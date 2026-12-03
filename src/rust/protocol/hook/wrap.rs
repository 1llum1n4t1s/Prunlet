//! 本文を別のシェルへ渡すコマンド（bash・pwsh・Start-Process）の引数解析。
use super::command::{all_static, check_command_node, join, shell_input};
use super::model::{Arg, Ctx, PsRequest, SENT, Stdin, Verdict, cat};
use super::posix::{self, State};
use base64::{Engine, engine::general_purpose::STANDARD};

/// bash/sh のオプション解析の結果
struct ShellOpts {
    c: bool,
    s: bool,
    operand: Option<usize>,
}

/// 値を取るロングオプションの読み飛ばし幅
fn long_width(t: &str) -> usize {
    if matches!(t, "--init-file" | "--rcfile") {
        2
    } else {
        1
    }
}

/// 短いオプションの塊 `-abc` の中の c・s と、値を取る o・O の数
fn cluster(t: &str, o: &mut ShellOpts) -> usize {
    let mut extra = 0;
    for ch in t[1..].chars() {
        o.c |= ch == 'c';
        o.s |= ch == 's';
        extra += usize::from(matches!(ch, 'o' | 'O'));
    }
    extra
}

fn shell_opts(args: &[Arg]) -> ShellOpts {
    let mut o = ShellOpts {
        c: false,
        s: false,
        operand: None,
    };
    let mut i = 0;
    while let Some(t) = args.get(i).and_then(|a| a.value.as_deref()) {
        if t == "--" {
            i += 1;
            break;
        }
        if !(t.starts_with(['-', '+']) && t.len() > 1) {
            break;
        }
        i += if t.starts_with("--") {
            long_width(t)
        } else {
            1 + cluster(t, &mut o)
        };
    }
    o.operand = (i < args.len()).then_some(i);
    o
}

/// bash/sh/zsh/dash: `-c` の本文、標準入力、プロセス置換の本文を検査する
pub fn check_shell(cx: &mut Ctx, args: &[Arg], stdin: &Stdin, depth: u32) -> Verdict {
    let o = shell_opts(args);
    let Some(i) = o.operand else {
        return if o.c {
            Ok(())
        } else {
            shell_input(cx, stdin, depth)
        };
    };
    let a = &args[i];
    if o.c {
        return match &a.value {
            Some(s) => posix::check_script(cx, s, depth + 1, State::default()),
            None => cx.deny(cat::DYN_BODY, "P4", a.raw.clone()),
        };
    }
    if o.s || matches!(a.value.as_deref(), Some("-" | "/dev/stdin")) {
        return shell_input(cx, stdin, depth);
    }
    a.psub
        .as_ref()
        .map_or(Ok(()), |p| shell_input(cx, p, depth))
}

const DASHES: [char; 5] = ['-', '\u{2013}', '\u{2014}', '\u{2015}', '/'];

/// pwsh のオプション形（`-` `/` と Unicode のダッシュ）
fn pw_opt(t: &str) -> bool {
    t.chars().count() >= 2 && t.starts_with(DASHES)
}

fn pw_name(t: &str) -> String {
    t.trim_start_matches(DASHES).to_lowercase()
}

/// 値を取るか取らないかが名前で決まるオプションの分類。別名・未知の名前は `Either`（両方の解釈で本文を解析する）
#[derive(Clone, Copy)]
enum Arity {
    Flag,
    Value,
    Either,
}

/// 値を1つ取る既知のオプション（前方一致で略記できる）か、値を取らない既知のオプションか
fn arity(name: &str) -> Arity {
    const VALUE: [&str; 8] = [
        "executionpolicy",
        "windowstyle",
        "workingdirectory",
        "outputformat",
        "inputformat",
        "version",
        "configurationname",
        "settingsfile",
    ];
    const FLAG: [&str; 9] = [
        "noexit",
        "nologo",
        "noprofile",
        "noninteractive",
        "noprofileloadtime",
        "login",
        "interactive",
        "sta",
        "mta",
    ];
    let abbrev =
        |list: &[&str], min: usize| name.len() >= min && list.iter().any(|l| l.starts_with(name));
    match () {
        _ if abbrev(&VALUE, 2) || matches!(name, "w" | "wd") => Arity::Value,
        _ if abbrev(&FLAG, 3) => Arity::Flag,
        _ => Arity::Either,
    }
}

fn pwsh_stdin(cx: &mut Ctx, stdin: &Stdin, depth: u32) -> Verdict {
    match stdin {
        Stdin::Static(h) => analyze(cx, h, false, depth),
        Stdin::Dyn => cx.deny(cat::STDIN, "H1", "pwsh input"),
        Stdin::None => Ok(()),
    }
}

fn analyze(cx: &mut Ctx, code: &str, sentinel: bool, depth: u32) -> Verdict {
    // 入れ子の pwsh は `-NoProfile` のときだけ、登録済み実行ファイルの昇格起動（E1）を許す
    let elevation = cx.noprofile;
    cx.ps.analyze(
        &PsRequest {
            code,
            sentinel,
            elevation,
        },
        depth + 1,
    )
}

/// 本文の前の選択肢に、値なしの `-NoProfile`（略記を含む）があるか。本文の中の同じ語は数えない。
/// 値を取るか決まらない選択肢以降は読まず、見つからない側（E1 を使わない側）に倒す
fn has_noprofile(args: &[Arg]) -> bool {
    let mut i = 0;
    while let Some(t) = args
        .get(i)
        .and_then(|a| a.value.as_deref())
        .filter(|t| pw_opt(t))
    {
        let (head, attached) = t.split_once(':').map_or((t, None), |(h, v)| (h, Some(v)));
        let name = pw_name(head);
        match pw_kind(&name) {
            PwOpt::Skip(Arity::Flag)
                if attached.is_none() && name.len() >= 3 && "noprofile".starts_with(&name) =>
            {
                return true;
            }
            PwOpt::Skip(Arity::Value) if attached.is_none() => i += 1,
            PwOpt::Skip(Arity::Flag) => {}
            _ => return false,
        }
        i += 1;
    }
    false
}

/// pwsh の本文。動的な部分は番兵の名前に置き換えて解析へ渡す（W4）
fn pwsh_body(cx: &mut Ctx, rest: &[Arg], stdin: &Stdin, depth: u32) -> Verdict {
    if rest.is_empty() || rest[0].value.as_deref() == Some("-") {
        return pwsh_stdin(cx, stdin, depth);
    }
    if all_static(rest) {
        return analyze(cx, &join(rest), false, depth);
    }
    let text = rest
        .iter()
        .map(|a| a.template.as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .replace(SENT, "QQDYNQQ");
    analyze(cx, &text, true, depth)
}

fn decode_utf16(b64: &str) -> Option<String> {
    let bytes = STANDARD.decode(b64.trim()).ok()?;
    let u: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    Some(String::from_utf16_lossy(&u))
}

/// `-EncodedCommand` の値を復号して解析へ渡す
pub fn check_encoded(cx: &mut Ctx, v: Option<&Arg>, depth: u32) -> Verdict {
    match v.and_then(|a| a.value.as_deref()).and_then(decode_utf16) {
        Some(code) => analyze(cx, &code, false, depth),
        None => cx.deny(cat::DYN_BODY, "P4", "pwsh -EncodedCommand"),
    }
}

/// オプション名ごとの動作
enum PwOpt {
    Encoded,
    Command,
    File,
    Skip(Arity),
}

fn pw_kind(name: &str) -> PwOpt {
    if matches!(name, "e" | "ec") || (name.len() >= 2 && "encodedcommand".starts_with(name)) {
        PwOpt::Encoded
    } else if "command".starts_with(name) {
        PwOpt::Command
    } else if "file".starts_with(name) {
        PwOpt::File
    } else {
        PwOpt::Skip(arity(name))
    }
}

/// pwsh の引数を位置 `i` から1語読む。読み進める先の位置を `next` へ足す（値の有無が決まらないオプションは2つ足す）
fn pw_step(
    cx: &mut Ctx,
    args: &[Arg],
    i: usize,
    stdin: &Stdin,
    depth: u32,
    next: &mut Vec<usize>,
) -> Verdict {
    let Some(a) = args.get(i) else {
        return pwsh_stdin(cx, stdin, depth);
    };
    let Some(t) = a.value.as_deref().filter(|t| pw_opt(t)) else {
        return pwsh_body(cx, &args[i..], stdin, depth);
    };
    // `-Name:値` の形は、値が同じ語に付く
    let (head, attached) = t.split_once(':').map_or((t, None), |(h, v)| (h, Some(v)));
    match pw_kind(&pw_name(head)) {
        PwOpt::Encoded => check_encoded(
            cx,
            attached.map(Arg::literal).as_ref().or(args.get(i + 1)),
            depth,
        ),
        PwOpt::Command => {
            let mut rest: Vec<Arg> = attached.map(Arg::literal).into_iter().collect();
            rest.extend_from_slice(&args[i + 1..]);
            pwsh_body(cx, &rest, stdin, depth)
        }
        PwOpt::File => {
            let dash = args.get(i + 1).and_then(|x| x.value.as_deref()) == Some("-");
            if dash {
                pwsh_stdin(cx, stdin, depth)
            } else {
                Ok(())
            }
        }
        PwOpt::Skip(ar) => {
            next.extend(skip_to(i, ar, attached.is_some()));
            Ok(())
        }
    }
}

fn skip_to(i: usize, ar: Arity, attached: bool) -> Vec<usize> {
    match ar {
        _ if attached => vec![i + 1],
        Arity::Flag => vec![i + 1],
        Arity::Value => vec![i + 2],
        Arity::Either => vec![i + 1, i + 2],
    }
}

/// 値の有無が決まらないオプションは両方の解釈で本文を調べ、どちらかが拒否なら拒否する（位置ごとに1回だけ調べる）
pub fn check_pwsh(cx: &mut Ctx, args: &[Arg], stdin: &Stdin, depth: u32) -> Verdict {
    let saved = std::mem::replace(&mut cx.noprofile, has_noprofile(args));
    let out = pw_steps(cx, args, stdin, depth);
    cx.noprofile = saved;
    out
}

fn pw_steps(cx: &mut Ctx, args: &[Arg], stdin: &Stdin, depth: u32) -> Verdict {
    let mut seen = vec![false; args.len() + 1];
    let mut work = vec![0];
    while let Some(i) = work.pop() {
        let i = i.min(args.len());
        if std::mem::replace(&mut seen[i], true) {
            continue;
        }
        pw_step(cx, args, i, stdin, depth, &mut work)?;
    }
    Ok(())
}

fn pname(a: &Arg) -> String {
    a.value
        .as_deref()
        .unwrap_or("")
        .trim_start_matches('-')
        .to_lowercase()
}

/// Start-Process の値を1つ取るパラメーター（略記を含む）
fn sp_value_param(n: &str) -> bool {
    ["wi", "wo", "ve", "cr", "redirect"]
        .iter()
        .any(|p| n.starts_with(p))
        || n == "wd"
        || sp_common_value(n)
}

/// 共通パラメーターのうち値を取るもの（-ea 0、-ov o など）
fn sp_common_value(n: &str) -> bool {
    const SHORT: [&str; 9] = ["ea", "wa", "infa", "ev", "wv", "iv", "ov", "ob", "pv"];
    const LONG: [&str; 9] = [
        "erroraction",
        "warningaction",
        "informationaction",
        "errorvariable",
        "warningvariable",
        "informationvariable",
        "outvariable",
        "outbuffer",
        "pipelinevariable",
    ];
    SHORT.contains(&n) || (n.len() >= 3 && LONG.iter().any(|l| l.starts_with(n)))
}

fn sp_is_file(n: &str) -> bool {
    (!n.is_empty() && "filepath".starts_with(n)) || matches!(n, "path" | "pspath" | "literalpath")
}

fn sp_is_list(n: &str) -> bool {
    (!n.is_empty() && "argumentlist".starts_with(n)) || n == "args"
}

/// 引用符を外して空白で分ける
fn split_words(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut q, mut had) = (vec![], String::new(), None::<char>, false);
    for ch in s.chars() {
        match (q, ch) {
            (Some(c), x) if x == c => q = None,
            (Some(_), x) => cur.push(x),
            (None, '"' | '\'') => {
                q = Some(ch);
                had = true;
            }
            (None, x) if x.is_whitespace() => {
                if !cur.is_empty() || had {
                    out.push(std::mem::take(&mut cur));
                }
                had = false;
            }
            (None, x) => cur.push(x),
        }
    }
    if !cur.is_empty() || had {
        out.push(cur);
    }
    out
}

/// -ArgumentList の値（次の1要素、または同じ配列リテラルの要素すべて）を取り込み、次の位置を返す
fn take_list(args: &[Arg], i: usize, list: &mut Vec<Arg>) -> usize {
    let Some(first) = args.get(i) else { return i };
    list.push(first.clone());
    let mut j = i + 1;
    while first.group > 0 && args.get(j).is_some_and(|a| a.group == first.group) {
        list.push(args[j].clone());
        j += 1;
    }
    j
}

/// Start-Process の解析の途中経過
#[derive(Default)]
struct Sp<'a> {
    file: Option<&'a Arg>,
    list: Vec<Arg>,
    pos: u32,
}

/// 位置引数1つ（1つ目が実行ファイル、2つ目が引数リスト）
fn sp_positional<'a>(sp: &mut Sp<'a>, a: &'a Arg) {
    sp.pos += 1;
    match sp.pos {
        1 => sp.file = Some(a),
        2 => sp.list.push(a.clone()),
        _ => {}
    }
}

/// パラメーター1つを処理し、次の位置を返す
fn sp_param<'a>(sp: &mut Sp<'a>, args: &'a [Arg], i: usize) -> usize {
    let n = pname(&args[i]);
    if sp_is_file(&n) {
        sp.file = args.get(i + 1);
        i + 2
    } else if sp_is_list(&n) {
        take_list(args, i + 1, &mut sp.list)
    } else if sp_value_param(&n) {
        i + 2
    } else {
        i + 1
    }
}

/// Start-Process・start・saps: 実行ファイルと引数リストを、通常のコマンドとして判定する
pub fn check_start_process(cx: &mut Ctx, args: &[Arg], depth: u32) -> Verdict {
    let mut sp = Sp::default();
    let mut i = 0;
    while i < args.len() {
        if args[i].is_parameter {
            i = sp_param(&mut sp, args, i);
        } else {
            sp_positional(&mut sp, &args[i]);
            i += 1;
        }
    }
    let Some(f) = sp.file else { return Ok(()) };
    let mut list = sp.list;
    if list.len() == 1 && list[0].value.is_some() {
        list = split_words(list[0].value.as_deref().unwrap_or(""))
            .iter()
            .map(|w| Arg::literal(w))
            .collect();
    }
    // 動的な実行対象・引数の拒否は、Start-Process 自体が決めたものとして記録する（副の解釈が数える）
    check_command_node(cx, f, &list, &Stdin::None, depth + 1).map_err(|mut r| {
        if matches!(r.category, cat::DYN_NAME | cat::DYN_BODY) {
            r.node = "start-process".into();
        }
        r
    })
}
