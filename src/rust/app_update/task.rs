//! 定期保守のスケジュールタスク（`prunlet-maintenance.exe --config <config> maintain --apply`）の登録。
//!
//! 旧導入の `integration\maintenance-task.ps1` と同じ契約で、Setup 版でも毎日 03:00 とログオン時に保守を動かす。
//! - 名前: `Prunlet-Maintenance-<キー先頭24桁>`。キーは `SHA256(sid \n 小文字のCLIパス \n 小文字のconfigパス)` の大文字16進。
//!   CLI は `current\prunlet.exe`。旧導入は `~\.local\Prunlet\bin\prunlet.exe` から別の名前になる。
//! - 所有印: 説明欄の `Prunlet managed maintenance v1:<キー全体>`、利用者の SID、単一の Exec
//!   （Command は CLI か `prunlet-maintenance.exe`、引数は `--config "<config>" maintain --apply`）。
//!   1つでも違えば他人のタスクとして触らない。
//! - 旧導入のタスクが所有確認できれば、時刻・無効化などの設定を保ったまま実行先だけを `current` の保守 exe へ移す。
//!
//! Task Scheduler は `schtasks.exe` で扱い、[`TaskHost`] で差し替える。単体テストは偽の実装を使い、実際のタスクに触れない。
//! `velopack-test` ビルドは実際のタスクを一切扱わない。
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// 保守 exe のファイル名（`current` の中）。
const MAINTENANCE_EXE: &str = "prunlet-maintenance.exe";
const NAME_PREFIX: &str = "Prunlet-Maintenance-";
const MARKER_PREFIX: &str = "Prunlet managed maintenance v1:";

/// Task Scheduler への操作（ルートフォルダー `\` のタスクだけ）。
pub trait TaskHost {
    /// 名前のタスクがあるか。列挙できないときは Err（存在しないこととアクセス拒否を混同しない）。
    fn exists(&self, name: &str) -> Result<bool, String>;
    /// タスクの XML。
    fn export(&self, name: &str) -> Result<String, String>;
    /// XML から登録する。`overwrite` が false なら既存があると失敗する。
    fn create(&self, name: &str, xml: &str, overwrite: bool) -> Result<(), String>;
    fn delete(&self, name: &str) -> Result<(), String>;
}

/// 登録に要る入力。
#[derive(Debug, Clone)]
pub struct Spec {
    pub sid: String,
    /// `current\prunlet.exe`。
    pub executable: PathBuf,
    pub config: PathBuf,
    /// 旧導入の `bin\prunlet.exe`（あれば旧タスクの移行・撤去を試みる）。
    pub legacy_executable: Option<PathBuf>,
    /// 新規登録の日次トリガーの開始（`YYYY-MM-DDT03:00:00`）。
    pub start: String,
}

/// タスクの識別（名前・所有印・期待する実行内容）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Identity {
    name: String,
    marker: String,
    sid: String,
    executable: String,
    maintenance: String,
    arguments: String,
}

/// .NET の `ToLowerInvariant` と同じ単純な小文字化（文字ごと。結果が1文字にならない `İ` などは元の文字のまま）。
/// `str::to_lowercase` は語末の `Σ` の文脈処理などで .NET と結果が違い、名前のキーがずれるため使わない。
fn invariant_lower(text: &str) -> String {
    text.chars()
        .map(|c| {
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(single), None) => single,
                _ => c,
            }
        })
        .collect()
}

fn identity(sid: &str, executable: &Path, config: &Path) -> Result<Identity, String> {
    for path in [executable, config] {
        let text = path.to_string_lossy();
        if !path.is_absolute() || text.contains(['"', '\r', '\n']) {
            return Err(
                "Maintenance task paths must be absolute paths without quotes or line breaks."
                    .into(),
            );
        }
    }
    let executable_text = executable.to_string_lossy().into_owned();
    let config_text = config.to_string_lossy().into_owned();
    let seed = format!(
        "{sid}\n{}\n{}",
        invariant_lower(&executable_text),
        invariant_lower(&config_text)
    );
    let key = hex::encode_upper(Sha256::digest(seed.as_bytes()));
    let maintenance = executable
        .parent()
        .map(|dir| dir.join(MAINTENANCE_EXE))
        .ok_or("The CLI path has no parent folder.")?;
    Ok(Identity {
        name: format!("{NAME_PREFIX}{}", &key[..24]),
        marker: format!("{MARKER_PREFIX}{key}"),
        sid: sid.to_owned(),
        executable: executable_text,
        maintenance: maintenance.to_string_lossy().into_owned(),
        arguments: format!("--config \"{config_text}\" maintain --apply"),
    })
}

// ───────────────────────── XML の最小限の読み書き ─────────────────────────

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// `<tag ...>…</tag>` の内側（開始タグは属性付きでもよい）。
fn section<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let mut from = 0;
    while let Some(found) = xml[from..].find(&open) {
        let start = from + found + open.len();
        if matches!(xml[start..].chars().next(), Some('>' | ' ')) {
            let inner = start + xml[start..].find('>')? + 1;
            let end = inner + xml[inner..].find(&format!("</{tag}>"))?;
            return Some(&xml[inner..end]);
        }
        from = start;
    }
    None
}

/// 内側の文字列（エスケープを戻したもの）。
fn element(xml: &str, tag: &str) -> Option<String> {
    section(xml, tag).map(unescape)
}

/// 最初の `<tag>…</tag>` の内側を置き換える。無ければ None。
fn replace_element(xml: &str, tag: &str, value: &str) -> Option<String> {
    let inner = section(xml, tag)?;
    let start = inner.as_ptr() as usize - xml.as_ptr() as usize;
    Some(format!(
        "{}{}{}",
        &xml[..start],
        escape(value),
        &xml[start + inner.len()..]
    ))
}

/// 最初の `<tag>…</tag>` を取り除く（無ければそのまま）。
fn strip_element(xml: &str, tag: &str) -> String {
    let Some(inner) = section(xml, tag) else {
        return xml.to_owned();
    };
    let inner_start = inner.as_ptr() as usize - xml.as_ptr() as usize;
    let start = xml[..inner_start].rfind(&format!("<{tag}")).unwrap_or(0);
    let end = inner_start + inner.len() + format!("</{tag}>").len();
    format!("{}{}", &xml[..start], &xml[end..])
}

/// Actions が単一の Exec だけか（COM ハンドラー・メール・メッセージ表示などを含まない）。
fn single_exec(actions: &str) -> bool {
    let names: Vec<&str> = actions
        .split('<')
        .skip(1)
        .filter(|part| !part.starts_with('/'))
        .map(|part| part.split(['>', ' ', '/']).next().unwrap_or(""))
        .collect();
    names.iter().filter(|name| **name == "Exec").count() == 1
        && names
            .iter()
            .all(|name| matches!(*name, "Exec" | "Command" | "Arguments" | "WorkingDirectory"))
}

/// 所有印・利用者・単一の Exec・Command・引数を確かめる。外れたら理由を返す（タスクは保全する）。
fn assert_owned(id: &Identity, xml: &str) -> Result<(), String> {
    let description =
        section(xml, "RegistrationInfo").and_then(|info| element(info, "Description"));
    let principal = section(xml, "Principals").and_then(|p| element(p, "UserId"));
    let actions = section(xml, "Actions");
    let owned = description.as_deref() == Some(id.marker.as_str())
        && principal.is_some_and(|user| user.eq_ignore_ascii_case(&id.sid))
        && actions.is_some_and(single_exec);
    if !owned {
        return Err(
            "Existing maintenance task is not owned by this installation; it was preserved.".into(),
        );
    }
    let command = element(xml, "Command");
    let arguments = element(xml, "Arguments");
    let same = |a: &str, b: &str| invariant_lower(a) == invariant_lower(b);
    let command_ok = command
        .as_deref()
        .is_some_and(|c| same(c, &id.executable) || same(c, &id.maintenance));
    let arguments_ok = arguments.as_deref().is_some_and(|a| same(a, &id.arguments));
    if !command_ok || !arguments_ok {
        return Err("Existing maintenance task action was changed; it was preserved.".into());
    }
    Ok(())
}

fn runs_maintenance_exe(id: &Identity, xml: &str) -> bool {
    element(xml, "Command").is_some_and(|c| invariant_lower(&c) == invariant_lower(&id.maintenance))
}

/// 新規登録の XML（パスは Command と Arguments に別々に保存し、shell へ渡さない）。
fn fresh_xml(id: &Identity, start: &str) -> String {
    let sid = escape(&id.sid);
    let marker = escape(&id.marker);
    let command = escape(&id.maintenance);
    let arguments = escape(&id.arguments);
    let start = escape(start);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>{marker}</Description></RegistrationInfo>
  <Triggers><CalendarTrigger><StartBoundary>{start}</StartBoundary><Enabled>true</Enabled><ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay></CalendarTrigger><LogonTrigger><Enabled>true</Enabled><UserId>{sid}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Owner"><UserId>{sid}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><Enabled>true</Enabled><Hidden>true</Hidden><ExecutionTimeLimit>PT0S</ExecutionTimeLimit></Settings>
  <Actions Context="Owner"><Exec><Command>{command}</Command><Arguments>{arguments}</Arguments></Exec></Actions>
</Task>
"#
    )
}

// ───────────────────────── 登録・解除・状態 ─────────────────────────

/// 登録の結果。
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Created,
    /// 旧 CLI を指す自分のタスクの実行先を保守 exe へ直した。
    Updated,
    /// 旧導入のタスクを引き継いで新しい名前へ移した。
    Migrated,
    Unchanged,
    /// 所有を確かめられない同名のタスクがあるため触らなかった（理由つき）。
    Preserved(String),
}

/// 旧導入のタスクの扱い。
#[derive(Debug, PartialEq, Eq)]
pub enum Legacy {
    Absent,
    Removed,
    /// 所有を確かめられないので残した。
    Preserved(String),
    /// 撤去に失敗した（次回再試行）。
    Failed(String),
    /// 新しい名前のタスクが所有外で何も変更しなかったため、旧タスクは調べていない。
    Unchecked,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Report {
    pub name: String,
    pub outcome: Outcome,
    pub legacy: Legacy,
}

impl Report {
    /// 次の更新・起動で再試行すべきか（保全した所有外のタスクは再試行しても変わらないので含めない）。
    pub fn needs_retry(&self) -> bool {
        matches!(self.legacy, Legacy::Failed(_))
    }

    /// 導入記録（`setup.maintenanceTask`）の値。
    pub fn to_json(&self, at: u64) -> Value {
        let (status, detail) = match &self.outcome {
            Outcome::Created => ("created", None),
            Outcome::Updated => ("updated", None),
            Outcome::Migrated => ("migrated", None),
            Outcome::Unchanged => ("unchanged", None),
            Outcome::Preserved(reason) => ("preserved", Some(reason.clone())),
        };
        let (legacy, legacy_detail) = match &self.legacy {
            Legacy::Absent => ("absent", None),
            Legacy::Removed => ("removed", None),
            Legacy::Preserved(reason) => ("preserved", Some(reason.clone())),
            Legacy::Failed(reason) => ("failed", Some(reason.clone())),
            Legacy::Unchecked => ("unchecked", None),
        };
        let mut value = json!({"status": status, "name": self.name, "legacy": legacy, "at": at});
        if let Some(detail) = detail.or(legacy_detail) {
            value["detail"] = json!(detail);
        }
        value
    }
}

fn read(host: &dyn TaskHost, name: &str) -> Result<Option<String>, String> {
    if host.exists(name)? {
        host.export(name).map(Some)
    } else {
        Ok(None)
    }
}

/// 登録したタスクを読み直し、所有印と実行先を確かめる。
fn verify(host: &dyn TaskHost, id: &Identity) -> Result<(), String> {
    let xml = host.export(&id.name)?;
    assert_owned(id, &xml)?;
    if !runs_maintenance_exe(id, &xml) {
        return Err(
            "Maintenance task registration did not select the console-free executable.".into(),
        );
    }
    Ok(())
}

/// 登録して読み直す。確認に失敗したら、今回の呼び出しが作った・置き換えたタスクを戻す（作ったなら削除、
/// 置換なら元の XML を張り直す）。放置すると次回から所有外に見える残骸になる。
/// 戻しも失敗したら、元の失敗に `; rollback failed: <理由>` を付けて返す（呼び出し側が再試行として記録する）。
fn create_verified(
    host: &dyn TaskHost,
    id: &Identity,
    xml: &str,
    previous: Option<&str>,
) -> Result<(), String> {
    host.create(&id.name, xml, previous.is_some())?;
    verify(host, id).map_err(|error| {
        let rollback = match previous {
            Some(old) => host.create(&id.name, old, true),
            None => host.delete(&id.name),
        };
        match rollback {
            Ok(()) => error,
            Err(failure) => format!("{error}; rollback failed: {failure}"),
        }
    })
}

fn adopt(host: &dyn TaskHost, id: &Identity, source: &str) -> Result<(), String> {
    let xml = replace_element(source, "Description", &id.marker)
        .and_then(|xml| replace_element(&xml, "Command", &id.maintenance))
        .ok_or("The legacy maintenance task has an unexpected shape; it was preserved.")?;
    // 名前は /TN で決める。旧名の URI は引き継がない。
    create_verified(host, id, &strip_element(&xml, "URI"), None)
}

fn repoint(host: &dyn TaskHost, id: &Identity, xml: &str) -> Result<Outcome, String> {
    if runs_maintenance_exe(id, xml) {
        return Ok(Outcome::Unchanged);
    }
    let changed = replace_element(xml, "Command", &id.maintenance)
        .ok_or("The maintenance task has an unexpected shape; it was preserved.")?;
    create_verified(host, id, &changed, Some(xml))?;
    Ok(Outcome::Updated)
}

/// 旧タスクを撤去する。既に読んだ結果（無い場合の `None`・所有外の XML を含む）は `known` で渡し、再取得しない
/// （一覧が約0.9秒、PowerShell の XML 取得が約1.5秒かかるため）。
fn remove_legacy(
    host: &dyn TaskHost,
    legacy: Option<&Identity>,
    known: Option<Option<String>>,
) -> Legacy {
    let Some(legacy) = legacy else {
        return Legacy::Absent;
    };
    let found = match known {
        Some(read_result) => Ok(read_result),
        None => read(host, &legacy.name),
    };
    match found {
        Err(error) => Legacy::Failed(error),
        Ok(None) => Legacy::Absent,
        Ok(Some(xml)) => match assert_owned(legacy, &xml) {
            Err(reason) => Legacy::Preserved(reason),
            Ok(()) => match host.delete(&legacy.name) {
                Ok(()) => Legacy::Removed,
                Err(error) => Legacy::Failed(error),
            },
        },
    }
}

fn legacy_identity(spec: &Spec) -> Result<Option<Identity>, String> {
    match &spec.legacy_executable {
        Some(path)
            if !path
                .to_string_lossy()
                .eq_ignore_ascii_case(&spec.executable.to_string_lossy()) =>
        {
            identity(&spec.sid, path, &spec.config).map(Some)
        }
        _ => Ok(None),
    }
}

/// 保守タスクを登録・更新する。失敗（Err）は呼び出し側が記録し、次の更新・起動で再試行する。
pub fn ensure(host: &dyn TaskHost, spec: &Spec) -> Result<Report, String> {
    let id = identity(&spec.sid, &spec.executable, &spec.config)?;
    let legacy = legacy_identity(spec)?;
    let mut known_legacy: Option<Option<String>> = None;
    let outcome = match read(host, &id.name)? {
        Some(xml) => match assert_owned(&id, &xml) {
            Err(reason) => {
                return Ok(Report {
                    name: id.name,
                    outcome: Outcome::Preserved(reason),
                    legacy: Legacy::Unchecked,
                });
            }
            Ok(()) => repoint(host, &id, &xml)?,
        },
        None => {
            // 旧タスクは1回だけ読み、所有確認と撤去で共用する。
            if let Some(old) = legacy.as_ref() {
                known_legacy = Some(read(host, &old.name)?);
            }
            let owned = legacy
                .as_ref()
                .zip(known_legacy.as_ref().and_then(Option::as_ref));
            match owned.filter(|(old, xml)| assert_owned(old, xml).is_ok()) {
                Some((_, source)) => {
                    adopt(host, &id, source)?;
                    Outcome::Migrated
                }
                None => {
                    create_verified(host, &id, &fresh_xml(&id, &spec.start), None)?;
                    Outcome::Created
                }
            }
        }
    };
    let legacy = remove_legacy(host, legacy.as_ref(), known_legacy);
    Ok(Report {
        name: id.name,
        outcome,
        legacy,
    })
}

/// 解除する。所有確認できる自分のタスクだけを消し、消したかを返す（旧導入のタスクは触らない）。
pub fn unregister(host: &dyn TaskHost, spec: &Spec) -> Result<bool, String> {
    let id = identity(&spec.sid, &spec.executable, &spec.config)?;
    match read(host, &id.name)? {
        Some(xml) if assert_owned(&id, &xml).is_ok() => host.delete(&id.name).map(|()| true),
        _ => Ok(false),
    }
}

/// `setup status` 用の現在の状態（`registered`・`outdated`・`missing`・`preserved`・`error`）。
pub fn status(host: &dyn TaskHost, spec: &Spec) -> Value {
    let id = match identity(&spec.sid, &spec.executable, &spec.config) {
        Ok(id) => id,
        Err(error) => return json!({"status":"error","detail":error}),
    };
    let legacy = legacy_identity(spec).ok().flatten();
    let legacy_present = legacy
        .as_ref()
        .is_some_and(|l| host.exists(&l.name).unwrap_or(false));
    let mut value = match read(host, &id.name) {
        Err(error) => json!({"status":"error","detail":error}),
        Ok(None) => json!({"status":"missing"}),
        Ok(Some(xml)) => match assert_owned(&id, &xml) {
            Err(reason) => json!({"status":"preserved","detail":reason}),
            Ok(()) if runs_maintenance_exe(&id, &xml) => json!({"status":"registered"}),
            Ok(()) => json!({"status":"outdated"}),
        },
    };
    value["name"] = json!(id.name);
    value["legacyPresent"] = json!(legacy_present);
    value
}

// ───────────────────────── 本番（schtasks.exe） ─────────────────────────

/// `schtasks.exe` を使う実際の Task Scheduler。XML は状態フォルダーの一時ファイルを経由して渡す。
pub struct Schtasks {
    work_dir: PathBuf,
}

impl Schtasks {
    fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        Self::spawn("schtasks.exe", &["schtasks.exe"], args)
    }

    /// Windows PowerShell 5.1（System32 に常にある）で XML を UTF-16 のまま取り出す（1回 1〜2 秒）。
    fn run_powershell(&self, script: &str) -> Result<Vec<u8>, String> {
        Self::spawn(
            "powershell.exe",
            &["WindowsPowerShell", "v1.0", "powershell.exe"],
            &["-NoProfile", "-NonInteractive", "-Command", script],
        )
    }

    /// `label` は失敗メッセージに出す、実際に動かしたプログラムの名前。
    fn spawn(label: &str, program: &[&str], args: &[&str]) -> Result<Vec<u8>, String> {
        use std::os::windows::process::CommandExt;
        let system = std::env::var_os("SystemRoot")
            .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        let exe = program
            .iter()
            .fold(system.join("System32"), |path, part| path.join(part));
        let output = std::process::Command::new(exe)
            .args(args)
            .stdin(std::process::Stdio::null())
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .output()
            .map_err(|e| format!("{label} could not be started: {e}"))?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            let text = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            Err(format!("{label} failed ({}): {text}", output.status))
        }
    }
}

/// `Export-ScheduledTask` の XML を、UTF-16LE のバイト列の Base64（ASCII だけ）で受けた出力から戻す。
/// `schtasks /Query /XML` はパイプへコンソールの文字コード（CP932 など）で出し、非 ASCII が劣化するため使わない。
/// ASCII の Base64 以外のバイト・不正な UTF-16（孤立サロゲート）・U+FFFD を含む出力は、劣化の疑いとして拒否する
/// （呼び出し側は作成・置換をしない）。
fn decode_export(stdout: &[u8]) -> Result<String, String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let bad = || "The task XML could not be read without loss.".to_owned();
    let text = stdout.trim_ascii();
    if text.is_empty()
        || !text
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
    {
        return Err(bad());
    }
    let bytes = STANDARD.decode(text).map_err(|_| bad())?;
    let (pairs, rest) = bytes.as_chunks::<2>();
    if !rest.is_empty() {
        return Err(bad());
    }
    let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    let xml = String::from_utf16(&units).map_err(|_| bad())?;
    if xml.contains('\u{FFFD}') {
        return Err(bad());
    }
    Ok(xml.trim_start_matches('\u{FEFF}').to_owned())
}

impl TaskHost for Schtasks {
    fn exists(&self, name: &str) -> Result<bool, String> {
        let listing = self.run(&["/Query", "/FO", "CSV", "/NH"])?;
        let wanted = format!("\"\\{name}\"").to_lowercase();
        Ok(String::from_utf8_lossy(&listing)
            .lines()
            .any(|line| line.to_lowercase().split(',').next() == Some(wanted.as_str())))
    }

    fn export(&self, name: &str) -> Result<String, String> {
        // 名前は自分の形式（英数字とハイフン）だけ。スクリプトへ埋め込むため、他の文字は拒否する。
        if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err("The task name is not in the expected form.".into());
        }
        let script = format!(
            "[Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes((Export-ScheduledTask -TaskPath '\\' -TaskName '{name}' -ErrorAction Stop)))"
        );
        let output = self.run_powershell(&script)?;
        decode_export(&output)
    }

    fn create(&self, name: &str, xml: &str, overwrite: bool) -> Result<(), String> {
        std::fs::create_dir_all(&self.work_dir)
            .map_err(|e| format!("The task work folder cannot be created: {e}"))?;
        let file = self.work_dir.join(format!(
            "maintenance-task-{}.xml",
            uuid::Uuid::new_v4().simple()
        ));
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
        std::fs::write(&file, bytes).map_err(|e| format!("The task XML cannot be written: {e}"))?;
        let path = file.to_string_lossy().into_owned();
        let mut args = vec!["/Create", "/TN", name, "/XML", path.as_str()];
        if overwrite {
            args.push("/F");
        }
        let result = self.run(&args).map(|_| ());
        let _ = std::fs::remove_file(&file);
        result
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        self.run(&["/Delete", "/TN", name, "/F"]).map(|_| ())
    }
}

/// 本番の入力。`velopack-test` ビルドは None（実際のタスクに触れない）。config が無ければ Err。
fn production(executable: &Path) -> Option<Result<(Schtasks, Spec), String>> {
    #[cfg(feature = "velopack-test")]
    {
        let _ = executable;
        None
    }
    #[cfg(not(feature = "velopack-test"))]
    {
        Some(production_inputs(executable))
    }
}

#[cfg(not(feature = "velopack-test"))]
fn production_inputs(executable: &Path) -> Result<(Schtasks, Spec), String> {
    let sid = crate::platform::windows::security::current_user_sid().map_err(|e| e.to_string())?;
    let config = super::paths::resolve_config()
        .filter(|choice| choice.exists)
        .ok_or("The config does not exist yet.")?;
    let work_dir = super::paths::state_dir().ok_or("The state folder cannot be resolved.")?;
    let spec = Spec {
        sid,
        executable: executable.to_path_buf(),
        config: config.path,
        legacy_executable: super::paths::legacy_bin().map(|bin| bin.join("prunlet.exe")),
        start: chrono::Local::now().format("%Y-%m-%dT03:00:00").to_string(),
    };
    Ok((Schtasks { work_dir }, spec))
}

/// 本番の登録。テスト用ビルドでは None。
pub fn ensure_production(executable: &Path) -> Option<Result<Report, String>> {
    production(executable).map(|inputs| inputs.and_then(|(host, spec)| ensure(&host, &spec)))
}

/// 本番の解除。テスト用ビルドでは None。config が無い導入は解除する物が無い（false）。
pub fn unregister_production(executable: &Path) -> Option<Result<bool, String>> {
    production(executable).map(|inputs| match inputs {
        Ok((host, spec)) => unregister(&host, &spec),
        Err(_) => Ok(false),
    })
}

/// 本番の状態。
pub fn status_production(executable: &Path) -> Value {
    match production(executable) {
        None => json!({"status":"skipped","detail":"no task scheduler in this build"}),
        Some(Ok((host, spec))) => status(&host, &spec),
        Some(Err(error)) => json!({"status":"error","detail":error}),
    }
}

/// テスト用の偽の Task Scheduler（名前 → XML）。
#[cfg(test)]
#[derive(Default)]
struct FakeHost {
    tasks: std::cell::RefCell<std::collections::BTreeMap<String, String>>,
    fail_delete: bool,
    /// 保守 exe を指す XML を登録すると、読み直しの XML の形が変わる（所有印が消える）。
    mangle_created: bool,
    fail_exists: bool,
    fail_export: bool,
    /// `exists` と `export` を呼んだ回数（再取得をしないことの確認用）。
    reads: std::cell::Cell<u32>,
}

#[cfg(test)]
impl TaskHost for FakeHost {
    fn exists(&self, name: &str) -> Result<bool, String> {
        self.reads.set(self.reads.get() + 1);
        if self.fail_exists {
            return Err("cannot list".into());
        }
        Ok(self.tasks.borrow().contains_key(name))
    }

    fn export(&self, name: &str) -> Result<String, String> {
        self.reads.set(self.reads.get() + 1);
        if self.fail_export {
            return Err("cannot export".into());
        }
        self.tasks
            .borrow()
            .get(name)
            .cloned()
            .ok_or_else(|| "not found".to_owned())
    }

    fn create(&self, name: &str, xml: &str, overwrite: bool) -> Result<(), String> {
        let mut tasks = self.tasks.borrow_mut();
        if !overwrite && tasks.contains_key(name) {
            return Err("already exists".into());
        }
        let stored = if self.mangle_created && xml.contains("prunlet-maintenance.exe") {
            xml.replace("Prunlet managed", "Mangled")
        } else {
            xml.to_owned()
        };
        tasks.insert(name.to_owned(), stored);
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        if self.fail_delete {
            return Err("access denied".into());
        }
        self.tasks.borrow_mut().remove(name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SID: &str = "S-1-5-21-1-2-3-1001";

    fn spec() -> Spec {
        Spec {
            sid: SID.into(),
            executable: PathBuf::from(r"C:\Apps\PrunletApp\current\prunlet.exe"),
            config: PathBuf::from(r"C:\Users\a b\.local\Prunlet\config.json"),
            legacy_executable: Some(PathBuf::from(
                r"C:\Users\a b\.local\Prunlet\bin\prunlet.exe",
            )),
            start: "2026-01-02T03:00:00".into(),
        }
    }

    fn ids() -> (Identity, Identity) {
        let spec = spec();
        (
            identity(SID, &spec.executable, &spec.config).unwrap(),
            legacy_identity(&spec).unwrap().unwrap(),
        )
    }

    /// 旧導入が登録した形（利用者が時刻や無効化を変えた設定を含む）。
    fn legacy_xml(legacy: &Identity, command: &str) -> String {
        format!(
            "<Task><RegistrationInfo><Description>{}</Description><URI>\\{}</URI></RegistrationInfo>\
             <Triggers><CalendarTrigger><StartBoundary>2026-05-05T04:15:00</StartBoundary></CalendarTrigger></Triggers>\
             <Principals><Principal id=\"Owner\"><UserId>{SID}</UserId></Principal></Principals>\
             <Settings><Enabled>false</Enabled></Settings>\
             <Actions Context=\"Owner\"><Exec><Command>{}</Command><Arguments>{}</Arguments></Exec></Actions></Task>",
            escape(&legacy.marker),
            legacy.name,
            escape(command),
            escape(&legacy.arguments)
        )
    }

    #[test]
    fn name_follows_the_script_contract() {
        let (id, legacy) = ids();
        assert_eq!(id.name, "Prunlet-Maintenance-57C4EDCBF4C005FB8FDC3DA9");
        assert_eq!(
            id.marker,
            "Prunlet managed maintenance v1:57C4EDCBF4C005FB8FDC3DA9C940A36AFEFC7027314EE0A30C631D4E02F228CD"
        );
        assert_eq!(
            id.maintenance,
            r"C:\Apps\PrunletApp\current\prunlet-maintenance.exe"
        );
        assert_eq!(
            id.arguments,
            r#"--config "C:\Users\a b\.local\Prunlet\config.json" maintain --apply"#
        );
        assert_ne!(id.name, legacy.name);
        assert!(identity(SID, Path::new("relative.exe"), &spec().config).is_err());
    }

    #[test]
    fn fresh_registration_is_idempotent_and_owned() {
        let host = FakeHost::default();
        let report = ensure(&host, &spec()).unwrap();
        assert_eq!(report.outcome, Outcome::Created);
        assert_eq!(report.legacy, Legacy::Absent);
        let (id, _) = ids();
        let xml = host.export(&id.name).unwrap();
        assert!(xml.contains("<StartBoundary>2026-01-02T03:00:00</StartBoundary>"));
        assert!(xml.contains("<LogonTrigger>"));
        assert_eq!(status(&host, &spec())["status"], "registered");
        assert_eq!(ensure(&host, &spec()).unwrap().outcome, Outcome::Unchanged);
        // 同じ入力なら登録を張り直さない（利用者が変えた設定を壊さない）。
        assert_eq!(host.tasks.borrow().len(), 1);
    }

    #[test]
    fn a_task_with_the_same_name_but_no_marker_is_preserved() {
        let host = FakeHost::default();
        let (id, _) = ids();
        let foreign =
            "<Task><RegistrationInfo><Description>mine</Description></RegistrationInfo></Task>";
        host.create(&id.name, foreign, false).unwrap();
        let report = ensure(&host, &spec()).unwrap();
        assert!(matches!(report.outcome, Outcome::Preserved(_)));
        assert!(!report.needs_retry());
        assert_eq!(host.export(&id.name).unwrap(), foreign);
        assert_eq!(status(&host, &spec())["status"], "preserved");
        assert!(!unregister(&host, &spec()).unwrap());
        assert_eq!(host.export(&id.name).unwrap(), foreign);
    }

    #[test]
    fn a_task_whose_arguments_were_changed_is_preserved() {
        let host = FakeHost::default();
        let (id, _) = ids();
        let xml = legacy_xml(&id, &id.maintenance)
            .replace("maintain --apply", "maintain --apply --extra");
        host.create(&id.name, &xml, false).unwrap();
        assert!(matches!(
            ensure(&host, &spec()).unwrap().outcome,
            Outcome::Preserved(_)
        ));
        assert_eq!(host.export(&id.name).unwrap(), xml);
    }

    #[test]
    fn an_owned_task_pointing_at_the_cli_is_repointed_keeping_user_settings() {
        let host = FakeHost::default();
        let (id, _) = ids();
        host.create(&id.name, &legacy_xml(&id, &id.executable), false)
            .unwrap();
        let report = ensure(&host, &spec()).unwrap();
        assert_eq!(report.outcome, Outcome::Updated);
        let xml = host.export(&id.name).unwrap();
        assert!(xml.contains("<Enabled>false</Enabled>") && xml.contains("04:15:00"));
        assert!(runs_maintenance_exe(&id, &xml));
    }

    #[test]
    fn legacy_task_is_migrated_and_removed() {
        let host = FakeHost::default();
        let (id, legacy) = ids();
        let old = legacy_xml(
            &legacy,
            r"C:\Users\a b\.local\Prunlet\bin\prunlet-maintenance.exe",
        );
        host.create(&legacy.name, &old, false).unwrap();
        let report = ensure(&host, &spec()).unwrap();
        assert_eq!(report.outcome, Outcome::Migrated);
        assert_eq!(report.legacy, Legacy::Removed);
        assert_eq!(host.tasks.borrow().len(), 1);
        let xml = host.export(&id.name).unwrap();
        assert!(xml.contains("<Enabled>false</Enabled>") && xml.contains("04:15:00"));
        assert!(!xml.contains("<URI>"));
        assert!(xml.contains(&escape(&id.marker)) && runs_maintenance_exe(&id, &xml));
        assert_eq!(status(&host, &spec())["legacyPresent"], false);
    }

    #[test]
    fn a_foreign_legacy_named_task_is_kept_and_a_fresh_task_is_made() {
        let host = FakeHost::default();
        let (id, legacy) = ids();
        let foreign =
            "<Task><RegistrationInfo><Description>other</Description></RegistrationInfo></Task>";
        host.create(&legacy.name, foreign, false).unwrap();
        let report = ensure(&host, &spec()).unwrap();
        assert_eq!(report.outcome, Outcome::Created);
        assert!(matches!(report.legacy, Legacy::Preserved(_)));
        assert_eq!(host.export(&legacy.name).unwrap(), foreign);
        assert!(host.exists(&id.name).unwrap());
    }

    #[test]
    fn a_failed_legacy_removal_asks_for_a_retry_without_losing_the_new_task() {
        let host = FakeHost {
            fail_delete: true,
            ..FakeHost::default()
        };
        let (id, legacy) = ids();
        host.create(
            &legacy.name,
            &legacy_xml(&legacy, &legacy.executable),
            false,
        )
        .unwrap();
        let report = ensure(&host, &spec()).unwrap();
        assert!(matches!(report.legacy, Legacy::Failed(_)) && report.needs_retry());
        assert!(host.exists(&id.name).unwrap());
        assert_eq!(report.to_json(7)["legacy"], "failed");
    }

    #[test]
    fn unregister_removes_only_the_owned_task() {
        let host = FakeHost::default();
        let (id, legacy) = ids();
        ensure(&host, &spec()).unwrap();
        host.create(
            &legacy.name,
            &legacy_xml(&legacy, &legacy.executable),
            false,
        )
        .unwrap();
        assert!(unregister(&host, &spec()).unwrap());
        assert!(!host.exists(&id.name).unwrap());
        assert!(host.exists(&legacy.name).unwrap());
        assert!(!unregister(&host, &spec()).unwrap());
    }

    #[test]
    fn schtasks_pretty_printed_xml_of_a_hand_made_task_is_owned() {
        // `schtasks /Query /XML` が返す整形済みの形（RunLevel なし、Principal より後に Triggers、URI あり）。
        let (id, _) = ids();
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n  <RegistrationInfo>\r\n    <Description>{}</Description>\r\n    <URI>\\{}</URI>\r\n  </RegistrationInfo>\r\n  <Principals>\r\n    <Principal id=\"Owner\">\r\n      <UserId>{SID}</UserId>\r\n      <LogonType>InteractiveToken</LogonType>\r\n    </Principal>\r\n  </Principals>\r\n  <Triggers>\r\n    <LogonTrigger>\r\n      <UserId>PC\\user</UserId>\r\n    </LogonTrigger>\r\n  </Triggers>\r\n  <Actions Context=\"Owner\">\r\n    <Exec>\r\n      <Command>{}</Command>\r\n      <Arguments>{}</Arguments>\r\n    </Exec>\r\n  </Actions>\r\n</Task>",
            id.marker,
            id.name,
            id.maintenance.to_uppercase(),
            id.arguments.replace('"', "&quot;")
        );
        assert_eq!(assert_owned(&id, &xml), Ok(()));
        let host = FakeHost::default();
        host.create(&id.name, &xml, false).unwrap();
        assert_eq!(ensure(&host, &spec()).unwrap().outcome, Outcome::Unchanged);
    }

    #[test]
    fn xml_values_with_markup_characters_round_trip() {
        let xml = format!("<A><B>{}</B></A>", escape(r#"C:\a&b\<c>"d"'e'"#));
        assert_eq!(element(&xml, "B").unwrap(), r#"C:\a&b\<c>"d"'e'"#);
    }

    fn utf16_base64(text: &str) -> String {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        STANDARD.encode(bytes)
    }

    #[test]
    fn export_output_keeps_non_ascii_and_rejects_anything_lossy() {
        let xml =
            "<Task><UserId>PC\\ユーザー</UserId><Command>C:\\ユーザー\\a.exe</Command></Task>";
        let encoded = utf16_base64(xml);
        assert_eq!(
            decode_export(format!("{encoded}\r\n").as_bytes()).unwrap(),
            xml
        );
        // BOM は取り除く。
        assert_eq!(
            decode_export(utf16_base64("\u{FEFF}ab").as_bytes()).unwrap(),
            "ab"
        );
        // コンソールの文字コードで出た生の XML（CP932 のバイトを含む）・空・Base64 でない文字は拒否する。
        assert!(decode_export(b"<Task>\x83\x86\x81[</Task>").is_err());
        assert!(decode_export("ユーザー".as_bytes()).is_err());
        assert!(decode_export(b"  \r\n").is_err());
        assert!(decode_export(b"!!!!").is_err());
        // 孤立サロゲート・U+FFFD・奇数バイトも拒否する。
        use base64::{Engine, engine::general_purpose::STANDARD};
        assert!(decode_export(STANDARD.encode([0x00, 0xD8, b'a', 0]).as_bytes()).is_err());
        assert!(decode_export(utf16_base64("a\u{FFFD}b").as_bytes()).is_err());
        assert!(decode_export(STANDARD.encode([b'a', 0, b'b']).as_bytes()).is_err());
    }

    #[test]
    fn non_ascii_paths_and_accounts_are_registered_owned_and_removed() {
        let mut spec = spec();
        spec.executable =
            PathBuf::from(r"C:\Users\山田 太郎\AppData\Local\PrunletApp\current\prunlet.exe");
        spec.config = PathBuf::from(r"C:\Users\山田 太郎\.local\Prunlet\config.json");
        spec.legacy_executable = Some(PathBuf::from(
            r"C:\Users\山田 太郎\.local\Prunlet\bin\prunlet.exe",
        ));
        let host = FakeHost::default();
        assert_eq!(ensure(&host, &spec).unwrap().outcome, Outcome::Created);
        assert_eq!(ensure(&host, &spec).unwrap().outcome, Outcome::Unchanged);
        assert_eq!(status(&host, &spec)["status"], "registered");
        // 旧導入のタスク（非 ASCII の旧パス）も、所有確認して移行する。
        let host = FakeHost::default();
        let legacy = legacy_identity(&spec).unwrap().unwrap();
        host.create(
            &legacy.name,
            &legacy_xml(&legacy, &legacy.maintenance),
            false,
        )
        .unwrap();
        let report = ensure(&host, &spec).unwrap();
        assert_eq!(
            (report.outcome, report.legacy),
            (Outcome::Migrated, Legacy::Removed)
        );
        assert!(unregister(&host, &spec).unwrap());
        assert!(host.tasks.borrow().is_empty());
    }

    #[test]
    fn a_failed_check_after_creating_removes_the_created_task() {
        let host = FakeHost {
            mangle_created: true,
            ..FakeHost::default()
        };
        assert!(ensure(&host, &spec()).is_err());
        assert!(host.tasks.borrow().is_empty());
        // 旧導入のタスクを引き継ぐ場合も、新しい名前の残骸を残さず、旧タスクは保全する。
        let (_, legacy) = ids();
        host.create(
            &legacy.name,
            &legacy_xml(&legacy, &legacy.executable),
            false,
        )
        .unwrap();
        assert!(ensure(&host, &spec()).is_err());
        assert_eq!(host.tasks.borrow().len(), 1);
        assert!(host.exists(&legacy.name).unwrap());
    }

    #[test]
    fn a_failed_check_after_repointing_restores_the_previous_task() {
        let host = FakeHost {
            mangle_created: true,
            ..FakeHost::default()
        };
        let (id, _) = ids();
        let old = legacy_xml(&id, &id.executable);
        host.create(&id.name, &old, false).unwrap();
        assert!(ensure(&host, &spec()).is_err());
        assert_eq!(host.export(&id.name).unwrap(), old);
    }

    #[test]
    fn a_failed_rollback_is_reported_together_with_the_original_failure() {
        let host = FakeHost {
            mangle_created: true,
            fail_delete: true,
            ..FakeHost::default()
        };
        let error = ensure(&host, &spec()).unwrap_err();
        assert!(
            error.contains("; rollback failed: access denied"),
            "{error}"
        );
        // 形の崩れたタスクが残る（次回は所有外に見える）ので、失敗として返して呼び出し側に再試行を記録させる。
        assert_eq!(host.tasks.borrow().len(), 1);
    }

    #[test]
    fn unreadable_scheduler_state_creates_nothing() {
        let (_, legacy) = ids();
        let list_fails = FakeHost {
            fail_exists: true,
            ..FakeHost::default()
        };
        assert!(ensure(&list_fails, &spec()).is_err());
        assert!(unregister(&list_fails, &spec()).is_err());
        assert!(list_fails.tasks.borrow().is_empty());
        // 旧タスクの読み取りだけが失敗する場合（新しい名前は無い）も、何も作らない。
        let export_fails = FakeHost {
            fail_export: true,
            ..FakeHost::default()
        };
        export_fails
            .create(
                &legacy.name,
                &legacy_xml(&legacy, &legacy.executable),
                false,
            )
            .unwrap();
        assert!(ensure(&export_fails, &spec()).is_err());
        assert_eq!(export_fails.tasks.borrow().len(), 1);
        assert_eq!(status(&export_fails, &spec())["status"], "missing");
    }

    #[test]
    fn repointing_and_removing_an_owned_legacy_task_happen_together() {
        let host = FakeHost::default();
        let (id, legacy) = ids();
        host.create(&id.name, &legacy_xml(&id, &id.executable), false)
            .unwrap();
        host.create(
            &legacy.name,
            &legacy_xml(&legacy, &legacy.executable),
            false,
        )
        .unwrap();
        let report = ensure(&host, &spec()).unwrap();
        assert_eq!(
            (report.outcome, report.legacy),
            (Outcome::Updated, Legacy::Removed)
        );
        assert!(!host.exists(&legacy.name).unwrap());
        assert!(runs_maintenance_exe(&id, &host.export(&id.name).unwrap()));
    }

    #[test]
    fn a_legacy_task_read_once_is_not_read_again() {
        let host = FakeHost::default();
        let (_, legacy) = ids();
        let foreign =
            "<Task><RegistrationInfo><Description>other</Description></RegistrationInfo></Task>";
        host.create(&legacy.name, foreign, false).unwrap();
        host.reads.set(0);
        let report = ensure(&host, &spec()).unwrap();
        assert!(matches!(report.legacy, Legacy::Preserved(_)));
        // 新しい名前の存在確認・旧タスクの存在確認と取得・作成後の確認の4回だけ。
        assert_eq!(host.reads.get(), 4);
    }

    #[test]
    fn a_preserved_new_task_leaves_the_legacy_task_unchecked() {
        let host = FakeHost::default();
        let (id, legacy) = ids();
        host.create(&id.name, "<Task/>", false).unwrap();
        host.create(
            &legacy.name,
            &legacy_xml(&legacy, &legacy.executable),
            false,
        )
        .unwrap();
        let report = ensure(&host, &spec()).unwrap();
        assert_eq!(report.legacy, Legacy::Unchecked);
        assert_eq!(report.to_json(1)["legacy"], "unchecked");
        assert!(host.exists(&legacy.name).unwrap());
    }

    #[test]
    fn lowercasing_matches_dotnet_to_lower_invariant() {
        // pwsh の `'AΣ İ ẞ ÀÉ Ω ǅ Ⅷ'.ToLowerInvariant()` の結果（İ は変わらず、語末でも Σ は σ）。
        assert_eq!(
            invariant_lower("AΣ İ ẞ ÀÉ Ω \u{01C5} \u{2167}"),
            "a\u{03C3} \u{0130} \u{00DF} \u{00E0}\u{00E9} \u{03C9} \u{01C6} \u{2177}"
        );
    }
}
