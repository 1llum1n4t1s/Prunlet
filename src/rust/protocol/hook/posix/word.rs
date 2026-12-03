//! POSIX の語の評価。静的に決まる語は値を、決まらない語は番兵入りのテンプレートを返す。
use super::super::model::{Arg, SENT};
use super::escape::decode_all;
use brush_parser::ParserOptions;
use brush_parser::word::{self, Parameter, ParameterExpr, WordPiece, WordPieceWithSource};
use std::collections::HashMap;

/// 変数名 → 静的な値。値が None の変数は「値を決められない」変数（汚染済み）
pub type Vars = HashMap<String, Option<String>>;

/// 語の先頭にあるとき、導入先を問わず安全な位置を指すと見なす環境変数（P17）。
pub const KNOWN_ENV: &[&str] = &[
    "HOME",
    "USERPROFILE",
    "TEMP",
    "TMP",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMFILES",
    "PROGRAMDATA",
    "SYSTEMROOT",
    "WINDIR",
    "HOMEDRIVE",
    "HOMEPATH",
    "USERNAME",
    "SYSTEMDRIVE",
];

/// 評価の途中経過
struct Ev {
    value: Option<String>,
    why: Option<String>,
    /// 語の中のコマンド置換の本文（別途検査する）
    subs: Vec<String>,
    template: String,
    /// 二重引用の外側に動的な部分がある
    unquoted_dyn: bool,
    /// `${x:-$(…)}` のような複雑な展開を含む（既定語などの中のコマンド置換を拾う）
    complex: bool,
}

/// 評価結果。`subs` のコマンド置換は呼び出し側が検査する。
pub struct Evaluated {
    pub arg: Arg,
    pub subs: Vec<String>,
}

pub fn eval_word(raw: &str, vars: &Vars) -> Evaluated {
    let mut ev = Ev {
        value: Some(String::new()),
        why: None,
        subs: vec![],
        template: String::new(),
        unquoted_dyn: false,
        complex: false,
    };
    match word::parse(raw, &ParserOptions::default()) {
        Ok(pieces) => walk_pieces(&pieces, &mut ev, vars),
        Err(_) => mark_dynamic(&mut ev, "wordparse".into(), false),
    }
    if ev.complex {
        // 既定語・代替語の中のコマンド置換は実行されうるので、語全体から拾って別途検査する
        ev.subs.extend(text_subs(raw));
    }
    let glob = !raw.contains(['\'', '"', '\\']) && raw.contains(['?', '*']);
    let arg = Arg {
        value: ev.value,
        raw: raw.to_string(),
        why: ev.why,
        template: ev.template,
        dq_only: !ev.unquoted_dyn,
        glob,
        ..Default::default()
    };
    Evaluated { arg, subs: ev.subs }
}

fn mark_dynamic(ev: &mut Ev, why: String, in_dq: bool) {
    ev.value = None;
    ev.template.push(SENT);
    ev.unquoted_dyn |= !in_dq;
    ev.why.get_or_insert(why);
}

fn push_text(ev: &mut Ev, t: &str) {
    ev.template.push_str(t);
    if let Some(v) = ev.value.as_mut() {
        v.push_str(t);
    }
}

fn walk_pieces(pieces: &[WordPieceWithSource], ev: &mut Ev, vars: &Vars) {
    pieces
        .iter()
        .for_each(|p| walk_piece(&p.piece, ev, vars, false));
}

/// バックスラッシュを外す。二重引用符の中では `$ ` " \ 改行` だけが対象
fn unescape(t: &str, in_dq: bool) -> String {
    match t.strip_prefix('\\') {
        Some(rest) if !in_dq || rest.starts_with(['$', '`', '"', '\\', '\n']) => rest.to_string(),
        _ => t.to_string(),
    }
}

fn walk_piece(p: &WordPiece, ev: &mut Ev, vars: &Vars, in_dq: bool) {
    match p {
        WordPiece::Text(t) | WordPiece::SingleQuotedText(t) => push_text(ev, t),
        WordPiece::AnsiCQuotedText(t) => match decode_all(t, false) {
            Some(s) => push_text(ev, &s),
            None => mark_dynamic(ev, "$'..'".into(), in_dq),
        },
        WordPiece::EscapeSequence(t) => push_text(ev, &unescape(t, in_dq)),
        WordPiece::DoubleQuotedSequence(v) | WordPiece::GettextDoubleQuotedSequence(v) => {
            v.iter().for_each(|x| walk_piece(&x.piece, ev, vars, true));
        }
        WordPiece::TildeExpansion(_) => push_text(ev, "~"),
        WordPiece::ParameterExpansion(pe) => walk_param(pe, ev, vars, in_dq),
        WordPiece::CommandSubstitution(s) | WordPiece::BackquotedCommandSubstitution(s) => {
            ev.subs.push(s.clone());
            mark_dynamic(ev, "$()".into(), in_dq);
        }
        WordPiece::ArithmeticExpression(_) => mark_dynamic(ev, "$(())".into(), in_dq),
    }
}

fn walk_param(pe: &ParameterExpr, ev: &mut Ev, vars: &Vars, in_dq: bool) {
    match pe {
        ParameterExpr::Parameter {
            parameter: Parameter::Named(n),
            indirect: false,
        } => lookup(n, ev, vars, in_dq),
        _ => {
            ev.complex = true;
            mark_dynamic(ev, "${expansion}".into(), in_dq);
        }
    }
}

fn lookup(name: &str, ev: &mut Ev, vars: &Vars, in_dq: bool) {
    if let Some(Some(v)) = vars.get(name) {
        push_text(ev, &v.clone());
        return;
    }
    let at_start = ev.value.as_deref() == Some("");
    let known = KNOWN_ENV.iter().any(|k| k.eq_ignore_ascii_case(name));
    if known && at_start && !vars.contains_key(name) {
        push_text(ev, &format!("<ENV:{}>", name.to_uppercase()));
        return;
    }
    mark_dynamic(ev, format!("${name}"), in_dq);
}

/// ヒアドキュメント本文（引用なし）のコマンド置換 `$(…)` と `` `…` `` の本文を取り出す
pub fn text_subs(t: &str) -> Vec<String> {
    let ch: Vec<char> = t.chars().collect();
    let (mut out, mut i) = (vec![], 0);
    while i < ch.len() {
        let (found, end) = sub_at(&ch, i);
        out.extend(found);
        i = end + 1;
    }
    out
}

/// 位置 i から始まるコマンド置換があれば本文と終端位置を、無ければ位置 i をそのまま返す
fn sub_at(ch: &[char], i: usize) -> (Option<String>, usize) {
    match ch[i] {
        '\\' => (None, i + 1),
        '$' if ch.get(i + 1) == Some(&'(') && ch.get(i + 2) != Some(&'(') => {
            let (s, end) = scan_until(ch, i + 2, true);
            (Some(s), end)
        }
        '`' => {
            let (s, end) = scan_until(ch, i + 1, false);
            (Some(s), end)
        }
        _ => (None, i),
    }
}

/// 対応する閉じ（`)` か `` ` ``）までの本文と、その位置
fn scan_until(ch: &[char], start: usize, paren: bool) -> (String, usize) {
    let (mut depth, mut i) = (1, start);
    while i < ch.len() && depth > 0 {
        depth += paren_delta(ch[i], paren);
        if depth == 0 {
            break;
        }
        i += if !paren && ch[i] == '\\' { 2 } else { 1 };
    }
    (ch[start..i.min(ch.len())].iter().collect(), i)
}

fn paren_delta(c: char, paren: bool) -> i32 {
    match (paren, c) {
        (true, '(') => 1,
        (true, ')') | (false, '`') => -1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(raw: &str) -> Arg {
        eval_word(raw, &Vars::new()).arg
    }

    #[test]
    fn static_words_are_evaluated() {
        assert_eq!(ev("r''m").value.as_deref(), Some("rm"));
        assert_eq!(ev(r#""a b""#).value.as_deref(), Some("a b"));
        assert_eq!(ev(r"r\m").value.as_deref(), Some("rm"));
    }

    #[test]
    fn ansi_c_words_are_decoded_or_dynamic() {
        assert_eq!(ev(r"$'\x72m'").value.as_deref(), Some("rm"));
        assert_eq!(ev(r"$'\162m'").value.as_deref(), Some("rm"));
        assert_eq!(ev(r"$'a\n'").value.as_deref(), Some("a\n"));
        assert!(ev(concat!(r"$'\u", "0072m'")).value.is_none());
    }

    #[test]
    fn dynamic_words_keep_a_template() {
        let a = ev("r$x");
        assert!(a.value.is_none());
        assert_eq!(a.template, format!("r{SENT}"));
        assert!(!a.dq_only);
        assert!(ev(r#""$x/tool""#).dq_only);
    }

    #[test]
    fn known_env_is_replaced_only_at_the_start() {
        assert_eq!(ev("$HOME/bin").value.as_deref(), Some("<ENV:HOME>/bin"));
        assert!(ev("a$HOME").value.is_none());
    }

    #[test]
    fn variables_use_their_constant() {
        let mut v = Vars::new();
        v.insert("X".into(), Some("ls".into()));
        v.insert("Y".into(), None);
        assert_eq!(eval_word("$X", &v).arg.value.as_deref(), Some("ls"));
        assert!(eval_word("$Y", &v).arg.value.is_none());
    }

    #[test]
    fn command_substitutions_are_collected() {
        assert_eq!(
            eval_word("a$(echo rm)b", &Vars::new()).subs,
            vec!["echo rm".to_string()]
        );
        assert_eq!(
            text_subs("x $(a (b) c) `d` \\$(e)"),
            vec!["a (b) c".to_string(), "d".to_string()]
        );
    }
}
