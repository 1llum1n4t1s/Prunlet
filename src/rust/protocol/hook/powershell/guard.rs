//! PowerShell 固有の名前の検査。解析器が返すコマンド名・引数のうち、共通の判定表（command.rs）が持たない名前を拒否する。
//! 削除になる WMI・CIM・Clear-Item と、別名・関数の定義を書き換えるコマンド（alias:・function: ドライブを含む）が対象。
use super::super::command::{basename, is_delete_word};
use super::super::model::{ALIAS_DEF_NODE, Arg, Ctx, Verdict, cat};

/// 判定表の削除語にない、PowerShell 固有の削除コマンド（別名を含む）。Clear-Item はレジストリ値の削除になる
const EXTRA_DELETE: &[&str] = &[
    "remove-wmiobject",
    "rwmi",
    "remove-ciminstance",
    "rcim",
    "clear-item",
    "cli",
];

/// 別名を作るコマンド。値にかかわらず拒否する
const ALIAS_MAKERS: &[&str] = &["set-alias", "sal", "new-alias", "nal"];

/// alias:・function: ドライブを引数に取っても許す、読み取りだけのコマンド。
/// これ以外のコマンド（書き込み・コピー・移動・Set-Location など）が取れば拒否する。書き込み系の名前の表は持たない
const DRIVE_READERS: &[&str] = &[
    "get-childitem",
    "gci",
    "ls",
    "dir",
    "get-item",
    "gi",
    "get-content",
    "gc",
    "test-path",
    "get-alias",
    "gal",
    "resolve-path",
];

/// Path が動的でも、値が削除語・iex なら拒否する項目の書き込み（従来からの規則）
const ITEM_WRITERS: &[&str] = &["new-item", "ni", "set-item", "si"];

/// ファイルから別名を読み込む（値を静的に検査できない）
const ALIAS_LOADERS: &[&str] = &["import-alias", "ipal"];

/// コマンドの引数の枠。Provider は New-PSDrive のプロバイダー
#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Provider,
    Other,
}

/// Alias:・Function: プロバイダーの項目を書き換える経路のうち、静的に決まる形だけを拒否する（本人決定 (a)。規則は G1、行 id は rules.json の `alias_path_*`）。
///   A1 Set-Alias・New-Alias・Import-Alias: `ALIAS_MAKERS`・`ALIAS_LOADERS`（無条件拒否）
///   A2 alias:・function: のパスを、読み取り以外のコマンドが静的に引数へ取る形（`check_value`。New-Item・Set-Item・Rename-Item・
///      Copy-Item・Move-Item・Set-Location・`-Path:alias:\q` などを含む）
///   A3 New-Item・Set-Item（ni・si）: Path が動的で、値が静的な削除語・iex の形（`check_dynamic_path`。従来からの規則）
///   A4 New-PSDrive: 名前付きの `-PSProvider` が静的に Alias・Function（修飾つきを含む）の形（`WRITERS`）
///   A5 Clear-Item・Remove-Item: 削除系として `EXTRA_DELETE`・共通の判定表が拒否
///   A6 `${alias:x}=`・`${function:x}=` の代入: 解析器の事象（S5 の区分）で拒否
/// 既知の限界（検出しない）: 動的な値・パス・パイプ入力・splat・`-Target`・Set-Location の動的なパスやパイプ・`SetLocation` メソッドによる移動、
/// New-PSDrive の位置引数と動的な `-PSProvider`、Set-Content・Add-Content を経由した書き換え
const WRITERS: &[Writer] = &[Writer {
    names: &["new-psdrive", "ndr", "mount"],
    named: &[
        ("name", Slot::Other),
        ("psprovider", Slot::Provider),
        ("root", Slot::Other),
    ],
}];

struct Writer {
    names: &'static [&'static str],
    named: &'static [(&'static str, Slot)],
}

/// 値を取らないパラメーター（前方一致）。これ以外の名前は次の値を取るものとして読む
const SWITCHES: &[&str] = &[
    "force",
    "passthru",
    "whatif",
    "confirm",
    "usetransaction",
    "recurse",
    "container",
    "persist",
    "verbose",
    "debug",
];

pub fn check(cx: &Ctx, name: &Arg, args: &[Arg]) -> Verdict {
    let Some(base) = name.value.as_deref().map(basename) else {
        return Ok(());
    };
    if EXTRA_DELETE.contains(&base.as_str()) {
        return cx.deny(cat::DELETE, "S2", base);
    }
    // 別名を作るコマンドは無条件に拒否する（値は `iex`・`Get-Command Remove-I*`・`Clear-Item` など静的に決められない・
    // 表にない名前でも、後で削除や本文の実行を呼べる。コーパスでの出現は95138行中2行）
    if ALIAS_MAKERS.contains(&base.as_str()) || ALIAS_LOADERS.contains(&base.as_str()) {
        return cx.deny_counted(cat::G1, "G1", base, ALIAS_DEF_NODE);
    }
    for a in args.iter().filter_map(|a| a.value.as_deref()) {
        check_value(cx, &base, a)?;
    }
    check_dynamic_path(cx, &base, args)?;
    match WRITERS.iter().find(|w| w.names.contains(&base.as_str())) {
        Some(writer) => check_drive(cx, &bind(writer, args)),
        None => Ok(()),
    }
}

/// Path が動的で、値が削除語・iex の New-Item・Set-Item を拒否する（Path が alias: に解決されうるため）。
/// 値が動的・値のない形（`-ItemType Directory` など）は検出しない（既知の限界）
fn check_dynamic_path(cx: &Ctx, command: &str, args: &[Arg]) -> Verdict {
    let positional = || args.iter().filter(|a| !a.is_parameter);
    if !ITEM_WRITERS.contains(&command) || !positional().any(|a| a.value.is_none()) {
        return Ok(());
    }
    match positional()
        .filter_map(|a| a.value.as_deref())
        .find(|v| runs_command(v))
    {
        Some(value) => cx.deny_counted(cat::G1, "G1", value, ALIAS_DEF_NODE),
        None => Ok(()),
    }
}

/// 値の語のどれかが、削除コマンド・`iex`・`Invoke-Expression` か
fn runs_command(value: &str) -> bool {
    value
        .split_whitespace()
        .any(|t| is_delete_word(t) || matches!(basename(t).as_str(), "iex" | "invoke-expression"))
}

fn check_value(cx: &Ctx, command: &str, value: &str) -> Verdict {
    // 別名・関数の定義は、後で削除コマンドを呼べる。読み取り以外のコマンドが alias:・function: を引数に取れば拒否する。
    // 移動先が alias:・function: でも、相対パスの `New-Item q -Value iex` で定義できるため同じに扱う
    if !DRIVE_READERS.contains(&command) && is_definition_path(value) {
        return cx.deny_counted(cat::G1, "G1", value, ALIAS_DEF_NODE);
    }
    Ok(())
}

/// パラメーター名（`-PSProvider`）が属する枠。値を取らない名前は None
fn slot_of(writer: &Writer, param: &str) -> Option<Slot> {
    let name = param.trim_start_matches('-').to_ascii_lowercase();
    let hits: Vec<Slot> = writer
        .named
        .iter()
        .filter(|(full, _)| full.starts_with(name.as_str()))
        .map(|(_, slot)| *slot)
        .collect();
    if hits.contains(&Slot::Provider) {
        return Some(Slot::Provider);
    }
    (!hits.is_empty() || !SWITCHES.iter().any(|s| s.starts_with(name.as_str())))
        .then_some(Slot::Other)
}

/// パラメーター語が値を取るときの枠。コロンでつないだ形（`-Force:$true`・`-PSProvider:Alias`）は、スイッチでも値を取る
fn param_slot(writer: &Writer, a: &Arg) -> Option<Slot> {
    let slot = slot_of(
        writer,
        a.value
            .as_deref()
            .unwrap_or(&a.raw)
            .split(':')
            .next()
            .unwrap_or(""),
    );
    slot.or(a.raw.contains(':').then_some(Slot::Other))
}

/// 名前付きパラメーターを、次の値とともに枠へ割り当てる。位置引数は読まない（既知の限界）
fn bind<'a>(writer: &Writer, args: &'a [Arg]) -> Vec<(Slot, &'a Arg)> {
    let mut bound = Vec::new();
    let mut it = args.iter().peekable();
    while let Some(a) = it.next() {
        if let Some(slot) = a.is_parameter.then(|| param_slot(writer, a)).flatten() {
            bound.extend(it.next_if(|v| !v.is_parameter).map(|v| (slot, v)));
        }
    }
    bound
}

/// New-PSDrive の `-PSProvider` が静的に Alias・Function なら拒否する（動的・なし・位置引数は検出しない）
fn check_drive(cx: &Ctx, bound: &[(Slot, &Arg)]) -> Verdict {
    match bound.iter().find(|(s, a)| {
        *s == Slot::Provider && a.value.as_deref().is_some_and(is_definition_provider)
    }) {
        Some((_, p)) => cx.deny_counted(cat::G1, "G1", p.raw.as_str(), ALIAS_DEF_NODE),
        None => Ok(()),
    }
}

/// プロバイダー名が Alias・Function か（`Microsoft.PowerShell.Core\Alias` のような修飾つきも含む）
fn is_definition_provider(value: &str) -> bool {
    let low = value.to_ascii_lowercase();
    matches!(low.rsplit('\\').next().unwrap_or(""), "alias" | "function")
}

/// パスのどこかに alias:・function: ドライブの指定があるか。
/// `alias:q`・`alias:\q`・`Alias:\`（-Name と組み合わせる）・`alias:/q`・`Microsoft.PowerShell.Core\Alias::q`・`function:\q`。
/// 区切りの後ろだけを見ると `alias:\q` が `q` になり見逃すため、先頭か区切り（`\`・`/`・`:`）の直後のドライブ名を探す。
/// 値に空白があっても（`'alias:\q x'`）、先頭の空白で区切った最初の語がドライブの指定なら定義先として扱う。
/// 空白の後ろの語は見ない（`'echo alias:q'` のような文章は対象外）
fn is_definition_path(value: &str) -> bool {
    let low = value.to_ascii_lowercase();
    let head = low.split_whitespace().next().unwrap_or("");
    ["alias:", "function:"].iter().any(|drive| {
        head.match_indices(drive)
            .any(|(i, _)| i == 0 || matches!(head.as_bytes()[i - 1], b'\\' | b'/' | b':'))
    })
}
