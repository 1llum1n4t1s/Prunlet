use std::{env, fs, path::PathBuf, process::Command};

fn git_output(arguments: &[&str]) -> Option<String> {
    Command::new("git")
        .current_dir(env::var_os("CARGO_MANIFEST_DIR")?)
        .args(arguments)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|text| text.trim().to_owned())
}

fn watch_git_input(name: &str) {
    if let Some(path) = git_output(&["rev-parse", "--git-path", name]) {
        let path = PathBuf::from(path);
        let path = if path.is_absolute() {
            path
        } else {
            PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join(path)
        };
        if path.is_file() {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
}

/// フックの規則表（rules.json）の1行を1つの`#[test]`にして、OUT_DIRへ書き出す。
/// 行のidは英小文字・数字・`_`で始まりが英字、重複は不可（テスト名になるため）。
fn generate_hook_rule_tests() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let table = manifest.join("src/rust/protocol/hook/rules.json");
    println!("cargo:rerun-if-changed={}", table.display());
    let text = fs::read_to_string(&table).expect("Cannot read hook rules.json");
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(&text).expect("hook rules.json is not a JSON array");
    let mut seen = std::collections::HashSet::new();
    let mut code = String::new();
    for (index, row) in rows.iter().enumerate() {
        let id = row["id"].as_str().expect("hook rules.json row has no id");
        let valid = id.starts_with(|c: char| c.is_ascii_lowercase())
            && id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_');
        assert!(valid, "invalid hook rule id: {id}");
        assert!(seen.insert(id.to_owned()), "duplicate hook rule id: {id}");
        // `os`は任意。"windows"の行はWindowsの読み方でしか成り立たない期待値なので、Windowsでだけ生成する（ignoreにはしない）
        let cfg = match row.get("os") {
            None => "",
            Some(v) if v.as_str() == Some("windows") => "#[cfg(windows)]\n",
            Some(other) => panic!("unknown os in hook rules.json row {id}: {other}"),
        };
        code.push_str(&format!(
            "{cfg}#[test]\nfn {id}() {{\n    run_row({index});\n}}\n"
        ));
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("hook_rules.rs"),
        code,
    )
    .expect("Cannot write hook_rules.rs");
}

fn main() {
    generate_hook_rule_tests();
    println!("cargo:rustc-check-cfg=cfg(prunlet_macos_race_tests)");
    println!("cargo:rustc-check-cfg=cfg(prunlet_linux_update_tests)");
    // Windows ZIP の起動時更新を通信なしで検証するテスト用ビルド（update/fixture.rs）。配布ビルドでは指定しない。
    println!("cargo:rustc-check-cfg=cfg(prunlet_windows_update_tests)");
    println!("cargo:rerun-if-env-changed=PRUNLET_SOURCE_COMMIT");
    println!("cargo:rerun-if-env-changed=PRUNLET_MACOS_TEAM_ID");
    println!("cargo:rerun-if-changed=build.rs");
    let commit = env::var("PRUNLET_SOURCE_COMMIT")
        .ok()
        .or_else(|| {
            // archiveには.gitがない。存在しない入力をwatchして毎回buildしない。
            watch_git_input("HEAD");
            watch_git_input("packed-refs");
            if let Some(reference) = git_output(&["symbolic-ref", "--quiet", "HEAD"]) {
                watch_git_input(&reference);
            }
            git_output(&["rev-parse", "HEAD"])
        })
        .filter(|s| s.len() == 40 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .unwrap_or_else(|| "development".into());
    println!("cargo:rustc-env=PRUNLET_SOURCE_COMMIT={commit}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let parts: Vec<_> = version.split('.').collect();
    let numeric = format!("{},{},{},0", parts[0], parts[1], parts[2]);
    let resource = format!(
        r#"#include <windows.h>
1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "CompanyName", "Kagayoi\0"
   VALUE "FileDescription", "Prunlet\0"
   VALUE "FileVersion", "{version}.0\0"
   VALUE "ProductName", "Prunlet\0"
   VALUE "ProductVersion", "{version}+{commit}\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"#
    );
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("prunlet-version.rc");
    fs::write(&path, resource).expect("Cannot write Windows version resource");
    embed_resource::compile_for(
        path,
        ["prunlet", "prunlet-maintenance"],
        embed_resource::NONE,
    )
    .manifest_optional()
    .expect("Cannot compile Windows version resource");
}
