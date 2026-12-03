//! 規則表 `rules.json` の1行を1つの #[test] として走らせる。テスト関数は build.rs が行 id から生成する。
//! 入口（`inspect_with`）を通すため、ツール名・shell・拒否文の書式まで実際の経路と同じになる。
//! PowerShell の解析が要る行は、テストプロセスごとに1つの常駐を共有する（行ごとに塩を変えない）。
use super::{Client, inspect_with};
use serde_json::{Value, json};
use std::{path::Path, sync::OnceLock};

const CLI: &str = r"C:\fixture\prunlet.exe";
const CONFIG: &str = r"C:\fixture\config.json";

/// テストプロセスごとに1つの塩。最初の使用で1回要求して常駐を温め、並列の行が各自で起動しないようにする
fn shared() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        // 冷起動を行う他のテスト（tests.rs）と同時に pwsh を起動しない
        let _lock = super::powershell::cold_lock();
        let client = Client::with_idle(&format!("test-{}", std::process::id()), 30);
        let mut trace = super::powershell::Trace::new(&client);
        let reply = client.request_traced("Get-Date", false, &mut trace);
        assert!(
            reply.is_some(),
            "pwsh の常駐を起動できない\n{}",
            trace.report()
        );
        client
    })
}

fn rows() -> &'static Vec<Value> {
    static ROWS: OnceLock<Vec<Value>> = OnceLock::new();
    ROWS.get_or_init(|| serde_json::from_str(include_str!("rules.json")).expect("rules.json"))
}

/// 拒否文から (区分, 検知した語) を取り出す。許可なら None
fn parsed(output: &Value) -> Option<(String, String)> {
    let text = output
        .pointer("/hookSpecificOutput/permissionDecisionReason")?
        .as_str()?;
    let rest = text.strip_prefix("Prunlet rejected this command: ")?;
    let (head, tail) = rest.split_once("; detected token ")?;
    let category = head.split(" (").next().unwrap_or(head);
    let (token, _) = tail.split_once("; interpretation=")?;
    Some((
        category.to_string(),
        serde_json::from_str(token).expect("検知した語は JSON 文字列"),
    ))
}

fn run_row(index: usize) {
    let row = &rows()[index];
    let text = |key: &str| row[key].as_str().unwrap_or("");
    let mut tool_input = json!({"command": text("input")});
    if let Some(shell) = row["shell"].as_str() {
        tool_input["shell"] = json!(shell);
    }
    let input = json!({"tool_name": text("tool"), "tool_input": tool_input});
    // 登録済みの許可リストは固定の値を注入する（先頭以外は、登録しても無効な項目の拒否を確かめる）
    let allow = [
        r"C:\fixture\elevated.exe",
        r"C:\Windows\System32\cmd.exe",
        r"C:\fixture\pwsh.exe",
        r"C:\fixture\prunlet.exe",
        r"C:\Windows\Temp\elevated.exe",
        r"C:\fixture\prunlet-dev.exe",
    ]
    .map(String::from)
    .to_vec();
    let output = inspect_with(
        &input,
        Path::new(CONFIG),
        Path::new(CLI),
        shared().clone(),
        allow,
    )
    .expect("入口は常に JSON を返す");
    let got = parsed(&output);
    let id = text("id");
    match (text("expect"), got) {
        ("allow", None) => {}
        ("allow", Some(denied)) => {
            panic!("{id}: 許可のはずが拒否 {denied:?}\n入力: {}", text("input"))
        }
        ("deny", None) => panic!("{id}: 拒否のはずが許可\n入力: {}", text("input")),
        ("deny", Some((category, token))) => {
            assert_eq!(
                category,
                text("category"),
                "{id}: 区分\n入力: {}",
                text("input")
            );
            if let Some(expected) = row["token"].as_str() {
                assert_eq!(token, expected, "{id}: 検知した語");
            }
        }
        (other, _) => panic!("{id}: expect は allow か deny: {other}"),
    }
}

include!(concat!(env!("OUT_DIR"), "/hook_rules.rs"));
