//! 単純コマンドの判定表。POSIX・PowerShell・CMD のどの解析も、コマンド名と評価済みの引数をここへ渡す。
//! 削除語の表は1つで、解釈系統ごとの別の表は持たない。
use super::model::{Arg, Ctx, Interp, MAX_DEPTH, SENT, Stdin, Verdict, cat};
use super::posix::{self, State, nested};
use super::{cmd, ssh, wrap};

/// 削除コマンドの名前（小文字・拡張子なし）。POSIX・PowerShell・CMD で共通
pub const DELETE: &[&str] = &[
    "rm",
    "rmdir",
    "del",
    "erase",
    "rd",
    "unlink",
    "shred",
    "rimraf",
    "srm",
    "remove-item",
    "ri",
    "remove-itemproperty",
    "rp",
    "clear-recyclebin",
];

/// 引数の先頭のパターンが削除名と同じでも拒否しない検索コマンド（G1 の例外）
const SEARCH: &[&str] = &["grep", "egrep", "fgrep", "rg", "select-string", "sls", "es"];

/// 出力だけのコマンド（B3。引数の `pwsh -EncodedCommand` や `-c` は、ただの文字列）
const PRINT: &[&str] = &["echo", "printf", "write-output", "write-host"];

/// 検索コマンドでも実行を伴うため例外にしないオプション（値が外部コマンド）
const EXEC_OPTS: &[&str] = &["--pre", "--pre-glob"];

/// 前置コマンドのオプションの仕様
#[derive(Clone, Copy)]
pub struct Spec {
    pub name: &'static str,
    /// 次の語を値として取るオプション
    pub values: &'static [&'static str],
    /// 最初の位置引数を読み飛ばす（timeout の期間・flock のファイル・chroot の新ルート・taskset のマスクなど）
    pub dur: bool,
    /// `NAME=value` の代入を読み飛ばす（env）
    pub assigns: bool,
    /// 後ろの語を空白で連結してシェルの本文として検査する（watch・parallel。sudo -s と同じ扱い）
    pub body: bool,
    /// 本文をシェルへ渡しうるコマンド（flock）。オプションの位置や形を読まず、`nested::table` の保守的な検査を全引数にかける。
    /// それ以外の前置コマンドの `-c` は値つきのオプション（ionice・taskset など）で、静的な値だけを字句検査する
    pub table: bool,
}

/// 既定（位置引数なし・代入なし・本文でない）の仕様
const fn w(name: &'static str, values: &'static [&'static str]) -> Spec {
    Spec {
        name,
        values,
        dur: false,
        assigns: false,
        body: false,
        table: false,
    }
}

const WRAPPERS: &[Spec] = &[
    w(
        "sudo",
        &[
            "-u",
            "-g",
            "-h",
            "-p",
            "-C",
            "-D",
            "-R",
            "-T",
            "-U",
            "--user",
            "--group",
            "--host",
            "--prompt",
            "--close-from",
            "--chdir",
            "--chroot",
            "--type",
            "--role",
            "--other-user",
        ],
    ),
    w("nice", &["-n", "--adjustment"]),
    Spec {
        assigns: true,
        ..w("env", &["-u", "-C", "--unset", "--chdir"])
    },
    Spec {
        dur: true,
        ..w("timeout", &["-s", "-k", "--signal", "--kill-after"])
    },
    w("time", &["-o", "-f", "--output", "--format"]),
    w("exec", &["-a"]),
    w("command", &[]),
    w("nohup", &[]),
    w("builtin", &[]),
    w("noglob", &[]),
    w("nocorrect", &[]),
    w("setsid", &[]),
    w(
        "ionice",
        &["-c", "-n", "-p", "-P", "-u", "--class", "--classdata"],
    ),
    w(
        "stdbuf",
        &["-i", "-o", "-e", "--input", "--output", "--error"],
    ),
    w("busybox", &[]),
    w("doas", &["-u", "-C"]),
    w("pkexec", &["--user"]),
    w(
        "wsl",
        &[
            "-d",
            "--distribution",
            "-u",
            "--user",
            "--cd",
            "--distribution-id",
        ],
    ),
    w("unbuffer", &[]),
    w("fakeroot", &[]),
    w("eatmydata", &[]),
    w("entr", &[]),
    w("caffeinate", &["-t"]),
    w("sshpass", &["-p", "-f", "-d", "-P"]),
    w(
        "nsenter",
        &["-t", "--target", "-S", "-G", "--setuid", "--setgid"],
    ),
    w("unshare", &[]),
    Spec {
        dur: true,
        ..w("chroot", &["--userspec", "--groups"])
    },
    Spec {
        dur: true,
        table: true,
        ..w(
            "flock",
            &["-w", "--wait", "--timeout", "-E", "--conflict-exit-code"],
        )
    },
    Spec {
        dur: true,
        ..w("taskset", &[])
    },
    Spec {
        dur: true,
        ..w("chrt", &[])
    },
    Spec {
        dur: true,
        ..w("gosu", &[])
    },
    Spec {
        dur: true,
        ..w("su-exec", &[])
    },
    Spec {
        body: true,
        ..w("watch", &["-n", "--interval"])
    },
    Spec {
        body: true,
        ..w(
            "parallel",
            &[
                "-j",
                "--jobs",
                "-n",
                "--max-args",
                "-N",
                "-a",
                "--arg-file",
                "-S",
                "--sshlogin",
                "-L",
                "-l",
                "--max-lines",
                "-d",
                "--delimiter",
                "--results",
                "--joblog",
                "--timeout",
                "--retries",
                "-E",
                "-s",
                "--colsep",
                "-C",
                "--tmpdir",
                "-I",
            ],
        )
    },
];

/// xargs のオプション（値を取るもの）。コマンドの検査は前置コマンドと同じ手順で行う
const XARGS: Spec = w(
    "xargs",
    &[
        "-I",
        "-n",
        "-P",
        "-L",
        "-s",
        "-d",
        "-E",
        "-a",
        "--max-args",
        "--max-procs",
        "--max-lines",
        "--max-chars",
        "--delimiter",
        "--arg-file",
        "--process-slot-var",
    ],
);

/// bash 系のシェル（`-c` の本文・標準入力・プロセス置換を検査する）。fish・csh 系も `-c` の形が同じ
const SHELLS: &[&str] = &[
    "bash", "sh", "zsh", "dash", "ksh", "ksh93", "mksh", "pdksh", "ash", "yash", "posh", "fish",
    "csh", "tcsh", "rbash", "rzsh",
];

/// 引数の名前（ディレクトリと `.exe` を除く）が、bash 系のシェルか
pub fn is_shell_name(v: &str) -> bool {
    SHELLS.contains(&basename(v).as_str())
}

/// 引数の名前が、本文を実行するシェル（bash 系・pwsh・powershell・cmd）か。
/// 未知のコマンドの引数にあるときは、起動役（strace・winpty・uv run など）の後ろの本物のシェルとして、全位置を同じ扱いで検査する
/// （`nested::dash_c_unknown`。`echo pwsh` のような出力だけのコマンドは `Kind::Print` で、この検査に入らない）。
pub fn is_launch_target(v: &str) -> bool {
    is_shell_name(v) || matches!(basename(v).as_str(), "pwsh" | "powershell" | "cmd")
}

enum Kind {
    Iex,
    Reg,
    Wrap(&'static Spec),
    Eval,
    Xargs,
    Find,
    Shell,
    Pwsh,
    Cmd,
    Ssh,
    StartProcess,
    Forfiles,
    Bat,
    Search,
    /// B3: 出力だけのコマンド。引数は本文でも起動対象でもないため、`-c` と起動対象の位置を探さず G1 だけを検査する
    Print,
    Trap,
    Alias,
    Git,
    /// `at`・`batch`: 標準入力がシェルの本文になる
    StdinShell,
    /// 名前が `sh` で終わる未知のコマンド（oksh・hush・brush など）。`-c` の本文は主の扱いで検査する
    LikeShell,
    /// su・runuser・sg・script: 本文をシェルへ渡しうる。オプションの位置や形を読まず、全引数を `nested::table` で保守的に検査する。
    /// 値は、先頭が `runuser -u 利用者 --` の形のとき、後ろをコマンドの直接実行として動的な引数を許す（runuser だけ）
    DashC(bool),
    /// 表に無い未知のコマンド。`-c` はただのオプション
    Other,
}

/// 名前が `sh` で終わる未知のコマンドか（シェルの可能性が高いものを、`-c` の主の検査へ入れる）
fn is_like_shell(b: &str) -> bool {
    b.len() > 2 && b.ends_with("sh") && !b.contains('.')
}

fn kind_of(base: &str) -> Kind {
    match base {
        "invoke-expression" | "iex" => Kind::Iex,
        "reg" => Kind::Reg,
        "eval" | "source" | "." => Kind::Eval,
        "xargs" => Kind::Xargs,
        "find" => Kind::Find,
        "trap" => Kind::Trap,
        "alias" => Kind::Alias,
        "git" => Kind::Git,
        "at" | "batch" => Kind::StdinShell,
        "runuser" => Kind::DashC(true),
        "su" | "sg" | "script" => Kind::DashC(false),
        b if SHELLS.contains(&b) => Kind::Shell,
        "pwsh" | "powershell" => Kind::Pwsh,
        "cmd" => Kind::Cmd,
        "ssh" => Kind::Ssh,
        "start-process" | "saps" | "start" => Kind::StartProcess,
        "forfiles" => Kind::Forfiles,
        b if b.ends_with(".bat") || b.ends_with(".cmd") => Kind::Bat,
        b if SEARCH.contains(&b) => Kind::Search,
        b if PRINT.contains(&b) => Kind::Print,
        b => WRAPPERS.iter().find(|w| w.name == b).map_or_else(
            || {
                if is_like_shell(b) {
                    Kind::LikeShell
                } else {
                    Kind::Other
                }
            },
            Kind::Wrap,
        ),
    }
}

/// 実行名の正規化。末尾の空白・ピリオド・区切りを無視し、ディレクトリと `.exe` を外して小文字にする
pub fn basename(s: &str) -> String {
    let r = s.trim_end_matches([' ', '.', '/', '\\']);
    let t = if r.is_empty() { s } else { r };
    let b = t.rsplit(['/', '\\']).next().unwrap_or(t).to_lowercase();
    b.strip_suffix(".exe").map(str::to_string).unwrap_or(b)
}

pub fn is_delete_word(t: &str) -> bool {
    DELETE.contains(&basename(t).as_str())
}

pub fn all_static(args: &[Arg]) -> bool {
    args.iter().all(|a| a.value.is_some())
}

pub fn join(args: &[Arg]) -> String {
    args.iter().map(Arg::text).collect::<Vec<_>>().join(" ")
}

/// 動的な語を `DYN` に置いて空白で連結する
pub fn words_text(args: &[Arg]) -> String {
    args.iter()
        .map(|a| a.value.clone().unwrap_or_else(|| "DYN".into()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// 配置済み CLI のパスの比較用の正規化。区切りを `/` にし、ASCII の大文字小文字を揃え、
/// Git Bash 形 `/c/…` を `c:/…` にして、`.` と `..` を字句で解消する（Unicode の大小は畳まない）。
pub fn norm_path(p: &str) -> String {
    let s = p.trim().replace('\\', "/").to_ascii_lowercase();
    let s = match s.as_bytes() {
        [b'/', d, b'/', ..] if d.is_ascii_alphabetic() => format!("{}:{}", *d as char, &s[2..]),
        _ => s,
    };
    let (drive, rest) = if s.as_bytes().get(1) == Some(&b':') {
        s.split_at(2)
    } else {
        ("", s.as_str())
    };
    let mut parts: Vec<&str> = vec![];
    for seg in rest.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let root = if rest.starts_with('/') { "/" } else { "" };
    format!("{drive}{root}{}", parts.join("/"))
}

/// 2つのパスが、正規化して同じ実行ファイルを指すか。空のパスは一致しない（信頼しない）
pub fn same_exe(a: &str, b: &str) -> bool {
    !a.trim().is_empty() && !b.trim().is_empty() && norm_path(a) == norm_path(b)
}

/// 名前の静的な値。全体が静的、または P6/S9 の静的な末尾
fn resolve(name: &Arg) -> Option<String> {
    if let Some(v) = &name.value {
        return Some(v.clone());
    }
    if !name.template.contains(SENT) {
        return Some(name.template.clone());
    }
    if !name.dq_only {
        return None;
    }
    let i = name.template.rfind(['/', '\\'])?;
    let tail = &name.template[i + 1..];
    (!tail.is_empty() && !tail.contains(SENT)).then(|| tail.to_string())
}

/// 単純コマンド1つを判定する。拒否には、最初に決めたコマンドの名前（`node`）を添える。
pub fn check_command(cx: &mut Ctx, name: &Arg, args: &[Arg], stdin: &Stdin, depth: u32) -> Verdict {
    check_command_node(cx, name, args, stdin, depth)
}

/// `check_command` と同じ（Start-Process が、対象の拒否へ自分の名前を付け直すために使う）
pub fn check_command_node(
    cx: &mut Ctx,
    name: &Arg,
    args: &[Arg],
    stdin: &Stdin,
    depth: u32,
) -> Verdict {
    decide(cx, name, args, stdin, depth).map_err(|mut reason| {
        if reason.node.is_empty() {
            reason.node = basename(&name.raw);
        }
        reason
    })
}

fn decide(cx: &mut Ctx, name: &Arg, args: &[Arg], stdin: &Stdin, depth: u32) -> Verdict {
    if depth > MAX_DEPTH {
        return cx.deny(cat::DEPTH, "P9", name.raw.clone());
    }
    let Some(n) = resolve(name) else {
        return cx.deny(
            cat::DYN_NAME,
            "P6",
            format!("{} ({})", name.raw, name.why.clone().unwrap_or_default()),
        );
    };
    if name.glob && name.value.is_some() {
        return cx.deny(cat::GLOB, "P8", name.raw.clone());
    }
    let base = basename(&n);
    if DELETE.contains(&base.as_str()) {
        return cx.deny(cat::DELETE, "P2", base);
    }
    if same_exe(&n, cx.cli) {
        return Ok(());
    }
    if base == "start" && cx.interp == Interp::Posix {
        return posix_start(cx, args, stdin, depth);
    }
    run_kind(cx, kind_of(&base), args, stdin, depth)
}

/// POSIX の `COMSPEC` への代入（前置代入・`export`・`env NAME=値`）が `cmd` 以外なら拒否する。
/// `start` は `$COMSPEC` を実行するため、別のコマンドへ差し替えられると cmd の検査が意味を失う。
/// 値が動的な場合も決められないため拒否する。
pub fn check_comspec(cx: &Ctx, name: &str, value: Option<&str>) -> Verdict {
    if !name.eq_ignore_ascii_case("COMSPEC") || value.is_some_and(is_cmd_exe) {
        return Ok(());
    }
    cx.deny(
        cat::DYN_BODY,
        "C8",
        format!("COMSPEC={}", value.unwrap_or("DYN")),
    )
}

/// `COMSPEC` として許す値。`cmd`・`cmd.exe` の名前だけか、`Windows\System32\cmd.exe` の絶対パス
/// （`./cmd`・`cmd.bat`・別の場所の `cmd.exe` は、実体を決められないため許さない）
fn is_cmd_exe(v: &str) -> bool {
    let n = norm_path(v);
    matches!(n.as_str(), "cmd" | "cmd.exe") || n.ends_with(":/windows/system32/cmd.exe")
}

/// `read`・`printf -v`・`mapfile`・`declare -n` など、代入構文以外で変数を書き換える組み込みが
/// `COMSPEC` を対象にしうるか（名前が動的な場合を含む）を拒否側で判定する（C8）
pub fn check_comspec_builtin(cx: &Ctx, base: &str, args: &[Arg]) -> Verdict {
    let is_opt = |a: &Arg| {
        a.value
            .as_deref()
            .is_some_and(|v| v.starts_with('-') && v.len() > 1)
    };
    let is_comspec = |a: &Arg| {
        a.value
            .as_deref()
            .is_some_and(|v| v.eq_ignore_ascii_case("COMSPEC"))
    };
    let deny = |t: &str| cx.deny(cat::DYN_BODY, "C8", format!("{base} {t}"));
    match base {
        "read" | "mapfile" | "readarray" | "getopts" => args
            .iter()
            .filter(|a| !is_opt(a))
            .find(|a| is_comspec(a) || a.value.is_none())
            .map_or(Ok(()), |a| deny(&a.raw)),
        "printf" => {
            let target = args
                .iter()
                .enumerate()
                .find_map(|(i, a)| match a.value.as_deref() {
                    Some("-v") => Some(args.get(i + 1).cloned().unwrap_or_default()),
                    Some(v) if v.starts_with("-v") => Some(Arg::literal(&v[2..])),
                    _ => None,
                });
            match target {
                Some(t) if is_comspec(&t) || t.value.is_none() => deny(&t.raw),
                _ => Ok(()),
            }
        }
        "declare" | "typeset" | "local" | "export" | "readonly" => {
            let nameref = matches!(base, "declare" | "typeset" | "local")
                && args
                    .iter()
                    .filter_map(|a| a.value.as_deref())
                    .any(|v| v.starts_with('-') && !v.starts_with("--") && v[1..].contains('n'));
            if nameref {
                return deny("-n");
            }
            if let Some(a) = args
                .iter()
                .filter(|a| !is_opt(a))
                .find(|a| a.template.split('=').next().unwrap_or("").contains(SENT))
            {
                return deny(&a.raw);
            }
            check_comspec_words(cx, args)
        }
        _ => Ok(()),
    }
}

/// 前置コマンドの `NAME=値` の語（`env COMSPEC=rm start …`）に `check_comspec` を当てる
fn check_comspec_words(cx: &Ctx, words: &[Arg]) -> Verdict {
    words.iter().try_for_each(|a| match a.value.as_deref() {
        Some(t) => t
            .split_once('=')
            .map_or(Ok(()), |(k, v)| check_comspec(cx, k, Some(v))),
        None => a
            .template
            .split_once('=')
            .map_or(Ok(()), |(k, _)| check_comspec(cx, k, None)),
    })
}

/// POSIX（Git Bash）の `start` は実体 `/usr/bin/start` で、`$COMSPEC //c start 引数…` を実行する。
/// そのため Start-Process としては読まず、`start 全引数` を CMD の本文として検査する（C2・C3）。
/// 標準入力が静的なら語を引数の末尾へ足し（`xargs start` で引数になる）、動的なら決められないため拒否する。
/// 動的な引数は cmd がどう読むか決められないため C6 で拒否する。
fn posix_start(cx: &mut Ctx, args: &[Arg], stdin: &Stdin, depth: u32) -> Verdict {
    let mut body = std::iter::once("start")
        .chain(args.iter().map(|a| a.template.as_str()))
        .collect::<Vec<_>>()
        .join(" ");
    match stdin {
        Stdin::Static(t) => {
            body.push(' ');
            body.push_str(&t.split_whitespace().collect::<Vec<_>>().join(" "));
        }
        Stdin::Dyn => body.push_str(&format!(" {SENT}")),
        Stdin::None => {}
    }
    if body.contains(SENT) {
        return cx.within(Interp::Cmd, |cx| cx.deny(cat::DYN_BODY, "C6", body.clone()));
    }
    cmd::check_body(cx, &body, depth + 1)
}

fn run_kind(cx: &mut Ctx, kind: Kind, args: &[Arg], stdin: &Stdin, depth: u32) -> Verdict {
    match kind {
        Kind::Iex => cx.deny(cat::DYN_BODY, "P7", "iex"),
        Kind::Reg => check_reg(cx, args),
        Kind::Wrap(spec) => check_wrapper(cx, spec, args, stdin, depth),
        Kind::Eval => check_eval(cx, args, depth),
        Kind::Xargs => check_xargs(cx, args, stdin, depth),
        Kind::Find => nested::find(cx, args, depth),
        Kind::Trap => nested::trap(cx, args, depth),
        Kind::Alias => nested::alias(cx, args, depth),
        Kind::Git => check_g1(cx, args).and_then(|_| nested::git(cx, args, depth)),
        Kind::StdinShell => shell_input(cx, stdin, depth),
        Kind::Shell => wrap::check_shell(cx, args, stdin, depth),
        Kind::Pwsh => wrap::check_pwsh(cx, args, stdin, depth),
        Kind::Cmd => cmd::check_wrapper(cx, args, stdin, depth),
        Kind::Ssh => ssh::check(cx, args, stdin),
        Kind::StartProcess => wrap::check_start_process(cx, args, depth),
        Kind::Forfiles => cmd::check_forfiles(cx, args, depth),
        Kind::Bat => cmd::check_bat(cx, args),
        Kind::Search => check_search(cx, args),
        Kind::Print => check_g1(cx, args),
        Kind::LikeShell => check_g1(cx, args).and_then(|_| nested::dash_c(cx, args, depth)),
        Kind::DashC(direct) => {
            check_g1(cx, args).and_then(|_| nested::table(cx, args, stdin, depth, direct))
        }
        Kind::Other => {
            check_g1(cx, args).and_then(|_| nested::dash_c_unknown(cx, args, stdin, depth))
        }
    }
}

/// G1: 未知のコマンドの静的な引数が削除コマンド名なら拒否する（パラメーター名は対象外）。
/// パス付き・拡張子付きの綴り（`/bin/rm`・`rm.exe`）も同じ名前として扱う。
fn check_g1(cx: &Ctx, args: &[Arg]) -> Verdict {
    let hit = args
        .iter()
        .filter(|a| !a.is_parameter)
        .filter_map(|a| a.value.as_deref())
        .find(|s| is_delete_word(s));
    hit.map_or(Ok(()), |s| cx.deny(cat::G1, "G1", s))
}

/// 検索コマンド: 位置引数のパターンは対象外。外部コマンドを実行するオプションの値だけは G1 の対象にする。
fn check_search(cx: &Ctx, args: &[Arg]) -> Verdict {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let t = a.value.as_deref().unwrap_or("");
        let inline = t
            .split_once('=')
            .filter(|(k, _)| EXEC_OPTS.contains(k))
            .map(|(_, v)| v.to_string());
        let value = if EXEC_OPTS.contains(&t) {
            it.next().and_then(|n| n.value.clone())
        } else {
            inline
        };
        if let Some(v) = value.filter(|v| is_delete_word(v)) {
            return cx.deny(cat::G1, "G1", v);
        }
    }
    Ok(())
}

/// `reg`: `--%` を読み飛ばした最初の操作が delete か、静的に決まらなければ拒否する
fn check_reg(cx: &Ctx, args: &[Arg]) -> Verdict {
    let first = args.iter().find(|a| {
        a.value
            .as_deref()
            .is_none_or(|t| !matches!(t.trim(), "--%" | "-%"))
    });
    let Some(a) = first else { return Ok(()) };
    let Some(t) = a.value.as_deref() else {
        return cx.deny(cat::REGISTRY, "R1", "reg dynamic operation");
    };
    let op = t.split_whitespace().next().unwrap_or("").to_lowercase();
    if matches!(op.as_str(), "delete" | "-delete") {
        return cx.deny(cat::REGISTRY, "R1", "reg delete");
    }
    Ok(())
}

/// 前置コマンドのオプションを読んだ結果
enum Opts {
    /// 実際のコマンドは args[at..]。shell は sudo -s / -i
    Command { at: usize, shell: bool },
    /// env -S の本文
    Split(String),
    /// env -S の本文が動的
    SplitDyn,
}

/// env の `-S` / `--split-string` の値（次の語の本文）と、その後ろの位置
fn env_split(args: &[Arg], i: usize) -> Option<(Option<&Arg>, String, usize)> {
    let t = args[i].value.as_deref()?;
    match t {
        "-S" | "--split-string" => Some((args.get(i + 1), String::new(), i + 2)),
        _ => {
            let rest = t
                .strip_prefix("--split-string=")
                .or_else(|| t.strip_prefix("-S"))
                .filter(|r| !r.is_empty())?;
            Some((None, rest.to_string(), i + 1))
        }
    }
}

/// `-s` `-i` を含むオプションの塊（sudo -s・-i・-Es など）
fn is_shell_cluster(t: &str) -> bool {
    t.len() > 1
        && !t.starts_with("--")
        && t[1..].chars().all(|c| c.is_ascii_alphabetic())
        && t[1..].contains(['s', 'i'])
}

/// 1語が前置コマンドのオプションとして何語を消費するか。オプションでなければ None
fn option_width(spec: &Spec, t: &str, dur: &mut bool) -> Option<usize> {
    if t.starts_with('-') && t.len() > 1 {
        return Some(if spec.values.contains(&t) { 2 } else { 1 });
    }
    if spec.assigns && t.contains('=') && !t.starts_with('=') {
        return Some(1);
    }
    std::mem::take(dur).then_some(1)
}

fn skip_opts(spec: &Spec, args: &[Arg]) -> Opts {
    let (mut i, mut dur, mut shell) = (0, spec.dur, spec.body);
    while let Some(t) = args.get(i).and_then(|a| a.value.as_deref()) {
        if t == "--" {
            i += 1;
            break;
        }
        if let Some((v, inline, next)) = env_split(args, i).filter(|_| spec.name == "env") {
            return split_body(v, inline, &args[next.min(args.len())..]);
        }
        shell |= spec.name == "sudo" && is_shell_cluster(t);
        let Some(w) = option_width(spec, t, &mut dur) else {
            break;
        };
        i += w;
    }
    Opts::Command {
        at: i.min(args.len()),
        shell,
    }
}

fn split_body(v: Option<&Arg>, inline: String, rest: &[Arg]) -> Opts {
    let first = match v {
        Some(a) => match a.value.as_deref() {
            Some(s) => s.to_string(),
            None => return Opts::SplitDyn,
        },
        None => inline,
    };
    Opts::Split(format!("{first} {}", words_text(rest)))
}

fn check_wrapper(cx: &mut Ctx, spec: &Spec, args: &[Arg], stdin: &Stdin, depth: u32) -> Verdict {
    match skip_opts(spec, args) {
        Opts::SplitDyn => cx.deny(cat::DYN_BODY, "P3", "env -S"),
        Opts::Split(body) => posix::check_script(cx, &body, depth + 1, State::default()),
        Opts::Command { at, shell } => {
            if spec.assigns {
                check_comspec_words(cx, &args[..at])?;
            }
            let head = &args[..(at + 1).min(args.len())];
            if spec.table {
                nested::table(cx, args, stdin, depth, false)?
            } else {
                nested::dash_c_plain(cx, head)?
            }
            if shell {
                check_body(cx, &args[at..], depth)
            } else {
                first_command(cx, &args[at..], stdin, depth)
            }
        }
    }
}

/// 語の並びの先頭をコマンド名、残りを引数として判定する（空なら許可）
pub fn first_command(cx: &mut Ctx, rest: &[Arg], stdin: &Stdin, depth: u32) -> Verdict {
    match rest.split_first() {
        None => Ok(()),
        Some((n, r)) => check_command(cx, n, r, stdin, depth + 1),
    }
}

/// 後ろの語を空白で連結した本文（`:::` より前）を、POSIX として検査する。本文に動的な語があれば再解釈されうるため拒否する
fn check_body(cx: &mut Ctx, rest: &[Arg], depth: u32) -> Verdict {
    let end = rest
        .iter()
        .position(|a| a.text().starts_with(":::"))
        .unwrap_or(rest.len());
    let words = &rest[..end];
    match (words.is_empty(), all_static(words)) {
        (true, _) => Ok(()),
        (false, false) => cx.deny(cat::DYN_BODY, "P4", words_text(words)),
        (false, true) => posix::check_script(cx, &join(words), depth + 1, State::default()),
    }
}

/// eval・source・`.`: プロセス置換の中身か、静的な本文を検査する
fn check_eval(cx: &mut Ctx, args: &[Arg], depth: u32) -> Verdict {
    if let Some(p) = args.iter().find_map(|a| a.psub.as_ref()) {
        return shell_input(cx, p, depth);
    }
    if !all_static(args) {
        return cx.deny(cat::DYN_BODY, "P7", "eval/source dynamic argument");
    }
    posix::check_script(cx, &join(args), depth + 1, State::default())
}

/// シェルが標準入力・プロセス置換から読む本文を検査する
pub fn shell_input(cx: &mut Ctx, input: &Stdin, depth: u32) -> Verdict {
    match input {
        Stdin::None => Ok(()),
        Stdin::Static(t) => posix::check_script(cx, t, depth + 1, State::default()),
        Stdin::Dyn => cx.deny(cat::STDIN, "H1", "shell input"),
    }
}

/// xargs: 引数に削除名があれば拒否し、オプションを読み飛ばした後ろのコマンドを通常のコマンドとして判定する
fn check_xargs(cx: &mut Ctx, args: &[Arg], stdin: &Stdin, depth: u32) -> Verdict {
    if let Some(t) = args
        .iter()
        .filter_map(|a| a.value.as_deref())
        .find(|t| is_delete_word(t))
    {
        return cx.deny(cat::DELETE, "P10", format!("xargs {t}"));
    }
    // xargs が標準入力・`-a` のファイルから足す語は、実行先の引数としても検査する。
    // 実際の分割（空白・改行・NUL・引用符・`-I` の置換）は再現しきれないため、複数の読みを作り、
    // どれかが拒否なら拒否する（本文を取る実行先でも、全体・行・語のどれで読まれても抜けない）
    for reading in xargs_readings(args, stdin) {
        check_wrapper(cx, &XARGS, &reading, stdin, depth)?;
    }
    Ok(())
}

/// 内容を静的に決められない xargs の入力語（番兵入り。本文を取る実行先は C6・P4 などで拒否される）
fn xargs_dyn_item() -> Arg {
    Arg {
        value: None,
        raw: "xargs-input".into(),
        why: Some("xargs input".into()),
        template: SENT.to_string(),
        ..Default::default()
    }
}

/// `-I`・`-i`・`--replace` の置換文字列
fn xargs_replace(args: &[Arg]) -> Option<String> {
    let vals: Vec<&str> = args.iter().map_while(|a| a.value.as_deref()).collect();
    for (i, t) in vals.iter().enumerate() {
        let hit = match *t {
            "-I" => vals.get(i + 1).map(|s| s.to_string()),
            "-i" | "--replace" => Some("{}".to_string()),
            _ => t
                .strip_prefix("--replace=")
                .or_else(|| t.strip_prefix("-I"))
                .filter(|r| !r.is_empty())
                .map(str::to_string),
        };
        if hit.is_some() {
            return hit;
        }
    }
    None
}

/// 入力を `-a`・`--arg-file` のファイルから読むか
fn xargs_arg_file(args: &[Arg]) -> bool {
    args.iter()
        .filter_map(|a| a.value.as_deref())
        .any(|t| t.starts_with("--arg-file") || (t.starts_with("-a") && !t.starts_with("--")))
}

/// 置換文字列を含む語に、入力1つを埋め込む（動的な入力なら動的な語になる）
fn xargs_subst(a: &Arg, repl: &str, item: &Arg) -> Arg {
    if !a.template.contains(repl) && !a.value.as_deref().is_some_and(|v| v.contains(repl)) {
        return a.clone();
    }
    match item.value.as_deref() {
        Some(v) => Arg::literal(&a.text().replace(repl, v)),
        None => xargs_dyn_item(),
    }
}

/// 1行ぶんを超える入力で全行を読み分けない上限（超えたら動的として扱う）
const XARGS_MAX_LINES: usize = 32;

/// xargs が実行先へ渡す引数列の読み。標準入力・`-a` が無ければ、渡された引数のまま
fn xargs_readings(args: &[Arg], stdin: &Stdin) -> Vec<Vec<Arg>> {
    let mut items: Vec<Arg> = vec![];
    let mut dynamic = matches!(stdin, Stdin::Dyn) || xargs_arg_file(args);
    let mut extra_words: Vec<Arg> = vec![];
    if let Stdin::Static(t) = stdin {
        let stripped = t.replace(['\'', '"'], "");
        extra_words = stripped.split_whitespace().map(Arg::literal).collect();
        for v in [t.as_str(), stripped.as_str()] {
            items.push(Arg::literal(v.trim_end_matches(['\n', '\r'])));
            let lines: Vec<&str> = v.split(['\n', '\0']).filter(|l| !l.is_empty()).collect();
            dynamic |= lines.len() > XARGS_MAX_LINES;
            items.extend(lines.into_iter().take(XARGS_MAX_LINES).map(Arg::literal));
        }
    }
    if dynamic {
        items.push(xargs_dyn_item());
    }
    if items.is_empty() {
        return vec![args.to_vec()];
    }
    let repl = xargs_replace(args);
    let mut out = vec![];
    if !extra_words.is_empty() {
        out.push([args, &extra_words[..]].concat());
    }
    for item in &items {
        out.push([args, std::slice::from_ref(item)].concat());
        if let Some(r) = &repl {
            out.push(args.iter().map(|a| xargs_subst(a, r, item)).collect());
        }
    }
    out
}
