//! 本文やコマンドを別のプロセス・後の実行へ渡すコマンドの再検査。
//! 表に載せたコマンド（su・runuser・sg・script・flock）の本文（位置を見ない保守的な検査 `table`）、`trap`・`alias` の本文、`git` の設定値、
//! `find -exec` の後ろのコマンドを、通常の判定へ戻す。表に無い未知のコマンドの `-c` は、ただのオプションとして読む。
use super::super::command::{check_command, first_command, is_delete_word, is_launch_target};
use super::super::model::{Arg, Ctx, SENT, Stdin, Verdict, cat};
use super::super::ssh;
use super::{State, check_script};

/// 静的な本文を POSIX として検査する。深さは1つ進める
fn script(cx: &mut Ctx, body: &str, depth: u32) -> Verdict {
    check_script(cx, body, depth + 1, State::default())
}

/// `-c` の本文。動的な部分があれば、本文を決められない
enum Body {
    Static(String),
    Dyn(String),
}

/// `-c`（`-ec` など文字だけの結合形を含む）か `--command`。次の語が本文になる
fn is_c_flag(t: &str) -> bool {
    t == "--command"
        || (t.starts_with('-')
            && !t.starts_with("--")
            && t.len() > 1
            && t[1..].chars().all(|c| c.is_ascii_alphabetic())
            && t.contains('c'))
}

/// i 番目の語が `-c` の形なら、その本文（次の語、または `--command=本文`・`-c本文` の同じ語に付いた形）
fn body_of(args: &[Arg], i: usize) -> Option<Body> {
    let a = &args[i];
    let Some(t) = a.value.as_deref() else {
        let inline = a.template.starts_with("--command=")
            || a.template
                .strip_prefix("-c")
                .is_some_and(|r| r.starts_with(SENT));
        return inline.then(|| Body::Dyn(a.raw.clone()));
    };
    if is_c_flag(t) {
        let next = args.get(i + 1)?;
        return Some(
            next.value
                .clone()
                .map_or_else(|| Body::Dyn(next.raw.clone()), Body::Static),
        );
    }
    let inline = t.strip_prefix("--command=").or_else(|| {
        t.strip_prefix("-c")
            .filter(|r| r.contains(char::is_whitespace))
    });
    inline.map(|s| Body::Static(s.to_string()))
}

/// 引数のシェルの名前（bash 系・pwsh・powershell・cmd）の全位置から、後ろの語を引数として検査する。
/// 最初の位置だけでは、前のオプションの値（`strace -o bash bash -c …`）に当たるため、全位置を同じ扱いで検査する。
/// 起動役（strace・winpty・runuser・uv run・docker exec など）の名前の表は持たない。
/// 呼び出し元の標準入力もそのまま渡す（`echo '…' | runuser -u u -- bash`）。
/// 名前でシェルと分かる位置は、そのシェルの系統で主として検査する。
/// `echo pwsh -EncodedCommand` のような出力だけのコマンドは、`Kind::Print`（B3）でここへ来ない。
fn launch_targets(cx: &mut Ctx, args: &[Arg], stdin: &Stdin, depth: u32) -> Verdict {
    (0..args.len())
        .filter(|&j| args[j].value.as_deref().is_some_and(is_launch_target))
        .try_for_each(|j| check_command(cx, &args[j], &args[j + 1..], stdin, depth + 1))
}

/// 引数の値が動的か（番兵を含む）
fn is_dynamic(a: &Arg) -> bool {
    a.value.is_none() || a.template.contains(SENT)
}

/// 動的な引数を P4 で拒否する範囲の長さ。先頭が `-u 利用者 --`・`-u利用者 --`・`--user 利用者 --`・`--user=利用者 --` の形なら、
/// `--` の後ろはコマンドの直接実行（本文をシェルへ渡さない）で、その後ろの動的な引数は範囲に含めない（`runuser -u u -- wc -c "$f"`）。
/// 先頭にある `-u` は他のオプションの値になりえないため、この形だけは位置を読んでも見逃しがない。他の形は全引数を範囲にする
fn dynamic_scope(args: &[Arg], direct: bool) -> usize {
    match user_option_len(args) {
        Some(end) if direct && args.get(end).and_then(|a| a.value.as_deref()) == Some("--") => {
            end + 1
        }
        _ => args.len(),
    }
}

/// 先頭の `-u 利用者`（2語）・`-u利用者`・`--user=利用者`（1語）の語数。他の形は None
fn user_option_len(args: &[Arg]) -> Option<usize> {
    match args.first()?.value.as_deref()? {
        "-u" | "--user" => Some(2),
        t if t.starts_with("--user=") || (t.starts_with("-u") && t.len() > 2) => Some(1),
        _ => None,
    }
}

/// 値そのものと、先頭の `-`・英字・`=` の列の途中・直後から始まる後ろの部分。
/// `-lc'rm -rf x'`（値は `-lcrm -rf x`）や `--session-command=rm x` から本文を取り出すため、オプションの綴りを解釈せず全ての切り出しを試す
fn body_candidates(v: &str) -> impl Iterator<Item = &str> {
    let run = v
        .find(|c: char| !(c == '-' || c == '=' || c.is_ascii_alphabetic()))
        .unwrap_or(v.len());
    std::iter::once(v)
        .chain((1..=run).map(move |k| &v[k..]))
        .filter(|s| !s.trim().is_empty())
}

/// 表に載せた本文実行コマンド（su・runuser・sg・script・flock）の保守的な検査。オプションの位置や形は解釈しない。
/// (a) 動的な引数（`-c"r$X"` のように一部だけ動的でも）は P4 で拒否する。
/// (b) 静的な全引数の本文候補（`body_candidates`）を POSIX として検査する。読めない本文は P1 の拒否になる。
/// (c) 全位置から後ろを、コマンドとして判定する（`runuser -u u -m -- find . -delete`）。標準入力はそのまま渡す。
/// 動的な語の位置は、(a) が拒否済みなので飛ばす（`-u u --` の後ろは、直接実行するコマンド名の位置だけ判定する）
pub fn table(cx: &mut Ctx, args: &[Arg], stdin: &Stdin, depth: u32, direct: bool) -> Verdict {
    let scope = dynamic_scope(args, direct);
    if let Some(a) = args[..scope].iter().find(|a| is_dynamic(a)) {
        return cx.deny(cat::DYN_BODY, "P4", a.raw.clone());
    }
    let statics = args
        .iter()
        .filter(|a| !is_dynamic(a))
        .filter_map(|a| a.value.as_deref());
    statics
        .flat_map(body_candidates)
        .try_for_each(|b| script(cx, b, depth))?;
    (0..args.len())
        .filter(|&i| i == scope || !is_dynamic(&args[i]))
        .try_for_each(|i| first_command(cx, &args[i..], stdin, depth))
}

/// 表に無い未知のコマンド（`wc -c` のように `-c` が別の意味のものもある）。`-c` はただのオプションで、
/// 値が動的なら検査せず、静的なら削除語の字句検査（ssh.rs と同じ）だけを行う。
/// 引数のシェルの名前の位置を先に検査し（本物のシェルの `-c` は、その系統の規則の理由で拒否する）、最後に字句検査をかける
pub fn dash_c_unknown(cx: &mut Ctx, args: &[Arg], stdin: &Stdin, depth: u32) -> Verdict {
    launch_targets(cx, args, stdin, depth)?;
    dash_c_plain(cx, args)
}

/// 引数にある `-c` の本文を POSIX として検査する。動的な本文は P4 で拒否する（シェルに似た名前）
pub fn dash_c(cx: &mut Ctx, args: &[Arg], depth: u32) -> Verdict {
    (0..args.len())
        .filter_map(|i| body_of(args, i))
        .try_for_each(|b| match b {
            Body::Static(s) => script(cx, &s, depth),
            Body::Dyn(raw) => cx.deny(cat::DYN_BODY, "P4", raw),
        })
}

/// 引数の `-c` をただのオプションとして読む。静的な値の先頭の語だけを削除語と照合し、2語目以降と動的な値は検査しない
/// （`python -c "p=r'src/connect.rs'"` や `strace -c` の集計の値は本文ではない）
pub fn dash_c_plain(cx: &Ctx, args: &[Arg]) -> Verdict {
    let mut values = (0..args.len())
        .filter_map(|i| body_of(args, i))
        .filter_map(|b| match b {
            Body::Static(s) => Some(s),
            Body::Dyn(_) => None,
        });
    values
        .find_map(|s| ssh::first_delete_word(&s))
        .map_or(Ok(()), |w| cx.deny(cat::DELETE, "P2", w))
}

/// `trap 本文 シグナル…`: 本文は後でシェルが評価する。静的でなければ拒否する
pub fn trap(cx: &mut Ctx, args: &[Arg], depth: u32) -> Verdict {
    let mut words = args
        .iter()
        .filter(|a| !matches!(a.value.as_deref(), Some("-l" | "-p" | "--")));
    match words.next().map(|a| a.value.as_deref()) {
        None | Some(Some("-")) => Ok(()),
        Some(None) => cx.deny(cat::DYN_BODY, "P4", "trap dynamic body"),
        Some(Some(body)) => script(cx, body, depth),
    }
}

/// `alias 名前=値`: 値は後の実行でシェルの本文になるため、定義の時点で POSIX として検査する
pub fn alias(cx: &mut Ctx, args: &[Arg], depth: u32) -> Verdict {
    args.iter().try_for_each(|a| match a.value.as_deref() {
        None => cx.deny(cat::DYN_BODY, "P4", "alias dynamic definition"),
        Some(t) => t
            .split_once('=')
            .map_or(Ok(()), |(_, v)| script(cx, v, depth)),
    })
}

/// 値が実行されるコマンド行になる git の設定キー（alias.* は別に扱う）
const GIT_COMMAND_KEYS: &[&str] = &[
    "core.pager",
    "core.editor",
    "core.sshcommand",
    "core.fsmonitor",
    "core.askpass",
    "sequence.editor",
    "credential.helper",
    "diff.external",
    "gpg.program",
];

fn is_alias_key(k: &str) -> bool {
    k.to_lowercase().starts_with("alias.")
}

fn is_command_key(k: &str) -> bool {
    is_alias_key(k) || GIT_COMMAND_KEYS.contains(&k.to_lowercase().as_str())
}

/// i 番目の語が `キー=値`（`git -c` の形）か、キーだけの語（`git config` の形。値は次の語）のとき、実行される値を持つ設定の (キー, 値)
fn setting(args: &[Arg], i: usize) -> Option<(String, String)> {
    let t = args[i].value.as_deref()?;
    match t.split_once('=') {
        Some((k, v)) => is_command_key(k).then(|| (k.to_string(), v.to_string())),
        None => is_command_key(t)
            .then(|| args.get(i + 1)?.value.clone())
            .flatten()
            .map(|v| (t.to_string(), v)),
    }
}

/// `git -c キー=値` の語が動的で、キーが決まらない・実行される設定のキーである語
fn dynamic_key(args: &[Arg]) -> Option<&Arg> {
    let key_of = |a: &Arg| a.template.split('=').next().unwrap_or("").to_string();
    args.windows(2)
        .filter(|w| w[0].value.as_deref() == Some("-c") && w[1].value.is_none())
        .map(|w| &w[1])
        .find(|a| key_of(a).contains(SENT) || is_command_key(&key_of(a)))
}

/// 設定値の検査。alias は `!` で始まれば本文、そうでなければ git のサブコマンド名（削除名なら拒否）。他のキーは本文
fn check_setting(cx: &mut Ctx, key: &str, val: &str, depth: u32) -> Verdict {
    if !is_alias_key(key) {
        return script(cx, val, depth);
    }
    match val.strip_prefix('!') {
        Some(body) => script(cx, body, depth),
        None if val.split_whitespace().next().is_some_and(is_delete_word) => {
            cx.deny(cat::G1, "G1", val)
        }
        None => Ok(()),
    }
}

/// git: `-c alias.x='!…'`・`git config alias.x '!…'`・`core.pager` など、値がコマンド行として実行される設定を検査する
pub fn git(cx: &mut Ctx, args: &[Arg], depth: u32) -> Verdict {
    if let Some(a) = dynamic_key(args) {
        return cx.deny(cat::DYN_BODY, "P4", a.raw.clone());
    }
    (0..args.len())
        .filter_map(|i| setting(args, i))
        .try_for_each(|(k, v)| check_setting(cx, &k, &v, depth))
}

fn is_exec(a: &Arg) -> bool {
    matches!(a.lower().as_str(), "-exec" | "-execdir" | "-ok" | "-okdir")
}

/// `-exec` の後ろの、終端 `;`（`\;`）か `+` の前までの語（コマンドと引数）
fn exec_words(rest: &[Arg]) -> &[Arg] {
    let end = rest
        .iter()
        .position(|a| matches!(a.value.as_deref(), Some(";" | "+")))
        .unwrap_or(rest.len());
    &rest[..end]
}

/// find: `-delete` と、`-exec`・`-execdir`・`-ok`・`-okdir` の後ろのコマンドを、通常のコマンドとして判定する
pub fn find(cx: &mut Ctx, args: &[Arg], depth: u32) -> Verdict {
    if args.iter().any(|a| a.lower() == "-delete") {
        return cx.deny(cat::DELETE, "P10", "find -delete");
    }
    let cmds: Vec<&[Arg]> = (0..args.len())
        .filter(|&i| is_exec(&args[i]))
        .map(|i| exec_words(&args[i + 1..]))
        .collect();
    cmds.iter().try_for_each(|c| match c.split_first() {
        Some((n, r)) => check_command(cx, n, r, &Stdin::None, depth + 1),
        None => Ok(()),
    })
}
