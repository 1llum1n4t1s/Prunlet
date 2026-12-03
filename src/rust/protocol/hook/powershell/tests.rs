//! PowerShell 解析の表にできないテスト（常駐の起動・期限・同時起動・パイプ名）。
//! 規則ごとの入力と期待は `hook/rules.json` の行にあり、`hook/rules_tests.rs` が1行1テストで走らせる。
use super::super::inspect_with;
use super::super::model::{ALIAS_DEF_NODE, Arg, Ctx, Interp, PsAnalyzer, PsRequest, Verdict, cat};
use super::{Analyzer, Client, Trace};
use serde_json::json;
use std::path::Path;
use std::time::{Duration, Instant};

const CLI: &str = r"C:\fixture\prunlet.exe";
const CONFIG: &str = r"C:\fixture\config.json";

#[test]
fn deep_nesting_is_rejected_before_asking_the_analyzer() {
    let mut a = Analyzer::new(
        Client::with_idle("never-started", 1).with_program("prunlet-no-such-program"),
        CLI,
        CONFIG,
    );
    let code = "(".repeat(70);
    let v = a.analyze(
        &PsRequest {
            code: &code,
            sentinel: false,
            elevation: true,
        },
        0,
    );
    assert_eq!(v.unwrap_err().category, cat::DEPTH);
}

/// pwsh を起動できない環境では、PowerShell の解析が要る入力だけを拒否し、POSIX だけで決まる入力は通す
#[test]
fn missing_pwsh_rejects_only_inputs_that_need_it() {
    let client = Client::with_idle("missing-pwsh", 1).with_program("prunlet-no-such-program");
    let ask = |command: &str| {
        let input = json!({"tool_name": "Bash", "tool_input": {"command": command}});
        inspect_with(&input, Path::new(CONFIG), Path::new(CLI), client.clone()).unwrap()
    };
    let began = Instant::now();
    let denied = ask("pwsh -Command 'Get-Date'");
    let text = denied
        .pointer("/hookSpecificOutput/permissionDecisionReason")
        .and_then(|v| v.as_str())
        .expect("拒否される");
    assert!(text.contains(cat::PS_UNAVAILABLE), "{text}");
    // 起動の失敗は CONNECT（10秒）を待たず即座に拒否する。2秒は spawn 失敗と判定の所要時間に十分な余裕で、CONNECT よりずっと短い
    assert!(
        began.elapsed() < Duration::from_secs(2),
        "起動の失敗で即座に拒否する: {:?}",
        began.elapsed()
    );
    assert_eq!(ask("ls -la"), json!({}));
}

/// 昇格起動（E2）は Windows の PowerShell ツールだけ。同じ本文でも `turn_id` のある入力（Codex の形）は拒否する
#[cfg(windows)]
#[test]
fn elevation_is_denied_for_codex_shaped_input() {
    let _lock = super::cold_lock();
    let client = Client::with_idle(&format!("elev-{}", std::process::id()), 20);
    let ask = |extra: Option<&str>| {
        let mut input = json!({"tool_name": "PowerShell", "tool_input": {"command": r"Start-Process -FilePath C:\fixture\app.exe -Verb RunAs"}});
        if let Some(id) = extra {
            input["turn_id"] = json!(id);
        }
        inspect_with(&input, Path::new(CONFIG), Path::new(CLI), client.clone()).unwrap()
    };
    assert_eq!(ask(None), json!({}));
    let denied = ask(Some("t1"));
    let text = denied
        .pointer("/hookSpecificOutput/permissionDecisionReason")
        .and_then(|v| v.as_str())
        .expect("拒否される");
    assert!(text.contains(cat::PS_ELEVATE), "{text}");
}

/// 同時の冷起動でも、どちらの要求も応答を得て、常駐は1つだけ残る（パイプのインスタンスは1）
#[test]
fn concurrent_cold_starts_both_succeed() {
    let _lock = super::cold_lock();
    let client = Client::with_idle(&format!("cold-{}", std::process::id()), 20);
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let c = client.clone();
            std::thread::spawn(move || {
                let mut trace = Trace::new(&c);
                let reply = c.request_traced("Get-Date", false, &mut trace);
                (reply, trace)
            })
        })
        .collect();
    for h in handles {
        let (reply, mut trace) = h.join().unwrap();
        let Some(reply) = reply else {
            panic!("応答を得る\n{}", trace.report());
        };
        assert!(reply.contains("\"ok\":1"), "{reply}\n{}", trace.report());
    }
    assert!(client.is_listening() || client.request("Get-Date", false).is_some());
}

/// 最後の要求から idle 秒で自終了し、次の要求がまた起動する。冷・温の時間を出力する
#[test]
fn resident_expires_after_idle_and_restarts() {
    let _lock = super::cold_lock();
    let client = Client::with_idle(&format!("idle-{}", std::process::id()), 2);
    let mut first = Trace::new(&client);
    let cold = Instant::now();
    let reply = client.request_traced("Get-Date", false, &mut first);
    assert!(reply.is_some(), "冷起動の要求\n{}", first.report());
    let cold = cold.elapsed();
    let mut second = Trace::new(&client);
    let warm = Instant::now();
    let reply = client.request_traced("Get-Date", false, &mut second);
    assert!(reply.is_some(), "温かい要求\n{}", second.report());
    println!("PSAST cold={cold:?} warm={:?}", warm.elapsed());
    std::thread::sleep(Duration::from_millis(4500));
    assert!(!client.is_listening(), "idle 後に終了している");
    let mut restart = Trace::new(&client);
    let reply = client.request_traced("Get-Date", false, &mut restart);
    assert!(
        reply.is_some(),
        "終了後の要求で再起動する\n{}",
        restart.report()
    );
    // idle 終了した常駐はソケットを残すため、Unix では接続拒否のあとに起動する
    #[cfg(unix)]
    {
        let lines = restart.lines();
        let refused = lines.find("ConnectionRefused");
        let spawned = lines.find("spawn: ok");
        assert!(
            matches!((refused, spawned), (Some(r), Some(s)) if r < s),
            "Refused の後に spawn する\n{lines}"
        );
    }
}

/// 指摘8: 常駐はフック起動時の作業フォルダーを握らない（固定の場所で起動する）
#[test]
fn resident_starts_in_a_fixed_directory() {
    let cmd = Client::with_idle("cwd", 1).spawn_command();
    let dir = cmd.get_current_dir().expect("作業フォルダーを固定する");
    assert_eq!(dir, super::client::neutral_dir());
    assert!(dir.is_dir(), "{dir:?}");
    assert_ne!(Some(dir.to_path_buf()), std::env::current_dir().ok());
}

/// 指摘7: 本物の常駐は自分のアカウントとして確認でき、別のアカウントとの照合は拒否側に倒れる
#[test]
fn peer_check_accepts_own_account_and_rejects_another() {
    let _lock = super::cold_lock();
    let client = Client::with_idle(&format!("peer-{}", std::process::id()), 20);
    let mut trace = Trace::new(&client);
    let reply = client.request_traced("Get-Date", false, &mut trace);
    assert!(reply.is_some(), "冷起動の要求\n{}", trace.report());
    assert_eq!(client.peer_matches(&client.own_account()), Some(true));
    assert_eq!(client.peer_matches("S-1-5-21-1-2-3-9999"), Some(false));
    assert_eq!(client.peer_matches("9999999"), Some(false));
}

/// 指摘7: パイプ・ソケットでない接続（相手を確認できない）は、自分のアカウントと照合しても拒否する
#[test]
fn peer_check_rejects_a_connection_without_a_server_identity() {
    #[cfg(windows)]
    let stream = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
    #[cfg(unix)]
    let (stream, _other) = std::os::unix::net::UnixStream::pair().unwrap();
    // Windows の通常ファイルはサーバーのプロセスを持たず、失敗する。Unix の socketpair は自分自身が相手なので、別の uid の照合で拒否される
    let account = if cfg!(windows) {
        Client::new("x").own_account()
    } else {
        "4294967295".to_string()
    };
    assert!(!super::peer::is_account(&stream, &account));
}

/// 別名・関数ドライブへの定義の回り道（`alias:\q`・移動してからの相対パス・動的な Path）を、解析器なしで guard 単体で判定する
#[test]
fn guard_rejects_alias_definition_detours_and_keeps_plain_operations() {
    struct Unused;
    impl PsAnalyzer for Unused {
        fn analyze(&mut self, _: &PsRequest, _: u32) -> Verdict {
            Ok(())
        }
    }
    // 語の並び: `-` で始まる語はパラメーター、`$` で始まる語は動的な値
    let judge = |name: &str, words: &[&str]| {
        let mut ps = Unused;
        let cx = Ctx::new(CLI, &mut ps, Interp::PowerShell);
        let args: Vec<Arg> = words
            .iter()
            .map(|w| match (w.starts_with('-'), w.starts_with('$')) {
                (true, _) => Arg {
                    is_parameter: true,
                    raw: (*w).into(),
                    ..Default::default()
                },
                (_, true) => Arg {
                    raw: (*w).into(),
                    why: Some("W4".into()),
                    ..Default::default()
                },
                _ => Arg::literal(w),
            })
            .collect();
        super::guard::check(&cx, &Arg::literal(name), &args)
    };
    let denied: &[(&str, &[&str])] = &[
        ("New-Item", &["-Path", r"alias:\q", "-Value", "iex"]),
        (
            "New-Item",
            &["-Path", r"Alias:\", "-Name", "q", "-Value", "iex"],
        ),
        ("ni", &["alias:/q", "-Value", "iex"]),
        ("Set-Item", &["-Path", "Alias:q", "-Value", "Remove-Item"]),
        (
            "New-Item",
            &["-Path", r"function:\q", "-Value", "Remove-Item x"],
        ),
        (
            "New-Item",
            &[
                "-Path",
                r"Microsoft.PowerShell.Core\Alias::q",
                "-Value",
                "iex",
            ],
        ),
        ("Set-Location", &["alias:"]),
        ("cd", &[r"function:\"]),
        ("New-Item", &["-Path", "$p", "-Value", "iex"]),
        ("si", &["-Path", "$p", "-Value", "Invoke-Expression"]),
        ("New-Item", &[r"alias:\q x", "-Value", "Remove-Item"]),
        (
            "New-Item",
            &[
                "-Path",
                r"Microsoft.PowerShell.Core\Alias::q x",
                "-Value",
                "iex",
            ],
        ),
        ("Copy-Item", &["alias:ri", "alias:q"]),
        (
            "Move-Item",
            &["-Path", "function:a", "-Destination", "function:b"],
        ),
    ];
    for (name, words) in denied {
        let err = judge(name, words).expect_err(&format!("{name} {words:?}"));
        assert_eq!(
            (err.category, err.node.as_str()),
            (cat::G1, ALIAS_DEF_NODE),
            "{name} {words:?}"
        );
    }
    let allowed: &[(&str, &[&str])] = &[
        ("New-Item", &["-Path", r".\alias", "-ItemType", "Directory"]),
        ("Get-ChildItem", &["alias:"]),
        ("Get-Alias", &[]),
        ("Test-Path", &["function:q x"]),
        ("Write-Output", &["echo alias:q"]),
        ("Set-Location", &[r"C:\work"]),
        ("New-Item", &["-Path", "$p", "-ItemType", "File"]),
    ];
    for (name, words) in allowed {
        assert!(judge(name, words).is_ok(), "{name} {words:?}");
    }
}

#[test]
fn pipe_name_depends_on_script_and_salt() {
    let (a, b) = (Client::new("a"), Client::new("b"));
    assert_ne!(a.pipe_name(), b.pipe_name());
    assert!(a.pipe_name().starts_with("prunlet-psast-"));
    assert_eq!(a.pipe_name(), Client::new("a").pipe_name());
}
