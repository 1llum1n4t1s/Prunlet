//! ssh: リモートで実行される文字列は解釈系統を決められないため、削除語の字句検査だけを行う（H1〜H4）。
use super::model::{Arg, Ctx, Stdin, Verdict, cat};
use super::posix::escape::decode_all;
use std::iter::Peekable;
use std::str::Chars;

/// リモートの文字列に含まれていたら拒否する削除語（PowerShell の別名 ri・rp は誤検出が多いため含めない）
const REMOTE_DELETE: &[&str] = &[
    "rm", "rmdir", "del", "erase", "rd", "unlink", "shred", "rimraf", "srm",
];

/// 値を取る ssh のオプション
const VALUE_FLAGS: &[&str] = &[
    "-p", "-i", "-o", "-l", "-J", "-F", "-L", "-R", "-D", "-b", "-c", "-e", "-m", "-O", "-S", "-W",
    "-E", "-B", "-I", "-w",
];

/// 英数字・`-`・`_` の連なりを語として、削除語があるか
fn delete_token(text: &str) -> Option<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .map(str::to_lowercase)
        .find(|t| REMOTE_DELETE.contains(&t.as_str()))
}

/// 引用・退避・波括弧を外した形（`r""m`・`r\m`・`{rm,x}` 対策）
fn strip_quotes(text: &str) -> String {
    text.chars().filter(|c| !"'\"^\\`{}".contains(*c)).collect()
}

/// `$` の後ろの展開 1 つを読み飛ばす。`${..}` は中身ごと、`$name`・`$@`・`$*` などは名前ごと、`$'..'` は復号した本文を残す
fn skip_expansion(it: &mut Peekable<Chars>, out: &mut String) {
    match it.peek().copied() {
        Some('{') => it.by_ref().take_while(|c| *c != '}').for_each(drop),
        Some('\'') => out.push_str(&ansi_text(it)),
        Some(c) if c.is_ascii_alphanumeric() || c == '_' => {
            while it
                .next_if(|c| c.is_ascii_alphanumeric() || *c == '_')
                .is_some()
            {}
        }
        Some('@' | '*' | '#' | '?' | '!' | '$' | '-') => drop(it.next()),
        _ => {}
    }
}

/// `$'..'` の本文（先頭の `'` から閉じの `'` まで）を、退避を復号して返す。復号できなければ生のまま
fn ansi_text(it: &mut Peekable<Chars>) -> String {
    it.next();
    let mut raw = String::new();
    while let Some(c) = it.next() {
        match c {
            '\'' => break,
            '\\' => raw.extend([c].into_iter().chain(it.next())),
            _ => raw.push(c),
        }
    }
    decode_all(&raw, false).unwrap_or(raw)
}

/// `$` で始まる展開を取り除いた形。リモートのシェルは `r$@m`・`r${u}m`・`r$'m'` を `rm` に畳む
fn drop_expansions(text: &str) -> String {
    let (mut out, mut it) = (String::new(), text.chars().peekable());
    while let Some(c) = it.next() {
        if c == '$' {
            skip_expansion(&mut it, &mut out);
        } else {
            out.push(c);
        }
    }
    out
}

/// 元の文字列・引用を外した形・展開を取り除いた形のどれかにある削除語。
/// （ssh のリモートコマンド用。未知のコマンドの `-c` の値は `first_delete_word` で先頭の語だけを見る）
pub fn delete_word(text: &str) -> Option<String> {
    let dropped = drop_expansions(text);
    [text, dropped.as_str()]
        .iter()
        .find_map(|t| delete_token(t).or_else(|| delete_token(&strip_quotes(t))))
}

/// 値の先頭の語（空白区切り）だけを、引用を外し・ディレクトリと `.exe` を除き・小文字にして照合した削除語。
/// 未知のコマンドの静的な `-c` の値の検査（`nested::dash_c_plain`）は、2語目以降を見ない
pub fn first_delete_word(text: &str) -> Option<String> {
    let first = strip_quotes(text.split_whitespace().next()?);
    let base = super::command::basename(&first);
    REMOTE_DELETE.contains(&base.as_str()).then_some(base)
}

fn has_delete_word(text: &str) -> bool {
    delete_word(text).is_some()
}

/// リモートコマンド（ホストの後ろの語）。評価前の綴りも含めて連結する
fn remote_command(args: &[Arg]) -> String {
    let mut i = 0;
    while let Some(t) = args
        .get(i)
        .and_then(|a| a.value.as_deref())
        .filter(|t| t.starts_with('-') && t.len() > 1)
    {
        i += if VALUE_FLAGS.contains(&t) { 2 } else { 1 };
    }
    args.get(i + 1..)
        .unwrap_or(&[])
        .iter()
        .map(|a| format!("{} {}", a.text(), a.raw))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn check(cx: &Ctx, args: &[Arg], stdin: &Stdin) -> Verdict {
    if let Some(t) = stdin.text().filter(|t| has_delete_word(t)) {
        return cx.deny(cat::SSH, "H2", format!("ssh stdin: {t}"));
    }
    let remote = remote_command(args);
    if has_delete_word(&remote) {
        return cx.deny(cat::SSH, "H1", remote);
    }
    Ok(())
}
