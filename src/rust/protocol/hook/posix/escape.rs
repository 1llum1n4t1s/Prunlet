//! バックスラッシュの復号。ANSI-C 引用 `$'..'`・printf の書式・`echo -e` の本文・ssh の遠隔文字列が共有する。
//! 復号できない形（`\c`・`\u`・`\U`・未知の退避・NUL・桁のない `\x`）は None を返し、呼び出し側が動的扱いにする。
use std::iter::Peekable;
use std::str::Chars;

/// 1文字で決まる退避
fn simple(c: char) -> Option<char> {
    Some(match c {
        'a' => '\x07',
        'b' => '\x08',
        'e' | 'E' => '\x1b',
        'f' => '\x0c',
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        'v' => '\x0b',
        '\\' | '\'' | '"' | '?' => c,
        _ => return None,
    })
}

/// 数値の退避の続き。`first` は既に読んだ先頭の桁。桁がない・値が NUL（bash は本文を切る）なら None
fn numeric(it: &mut Peekable<Chars>, radix: u32, max: usize, first: Option<char>) -> Option<char> {
    let mut digits: Vec<u32> = first.and_then(|c| c.to_digit(radix)).into_iter().collect();
    while digits.len() < max {
        let Some(c) = it.next_if(|c| c.is_digit(radix)) else {
            break;
        };
        digits.extend(c.to_digit(radix));
    }
    let v = digits.iter().fold(0u32, |a, d| a * radix + d) as u8;
    (!digits.is_empty() && v != 0).then(|| char::from(v))
}

/// `\` の後ろの1文字 `c` と続きから、復号した1文字を返す。
/// `zero` が真なら `\0NNN`（echo -e・printf の `%b`）の形にも従い、`\NNN` も 8 進として復号する（過大側に倒す）。
pub fn escape(c: char, it: &mut Peekable<Chars>, zero: bool) -> Option<char> {
    if let Some(r) = simple(c) {
        return Some(r);
    }
    match c {
        'x' => numeric(it, 16, 2, None),
        '0' if zero => numeric(it, 8, 3, None),
        '0'..='7' => numeric(it, 8, 3, Some(c)),
        _ => None,
    }
}

/// 文字列全体の退避を復号する。1つでも復号できなければ None
pub fn decode_all(s: &str, zero: bool) -> Option<String> {
    let (mut out, mut it) = (String::new(), s.chars().peekable());
    while let Some(c) = it.next() {
        let d = if c == '\\' {
            escape(it.next()?, &mut it, zero)?
        } else {
            c
        };
        out.push(d);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_octal_and_simple_escapes_are_decoded() {
        assert_eq!(decode_all(r"\x72m", false).as_deref(), Some("rm"));
        assert_eq!(decode_all(r"\162m", false).as_deref(), Some("rm"));
        assert_eq!(decode_all(r"a\n\t\\", false).as_deref(), Some("a\n\t\\"));
        assert_eq!(decode_all(r"\0162", true).as_deref(), Some("r"));
    }

    #[test]
    fn undecodable_forms_are_refused() {
        let (u, big_u) = (concat!(r"\u", "0072"), concat!(r"\U", "00000072"));
        for s in [r"\c", u, big_u, r"\q", r"\x", r"\0", "a\\"] {
            assert_eq!(decode_all(s, false), None, "{s}");
        }
    }
}
