//! 標準入力の見積もり。ヒアドキュメント・here-string・パイプ・リダイレクトから、`| sh` や `ssh` へ流れる本文を静的に求める。
use super::super::model::{Arg, Stdin};
use super::escape::{decode_all, escape};
use super::word::{Vars, eval_word};
use brush_parser::ast::{IoFileRedirectKind, IoFileRedirectTarget, IoRedirect};

/// リダイレクトの fd が標準入力（省略か 0）か
fn is_stdin_fd(fd: &Option<i32>) -> bool {
    matches!(fd, None | Some(0))
}

/// 入力のリダイレクト1件が標準入力に与える内容。標準入力に関係しなければ None
pub fn redirect_stdin(r: &IoRedirect, vars: &Vars) -> Option<Stdin> {
    match r {
        IoRedirect::HereDocument(fd, h) if is_stdin_fd(fd) => {
            let text = &h.doc.value;
            let dynamic = h.requires_expansion && text.contains(['$', '`']);
            Some(if dynamic {
                Stdin::Dyn
            } else {
                Stdin::Static(text.clone())
            })
        }
        IoRedirect::HereString(fd, w) if is_stdin_fd(fd) => Some(
            eval_word(&w.value, vars)
                .arg
                .value
                .map_or(Stdin::Dyn, |s| Stdin::Static(format!("{s}\n"))),
        ),
        IoRedirect::File(fd, kind, target) if is_stdin_fd(fd) => file_stdin(kind, target),
        _ => None,
    }
}

fn file_stdin(kind: &IoFileRedirectKind, target: &IoFileRedirectTarget) -> Option<Stdin> {
    match (kind, target) {
        (IoFileRedirectKind::Read | IoFileRedirectKind::ReadAndWrite, _) => Some(Stdin::Dyn),
        (IoFileRedirectKind::DuplicateInput, IoFileRedirectTarget::Duplicate(w))
            if w.value == "-" =>
        {
            Some(Stdin::None)
        }
        (IoFileRedirectKind::DuplicateInput, _) => Some(Stdin::Dyn),
        _ => None,
    }
}

/// 最後の入力リダイレクトが勝つ
pub fn last_stdin(items: &[&IoRedirect], vars: &Vars) -> Option<Stdin> {
    items
        .iter()
        .filter_map(|r| redirect_stdin(r, vars))
        .next_back()
}

/// コマンドの標準出力の見積もり（パイプの次の要素の標準入力になる）
pub fn stdout_of(base: &str, args: &[Arg], stdin: &Stdin) -> Stdin {
    let all_static = args.iter().all(|a| a.value.is_some());
    let only_options = args
        .iter()
        .all(|a| a.value.as_deref().is_some_and(|t| t.starts_with('-')));
    let words: Vec<String> = args.iter().filter_map(|a| a.value.clone()).collect();
    match base {
        "printf" if all_static => printf_text(&words).map_or(Stdin::Dyn, Stdin::Static),
        "echo" if all_static => echo_text(&words).map_or(Stdin::Dyn, Stdin::Static),
        "cat" if only_options => stdin.clone(),
        "tee" => stdin.clone(),
        _ => Stdin::Dyn,
    }
}

/// printf の書式を展開する。引数が余る間は書式を繰り返す。
/// 書式の退避（`\NNN`・`\xHH` を含む）を復号し、復号できない形・`%s` `%b` `%%` 以外の変換は None（動的扱い）にする。
pub fn printf_text(words: &[String]) -> Option<String> {
    let Some(fmt) = words.first() else {
        return Some(String::new());
    };
    let (mut out, mut next) = (String::new(), 1);
    loop {
        let before = next;
        out.push_str(&render_once(fmt, words, &mut next)?);
        if next >= words.len() || next == before {
            return Some(out);
        }
    }
}

fn render_once(fmt: &str, words: &[String], next: &mut usize) -> Option<String> {
    let (mut out, mut it) = (String::new(), fmt.chars().peekable());
    while let Some(c) = it.next() {
        match c {
            '\\' => out.push(escape(it.next()?, &mut it, false)?),
            '%' => out.push_str(&conversion(it.next()?, words, next)?),
            c => out.push(c),
        }
    }
    Some(out)
}

/// `%` の後ろの変換文字。`%%` は `%`、`%s` は引数そのもの、`%b` は退避を復号した引数。幅・精度・他の変換は決められない
fn conversion(spec: char, words: &[String], next: &mut usize) -> Option<String> {
    if spec == '%' {
        return Some("%".into());
    }
    let arg = words.get(*next).cloned().unwrap_or_default();
    *next += 1;
    match spec {
        's' => Some(arg),
        'b' => decode_all(&arg, true),
        _ => None,
    }
}

/// echo の本文。先頭の `-n` `-e` `-E` は出力に含めない。`\` を含む本文は `-e`・xpg_echo 相当として復号し、復号できなければ None
fn echo_text(words: &[String]) -> Option<String> {
    let flags = words
        .iter()
        .take_while(|w| {
            w.len() > 1 && w.starts_with('-') && w[1..].chars().all(|c| "neE".contains(c))
        })
        .count();
    let body = words[flags..].join(" ");
    let text = if body.contains('\\') {
        decode_all(&body, true)?
    } else {
        body
    };
    Some(format!("{text}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn printf_expands_escapes_and_repeats_the_format() {
        assert_eq!(printf_text(&words(&["a\\nb"])).as_deref(), Some("a\nb"));
        assert_eq!(
            printf_text(&words(&["%s;", "x", "y"])).as_deref(),
            Some("x;y;")
        );
        assert_eq!(printf_text(&words(&["100%%"])).as_deref(), Some("100%"));
        assert_eq!(printf_text(&words(&["\\162m x"])).as_deref(), Some("rm x"));
        assert_eq!(
            printf_text(&words(&["%b", "\\x72m"])).as_deref(),
            Some("rm")
        );
        assert_eq!(printf_text(&words(&["%.1s", "rm"])), None);
        assert_eq!(printf_text(&words(&["\\q"])), None);
    }

    #[test]
    fn echo_drops_flags_and_decodes_backslashes() {
        assert_eq!(
            echo_text(&words(&["-e", "\\x72m x"])).as_deref(),
            Some("rm x\n")
        );
        assert_eq!(echo_text(&words(&["-n", "a"])).as_deref(), Some("a\n"));
        assert_eq!(echo_text(&words(&["\\c"])), None);
    }

    #[test]
    fn stdout_follows_echo_and_cat() {
        let a = Arg::literal("hi");
        assert_eq!(
            stdout_of("echo", std::slice::from_ref(&a), &Stdin::None),
            Stdin::Static("hi\n".into())
        );
        assert_eq!(
            stdout_of("cat", &[], &Stdin::Static("x".into())),
            Stdin::Static("x".into())
        );
        assert_eq!(stdout_of("ls", &[a], &Stdin::None), Stdin::Dyn);
    }
}
