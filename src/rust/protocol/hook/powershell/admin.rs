//! 管理者起動の固定形（`Start-Process -FilePath cmd -ArgumentList '<固定形>'`）。旧実装の許可形を、解析器の事象から判定する。
//! 実行体と設定は、このフックを起動した配置済み CLI（`--cli-executable`）と設定（`--config`）の完全一致（ASCII 大文字小文字のみ無視）に限る。
use serde_json::Value;
use std::collections::HashSet;

/// Start-Process の事象が、管理者起動の固定形ならば true（他の規則を通さず許可する）
pub fn is_admin_start(event: &Value, cli: &str, config: &str) -> bool {
    let name = &event["n"];
    let is_start = name["q"] == "b"
        && name["s"] == 1
        && matches!(
            lower(&name["t"]).as_str(),
            "start-process" | "saps" | "start"
        );
    let Some(args) = event["a"].as_array().filter(|_| is_start) else {
        return false;
    };
    let Some((file, arguments)) = read_parameters(args) else {
        return false;
    };
    matches!(
        file.to_ascii_lowercase().as_str(),
        "cmd" | "cmd.exe" | r"c:\windows\system32\cmd.exe"
    ) && admin_arguments(arguments, cli, config)
}

/// 固定形でない Start-Process が `-Verb`（RunAs など昇格の指定を含む）を使っているか。固定形以外の昇格は許さない
pub fn is_elevated_start(event: &Value) -> bool {
    let name = &event["n"];
    let is_start = name["s"] == 1
        && matches!(
            lower(&name["t"]).as_str(),
            "start-process" | "saps" | "start"
        );
    is_start
        && event["a"].as_array().is_some_and(|args| {
            args.iter().any(|a| {
                a["p"] == 1 && {
                    let t = lower(&a["t"]);
                    let t = t.trim_start_matches(['-', '/']);
                    let t = t.split(':').next().unwrap_or("");
                    t.len() >= 2 && "verb".starts_with(t)
                }
            })
        })
}

fn lower(v: &Value) -> String {
    v.as_str().unwrap_or("").to_ascii_lowercase()
}

/// 値として静的に読める語（退避のない素の語、または単一引用）
fn plain_value(v: &Value) -> Option<&str> {
    let text = v["t"].as_str().filter(|_| v["s"] == 1 && v["p"] != 1)?;
    match v["q"].as_str()? {
        "s" => Some(text),
        "b" if !text.is_empty()
            && !text.starts_with('-')
            && !text.contains(['$', '@', '\'', '"', ',', '(', ')', '[', ']', '{', '}']) =>
        {
            Some(text)
        }
        _ => None,
    }
}

/// 名前付き引数だけを読み、(FilePath, ArgumentList) を返す。位置引数・省略形・`-名前:値`・重複・未知の名前は None
fn read_parameters(args: &[Value]) -> Option<(&str, &str)> {
    let (mut file, mut list) = (None, None);
    let mut seen = HashSet::new();
    let mut k = 0;
    while k < args.len() {
        let a = &args[k];
        if a["p"] != 1 || a["c"] == 1 {
            return None;
        }
        let name = lower(&a["t"]).trim_start_matches('-').to_string();
        if matches!(name.as_str(), "wait" | "passthru" | "nonewwindow") {
            seen.insert(name).then_some(())?;
            k += 1;
            continue;
        }
        if !matches!(
            name.as_str(),
            "filepath" | "argumentlist" | "verb" | "windowstyle" | "workingdirectory"
        ) || !seen.insert(name.clone())
        {
            return None;
        }
        let value = args.get(k + 1)?;
        match name.as_str() {
            "filepath" => file = Some(plain_value(value)?),
            "argumentlist" => {
                list = Some(
                    value["t"]
                        .as_str()
                        .filter(|_| value["q"] == "s" && value["s"] == 1 && value["p"] != 1)?,
                )
            }
            _ => {
                plain_value(value)?;
            }
        }
        k += 2;
    }
    Some((file?, list?))
}

fn safe_path(path: &str) -> bool {
    let b = path.as_bytes();
    // `:` はドライブ指定の位置だけ（代替データストリームを含めない）
    b.len() >= 4
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && b[2] == b'\\'
        && b[2..]
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b' ' | b'\\' | b'-'))
}

/// 先頭から ASCII 大文字小文字を無視して `expected` を剥がす
fn strip<'a>(text: &'a str, expected: &str) -> Option<&'a str> {
    let head = text.get(..expected.len())?;
    head.eq_ignore_ascii_case(expected)
        .then(|| &text[expected.len()..])
}

/// 管理者起動の cmd.exe へ渡す引数が `/d /c ""<CLI>" --config "<設定>" <引数>[ > <出力 json> 2>&1]"` に一致するか
fn admin_arguments(arguments: &str, cli: &str, config: &str) -> bool {
    if !safe_path(cli) || !safe_path(config) {
        return false;
    }
    let Some(rest) = strip(arguments, "/d /c \"\"")
        .and_then(|r| strip(r, cli))
        .and_then(|r| strip(r, "\" --config \""))
        .and_then(|r| strip(r, config))
        .and_then(|r| strip(r, "\" "))
        .and_then(|r| r.strip_suffix('"'))
    else {
        return false;
    };
    // 出力先は拡張子 .json のみ（cmd.exe は起動前に対象を管理者権限で切り詰めるため、任意のファイルを指せない）
    let body = match rest
        .strip_suffix(" 2>&1")
        .and_then(|r| r.rsplit_once(" > "))
    {
        Some((body, output))
            if safe_path(output)
                && !output.contains(' ')
                && output.to_ascii_lowercase().ends_with(".json") =>
        {
            body
        }
        Some(_) => return false,
        None => rest,
    };
    !body.is_empty()
        && body.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'_' | b'.' | b':' | b'\\' | b' ' | b'=' | b'-')
        })
}
