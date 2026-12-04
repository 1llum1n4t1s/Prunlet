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
    // `Microsoft.PowerShell.Management\Start-Process` のようなモジュール修飾も同じコマンドとして扱う
    let lowered = lower(&name["t"]);
    let bare = lowered.rsplit('\\').next().unwrap_or("");
    let is_start = name["s"] == 1 && matches!(bare, "start-process" | "saps" | "start");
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

/// 静的な絶対パスの exe を、確認なしで昇格起動する許可形（規則 E2。登録は要らない）。
/// `Start-Process [-FilePath] <絶対パスの exe> -Verb RunAs [-Wait] [-PassThru] [-WindowStyle <静的>] [-WorkingDirectory <絶対パス>]` の完全名だけを許す。
/// 起動先は `launchable` を通ること。一致しても S7 の拒否だけを外し、他の規則（削除語・G1 など）はそのまま通す。
/// 入口が PowerShell ツールの本文で、Windows のときだけ呼ぶ（呼び出し側が `Trust::elevation` で決める）。
pub fn is_allowed_elevation(event: &Value, cli: &str) -> bool {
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
    let Some(shape) = read_elevation(args) else {
        return false;
    };
    shape.runas
        && shape.directory.is_none_or(|d| executable_path(d, false))
        && launchable(shape.file, cli)
}

/// 許可形から読み取った値
struct Elevation<'a> {
    file: &'a str,
    runas: bool,
    directory: Option<&'a str>,
}

/// 許可形の語だけを読む。位置引数は実行ファイル1つだけ。省略形・`-名前:値`・重複・未知の名前・配列・動的な値は None
fn read_elevation(args: &[Value]) -> Option<Elevation<'_>> {
    let (mut file, mut verb, mut directory) = (None, None, None);
    let mut seen = HashSet::new();
    let mut k = 0;
    while k < args.len() {
        let a = &args[k];
        if a["p"] != 1 {
            if file.is_some() {
                return None;
            }
            file = Some(literal_value(a)?);
            k += 1;
            continue;
        }
        if a["c"] == 1 || !a["t"].as_str()?.starts_with('-') {
            return None;
        }
        let name = lower(&a["t"])[1..].to_string();
        if !matches!(
            name.as_str(),
            "filepath" | "verb" | "wait" | "passthru" | "windowstyle" | "workingdirectory"
        ) || !seen.insert(name.clone())
        {
            return None;
        }
        if matches!(name.as_str(), "wait" | "passthru") {
            k += 1;
            continue;
        }
        let value = literal_value(args.get(k + 1)?)?;
        match name.as_str() {
            "filepath" if file.is_some() => return None,
            "filepath" => file = Some(value),
            "verb" => verb = Some(value),
            "workingdirectory" => directory = Some(value),
            _ => {}
        }
        k += 2;
    }
    Some(Elevation {
        file: file?,
        runas: verb.is_some_and(|v| v.eq_ignore_ascii_case("RunAs")),
        directory,
    })
}

/// 引用符の中に展開・退避が無く、そのままの文字列として読める値（素の語・単引用・展開のない二重引用）
fn literal_value(v: &Value) -> Option<&str> {
    if v["g"].as_u64().unwrap_or(0) != 0 {
        return None;
    }
    if v["q"] != "o" {
        return plain_value(v);
    }
    let text = v["t"].as_str().filter(|_| v["s"] == 1 && v["p"] != 1)?;
    let inner = v["r"].as_str()?.strip_prefix('"')?.strip_suffix('"')?;
    (inner == text && !inner.contains(['$', '`', '"'])).then_some(text)
}

/// 昇格起動に使う絶対パスの字句検査（任意ドライブの `X:\` で始まり、各区切りは英数字・`_`・`.`・`-`・空白だけ）。
/// 空区切り・`.`・`..`・末尾が `.` か空白の区切り・`~`・ドライブ指定以外の `:`・`/`・`\\?\`・UNC・ワイルドカード・相対は通さない。
/// 全体は 260 文字以内で、`exe` なら末尾 `.exe` も求める。`Windows` 配下などの無効化は `launchable` が行う
fn executable_path(path: &str, exe: bool) -> bool {
    let b = path.as_bytes();
    let Some(rest) =
        (b.len() >= 4 && b[0].is_ascii_alphabetic() && &b[1..3] == b":\\").then(|| &path[3..])
    else {
        return false;
    };
    let segments_ok = rest.split('\\').all(|s| {
        !s.is_empty()
            && !matches!(s, "." | "..")
            && !s.ends_with(['.', ' '])
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b' ' | b'-'))
    });
    // 末尾が `.exe` の区切りは「末尾が `.`」ではないので、拡張子つきの最後の区切りは上の検査を通る
    segments_ok && path.len() <= 260 && (!exe || path.to_ascii_lowercase().ends_with(".exe"))
}

/// 昇格起動に使うと危険な実行ファイル名（シェル・インタプリタ・LOLBin・昇格の仲介・Prunlet 自身）
const FORBIDDEN_STEMS: &[&str] = &[
    "cmd",
    "pwsh",
    "powershell",
    "powershell_ise",
    "wt",
    "windowsterminal",
    "conhost",
    "openconsole",
    "bash",
    "sh",
    "zsh",
    "dash",
    "wsl",
    "bun",
    "node",
    "deno",
    "py",
    "pythonw",
    "ruby",
    "perl",
    "php",
    "java",
    "javaw",
    "dotnet",
    "wscript",
    "cscript",
    "mshta",
    "rundll32",
    "regsvr32",
    "msiexec",
    "msbuild",
    "installutil",
    "regasm",
    "regsvcs",
    "schtasks",
    "sc",
    "reg",
    "regedit",
    "explorer",
    "mmc",
    "cmstp",
    "forfiles",
    "sudo",
    "gsudo",
    "runas",
    "psexec",
    "git-bash",
    "mintty",
    "nu",
    "fish",
    "csi",
    "cdb",
];

/// 昇格起動の対象として有効か。字句検査に通り、`Windows` 配下・禁止の名前・配置済み CLI のどれでもないこと
fn launchable(path: &str, cli: &str) -> bool {
    if !executable_path(path, true) || path.eq_ignore_ascii_case(cli) {
        return false;
    }
    let mut parts = path[3..].split('\\');
    let first = parts.next().unwrap_or("");
    let file = path.rsplit('\\').next().unwrap_or("").to_ascii_lowercase();
    let stem = file.strip_suffix(".exe").unwrap_or(&file);
    !first.eq_ignore_ascii_case("windows")
        && !FORBIDDEN_STEMS.contains(&stem)
        && !stem.starts_with("python")
        && !stem.starts_with("prunlet")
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
                // `{` `}` は GUID のレジストリキー名用。cmd.exe では演算子・引用・展開のいずれでもなく、本文としては無害
                || matches!(b, b'_' | b'.' | b':' | b'\\' | b' ' | b'=' | b'-' | b'{' | b'}')
        })
}

#[cfg(test)]
mod tests {
    use super::launchable;

    #[test]
    fn launchable_rejects_each_invalid_branch_alone() {
        // 配置済み CLI と一致する対象は、名前が prunlet でなくても無効
        assert!(!launchable(r"C:\Tools\cli.exe", r"c:\tools\CLI.exe"));
        assert!(launchable(r"C:\Tools\cli.exe", r"C:\Tools\other.exe"));
        // Windows 配下は任意ドライブでも無効
        assert!(!launchable(r"D:\windows\Temp\a.exe", r"C:\x\cli.exe"));
        // 禁止の名前・prunlet 始まり・python 始まり
        assert!(!launchable(r"C:\Tools\nu.exe", r"C:\x\cli.exe"));
        assert!(!launchable(r"C:\Tools\prunlet-dev.exe", r"C:\x\cli.exe"));
        assert!(!launchable(r"C:\Tools\python3.exe", r"C:\x\cli.exe"));
        assert!(launchable(
            r"C:\Program Files\Shisui\Shisui.exe",
            r"C:\x\cli.exe"
        ));
    }
}
