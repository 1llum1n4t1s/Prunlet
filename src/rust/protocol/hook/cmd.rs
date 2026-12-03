//! CMD（cmd.exe）の本文の判定。C1 信頼する prunlet、C2 削除語、C3 メタ文字、C4 文ごとの呼び出し、C6 動的な部分。
use super::command::{DELETE, basename, check_command, same_exe};
use super::model::{Arg, Ctx, Interp, SENT, Stdin, Verdict, cat};

/// cmd の組み込みの削除コマンド（字句検査で英数字の語として探す）
const BUILTIN_DELETE: &[&str] = &["del", "erase", "rd", "rmdir"];

/// 文の中で呼び出しとして再検査するコマンド名
const SCAN: &[&str] = &[
    "cmd",
    "pwsh",
    "powershell",
    "sh",
    "bash",
    "zsh",
    "dash",
    "forfiles",
    "reg",
    "start-process",
    "saps",
];

/// 本文の先頭の語（引用符で始まれば引用の中身）
fn first_token(b: &str) -> &str {
    match b.strip_prefix('"') {
        Some(r) => r.split('"').next().unwrap_or(""),
        None => b.split_whitespace().next().unwrap_or(""),
    }
}

/// `2>&1` などのリダイレクトを除いて、`&` `|` による連結があるか
fn has_chain(b: &str) -> bool {
    b.replace("2>&1", "").replace(">&", "").contains(['&', '|'])
}

/// C2: 削除語。cmd の組み込み（del など）と、削除コマンド名の表（rm・Remove-Item など）
fn check_delete_tokens(cx: &Ctx, low: &str) -> Verdict {
    match delete_word(low) {
        Some(t) => cx.deny(cat::DELETE, "C2", t),
        None => Ok(()),
    }
}

/// 小文字化した本文にある削除語（cmd の組み込み、または削除コマンド名の表）
fn delete_word(low: &str) -> Option<&str> {
    let builtin = low
        .split(|c: char| !c.is_ascii_alphanumeric())
        .find(|t| BUILTIN_DELETE.contains(t));
    let table = low
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .find(|t| DELETE.contains(t));
    builtin.or(table)
}

/// `cmd /c 本文`: コマンドラインの任意の位置の /c /k /r（`/cdel`・`;/c`・`x/c` を含む）の後ろを本文にする（C4）
pub fn check_wrapper(cx: &mut Ctx, args: &[Arg], stdin: &Stdin, depth: u32) -> Verdict {
    let line = args
        .iter()
        .map(|a| a.template.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let ch: Vec<char> = line.chars().collect();
    let pos = (0..ch.len().saturating_sub(1))
        .find(|&i| ch[i] == '/' && matches!(ch[i + 1], 'c' | 'C' | 'k' | 'K' | 'r' | 'R'));
    let Some(p) = pos else {
        return wrapper_without_body(cx, &line, stdin, depth);
    };
    let body: String = ch[p + 2..].iter().collect();
    if body.contains(SENT) || ch[..p].contains(&SENT) {
        return cx.within(Interp::Cmd, |cx| cx.deny(cat::DYN_BODY, "C6", line.clone()));
    }
    // スイッチより前の語も、cmd.exe が別の形で読むかもしれないため、全語の削除語と `^` `%` `!` を検査する
    let head: String = ch[..p].iter().collect();
    cx.within(Interp::Cmd, |cx| check_words(cx, &head))?;
    check_body(cx, &body, depth)
}

/// 本文のスイッチ（/c・/k・/r）を認識できない cmd（`cmd -c del x`・`cmd /^c"del x"`）: 動的な部分があれば拒否する。
/// cmd 以降の全引数は本文かもしれないため、C2（全語の削除語）・C3（`^` `%` `!`）で検査し、無ければ標準入力の本文を検査する
fn wrapper_without_body(cx: &mut Ctx, line: &str, stdin: &Stdin, depth: u32) -> Verdict {
    if line.contains(SENT) {
        return cx.within(Interp::Cmd, |cx| {
            cx.deny(cat::DYN_BODY, "C6", line.to_string())
        });
    }
    cx.within(Interp::Cmd, |cx| check_words(cx, &line.replace('\r', "")))?;
    match stdin {
        Stdin::None => Ok(()),
        Stdin::Static(t) => check_body(cx, t, depth),
        Stdin::Dyn => cx.within(Interp::Cmd, |cx| cx.deny(cat::STDIN, "H1", "cmd input")),
    }
}

/// CMD の本文を検査する（C1〜C4）
pub fn check_body(cx: &mut Ctx, body: &str, depth: u32) -> Verdict {
    cx.within(Interp::Cmd, |cx| {
        // cmd.exe は CR を読み飛ばす（`de<CR>l x` は `del x` として動く）ため、CR を除いた文字列を検査する
        let cleaned = body.replace('\r', "");
        let b = cleaned.trim();
        // 改行は文の区切りのため、連結と同じく早期の許可に入れない（1行目が prunlet でも2行目は別の文）
        if trusted_first(cx, b) && !has_chain(b) && !b.contains('\n') {
            return Ok(());
        }
        check_words(cx, b)?;
        check_segments(cx, b, depth)
    })
}

/// C2・C3: 字句の検査。C2 は位置を見ず、本文の全語に削除語があれば拒否する。
/// C3 は `^` `%` `!` があれば拒否する（cmd.exe が語を読み替えるため、静的に決められない。`d^el` もここで拒否される）
fn check_words(cx: &mut Ctx, b: &str) -> Verdict {
    if let Some(t) = delete_word(&b.to_lowercase()) {
        return cx.deny(cat::DELETE, "C2", t);
    }
    if b.contains(['^', '%', '!']) {
        return cx.deny(cat::CMD_META, "C3", b);
    }
    Ok(())
}

/// C1: 先頭語が配置済み CLI（正規化した一致）か
fn trusted_first(cx: &Ctx, b: &str) -> bool {
    same_exe(first_token(b), cx.cli)
}

/// cmd の文（`&` `|` `(` `)` 改行で区切る）。組み込みは `, ; =` も区切りとして読み、外部プログラムは空白区切りのまま読む
///
/// 括弧で切らない読み（`&` `|` 改行だけで切る）も加える。cmd.exe で括弧が特別なのは文の先頭と括弧塊の中だけで、
/// `pwsh -c [IO.File]::Delete('x')` の括弧は pwsh の本文の一部になるため、分けた結果との和集合で検査する
fn check_segments(cx: &mut Ctx, b: &str, depth: u32) -> Verdict {
    let (segs, ext, raw) = (
        segments(b, true, true),
        segments(b, false, true),
        segments(b, false, false),
    );
    // 3つの読みはそれぞれ独立に最後まで走査する（`; , =` だけの区切りで文の数が変わっても、番号で対応させない）
    scan_all(cx, &segs, true, depth)?;
    scan_all(cx, &ext, false, depth)?;
    scan_all(cx, &raw, false, depth)
}

type Segs = Vec<(bool, Vec<String>)>;

/// 文ごとの標準入力と語を、同じ読みの文の列から取って検査する
fn scan_all(cx: &mut Ctx, list: &Segs, only_reg: bool, depth: u32) -> Verdict {
    for (k, (pipe, toks)) in list.iter().enumerate() {
        let st = segment_stdin(list, k, *pipe);
        scan_tokens(cx, toks, only_reg, &st, depth)?;
    }
    Ok(())
}

/// 区切りの走査状態
#[derive(Default)]
struct Split {
    out: Vec<(bool, Vec<String>)>,
    cur: Vec<String>,
    tok: String,
    in_q: bool,
    had: bool,
    pipe: bool,
    prev: char,
    /// `(` `)` も文の区切りにするか
    parens: bool,
}

impl Split {
    fn flush_tok(&mut self) {
        if !self.tok.is_empty() || self.had {
            self.cur.push(std::mem::take(&mut self.tok));
        }
        self.had = false;
    }

    fn flush_seg(&mut self) {
        self.flush_tok();
        if !self.cur.is_empty() {
            self.out.push((self.pipe, std::mem::take(&mut self.cur)));
        }
    }

    fn feed(&mut self, ch: char, builtin: bool) {
        match ch {
            '"' => {
                self.in_q = !self.in_q;
                self.had = true;
            }
            '&' | '|' | '\n' if !self.in_q => {
                self.flush_seg();
                self.pipe = ch == '|' && self.prev != '|';
            }
            '(' | ')' if !self.in_q && self.parens => {
                self.flush_seg();
                self.pipe = ch == '|' && self.prev != '|';
            }
            ' ' | '\t' if !self.in_q => self.flush_tok(),
            ',' | ';' | '=' if !self.in_q && builtin => self.flush_tok(),
            _ => self.tok.push(ch),
        }
        self.prev = ch;
    }
}

fn segments(b: &str, builtin: bool, parens: bool) -> Segs {
    let mut s = Split {
        prev: ' ',
        parens,
        ..Default::default()
    };
    b.chars().for_each(|c| s.feed(c, builtin));
    s.flush_seg();
    s.out
}

/// 文の標準入力。`<` を含めば動的、直前が `echo` のパイプなら静的な本文
fn segment_stdin(segs: &[(bool, Vec<String>)], k: usize, pipe: bool) -> Stdin {
    if segs[k].1.iter().any(|t| t.starts_with('<')) {
        return Stdin::Dyn;
    }
    if !pipe || k == 0 {
        return Stdin::None;
    }
    let prev = &segs[k - 1].1;
    match prev.first() {
        Some(f) if basename(f) == "echo" => Stdin::Static(prev[1..].join(" ")),
        _ => Stdin::Dyn,
    }
}

/// 文の中の呼び出し対象（cmd・pwsh・sh・forfiles・reg など）を、その後ろの語を引数として再検査する
///
/// cmd.exe はコマンド名を `/` でも区切る（`cmd/cdel x` は `cmd` と `/cdel x`）。分割前と分割後の両方で検査する
fn scan_tokens(cx: &mut Ctx, toks: &[String], only_reg: bool, st: &Stdin, depth: u32) -> Verdict {
    scan_list(cx, toks, only_reg, st, depth)?;
    let split: Vec<String> = toks.iter().flat_map(|t| slash_split(t)).collect();
    if split == toks {
        return Ok(());
    }
    scan_list(cx, &split, only_reg, st, depth)
}

/// `a/b/c` を `a` `/b` `/c` に切る（先頭の空は捨てる）
fn slash_split(t: &str) -> Vec<String> {
    let mut parts = t.split('/');
    let head = parts.next().unwrap_or("");
    let first = (!head.is_empty()).then(|| head.to_string());
    first
        .into_iter()
        .chain(parts.map(|p| format!("/{p}")))
        .collect()
}

fn scan_list(cx: &mut Ctx, toks: &[String], only_reg: bool, st: &Stdin, depth: u32) -> Verdict {
    for (j, t) in toks.iter().enumerate() {
        // `@pwsh` のように、先頭の `@`（エコー抑止）を付けた呼び出しも同じ命令として読む
        let b = basename(t.trim_start_matches('@'));
        if !SCAN.contains(&b.as_str()) || (b == "reg") != only_reg {
            continue;
        }
        let args: Vec<Arg> = toks[j + 1..].iter().map(|x| Arg::literal(x)).collect();
        let lead = if j == 0 { st.clone() } else { Stdin::None };
        check_command(
            cx,
            &Arg::literal(t.trim_start_matches('@')),
            &args,
            &lead,
            depth + 1,
        )?;
    }
    Ok(())
}

/// forfiles は /c の後ろの文字列を cmd の本文として実行する
pub fn check_forfiles(cx: &mut Ctx, args: &[Arg], depth: u32) -> Verdict {
    let Some(i) = args.iter().position(|a| a.lower() == "/c") else {
        return Ok(());
    };
    match args.get(i + 1).and_then(|a| a.value.as_deref()) {
        Some(b) => check_body(cx, b, depth + 1),
        None => cx.within(Interp::Cmd, |cx| cx.deny(cat::DYN_BODY, "C6", "forfiles")),
    }
}

/// bat・cmd ファイルへ渡す引数は cmd が読み直すため、削除語を含めば拒否する（メタ文字だけでは拒否しない）
pub fn check_bat(cx: &Ctx, args: &[Arg]) -> Verdict {
    for a in args {
        if check_delete_tokens(cx, &a.lower()).is_err() {
            return cx.deny(cat::REINTERPRET, "C7", a.text());
        }
    }
    Ok(())
}
