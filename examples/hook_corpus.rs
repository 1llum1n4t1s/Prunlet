//! 開発用: JSONL の入力を 1 プロセスで一括判定する（配布物には入れない cargo example）。
//! 入力の 1 行は `{"tool":"Bash","shell":null,"cmd":"..."}`（`shell` は省略可）。出力の 1 行は入力と同じ順で、
//! 通過なら `{"ok":true}`、拒否なら区分・規則 ID・検知した語・拒否を決めたコマンド・解釈系統を持つ。
//! PowerShell の解析は、全スレッドで 1 つの常駐 pwsh（塩 `hook-corpus`）を共有する。コマンドは実行せず、文字列として判定するだけ。
//!
//! 使い方: `cargo run --release --locked --example hook_corpus -- <入力.jsonl> <出力.jsonl> [スレッド数]`
use prunlet::protocol::hook::dev_verdict;
use serde_json::{Value, json};
use std::{
    env, fs,
    path::Path,
    sync::Mutex,
    sync::atomic::{AtomicUsize, Ordering},
};

/// 実環境のフックが信頼する配置済み CLI と設定（コーパスの現行判定と同じ前提にそろえる）
const CLI: &str = r"C:\Users\IMT\AppData\Local\PrunletApp\current\prunlet.exe";
const CONFIG: &str = r"C:\Users\IMT\.local\Prunlet\config.json";
const SALT: &str = "hook-corpus";

fn judge(line: &str) -> Value {
    let item: Value = serde_json::from_str(line).expect("入力の行は JSON");
    let tool = item["tool"].as_str().unwrap_or("Bash");
    let cmd = item["cmd"].as_str().unwrap_or("");
    match dev_verdict(
        tool,
        item["shell"].as_str(),
        cmd,
        Path::new(CONFIG),
        Path::new(CLI),
        SALT,
    ) {
        None => json!({"ok": true}),
        Some(r) => {
            json!({"ok": false, "cat": r.category, "rule": r.rule, "token": r.token, "node": r.node, "interp": r.interp})
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let [_, input, output, rest @ ..] = args.as_slice() else {
        eprintln!("usage: hook_corpus <input.jsonl> <output.jsonl> [threads]");
        std::process::exit(2);
    };
    let threads: usize = rest.first().and_then(|s| s.parse().ok()).unwrap_or(8);
    let text = fs::read_to_string(input).expect("入力を読めない");
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let results: Mutex<Vec<Option<Value>>> = Mutex::new(vec![None; lines.len()]);
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(line) = lines.get(i) else { break };
                    let verdict = judge(line);
                    results.lock().unwrap()[i] = Some(verdict);
                }
            });
        }
    });
    let out: Vec<String> = results
        .into_inner()
        .unwrap()
        .into_iter()
        .map(|v| v.expect("全行を判定済み").to_string())
        .collect();
    fs::write(output, out.join("\n") + "\n").expect("出力を書けない");
    eprintln!("{} 行を判定した", out.len());
}
