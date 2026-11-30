use super::*;

pub(super) fn if_command(w: &[Token], c: usize) -> Option<usize> {
    if c + 2 >= w.len() {
        return None;
    }
    if !w[c].quoted
        && matches!(
            w[c].text.to_ascii_lowercase().as_str(),
            "exist" | "defined" | "errorlevel" | "cmdextversion"
        )
    {
        return Some(c + 2);
    }
    let mut comparison = c;
    if w[comparison].equality.is_none() {
        comparison += 1;
        if matches!(
            w[comparison].text.to_ascii_lowercase().as_str(),
            "equ" | "neq" | "lss" | "leq" | "gtr" | "geq"
        ) {
            return (c + 3 < w.len()).then_some(c + 3);
        }
        if w[comparison].equality != Some(0) {
            return None;
        }
    }
    let t = &w[comparison];
    let right = t.equality.unwrap() + 2 < t.text.len() || t.quoted_after_equality;
    let start = comparison + if right { 1 } else { 2 };
    (start < w.len()).then_some(start)
}
/// CMD-R8a: 外側がCMDのとき、子のcmd.exeへ渡る本文Bを元の文字列`source`の`from`から取る。
/// 先頭の空白・タブは読み飛ばし、終わりは外側の読みで引用の外にある最初の`&`・`|`・LF（`<&`・`>&`の`&`は除く）。
/// 語列が空でも（`cmd /c (del x)`の`(`は文境界で語にならない）元の文字列から取れる。
/// 本文の`^`は`cmd_simple_text`が拒否するため、`^`による退避は読まない。
pub(super) fn cmd_body_text(source: &[char], from: usize) -> String {
    let mut out = String::new();
    let (mut quote, mut previous) = (false, '\0');
    for &c in source.get(from..).unwrap_or_default() {
        if out.is_empty() && matches!(c, ' ' | '\t') {
            continue;
        }
        match c {
            '"' => quote = !quote,
            '\n' | '|' if !quote => break,
            '&' if !quote && !matches!(previous, '<' | '>') => break,
            _ => {}
        }
        out.push(c);
        previous = c;
    }
    out
}
/// CMD-R8a: cmd.exeが空白として扱いうる、または字句解析と読みがずれる特殊な空白（U+180Eを含む）。
fn cmd_special_space(c: char) -> bool {
    matches!(
        c,
        '\u{85}'
            | '\u{a0}'
            | '\u{1680}'
            | '\u{180e}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}
/// CMD-R8a・R8b: 入れ子の本文の1つの読み（B・S）が「単純な形」か。
/// どこでも禁止するのは、`^`・`%`・`!`、タブ以外のC0制御文字（CR・LFを含む）、DEL、特殊な空白。
/// 引用の外では、さらに`( ) ; { } |`と、`&`（`<&`・`>&`の直後が数字の`2>&1`形を除く）を禁止する。
/// `track_quotes`が偽なら、全体を引用の外として読む（R8bの値の検査）。検査量は文字数に比例する。
pub(super) fn cmd_simple_text(text: &str, track_quotes: bool) -> bool {
    let (mut quote, mut previous) = (false, '\0');
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if matches!(c, '^' | '%' | '!' | '\u{7f}')
            || (c < ' ' && c != '\t')
            || cmd_special_space(c)
        {
            return false;
        }
        if c == '"' && track_quotes {
            quote = !quote;
        } else if !quote {
            let redirect_digit = c == '&'
                && matches!(previous, '<' | '>')
                && chars.peek().is_some_and(char::is_ascii_digit);
            if matches!(c, '(' | ')' | ';' | '{' | '}' | '|') || (c == '&' && !redirect_digit) {
                return false;
            }
        }
        previous = c;
    }
    true
}
/// CMD-R7: cmd.exeの環境変数展開のうち、引用符を作れる置換（R7a `%名前:…=…%`で`"`を含むもの）と、
/// 実行中のコマンド行を取り込む`%CMDCMDLINE`（R7b）。該当すれば拒否理由の規則IDを返す。
/// 連続する`%`の間を1回ずつ読むため、検査量は文字数に比例する。
pub(super) fn cmd_forbidden_expansion(script: &str) -> Option<&'static str> {
    let bytes = script.as_bytes();
    let mut previous: Option<usize> = None;
    for (at, _) in script.match_indices('%') {
        if bytes
            .get(at + 1..at + 11)
            .is_some_and(|name| name.eq_ignore_ascii_case(b"CMDCMDLINE"))
        {
            return Some("CMD-R7b");
        }
        if let Some(open) = previous {
            let segment = &script[open + 1..at];
            if segment.contains('"')
                && segment.contains('=')
                && segment.find(':').is_some_and(|colon| colon > 0)
            {
                return Some("CMD-R7a");
            }
        }
        previous = Some(at);
    }
    None
}
/// CMD-R8a: `token`の綴り（`text`の先頭`byte_offset`バイト）が`source`の`token.pos`から一字一句そのまま並ぶとき、
/// その直後の`source`内の位置を返す。引用・退避・CRを含み綴りが一致しない語は`None`（位置を確定できない）。
pub(super) fn cmd_source_offset(
    source: &[char],
    token: &Token,
    byte_offset: usize,
) -> Option<usize> {
    let prefix = token.text.get(..byte_offset)?;
    let end = token.pos.checked_add(prefix.chars().count())?;
    let spelled = source.get(token.pos..end)?;
    spelled.iter().copied().eq(prefix.chars()).then_some(end)
}
/// CMD-R3: cmd.exeが展開しうる形（`%`の直後が英数字・`_`・`~`・`*`・`%`の`%名前%`・`%i`・`%1`・`%%i`、または`!`）か。
/// `100%'`・`x%.*`のように`%`の直後が記号なら、cmd.exeは展開せず文字のまま読む。
pub(super) fn cmd_expansion_like(text: &str) -> bool {
    text.contains('!')
        || text.match_indices('%').any(|(at, _)| {
            text[at + 1..].starts_with(|c: char| {
                c.is_ascii_alphanumeric() || matches!(c, '_' | '~' | '*' | '%')
            })
        })
}
/// CMD-R8b: MSYS（Git Bash）・pwshが、`"`を含まない引数1つをWindowsのコマンド行へ入れる形。
/// 空・空白・タブ・改行を含む引数は`"…"`で囲み、末尾の`\`は倍にする（`\"`の組み立ては`"`を含む値を
/// 拒否するため不要）。pwshは空の引数を渡さないので、呼出し側が除く。
pub(super) fn msys_argument(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\r']) {
        return arg.to_owned();
    }
    let trailing = arg.len() - arg.trim_end_matches('\\').len();
    format!("\"{arg}{}\"", "\\".repeat(trailing))
}
/// CMD-R8a・R8b: 粗い規則。本文の読み`text`が、引用の内外を問わず`&`・`|`を含む（ただし`<&`・`>&`の直後が数字の
/// `2>&1`の形は除く）か、`"`の数が奇数なら通さない。引用の解釈（フックとcmd.exeの食い違い）を読まずに文字の有無だけで判定する。
pub(super) fn cmd_coarse_ok(text: &str) -> bool {
    // 対象の文字はすべてASCIIなので、バイト列を1回だけ走査する。
    let bytes = text.as_bytes();
    let mut quotes = 0usize;
    for (at, &b) in bytes.iter().enumerate() {
        match b {
            b'"' => quotes += 1,
            b'|' => return false,
            b'&' => {
                let after_redirect = at > 0 && matches!(bytes[at - 1], b'<' | b'>');
                if !(after_redirect && bytes.get(at + 1).is_some_and(u8::is_ascii_digit)) {
                    return false;
                }
            }
            _ => {}
        }
    }
    quotes.is_multiple_of(2)
}
/// CMD-R9: 語`text`の先頭が`keyword`か。`^`をすべて除き、先頭の`@ , ; =`・U+180Eを除いた最初の語（`/`・`, ; =`・
/// U+180Eで切る。`for/f`のような直結形を含む）を、大文字小文字を区別せず比べる。
fn cmd_keyword_head(text: &str, keywords: &[&str]) -> bool {
    // 文字列を複製せず、`^`を飛ばしながら文字単位で比べる。
    let head = text
        .chars()
        .filter(|&c| c != '^')
        .skip_while(|&c| CMD_NAME_PREFIX.contains(&c) || c == '\u{180E}')
        .take_while(|&c| !CMD_KEYWORD_SEPARATORS.contains(&c));
    keywords.iter().any(|k| chars_eq_keyword(head.clone(), k))
}
/// CMD-R9: キーワードを割る区切り。
const CMD_KEYWORD_SEPARATORS: [char; 5] = [',', ';', '=', '/', '\u{180E}'];
/// 文字列`chars`が`keyword`と（大文字小文字を区別せず）一致するか。
fn chars_eq_keyword(mut chars: impl Iterator<Item = char>, keyword: &str) -> bool {
    keyword
        .chars()
        .all(|k| chars.next().is_some_and(|c| c.eq_ignore_ascii_case(&k)))
        && chars.next().is_none()
}
/// `haystack`に、ASCIIの大文字小文字を区別せず`needle`が含まれるか。
fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}
/// CMD-R9: 語`text`を`^`を除いて`, ; = /`・U+180Eで割った部分のどれかが`keyword`か（大文字小文字は区別しない）。
/// 前の語に区切りで直結した形（`1==1,for`・`do,for`・`else=for`）も見つける。
/// `^`を含まない語は、`keyword`を含まなければ割らずに抜ける（`^`は割る区切りでないので、除いても一致は変わらない）。
pub(super) fn cmd_keyword_part(text: &str, keyword: &str) -> bool {
    if !text.contains('^') && !contains_ignore_case(text, keyword) {
        return false;
    }
    text.split(CMD_KEYWORD_SEPARATORS).any(|part| {
        chars_eq_keyword(
            part.chars().filter(|&c| c != '^').skip_while(|&c| c == '@'),
            keyword,
        )
    })
}
/// CMD-R9: 語`text`に、`^`を除いた`/f`（`f`は大文字小文字を区別しない）があるか。`/f`は、cmd.exeが`for`の
/// スイッチとして読める位置だけを数える。直前が名前の一部（ASCIIの英数字・`_`・`.`・`-`）でない位置、
/// 語の先頭か区切り（`, ; =`・U+180E）の直後、または`for`に直結した位置（`for/f`）である。
/// `/tmp/f`のような経路の末尾は数えない。
/// 引用を含む語（`quoted`）は、字句解析が引用符を落とすため`"x"/f`の直前が分からない。そこで`/f`をすべて数える。
fn cmd_has_slash_f(text: &str, quoted: bool) -> bool {
    // 直前の区切りからの文字数（先頭の`@`は数えない）と、その文字列が`for`の先頭部分に一致し続けているか。
    let (mut since, mut is_for) = (0usize, true);
    let mut previous: Option<char> = None;
    let mut chars = text.chars().filter(|&c| c != '^').peekable();
    while let Some(c) = chars.next() {
        // `/`の直前が経路・名前の一部（ASCIIの英数字・`_`・`.`・`-`）でなければ、`"x"/f`・`)/f`・`'/f`も数える。
        let after_name = previous.is_some_and(|p| p.is_ascii_alphanumeric() || matches!(p, '_' | '.' | '-'));
        previous = Some(c);
        if c == '/'
            && chars.peek().is_some_and(|f| f.eq_ignore_ascii_case(&'f'))
            && (quoted || !after_name || since == 0 || (is_for && since == 3))
        {
            return true;
        }
        if CMD_KEYWORD_SEPARATORS.contains(&c) && c != '/' {
            (since, is_for) = (0, true);
        } else if !(c == '@' && since == 0) {
            is_for = is_for && "for".chars().nth(since).is_some_and(|k| k.eq_ignore_ascii_case(&c));
            since += 1;
        }
    }
    false
}
/// CMD-R9: 集めた語列`words`が、`if`・`for`の1語だけか。
/// `;`は直後の語をこの文へつなぐため、文の境界として扱わない判定に使う。
pub(super) fn cmd_keyword_only(words: &[Token]) -> bool {
    // 先頭が`if`・`for`・`call`で、残りが区切りだけの語（`call ,;^x`の`,`）なら、`;`で文を切らない。
    matches!(words, [t, rest @ ..] if !t.quoted
        && cmd_keyword_head(&t.text, &["if", "for", "call"])
        && rest.iter().all(|r| !r.quoted && r.text.trim_start_matches(super::names::CMD_NAME_PREFIX).is_empty()))
}
/// CMD-R9: `for /f`のコマンド集合を、文字の有無だけで判定する粗い規則の状態。文（語列）ごとに`rejects`へ渡す。
/// 文・区切り（`;`・`(`など）・順序と関係なく、入力全体（`lexed_statements`の1回分。改行でも戻さない）で次の3つが
/// そろったら拒否する。`in`・`do`は追跡しない（`delims=do`のような値と区別できないため）。
/// - `for`（`^`を除いた語を区切りで割った部分のどれか）
/// - `/f`（`^`を除いた語に。大文字小文字は区別しない）
/// - `'`か`` ` ``（どこかの語に）
#[derive(Default)]
pub(super) struct ForSet {
    /// `for`を見た。
    for_seen: bool,
    /// `/f`を見た。
    slash_f_seen: bool,
    /// `'`か`` ` ``を見た。
    quote_seen: bool,
}
impl ForSet {
    /// 文`words`を足し、3つがそろったら`true`（拒否）。印が立った項目は、以降の語で調べ直さない
    /// （1語につき各項目を最大1回走査する）。`for`・`/`・引用符を含まない語は、割らずに抜ける。
    pub(super) fn rejects(&mut self, words: &[Token]) -> bool {
        for t in words {
            let text = t.text.as_str();
            self.for_seen = self.for_seen || cmd_keyword_part(text, "for");
            self.slash_f_seen =
                self.slash_f_seen || (text.contains('/') && cmd_has_slash_f(text, t.quoted));
            self.quote_seen = self.quote_seen || text.contains(['\'', '`']);
        }
        self.for_seen && self.slash_f_seen && self.quote_seen
    }
}
/// CMD-R8b: 外側がPOSIX・PowerShellのとき、子のcmd.exeへ渡す値1つが「単純な値」か。値は静的（POSIXの動的な語・
/// ブレース展開、PowerShellの変数・splat・`--%`・退避を含まない）で、`"`を含まず、禁止文字（`cmd_simple_text`）を
/// 引用の外として当てても通ること。
pub(super) fn cmd_simple_value(word: &Token, powershell: bool) -> bool {
    let text = word.text.as_str();
    let dynamic = if powershell {
        // `@`は語頭のsplat（`@名前`）・`@(`・`@{`だけを動的とみなす。`a@b`は通常の文字。
        word.dynamic
            || word.escaped
            || text.contains('$')
            || (text.starts_with('@') && text.len() > 1)
            || text == "--%"
    } else {
        word.dynamic || word.brace
    };
    !dynamic && !text.contains('"') && cmd_simple_text(text, false)
}
pub(super) fn quote_token(t: &Token, cmd: bool) -> String {
    fn q(v: &str) -> String {
        format!("\"{}\"", v.replace('"', "\"\""))
    }
    if cmd && t.quoted {
        if let Some(eq) = t.equality {
            let left = &t.text[..eq];
            let right = &t.text[eq + 2..];
            return format!(
                "{}=={}",
                if !left.is_empty() || t.quote_start == Some(0) {
                    q(left)
                } else {
                    String::new()
                },
                if !right.is_empty() || t.quoted_after_equality {
                    q(right)
                } else {
                    String::new()
                }
            );
        }
    }
    if t.quoted { q(&t.text) } else { t.text.clone() }
}
pub(super) fn append(t: &mut Token, c: char, previous_equal: &mut bool) {
    if c == '=' {
        if *previous_equal && t.equality.is_none() {
            t.equality = Some(t.text.len() - 1);
        }
        *previous_equal = true;
    } else {
        *previous_equal = false;
    }
    t.text.push(c);
}
pub(super) fn flush(t: &mut Token, out: &mut Vec<Token>) {
    if !t.text.is_empty() || t.quoted {
        out.push(std::mem::replace(t, Token::new("")));
    }
}
pub(super) fn boundary(out: &mut Vec<Token>) {
    let mut t = Token::new("");
    t.boundary = true;
    out.push(t);
}
/// PowerShell strict検査で、`s[i]`の単独の`.`がdot-sourcingではなく、前のコマンドへ渡す
/// 引数（カレントディレクトリ）かを判定する。`rg -n x .`・`Get-ChildItem -Path .`・
/// `git grep x -- .`のような形を拒否しないために使う。
///
/// dot-sourcingはコマンド位置（文頭・`;`・`|`・`&`・`{`・`(`・`=`の直後や、
/// パイプラインを取るキーワードの直後）でだけ働く。そこで、同じ行で直前に
/// 空白以外の文字があり、それが通常の語の末尾として使われる文字で、かつ直前の語が
/// 文境界やキーワードでない場合だけ引数とみなす。`.(`は動的なdot-sourcingになりうるため、
/// 後続が空白の場合に限る。判定できない形は従来どおり拒否側に倒す。
pub(super) fn powershell_dot_argument(s: &[char], i: usize, out: &[Token]) -> bool {
    if s.get(i + 1).is_none_or(|c| !c.is_whitespace()) {
        return false;
    }
    // 改行・行継続は文の区切りを曖昧にするので、同じ行の空白とタブだけを読み飛ばす。
    let mut j = i;
    while j > 0 && matches!(s[j - 1], ' ' | '\t') {
        j -= 1;
    }
    if j == 0 || j == i {
        return false;
    }
    let previous = s[j - 1];
    if !(previous.is_alphanumeric()
        || matches!(
            previous,
            '\'' | '"' | '-' | '_' | '.' | '/' | '\\' | ':' | '*'
        ))
    {
        return false;
    }
    let Some(last) = out.last() else {
        return false;
    };
    if last.boundary || last.dynamic || last.subexpression {
        return false;
    }
    // パイプラインや文を後ろに取るキーワードの直後はコマンド位置になる。
    const KEYWORDS: &[&str] = &[
        "return",
        "throw",
        "exit",
        "in",
        "else",
        "elseif",
        "if",
        "do",
        "try",
        "catch",
        "finally",
        "begin",
        "process",
        "end",
        "param",
        "trap",
        "switch",
        "while",
        "until",
        "foreach",
        "for",
        "data",
        "dynamicparam",
        "filter",
        "function",
        "break",
        "continue",
        "class",
        "enum",
        "using",
        "workflow",
        "parallel",
        "sequence",
        "inlinescript",
    ];
    if !last.quoted && KEYWORDS.iter().any(|k| last.text.eq_ignore_ascii_case(k)) {
        return false;
    }
    true
}
/// 非strictのPowerShell規則で、引用符の種類（単一は`'`、二重は`"`）を返す。PowerShellはスマート引用符
/// （U+2018〜U+201Bを単一、U+201C〜U+201Eを二重）をASCIIの引用符と同じ種類として扱う。
pub(super) fn powershell_quote_kind(c: char) -> Option<char> {
    match c {
        '\'' | '\u{2018}'..='\u{201b}' => Some('\''),
        '"' | '\u{201c}'..='\u{201e}' => Some('"'),
        _ => None,
    }
}
