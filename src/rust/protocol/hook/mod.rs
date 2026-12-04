//! PreToolUse フックの入口。ツールの入力（T1〜T8）を、判定する系統（POSIX・CMD・PowerShell）へ振り分ける。
//! 判定は 64 MiB スタックの別スレッドで、panic を捕まえ、全体の期限つきで走らせる。失敗・期限切れはすべて拒否にする。
use super::bounded_input::read_to_end;
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

mod cmd;
mod command;
mod model;
mod posix;
mod powershell;
#[cfg(test)]
mod rules_tests;
mod ssh;
mod timing;
mod wrap;

use model::{Ctx, Interp, PsAnalyzer, PsRequest, Reason, Verdict, cat};
use powershell::{Analyzer, Client};
use timing::{Summary, Timing};

/// 解析用スレッドのスタック量（深い入れ子でも溢れさせない）
const STACK_BYTES: usize = 64 * 1024 * 1024;
/// 判定全体の期限（POSIX・PowerShell 共通の入口の安全網。フックの入口 `run` から数え、HKLM・stdin の読取も含める）。PowerShell 解析の `TOTAL`（8秒）より長く、Codex のフックの期限（10秒）より短くし、期限切れは拒否で返す
const DEADLINE: Duration = Duration::from_secs(9);

/// 本文を読む系統
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Posix,
    Cmd,
    PowerShell,
}

impl Mode {
    /// 計時の記録に書く系統の名前
    fn label(self) -> &'static str {
        match self {
            Mode::Posix => "posix",
            Mode::Cmd => "cmd",
            Mode::PowerShell => "powershell",
        }
    }

    fn interp(self) -> Interp {
        match self {
            Mode::Posix => Interp::Posix,
            Mode::Cmd => Interp::Cmd,
            Mode::PowerShell => Interp::PowerShell,
        }
    }
}

/// shell の名前から系統を引く表。Codex の `detect_shell_type`（codex-rs/shell-command/src/shell_detect.rs）と同じ照合にする。
/// 大文字小文字・空白・ピリオドは正規化せず、完全一致のあとに `file_stem`（場所と拡張子）を外した名前で再び照合する
fn shell_name(shell: &str) -> Option<&'static str> {
    match shell {
        "pwsh" => Some("pwsh"),
        "powershell" => Some("powershell"),
        "cmd" => Some("cmd"),
        "bash" => Some("bash"),
        "sh" => Some("sh"),
        "zsh" => Some("zsh"),
        _ => {
            let stem = Path::new(shell).file_stem()?.to_str()?;
            if Path::new(stem) == Path::new(shell) {
                None
            } else {
                shell_name(stem)
            }
        }
    }
}

/// Codex が `get_shell_path` で POSIX 系の実行ファイルを探すときの代替の場所（PATH にない場合）。
/// Windows では `/bin/bash` などは現在のドライブの直下を指す
fn fallback_paths(name: &str) -> &'static [&'static str] {
    match name {
        "bash" => &["/bin/bash", "/usr/bin/bash"],
        "sh" => &["/bin/sh"],
        "zsh" => &["/bin/zsh"],
        _ => &[],
    }
}

/// PATHEXT の解析。`which` 8.0.0 の `parse_path_ext` と同じく、`.` で始まる項目だけを使い、未設定（Unicode でない値を含む）なら補わず空にする
fn parse_path_ext(pathext: Option<&str>) -> Vec<&str> {
    pathext.map_or_else(Vec::new, |v| {
        v.split(';').filter(|e| e.starts_with('.')).collect()
    })
}

/// `which` 8.0.0 の `has_executable_extension`。拡張子が PATHEXT のどれかに（大文字小文字を区別せず）当たるか
fn has_executable_extension(p: &Path, exts: &[&str]) -> bool {
    let Some(ext) = p.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    exts.iter().any(|e| ext.eq_ignore_ascii_case(&e[1..]))
}

/// 1つの場所 `dir` での候補。`which` と同じく、名前そのもの、続けて（名前が PATHEXT の拡張子で終わらないときだけ）PATHEXT の各拡張子を足したものの順
fn shell_candidates(dir: &Path, name: &str, exts: &[&str]) -> Vec<std::path::PathBuf> {
    let base = dir.join(name);
    let mut out = vec![base.clone()];
    if !has_executable_extension(&base, exts) {
        out.extend(exts.iter().map(|ext| dir.join(format!("{name}{ext}"))));
    }
    out
}

/// 実行ファイル `name` を PATH（PATHEXT 込み）と Codex の代替の場所から探す。
/// 探索と判定は `which` 8.0.0 の Windows の規則に合わせる。候補は `exists`（ファイルまたはシンボリックリンクか）で絞り、
/// 拡張子のある候補は存在だけで実行可能とみなし、拡張子のない候補は `is_binary`（`GetBinaryTypeW` に当たる）で実行可能かを問う。
/// 注入点（実ファイルに依存させない）は `exists`・`is_binary`。
/// 既知の差: `which` が行う、PATH の空の項目（作業フォルダーで探す）と、先頭の `~` の展開は写さない
/// （フックの作業フォルダーが Codex のものと同じとは限らないため）。
/// モデルが与えた shell のパスそのものは見ない（Codex の `get_shell_by_model_provided_path` も、パスを系統の判定にだけ使い、実行ファイルは探し直す）
fn find_shell(
    name: &str,
    path: &std::ffi::OsStr,
    pathext: Option<&str>,
    exists: &dyn Fn(&Path) -> bool,
    is_binary: &dyn Fn(&Path) -> bool,
) -> bool {
    let exts = parse_path_ext(pathext);
    let valid = |p: &Path| exists(p) && (p.extension().is_some() || is_binary(p));
    let in_path = std::env::split_paths(path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .any(|dir| shell_candidates(&dir, name, &exts).iter().any(|p| valid(p)));
    in_path || fallback_paths(name).iter().any(|p| exists(Path::new(p)))
}

/// `which` の Windows の `exists`: シンボリックリンクをたどらず、ファイルまたはシンボリックリンクなら真
#[cfg(not(test))]
fn path_exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file() || m.is_symlink())
}

/// `which` の Windows の `is_valid_executable`: `GetBinaryTypeW` が成功すれば実行可能（Windows 以外では実行ビットの代わりにファイルかで見る）
#[cfg(all(not(test), windows))]
fn is_binary_executable(p: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = p
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut kind = 0u32;
    // SAFETY: `wide` は NUL 終端、`kind` は有効な書き込み先
    unsafe {
        windows_sys::Win32::Storage::FileSystem::GetBinaryTypeW(wide.as_ptr(), &mut kind) != 0
    }
}

#[cfg(all(not(test), not(windows)))]
fn is_binary_executable(p: &Path) -> bool {
    p.is_file()
}

/// フックのプロセスの PATH・PATHEXT で POSIX 系の shell の実行ファイルが見つかるか。
/// 単体テストの生成テスト（規則表）では、環境で結果が揺れないよう「見つかる」に固定する（Git Bash が PATH にある前提）。
/// 実プロセスの検証（`Verify-HookParsing.ps1`）は、PATH へ空の `bash.exe`・`sh.exe`・`zsh.exe` を置いた場所を足して同じ前提にする
#[cfg(not(test))]
fn shell_on_path(name: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    // 未設定でも補わない（`which` は補わず、Codex も補わない探索になる）
    let pathext = std::env::var("PATHEXT").ok();
    find_shell(
        name,
        &path,
        pathext.as_deref(),
        &path_exists,
        &is_binary_executable,
    )
}

#[cfg(test)]
fn shell_on_path(_name: &str) -> bool {
    true
}

/// T4〜T8: 道具と shell から、本文を読む系統を入口で1つだけ決める。
/// PowerShell ツールは PowerShell、Bash ツールは POSIX。`exec_command` は shell の名前の表に従い、
/// 未指定なら OS の既定（Windows は PowerShell、それ以外は POSIX）、未知の名前なら Windows は CMD、それ以外は POSIX にする。
/// Windows で名前が POSIX 系（bash・sh・zsh）に当たったときは、Codex と同じくその実行ファイルを探し、見つからなければ
/// Codex の最後の代替（`cmd.exe`）と同じく CMD で読む（解決できない・判断できない場合は CMD に倒す）。
fn mode_of(tool: &str, shell: Option<&str>) -> Mode {
    mode_with(tool, shell, cfg!(windows), &shell_on_path)
}

/// `mode_of` の本体。OS と実行ファイルの探索を注入できる形にして、単体テストで実ファイルシステムに依存させない
fn mode_with(tool: &str, shell: Option<&str>, windows: bool, found: &dyn Fn(&str) -> bool) -> Mode {
    match (tool, shell) {
        ("PowerShell", _) => Mode::PowerShell,
        ("Bash", _) => Mode::Posix,
        (_, None) if windows => Mode::PowerShell,
        (_, Some(s)) => match shell_name(s) {
            Some("pwsh" | "powershell") => Mode::PowerShell,
            Some("cmd") => Mode::Cmd,
            Some(posix) if windows && !found(posix) => Mode::Cmd,
            Some(_) => Mode::Posix,
            None if windows => Mode::Cmd,
            None => Mode::Posix,
        },
        _ => Mode::Posix,
    }
}

/// 判定の仕事。別スレッドへ渡すため、所有する値だけを持つ
struct Job {
    mode: Mode,
    commands: Vec<String>,
    cli: String,
    config: String,
    client: Client,
    /// 昇格起動（E2）を使えるか。Windows の PowerShell ツールの入力だけ真
    elevation: bool,
}

impl Job {
    /// 本文のどれかが拒否なら、その拒否を返す（T3: `command` と `cmd` の両方）
    fn run(self) -> Verdict {
        self.commands.iter().try_for_each(|src| self.read_as(src))
    }

    /// 決めた系統の外部の解析器（POSIX は brush-parser、PowerShell は常駐の Parser）で本文を判定する
    fn read_as(&self, src: &str) -> Verdict {
        let mut analyzer = Analyzer::new(self.client.clone(), &self.cli, &self.config);
        match self.mode {
            Mode::PowerShell => analyzer.analyze(
                &PsRequest {
                    code: src,
                    sentinel: false,
                    elevation: self.elevation,
                },
                0,
            ),
            Mode::Cmd => {
                let mut cx = Ctx::new(&self.cli, &mut analyzer, Interp::Cmd);
                cmd::check_body(&mut cx, src, 0)
            }
            Mode::Posix => {
                let mut cx = Ctx::new(&self.cli, &mut analyzer, Interp::Posix);
                posix::check(&mut cx, src)
            }
        }
    }
}

/// 大きなスタックの別スレッドで判定する。panic・スレッドの失敗・期限切れは拒否（P1）にする。
/// `limit` は判定に使える残り時間（入口から `DEADLINE` までの残り）。2つ目の値は、期限切れで拒否したか
fn guarded(job: Job, limit: Duration) -> (Verdict, bool) {
    let interp = job.mode.interp();
    let failure = |token: &str| {
        Err(Reason {
            category: cat::SYNTAX,
            rule: "P1",
            token: token.into(),
            interp,
            node: String::new(),
        })
    };
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job.run()));
            let _ = tx.send(outcome);
        });
    if spawned.is_err() {
        return (failure("analysis failed"), false);
    }
    match rx.recv_timeout(limit) {
        Ok(Ok(verdict)) => (verdict, false),
        Err(mpsc::RecvTimeoutError::Timeout) => (failure("inspection deadline exceeded"), true),
        _ => (failure("analysis failed"), false),
    }
}

/// フックの入力を判定する。製品の入口（常駐の PowerShell 解析器は塩なしの1つ）。
/// 期限は入口（`started`）から数える
fn inspect(
    input: &Value,
    config: &Path,
    cli: &Path,
    started: Instant,
    summary: &mut Summary,
) -> Result<Value> {
    let begun = Instant::now();
    let result = judge(input, config, cli, Client::new(""), started, summary);
    summary.inspect_ms = u64::try_from(begun.elapsed().as_millis()).unwrap_or(u64::MAX);
    result
}

/// 開発用の照合（`examples/hook_corpus.rs`）が読む拒否の内訳
#[doc(hidden)]
pub struct DevReject {
    pub category: &'static str,
    pub rule: &'static str,
    pub token: String,
    pub node: String,
    pub interp: &'static str,
}

impl From<Reason> for DevReject {
    fn from(r: Reason) -> DevReject {
        DevReject {
            category: r.category,
            rule: r.rule,
            token: r.token,
            node: r.node,
            interp: r.interp.label(),
        }
    }
}

/// 開発用の照合入口。製品の経路は使わない。入口と同じ判定（`mode_of`・期限・panic の扱い）を、塩つきの常駐で行い、拒否の内訳を返す。
#[doc(hidden)]
pub fn dev_verdict(
    tool: &str,
    shell: Option<&str>,
    command: &str,
    config: &Path,
    cli: &Path,
    salt: &str,
) -> Option<DevReject> {
    let job = Job {
        mode: mode_of(tool, shell),
        commands: vec![command.to_owned()],
        cli: cli.to_string_lossy().into_owned(),
        config: config.to_string_lossy().into_owned(),
        client: Client::new(salt),
        elevation: may_elevate(tool, None),
    };
    guarded(job, DEADLINE).0.err().map(DevReject::from)
}

/// T3: `command`と`cmd`が併存する場合、どちらをホストが実行するかはここで決められないため、存在する全てを検査する
fn commands_of(arguments: &Value) -> Result<Vec<String>> {
    let mut commands = Vec::new();
    for key in ["command", "cmd"] {
        if let Some(value) = arguments.get(key) {
            commands.push(
                value
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("Hook command must be a string."))?
                    .to_owned(),
            );
        }
    }
    if commands.is_empty() {
        bail!("Hook command must be a string.");
    }
    Ok(commands)
}

/// `judge` の、計時の要約を使わない形（単体テスト用。期限はこの呼び出しから数える）
#[cfg(test)]
fn inspect_with(input: &Value, config: &Path, cli: &Path, client: Client) -> Result<Value> {
    judge(
        input,
        config,
        cli,
        client,
        Instant::now(),
        &mut Summary::default(),
    )
}

/// 昇格起動（E2）を使える入力か。Windows の `PowerShell` ツールだけで、Codex の形（`turn_id` あり）・
/// `exec_command`・Bash ツールは使えない。`turn_id` は入力の最上位の値（`dev_verdict` は入力を持たないので None）
fn may_elevate(tool: &str, turn_id: Option<&Value>) -> bool {
    cfg!(windows) && tool == "PowerShell" && turn_id.is_none()
}

/// T1: 対象のツールか。T2: 検査できない形は拒否。T3: `command`・`cmd` を両方検査。
/// 判定の要約（道具・系統・結果・規則・期限切れ・常駐 pwsh の統計）を `summary` へ書く
fn judge(
    input: &Value,
    config: &Path,
    cli: &Path,
    client: Client,
    started: Instant,
    summary: &mut Summary,
) -> Result<Value> {
    if !input.is_object() {
        bail!("Hook input must be an object.");
    }
    let name = input
        .get("tool_name")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("Hook tool_name must be a string."))?;
    summary.tool = timing::tool_label(name);
    if !matches!(
        name,
        "Bash" | "exec_command" | "functions.exec_command" | "PowerShell"
    ) {
        summary.verdict = "allow";
        return Ok(json!({}));
    }
    let arguments = input
        .get("tool_input")
        .filter(|v| v.is_object())
        .ok_or_else(|| anyhow::anyhow!("Hook tool_input must be an object."))?;
    let commands = commands_of(arguments)?;
    let shell = arguments.get("shell").and_then(Value::as_str);
    let mode = mode_of(name, shell);
    summary.mode = mode.label();
    let stats = client.clone();
    let job = Job {
        mode,
        commands,
        cli: cli.to_string_lossy().into_owned(),
        config: config.to_string_lossy().into_owned(),
        client,
        elevation: may_elevate(name, input.get("turn_id")),
    };
    // 入口からの残り時間で数える（stdin の読取に使った分も差し引く）
    let (verdict, deadline) = guarded(job, DEADLINE.saturating_sub(started.elapsed()));
    summary.ps = stats.stats();
    summary.deadline = deadline;
    match verdict {
        Ok(()) => {
            summary.verdict = "allow";
            Ok(json!({}))
        }
        Err(reason) => {
            summary.rule = Some(reason.rule.to_owned());
            Ok(deny(&rejection_text(&reason, cli, config)))
        }
    }
}

/// 削除として拒否した区分か（CLI の使い方を長く案内する）。それ以外は検査の限界で、短く案内する
fn is_deletion(category: &str) -> bool {
    [
        cat::DELETE,
        cat::REGISTRY,
        cat::G1,
        cat::SSH,
        cat::GLOB,
        cat::PS_METHOD,
        cat::PS_ELEVATE,
    ]
    .contains(&category)
}

/// 拒否の理由文。先頭は `Reason::message()`（区分・語・解釈系統）で、続けて CLI の使い方を添える
fn rejection_text(reason: &Reason, cli: &Path, config: &Path) -> String {
    let mut text = reason.message();
    let executable = cli.to_string_lossy();
    let config = config.to_string_lossy();
    // 削除命令を検知していない拒否（構文を静的に検査できない場合）は、削除の手順を長く添えても
    // 役に立たず、拒否のたびに大量の文脈を消費する。原因と書き換えの方向だけを短く返す。
    if !is_deletion(reason.category) {
        text.push_str(&inspection_limit_text(reason, &executable, &config));
        text.push_str(setup_hint(cli));
        return text;
    }
    // 昇格起動（S7）の拒否は、許可される形を先に示す。判定は変えず案内だけを足す。
    if reason.category == cat::PS_ELEVATE {
        text.push_str(ELEVATION_GUIDANCE);
    }
    text.push_str(&deletion_guidance(&executable, &config));
    text.push_str(setup_hint(cli));
    text
}

/// 昇格起動（S7）の拒否に添える、許可される形の説明（仕様は `powershell/admin.rs`）
const ELEVATION_GUIDANCE: &str = " Elevated Start-Process (-Verb) is allowed only in two forms: (1) the fixed administrator launch of the installed Prunlet CLI: cmd.exe with a single-quoted -ArgumentList of the form /d /c \"\"<CLI>\" --config \"<config>\" <args>[ > <absolute .json> 2>&1]\" using the same --config as the installed CLI, with only letters, digits and the characters _ . : \\ space = - { } (braces are for GUID key names), or (2) only in the Windows PowerShell tool, a static absolute path to a .exe outside any \\Windows\\ folder, that is not a shell or interpreter, not Prunlet itself and not python*/prunlet*, with -Verb RunAs (optionally -Wait, -PassThru, -WindowStyle, -WorkingDirectory). Elevating cmd other than form (1), pwsh, powershell or scripts is not allowed; ask the user to do that step themselves.";

/// 検査の限界による拒否に添える短い案内
fn inspection_limit_text(reason: &Reason, executable: &str, config: &str) -> String {
    let mut text = String::new();
    text.push_str(&format!(
        " The hook did not execute the command. This is an inspection limit, not a detected deletion: rewrite the command without that construct (for example, run the logic from a script file). For authorized deletions use the installed Prunlet CLI: {} --config {} delete --paths-file <absolute-json-file>.",
        cli_quote(executable),
        cli_quote(config)
    ));
    // PowerShell 自身の構文エラー・予約文字（S1）は、原因と直し方を添える。
    // 期限切れ・panic（P1）も SYNTAX+PowerShell になるため、規則 S1 だけに限る。
    if reason.category == cat::SYNTAX
        && reason.rule == "S1"
        && reason.interp == Interp::PowerShell
    {
        text.push_str(" The PowerShell parser itself reported a syntax error in this text (for example an unbalanced quote or an unexpected token), or the text contains the reserved character U+E000; fix the syntax, or put the logic in a .ps1 file.");
    }
    // CMD の拒否は、cmd.exeが読み直す文字列を保守的に読む規則による。直し方を添える。
    if matches!(reason.category, cat::CMD_META | cat::REINTERPRET) {
        text.push_str(" This rejection comes from the CMD interpretation rules, which accept only simple forms of text that cmd.exe re-reads (nested cmd /c, for /f command sets, start, .bat/.cmd files). Keep deletions on the Prunlet CLI and run other Windows operations from PowerShell (the PowerShell tool, or exec_command with shell=pwsh).");
    }
    text
}

/// 削除を検知した拒否に添える、OS ごとの Prunlet CLI の案内
fn deletion_guidance(executable: &str, config: &str) -> String {
    let (e, c) = (cli_quote(executable), cli_quote(config));
    if cfg!(windows) {
        format!(
            " The hook did not execute the command. The following CLI guidance applies only to authorized Windows deletion targets. For explicitly authorized targets, use the installed Prunlet CLI from the start with shell=cmd.exe and login=false: {e} --config {c} delete --paths-file <absolute-json-file>; for registry keys/values use {e} --config {c} registry-delete --view <32|64> [--value-name <literal-name> | --value-name=] [--recursive] -- <registry-key-path>. File and folder deletions have no Prunlet operation record. Normally restore recycled items using Windows Recycle Bin; a file or folder Windows reports as too large may instead be permanently deleted. Dry-run cannot predict the final disposition. Keep registry operationId and use registry-restore <operationId>. On hosts supporting exec_command sandbox permissions, request sandbox_permissions=\"require_escalated\" from the first real file deletion because Recycle Bin access may be restricted. This is a formal host permission request, not Windows UAC or administrator elevation. A dry-run does not prove real-operation permissions. Existing host approvals and policies still apply. Do not retry a policy-rejected target through another route or automatically resend a failed deletion; check uncertain file results using the source and Windows Recycle Bin; reconcile registry results using registry-reconcile <operationId> before deciding next steps."
        )
    } else if cfg!(target_os = "linux") {
        format!(
            " The hook did not execute the command. For explicitly authorized local Linux targets use the installed Prunlet CLI: {e} --config {c} delete --paths-file <absolute-json-file>. Items move to the freedesktop home Trash on the same mount. Existing host approvals and policies still apply. Do not resend ambiguous deletion; inspect the source and Trash."
        )
    } else {
        format!(
            " The hook did not execute the command. For explicitly authorized local macOS targets use the installed native Prunlet CLI: {e} --config {c} delete --paths-file <absolute-json-file>. Files normally go to macOS Trash without Prunlet operation records. Registry operations are Windows-only and are unsupported on macOS. SSH names and remote script text do not bypass inspection. Existing host approvals and policies still apply. Do not resend failed or ambiguous deletion; inspect the source and Trash."
        )
    }
}

/// 案内したCLIが実在しないWindowsの導入（Setup版を更新中・アンインストール後など）にだけ、再実行の案内を足す。
/// CLIが存在する通常の導入では空で、従来の拒否理由を1バイトも変えない。
fn setup_hint(cli: &Path) -> &'static str {
    if cfg!(windows) && !cli.exists() {
        " If that CLI is missing: retry in a minute (it may be mid-update), then rerun Setup."
    } else {
        ""
    }
}

/// 拒否理由へ添えるCLIパスの引用規則。各OSの完全な案内と同じ規則にそろえる。
/// Windowsは空白を含むときだけ二重引用し、他OSは常にPOSIXの単一引用にする。
fn cli_quote(s: &str) -> String {
    if !cfg!(windows) {
        format!("'{}'", s.replace('\'', "'\\''"))
    } else if s.chars().any(char::is_whitespace) {
        format!("\"{s}\"")
    } else {
        s.into()
    }
}

pub(crate) fn deny(reason: &str) -> Value {
    json!({"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":reason}})
}

/// 句点で終わっていなければ`.`を補う。
fn sentence(text: &str) -> String {
    let text = text.trim_end();
    if text.ends_with(['.', '!', '?']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

/// 検査できない入力（stdin の読み取り・JSON・入力の型の誤り）の拒否理由
pub(crate) fn uninspectable_reason(error: &anyhow::Error) -> String {
    format!(
        "Prunlet could not inspect the hook input: {}",
        sentence(&error.to_string())
    )
}

/// 標準入力のフック入力を判定し、JSON を1行だけ出力する。どんな失敗でも終了コードは0（拒否の JSON を出す）
/// 入口と終了の計時を `.prunlet-hook-timing.*.jsonl` へ記録する（失敗は無視。判定・出力・終了コードは変えない）
pub fn run(config_path: &Path, cli_path: &Path) -> i32 {
    let timing = Timing::begin(config_path);
    let mut summary = Summary::default();
    let result = read_and_inspect(config_path, cli_path, timing.started(), &mut summary);
    let output = match result {
        Ok(v) => v,
        Err(e) => {
            eprintln!("Prunlet hook: {e}");
            deny(&uninspectable_reason(&e))
        }
    };
    println!("{output}");
    let _ = io::stdout().flush();
    timing.end(&summary);
    0
}

/// stdin を読んで判定する。読取の時間と大きさ・ID を `summary` へ書く
fn read_and_inspect(
    config_path: &Path,
    cli_path: &Path,
    started: Instant,
    summary: &mut Summary,
) -> Result<Value> {
    let reading = Instant::now();
    let text = read_to_end(io::stdin().lock())?;
    summary.stdin_ms = u64::try_from(reading.elapsed().as_millis()).unwrap_or(u64::MAX);
    summary.bytes = text.len();
    let input: Value = serde_json::from_str(&text)?;
    summary.take_ids(&input);
    inspect(&input, config_path, cli_path, started, summary)
}

#[cfg(test)]
mod mode_tests {
    use super::*;
    use std::ffi::OsString;

    fn pick(shell: &str, windows: bool, found: bool) -> Mode {
        mode_with("exec_command", Some(shell), windows, &|_| found)
    }

    /// S1（PowerShell）と S7 の拒否文に案内が付き、先頭は `Reason::message()` のまま
    #[test]
    fn rejection_text_explains_powershell_syntax_and_elevation() {
        let reason_of = |category, rule, interp| Reason {
            category,
            rule,
            token: "x".to_string(),
            interp,
            node: String::new(),
        };
        let (cli, config) = (Path::new("prunlet"), Path::new("config.json"));
        let syntax = "The PowerShell parser itself reported a syntax error";
        let elevation = "Elevated Start-Process (-Verb) is allowed only in two forms";

        let reason = |category, interp| reason_of(category, "S1", interp);

        let s1 = reason(cat::SYNTAX, Interp::PowerShell);
        let text = rejection_text(&s1, cli, config);
        assert!(text.starts_with(&s1.message()));
        assert!(text.contains(syntax));
        assert!(!text.contains(elevation));

        let posix = reason(cat::SYNTAX, Interp::Posix);
        let text = rejection_text(&posix, cli, config);
        assert!(text.starts_with(&posix.message()));
        assert!(!text.contains(syntax));

        // 期限切れ・panic（P1）は SYNTAX+PowerShell でも構文エラーの案内を付けない
        let p1 = reason_of(cat::SYNTAX, "P1", Interp::PowerShell);
        let text = rejection_text(&p1, cli, config);
        assert!(text.starts_with(&p1.message()));
        assert!(!text.contains(syntax));

        let s7 = reason(cat::PS_ELEVATE, Interp::PowerShell);
        let text = rejection_text(&s7, cli, config);
        assert!(text.starts_with(&s7.message()));
        assert!(text.contains(elevation));
        assert!(!text.contains(syntax));
        if cfg!(windows) {
            assert!(text.contains("registry-delete"));
        }
    }

    /// 見つかるなら POSIX、見つからなければ CMD（Windows）。パス付き・拡張子付きの名前も同じ
    #[test]
    fn windows_posix_shell_needs_an_executable() {
        for shell in [
            "bash",
            "sh",
            "zsh",
            "/bin/zsh",
            "C:/Program Files/Git/bin/bash.exe",
        ] {
            assert_eq!(pick(shell, true, true), Mode::Posix, "{shell}");
            assert_eq!(pick(shell, true, false), Mode::Cmd, "{shell}");
        }
    }

    /// `\`区切りのパスは、実行OSがWindowsのときだけ`file_stem`が分解できる
    #[cfg(windows)]
    #[test]
    fn windows_posix_shell_accepts_backslash_path() {
        let shell = r"C:\Program Files\Git\bin\bash.exe";
        assert_eq!(pick(shell, true, true), Mode::Posix);
        assert_eq!(pick(shell, true, false), Mode::Cmd);
    }

    /// Windows 以外は従来どおり（探索の結果にかかわらず POSIX）。PowerShell・CMD・未知の名前も探索に依存しない
    #[test]
    fn non_windows_and_other_shells_ignore_the_search() {
        for found in [true, false] {
            assert_eq!(pick("zsh", false, found), Mode::Posix);
            assert_eq!(pick("unknown-shell", false, found), Mode::Posix);
            assert_eq!(pick("pwsh", true, found), Mode::PowerShell);
            assert_eq!(pick("cmd", true, found), Mode::Cmd);
            assert_eq!(pick("unknown-shell", true, found), Mode::Cmd);
        }
        assert_eq!(
            mode_with("exec_command", None, true, &|_| false),
            Mode::PowerShell
        );
        assert_eq!(
            mode_with("Bash", Some("cmd"), true, &|_| false),
            Mode::Posix
        );
        assert_eq!(
            mode_with("exec_command", None, false, &|_| false),
            Mode::Posix
        );
    }

    /// 探索する名前は、パス・拡張子を外した正規の名前（`C:\x\bash.exe` なら `bash`）
    #[test]
    fn search_uses_the_canonical_name() {
        let seen = std::cell::RefCell::new(Vec::new());
        let record = |name: &str| {
            seen.borrow_mut().push(name.to_string());
            true
        };
        mode_with("exec_command", Some("C:/x/bash.exe"), true, &record);
        assert_eq!(*seen.borrow(), ["bash"]);
    }

    #[cfg(windows)]
    #[test]
    fn search_uses_the_canonical_name_of_backslash_path() {
        let seen = std::cell::RefCell::new(Vec::new());
        let record = |name: &str| {
            seen.borrow_mut().push(name.to_string());
            true
        };
        mode_with("exec_command", Some(r"C:\x\bash.exe"), true, &record);
        assert_eq!(*seen.borrow(), ["bash"]);
    }

    #[test]
    fn find_shell_checks_path_pathext_and_fallbacks() {
        let path = std::env::join_paths(["dir-a", "", "dir-b"]).expect("PATH を組み立てる");
        let only = |want: &'static str| move |p: &Path| p == Path::new(want);
        let yes = |_: &Path| true;
        let ext = Some(".COM;.EXE");
        assert!(find_shell(
            "bash",
            &path,
            ext,
            &|p| p == Path::new("dir-b").join("bash.EXE"),
            &yes
        ));
        assert!(!find_shell(
            "bash",
            &path,
            ext,
            &|p| p == Path::new("dir-b").join("bash.CMD"),
            &yes
        ));
        assert!(!find_shell("bash", &path, ext, &|_| false, &yes));
        assert!(find_shell(
            "bash",
            &OsString::new(),
            ext,
            &only("/usr/bin/bash"),
            &yes
        ));
        assert!(find_shell(
            "sh",
            &OsString::new(),
            ext,
            &only("/bin/sh"),
            &yes
        ));
        assert!(!find_shell(
            "zsh",
            &OsString::new(),
            ext,
            &only("/usr/bin/zsh"),
            &yes
        ));
    }

    /// PATHEXT が未設定なら補わない（`which` と同じ）。bash.exe だけがある環境は見つからず、Codex と同じく CMD になる
    #[test]
    fn find_shell_does_not_default_pathext() {
        let path = std::env::join_paths(["dir"]).expect("PATH を組み立てる");
        let only_exe = |p: &Path| p == Path::new("dir").join("bash.exe");
        assert!(!find_shell("bash", &path, None, &only_exe, &|_| true));
        assert!(find_shell("bash", &path, Some(".exe"), &only_exe, &|_| {
            true
        }));
        // `.` で始まらない項目は使わない
        assert!(!find_shell(
            "bash",
            &path,
            Some("EXE;;COM"),
            &only_exe,
            &|_| true
        ));
    }

    /// 拡張子のない `bash` は、実行可能の判定（`GetBinaryTypeW` の注入）に通れば見つかり、通らなければ見つからない
    #[test]
    fn find_shell_accepts_extensionless_binary() {
        let path = std::env::join_paths(["dir"]).expect("PATH を組み立てる");
        let bare = |p: &Path| p == Path::new("dir").join("bash");
        assert!(find_shell("bash", &path, None, &bare, &|_| true));
        assert!(!find_shell("bash", &path, None, &bare, &|_| false));
        // 拡張子のある候補は存在だけで通る
        let exe = |p: &Path| p == Path::new("dir").join("bash.exe");
        assert!(find_shell("bash", &path, Some(".exe"), &exe, &|_| false));
    }
}
