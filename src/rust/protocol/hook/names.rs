use super::*;

pub(super) fn leaf(value: &str) -> String {
    raw_leaf(value).to_ascii_lowercase()
}
fn raw_leaf(value: &str) -> &str {
    let name = value.rsplit(['/', '\\']).next().unwrap_or(value);
    if name.to_ascii_lowercase().ends_with(".exe") {
        &name[..name.len() - 4]
    } else {
        name
    }
}
pub(super) fn shell(name: &str) -> Option<Mode> {
    match name {
        "pwsh" | "powershell" => Some(Mode::PowerShell),
        "cmd" => Some(Mode::Cmd),
        "sh" | "bash" | "zsh" if !cfg!(windows) => Some(Mode::Posix),
        _ => None,
    }
}
pub(super) fn wrapper(name: &str) -> bool {
    matches!(name, "cmd" | "bash" | "sh" | "zsh" | "pwsh" | "powershell")
}
pub(super) fn option(value: &str) -> String {
    let name = value.trim_start_matches(['-', '/', '\u{2013}', '\u{2014}', '\u{2015}']);
    if name.len() == value.len() {
        String::new()
    } else {
        name.to_ascii_lowercase()
    }
}
pub(super) fn encoded(v: &str) -> bool {
    let n = option(v);
    !n.is_empty() && (n == "ec" || "encodedcommand".starts_with(&n))
}
pub(super) fn file_option(v: &str) -> bool {
    let n = option(v);
    !n.is_empty() && "file".starts_with(&n)
}
pub(super) fn command_option(v: &str) -> bool {
    let n = option(v);
    !n.is_empty() && ("command".starts_with(&n) || matches!(n.as_str(), "cwa" | "commandwithargs"))
}
/// cmd.exe の起動switchを解析した結果。
#[derive(Debug, PartialEq, Eq)]
pub(super) enum CmdSwitches {
    /// 本文switch（/C・/K・/R）を見つけた。`token`はそのswitchを含む語の位置、
    /// `attached`はswitch文字の直後に直結した本文（例: `/cdel x`の`del x`）。
    Body { token: usize, attached: String },
    /// 本文switchがない（対話起動や`/?`）。実行される本文が無いため検査対象もない。
    NoBody,
    /// 解釈できないswitchや、本文switchより前の未知の引数。安全側に拒否する。
    Unknown(String),
}
/// cmd.exe のswitch列を左から解析し、本文の開始位置を返す。
///
/// cmd.exe は `/` の後の1文字でswitchを判定し、`/d/c`のような連結や`/cdel`のような直結本文も受け付ける。
/// MSYS/Git Bash ではパス変換を避けるため`//c`のように`/`を重ねるので、先頭の`/`の連続は1つと同等に扱う。
/// 大文字小文字は区別しない。既知の非本文switchだけを読み飛ばし、未知のswitchは途中に本文switchが
/// 隠れている可能性があるため`Unknown`として呼出し元で拒否させる。PowerShell の`-c`系とは別関数で扱う。
pub(super) fn cmd_switches(words: &[Token], start: usize) -> CmdSwitches {
    // 本文switchより前に現れた`/`で始まらない語。後ろに本文switchが続いた時点で拒否理由にする。
    let mut stray: Option<&str> = None;
    for (index, word) in words.iter().enumerate().skip(start) {
        let text = word.text.as_str();
        if !text.starts_with('/') {
            // 旧実装はcmdでも`-c`・`-lc`・`-Command`を本文switchとして検査していたため、
            // 検知範囲を狭めないよう互換として本文扱いを維持する。
            if matches!(text, "-c" | "-lc" | "-Command" | "-command") {
                return match stray {
                    Some(s) => CmdSwitches::Unknown(s.to_owned()),
                    None => CmdSwitches::Body {
                        token: index,
                        attached: String::new(),
                    },
                };
            }
            // cmd.exe はコマンドライン全体から`/C`・`/K`を探すため、`x/c del …`や`,/c del …`のように
            // 語の途中にある`/`以降も本文switchになり得る。途中の`/`を含む語は解釈を推測せず拒否する。
            if text.contains('/') {
                return CmdSwitches::Unknown(text.to_owned());
            }
            stray.get_or_insert(text);
            continue;
        }
        let mut rest = text;
        let mut first = true;
        loop {
            rest = rest.trim_start_matches('/');
            if rest.is_empty() {
                // `/`だけの語は意味を確定できない。連結の末尾の`/`は無害として扱う。
                if first {
                    return CmdSwitches::Unknown(text.to_owned());
                }
                break;
            }
            first = false;
            let mut chars = rest.chars();
            let letter = chars.next().map(|c| c.to_ascii_lowercase());
            rest = chars.as_str();
            match letter {
                Some('c' | 'k' | 'r') => {
                    return match stray {
                        Some(s) => CmdSwitches::Unknown(s.to_owned()),
                        None => CmdSwitches::Body {
                            token: index,
                            attached: rest.to_owned(),
                        },
                    };
                }
                Some('?') => return CmdSwitches::NoBody,
                Some('d' | 'q' | 's' | 'a' | 'u' | 'x' | 'y') => {}
                Some(kind @ ('e' | 'v' | 'f' | 't')) => {
                    if let Some(value) = rest.strip_prefix(':') {
                        let end = value.find('/').unwrap_or(value.len());
                        let (argument, tail) = value.split_at(end);
                        let valid = if kind == 't' {
                            // 色指定は1〜2桁の16進数。
                            (1..=2).contains(&argument.len())
                                && argument.chars().all(|c| c.is_ascii_hexdigit())
                        } else {
                            argument.eq_ignore_ascii_case("on")
                                || argument.eq_ignore_ascii_case("off")
                        };
                        if !valid {
                            return CmdSwitches::Unknown(text.to_owned());
                        }
                        rest = tail;
                    } else if kind == 't' {
                        return CmdSwitches::Unknown(text.to_owned());
                    }
                }
                _ => return CmdSwitches::Unknown(text.to_owned()),
            }
            // 非本文switchの直後は語の終わりか次の`/`だけを許す（`/dq`などは解釈を推測しない）。
            if !rest.is_empty() && !rest.starts_with('/') {
                return CmdSwitches::Unknown(text.to_owned());
            }
        }
    }
    CmdSwitches::NoBody
}
/// CMD規則での実行名の先頭から落とす文字。
///
/// cmd.exe は `,` `;` `=` を空白と同じ区切りとして読み飛ばすため、`,del x`や`=del x`も`del x`として
/// 実行される。`@`（echo抑制）と同じく、実行名の判定前に落とす。実行名の位置だけに適用し、
/// `set X=1`や`if a==b`のような引数側の`=`には触れない。
pub(super) const CMD_NAME_PREFIX: [char; 4] = ['@', ',', ';', '='];
/// CMD規則で、実行名が`cmd`/`cmd.exe`のまま直後に区切り文字や`/`が直結した語を分解する。
///
/// cmd.exe は実行名を最初の `/` `,` `;` `=` で打ち切るため、`cmd/c del x`・`cmd.exe/c del x`・
/// `cmd,/c del x`・`cmd=/c del x` はいずれも`cmd`＋`/c del x`として実行される。
/// 一方、`leaf()`は`/`で語を切って`c`と判定してしまい、wrapper本文が素通りしていた。
/// `C:/Windows/System32/cmd.exe/c`のように`/`区切りの経路が前置される形も受けるため、
/// パス区切り（`/` `\`）で更新する語頭から区切り文字までを区間として照合する（1回の走査で線形）。
/// 区間が`cmd`・`cmd.exe`なら、その区切り文字以降（区切りを含む）を返す。該当なしは`None`。
pub(super) fn cmd_glued_tail(text: &str, explicit: bool) -> Option<&str> {
    let mut segment_start = 0;
    for (position, c) in text.char_indices() {
        if matches!(c, '/' | ',' | ';' | '=') {
            let segment = &text[segment_start..position];
            // 区間が`cmd`の場合だけ`=`の打切り条件を確かめる。先に区間を比べることで、
            // `x=,=,=,…`のような語でも`=`ごとの前方走査が起きず、全体が線形に保たれる。
            if (segment.eq_ignore_ascii_case("cmd") || segment.eq_ignore_ascii_case("cmd.exe"))
                && cmd_cut_at(text, position, explicit)
            {
                return Some(&text[position..]);
            }
        }
        if matches!(c, '/' | '\\') {
            segment_start = position + c.len_utf8();
        }
    }
    None
}
/// 実行名の判定結果。`glued`はCMD規則で`cmd`の直後に直結していた残り（区切り文字を含む）。
pub(super) struct ExecName<'a> {
    pub(super) name: String,
    /// 拒否理由に表示する実行名（先頭記号を落とし、`.exe`を除いた元の大小文字の名前）。
    pub(super) shown: &'a str,
    pub(super) glued: Option<&'a str>,
}
/// 実行名の位置で削除命令とみなす名前（POSIX以外の規則）。`Inspector::command`の判定と同じ集合。
pub(super) fn non_posix_delete_name(name: &str) -> bool {
    matches!(
        name,
        "remove-item"
            | "ri"
            | "rm"
            | "rmdir"
            | "rd"
            | "del"
            | "erase"
            | "remove-itemproperty"
            | "rp"
    )
}
/// CMD規則で、最初の`/` `,` `;` `=`より前の部分（`head`）が「単純名」かどうか。
///
/// cmd.exe は`\`や`:`を含まず`.`で始まらない単純名の実行名を、最初の`/` `,` `;` `=`で打ち切る
/// （`rd/s/q x`は`rd /s/q x`、`del,x`は`del x`）。`C:/tools/del/x`（headが`C:`）・`./del`（headが`.`）・
/// `/c/bin/del`（headが空）のような経路形式では`/`が経路区切りとして読まれ得るため、
/// 呼出し側は従来どおり`leaf()`（最後の区切り以降）で判定する。
fn cmd_simple_name(head: &str) -> bool {
    !head.is_empty() && !head.contains(['\\', ':']) && !head.starts_with('.')
}
/// CMD規則で、`text`の`position`にある区切り文字で実行名を打ち切るか。
///
/// `/` `,` `;`は常に打ち切る。`=`はshellがcmdと明示された場合（`explicit`）だけ無条件に打ち切る。
/// shell不明でCMD規則を候補として当てる場合、`rm=1`・`ri=0`・`rp=$(...)`のようなPOSIX代入を
/// 削除命令と誤認しないよう、`=`（続く`, ; =`を含む）の直後が`/`のとき（`rd=/s x`）に限って打ち切る。
fn cmd_cut_at(text: &str, position: usize, explicit: bool) -> bool {
    if explicit || !text[position..].starts_with('=') {
        return true;
    }
    text[position..]
        .trim_start_matches([',', ';', '='])
        .starts_with('/')
}
/// CMD-R2: 実行名の先頭の英字列がこの内部コマンドで、直後が`CMD_NAME_DELIMITERS`なら、cmd.exeはその内部コマンドとして実行する。
const CMD_INTERNAL_NAMES: [&str; 6] = ["del", "erase", "rd", "rmdir", "start", "call"];
/// CMD-R2: 内部コマンド名を打ち切る区切り。D外（`" ' ` ) ~ @ # $ - _ { } ! & 数字`）では切らない。
/// `if`・`for`には適用しない（`if/i`・`for/l`はcmd.exeが認識しない実測）。
const CMD_NAME_DELIMITERS: [char; 13] = [
    ' ', '\t', '/', ',', ';', '=', '.', ':', '\\', '+', '[', ']', '(',
];
/// CMD-R2: 実行名の位置の語（先頭の`@ , ; =`は落とし済み）の先頭が内部コマンド名＋区切りなら、その名前（小文字）と
/// 名前のbyte数を返す。`=`は`cmd_cut_at`に従い、shell不明時はPOSIXの代入（`rd=1`）として扱う。
pub(super) fn cmd_internal_name(text: &str, explicit: bool) -> Option<(&'static str, usize)> {
    let len = text
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(text.len());
    let name = CMD_INTERNAL_NAMES
        .iter()
        .find(|name| text[..len].eq_ignore_ascii_case(name))?;
    (text[len..].starts_with(CMD_NAME_DELIMITERS) && cmd_cut_at(text, len, explicit))
        .then_some((*name, len))
}
/// CMD-R3: 実行名の位置の語が動的に決まる名前か。名前部分（最後の`\`・`/`より後）に、直後に文字が続く`%`
/// （`%COMSPEC%`・`%i`）か、`!…!`（遅延展開）があれば真。単独・末尾の`%`（PowerShellの`% {`・`100%`）と
/// 単独の`!`・`!!`は通す。パス部分の`%`（`%COMSPEC%\cmd.exe`）は名前が静的なので対象外。
/// 適用は`inspector/command.rs`の`cmd_dynamic_exec`（`cmd_exec_position`の後）で行う。
pub(super) fn cmd_dynamic_name(text: &str) -> bool {
    let bare = text.trim_start_matches(CMD_NAME_PREFIX);
    let name = bare.rsplit(['\\', '/']).next().unwrap_or(bare);
    if name
        .char_indices()
        .any(|(i, c)| c == '%' && i + 1 < name.len())
    {
        return true;
    }
    let mut bangs = name.match_indices('!');
    bangs.next().is_some() && bangs.next().is_some() && name != "!!"
}
/// CMD-R3: 語全体のどこかに`%名前:`の修飾（`%COMSPEC:\=\%`・`%OS:~0,1%`）があるか。
/// `%`の直後が英数字・`_`の名前で、その直後が`:`なら真。`50%:`・`%:`・`%%`は通す。
/// 適用は`inspector/command.rs`の`cmd_dynamic_exec`で行う。
pub(super) fn cmd_percent_qualified(text: &str) -> bool {
    text.match_indices('%').any(|(i, _)| {
        let rest = &text[i + 1..];
        let len = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        len > 0 && rest[len..].starts_with(':')
    })
}
/// CMD規則で実行名の位置に置かれ、直結した残りを次の実行名として扱う語。
/// `call,del x`・`call=del x`・`for … do,del %i`・`… else,del x`はcmd.exeでいずれも`del`を実行する。
pub(super) fn cmd_prefix_word(name: &str) -> bool {
    matches!(name, "call" | "do" | "else")
}
/// CMD規則で、実行名の位置の語（`text`）がcmd.exeの内部コマンド`start`か。該当すれば`start`の直後に
/// 直結した残り（区切り文字を含む。直結がなければ空）を返す。経路形式（`C:\x\start`）・`start.exe`は対象外。
/// `=`の打切りは`exec_name_in`と同じ`cmd_cut_at`に従う（shell不明時の`start=1`はPOSIXの代入として扱う）。
pub(super) fn cmd_start_tail(text: &str, explicit: bool) -> Option<&str> {
    let bare = text.trim_start_matches(CMD_NAME_PREFIX);
    let tail = bare.get(5..)?;
    (bare[..5].eq_ignore_ascii_case("start")
        && (tail.is_empty()
            // CMD-R2: 直後が区切り集合なら`start`（`start.exe`・`start:`・`start\`も内部のstartになる）。
            || (tail.starts_with(CMD_NAME_DELIMITERS) && cmd_cut_at(tail, 0, explicit))))
    .then_some(tail)
}
/// 実行名の位置の語（`word`。`text`は語全体か、制御語に直結した残り）がcmd.exeの`start`か。
/// `start`と直後の区切りが引用の外にある場合だけ`start`として扱い、`start"t" x`・`"start" x`・`st"art" x`は
/// 従来どおり`start`としない（制御語に直結した残りは、従来どおり引用の位置を問わない）。
/// `start^ del x`は退避した空白・`"`が`start`の直後に並ぶ（語としては区切りがない）が、cmd.exeは`start`として
/// 読むため、`start`として認識して`^`を含む文の拒否へ回す。
pub(super) fn cmd_start_word(word: &Token, text: &str, whole: bool, explicit: bool) -> bool {
    let bare = text.trim_start_matches(CMD_NAME_PREFIX);
    let escaped = word.escaped
        && bare
            .get(..5)
            .is_some_and(|h| h.eq_ignore_ascii_case("start"))
        && bare[5..].starts_with(|c: char| c == '"' || c.is_whitespace());
    if cmd_start_tail(text, explicit).is_none() && !escaped {
        return false;
    }
    let Some(quote) = word.quote_start else {
        return true;
    };
    // 語の先頭から、`start`の直後の区切りの次までのbyte数（語は`text`を末尾に持つ）。
    let head_end = word.text.len() - bare.len() + 6;
    quote >= head_end || !whole
}
/// `start`の本当の文を取り直した結果。
pub(super) struct CmdStartStatement {
    /// 文の語数（`start`を含む。引用の外の空白・タブで区切る）。
    pub(super) words: usize,
    /// 実行名になる語の位置（`start`が0）。`None`は実行するコマンドがない
    /// （`start`だけ・`start "title"`は新しいcmd.exeを開くだけ）。
    pub(super) command: Option<usize>,
    /// 実行名の語の先頭の位置（`source`内の文字単位）。`command`が`None`のときは`None`。
    pub(super) command_start: Option<usize>,
    /// 文の終わり（`&`・`|`・改行の位置か`source`の長さ）。
    pub(super) end: usize,
}
/// 引用の外で、`start`の文に置けない文字。cmd.exeの区切り・退避・展開・リダイレクト・括弧である。
const CMD_START_FORBIDDEN: [char; 12] =
    ['^', '%', '!', ',', ';', '=', '(', ')', '{', '}', '<', '>'];
/// 語の引用の外に、語頭以外の`/`があるか。cmd.exeは`start`のswitchを読むとき、語の途中の`/`でも区切る
/// （`/dX/d`は`/dX`と`/d`、`/min/d`は`/min`と`/d`）が、フックの語は区切らないため、読みを確定できない。
/// 引用の中の`/`は区切られない（`/D "C:/w"`）。
fn slash_inside_word(word: &str) -> bool {
    let mut quote = false;
    for (index, c) in word.char_indices() {
        match c {
            '"' => quote = !quote,
            '/' if !quote && index > 0 => return true,
            _ => {}
        }
    }
    false
}
/// 語が引用で始まるなら、`"…"`の1語だけでできているか。
fn fully_quoted(word: &str) -> bool {
    word.len() >= 2
        && word.starts_with('"')
        && word.ends_with('"')
        && word.matches('"').count() == 2
}
/// `source`の`pos`にある`start`の本当の文を、引用の外にある次の`&`・`|`・改行（または末尾）まで取り直し、
/// 許可リストの形に当てはまる場合だけ語に分けて解析する。当てはまらなければ、検知した断片を返す。
///
/// フックの字句解析は`;` `(` `)` `{` `}`でも文を切るが、cmd.exeは切らないため、語列に頼らずに元の文字列を読む。
/// 許可リスト: 引用の外に`^ % ! , ; = ( ) { } < >`・空白とタブ以外の空白・制御文字がない。引用の中は`% ! ^`がない。
/// 引用は閉じている。`start`の直後は文末・空白・タブ・`/`だけ。switchは既知のものだけ。
/// タイトル・実行名・switchは、引用が語の途中にない（`"…"`の1語か、引用を含まない語）。
/// 実行名より前の語（switch・値・タイトル）は、引用の外に語頭以外の`/`がない（cmd.exeは語の途中の`/`でも区切る）。
/// switchの値の語が引用の外の`/`で始まる形は拒否する（cmd.exeは値を空として次のswitchに読む）。
/// 文の範囲内とその終端に単独のCR（直後がLFでない`\r`）があれば、引用の内外とも拒否する（cmd.exeは取り除く）。
/// 実行名が引用で始まる場合の外した形の検査は、呼び出し側（`cmd_start_skip`）が`command_start`・`end`で行う。
pub(super) fn cmd_start_statement(
    source: &[char],
    pos: usize,
) -> std::result::Result<CmdStartStatement, String> {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut quote = false;
    // 各語の先頭の位置（`source`内）。`words`と同じ順に並ぶ。
    let mut starts: Vec<usize> = Vec::new();
    let mut end = source.len();
    let chars = source.get(pos..).unwrap_or_default().iter().enumerate();
    for (n, &c) in chars {
        if quote {
            if matches!(c, '%' | '!' | '^' | '\n' | '\r') {
                return Err(c.to_string());
            }
            quote = c != '"';
            word.push(c);
            continue;
        }
        match c {
            '&' | '|' | '\n' => {
                end = pos + n;
                break;
            }
            '\r' => {
                // 直後がLFのCRLFだけを改行とする。単独のCRはcmd.exeが取り除くため、語の切れ目を確定できない。
                if source.get(pos + n + 1) != Some(&'\n') {
                    return Err(c.to_string());
                }
                end = pos + n;
                break;
            }
            ' ' | '\t' => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            '"' => {
                if word.is_empty() {
                    starts.push(pos + n);
                }
                quote = true;
                word.push(c);
            }
            c if CMD_START_FORBIDDEN.contains(&c) || c.is_whitespace() || c.is_control() => {
                return Err(c.to_string());
            }
            c => {
                if word.is_empty() {
                    starts.push(pos + n);
                }
                word.push(c);
            }
        }
    }
    if quote {
        return Err("\"".to_owned());
    }
    if !word.is_empty() {
        words.push(word);
    }
    // 先頭の語は`start`（直前の`@`・`for /f`の`'`・`` ` ``は読み飛ばす）。直後は文末か`/`（switchの直結）だけ。
    let head = words
        .first()
        .map(|w| w.trim_start_matches(['@', '\'', '`']));
    let Some(attached) = head
        .and_then(|h| {
            h.get(..5)
                .filter(|s| s.eq_ignore_ascii_case("start"))
                .map(|_| &h[5..])
        })
        .filter(|rest| rest.is_empty() || rest.starts_with('/'))
    else {
        return Err(head.unwrap_or_default().to_owned());
    };
    let mut items: Vec<(usize, &str)> = Vec::new();
    if !attached.is_empty() {
        items.push((0, attached));
    }
    items.extend(
        words
            .iter()
            .enumerate()
            .skip(1)
            .map(|(k, w)| (k, w.as_str())),
    );
    let mut title = false;
    let mut value_pending = None;
    for &(k, item) in &items {
        if let Some(switch) = value_pending.take() {
            // switchの値（`/D <path>`）。引用が語の途中にあれば値の終わりを確定できない。
            // 引用の外の語頭以外の`/`は、cmd.exeが値の途中でswitchとして区切る（`/D X/d`）。
            // 引用されていない`/`始まりの語は、cmd.exeが値を空として次のswitchに読む（`/D /D . del x`）。
            if (item.contains('"') && !fully_quoted(item))
                || slash_inside_word(item)
                || item.starts_with('/')
            {
                return Err(format!("{switch} {item}"));
            }
            continue;
        }
        if !item.starts_with('"') && item.starts_with('/') {
            // `/D"C:\a b"`のように引用が直結した値は読まない。語の途中の`/`（`/min/d`・`/dX/d`）も読まない。
            match cmd_start_switch(item) {
                Some(_) if slash_inside_word(item) => return Err(item.to_owned()),
                Some(takes_value) if !item.contains('"') => {
                    value_pending = takes_value.then_some(item);
                }
                _ => return Err(item.to_owned()),
            }
            continue;
        }
        if item.contains('"') && !fully_quoted(item) {
            return Err(item.to_owned());
        }
        if !title && item.starts_with('"') {
            // タイトル直後の`/`（`"t"/d`）も、cmd.exeはswitchとして区切る。
            if slash_inside_word(item) {
                return Err(item.to_owned());
            }
            title = true;
            continue;
        }
        return Ok(CmdStartStatement {
            words: words.len(),
            command: Some(k),
            command_start: starts.get(k).copied(),
            end,
        });
    }
    // 値を欠いた値付きswitch（`start /d`）は、読み飛ばし方を確定できない。
    if let Some(switch) = value_pending {
        return Err(switch.to_owned());
    }
    Ok(CmdStartStatement {
        words: words.len(),
        command: None,
        command_start: None,
        end,
    })
}
/// `start`のswitch（`start /?`の一覧）。値を次の語に取るものは`Some(true)`、取らないものは`Some(false)`。
/// `/D<path>`のように値が直結した`/D`も受ける。
fn cmd_start_switch(text: &str) -> Option<bool> {
    let lower = text.to_ascii_lowercase();
    match lower.as_str() {
        "/b" | "/i" | "/min" | "/max" | "/separate" | "/shared" | "/low" | "/normal" | "/high"
        | "/realtime" | "/abovenormal" | "/belownormal" | "/wait" | "/?" => Some(false),
        "/d" | "/node" | "/affinity" | "/machine" => Some(true),
        _ if lower.starts_with("/d") => Some(false),
        _ => None,
    }
}
/// 1語の中で区切りにより直結した制御語（`do,do,call,del`等）を順に剥がす回数の上限。
/// 実用の命令では数個で足りる。超えた入力は検査せず拒否し、計算量を入力長に対して線形に保つ。
pub(super) const CMD_GLUED_PREFIX_LIMIT: usize = 32;
/// 語の実行名を求める。CMD規則だけ、先頭の`@ , ; =`を落とし、`cmd`直結の残りを分離する。
/// 単純名が最初の`/ , ; =`で切れて削除命令・`reg`・`call`・`do`・`else`になる場合は、
/// その名前と残り（区切りを含む）を返す。
/// POSIX・PowerShell規則では従来どおり先頭の`@`だけを落として`leaf()`で判定する。
/// shellがcmdと明示された前提で判定する。shell不明の候補判定は`exec_name_in`で`explicit=false`を渡す。
#[cfg(test)]
pub(super) fn exec_name(text: &str, mode: Option<Mode>) -> ExecName<'_> {
    exec_name_in(text, mode, true)
}
/// `exec_name`の本体。`explicit`はCMD規則がshellの明示によるものか（`cmd_cut_at`参照）。
pub(super) fn exec_name_in(text: &str, mode: Option<Mode>, explicit: bool) -> ExecName<'_> {
    if mode == Some(Mode::Cmd) {
        let trimmed = text.trim_start_matches(CMD_NAME_PREFIX);
        if let Some(glued) = cmd_glued_tail(trimmed, explicit) {
            return ExecName {
                name: "cmd".into(),
                shown: raw_leaf(&trimmed[..trimmed.len() - glued.len()]),
                glued: Some(glued),
            };
        }
        // CMD-R2: 内部コマンド名＋区切り（`del.`・`rd[`・`call:`等）は、区切りの前の名前で判定する。
        if let Some((name, len)) = cmd_internal_name(trimmed, explicit) {
            return ExecName {
                name: name.into(),
                shown: &trimmed[..len],
                glued: Some(&trimmed[len..]),
            };
        }
        // 単純名かどうかは区切りより前の部分で判断する。`del,"C:\x"`の`C:\x`は引数側なので経路扱いしない。
        // 最初の区切りで判断する。打ち切らない`=`（shell不明時のPOSIX代入）に当たった場合は切らない。
        if let Some(cut) = trimmed.find(['/', ',', ';', '='])
            && cmd_cut_at(trimmed, cut, explicit)
            && cmd_simple_name(&trimmed[..cut])
        {
            let head = &trimmed[..cut];
            let name = leaf(head);
            // 削除命令・`reg`・後続を実行名とする語だけを切った名前で判定する。その他の名前は
            // 従来の`leaf()`判定を保ち、`foo/rm x`のような既存の拒否を緩めない。
            // CMD-R2: `if`・`for`は直結した`, ; =`で切れる（`if,1==1 del x`・`for;/f`）。`/`では切れない（`if/i`・`for/l`）。
            let control_cut = matches!(name.as_str(), "if" | "for") && !trimmed[cut..].starts_with('/');
            if non_posix_delete_name(&name)
                || name == "reg"
                || cmd_prefix_word(&name)
                || control_cut
            {
                return ExecName {
                    name,
                    shown: raw_leaf(head),
                    glued: Some(&trimmed[cut..]),
                };
            }
        }
        return ExecName {
            name: leaf(trimmed),
            shown: raw_leaf(trimmed),
            glued: None,
        };
    }
    let trimmed = text.trim_start_matches('@');
    ExecName {
        name: leaf(trimmed),
        shown: raw_leaf(trimmed),
        glued: None,
    }
}
