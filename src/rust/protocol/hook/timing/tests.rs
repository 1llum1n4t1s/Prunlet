use super::*;
use std::fs;
use std::sync::atomic::{AtomicU32, Ordering};

/// 一時置き場（リポジトリの外）に作る隔離フォルダー。落ちたときも片付く
struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Fixture {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "prunlet-timing-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).expect("隔離フォルダーを作れる");
        Fixture(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join("log.jsonl")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const TODAY: u64 = 20_000;

#[test]
fn weekday_counts_from_sunday_in_utc() {
    // 1970-01-01 は木曜、2000-01-02 は日曜、2026-12-05 は土曜
    assert_eq!(weekday(0), 4);
    assert_eq!(weekday(946_771_200_000), 0);
    assert_eq!(weekday(1_796_428_800_000), 6);
    assert_eq!(weekday(DAY_MS - 1), 4);
    assert_eq!(weekday(DAY_MS), 5);
}

/// 同じ行を2回追記すると2行になる（二重の呼び出しで失われず、混ざらない）
#[test]
fn append_twice_keeps_both_lines() {
    let fx = Fixture::new();
    let today = unix_ms() / DAY_MS;
    append(&fx.file(), r#"{"a":1}"#, today);
    append(&fx.file(), r#"{"a":1}"#, today);
    assert_eq!(
        fs::read_to_string(fx.file()).unwrap(),
        "{\"a\":1}\n{\"a\":1}\n"
    );
}

/// 保存先のフォルダーが無い・書けないときは、作らず、記録せず、パニックもしない
#[test]
fn missing_folder_is_not_created_and_not_an_error() {
    let fx = Fixture::new();
    let config = fx.0.join("absent").join("config.json");
    let timing = Timing::begin(&config);
    timing.end(&Summary::default());
    assert!(!fx.0.join("absent").exists());
    // フォルダーのあるべき場所がファイルなら、開けず黙って諦める
    let blocker = fx.file();
    fs::write(&blocker, "x").unwrap();
    append(&blocker.join("child"), "{}", unix_ms() / DAY_MS);
    assert_eq!(fs::read_to_string(&blocker).unwrap(), "x");
}

/// 更新日が今日でないファイルは、切り詰めてから書く
#[test]
fn stale_file_is_truncated_before_writing() {
    let fx = Fixture::new();
    fs::write(fx.file(), "old\nold\n").unwrap();
    let old = OpenOptions::new().write(true).open(fx.file()).unwrap();
    old.set_modified(UNIX_EPOCH + Duration::from_millis((TODAY - 3) * DAY_MS))
        .unwrap();
    drop(old);
    append(&fx.file(), "{\"new\":1}", TODAY);
    assert_eq!(fs::read_to_string(fx.file()).unwrap(), "{\"new\":1}\n");
    // 同じ日の2回目は切り詰めない（更新日は書込みで今に進むため、今日の扱いで確かめる）
    let now_day = unix_ms() / DAY_MS;
    append(&fx.file(), "{\"new\":2}", now_day);
    assert_eq!(
        fs::read_to_string(fx.file()).unwrap(),
        "{\"new\":1}\n{\"new\":2}\n"
    );
}

/// end は begin の日で切り詰めを判定する。日付をまたいで end が呼ばれても、begin の日のファイルは切り詰めない
#[test]
fn end_uses_the_day_of_begin() {
    let fx = Fixture::new();
    fs::write(fx.file(), "begin\n").unwrap();
    let file = OpenOptions::new().write(true).open(fx.file()).unwrap();
    file.set_modified(UNIX_EPOCH + Duration::from_millis(TODAY * DAY_MS))
        .unwrap();
    drop(file);
    let timing = Timing {
        path: Some(fx.file()),
        started: Instant::now(),
        startup_ms: 0,
        day: TODAY,
    };
    timing.end(&Summary::default());
    let text = fs::read_to_string(fx.file()).unwrap();
    assert!(text.starts_with("begin\n{"), "{text}");
    assert_eq!(text.lines().count(), 2);
}

/// UUID（`-` を含む）の ID を通す
#[test]
fn uuid_ids_are_kept() {
    let id = "123e4567-e89b-12d3-a456-426614174000";
    assert_eq!(clean_id(Some(&json!(id))).as_deref(), Some(id));
    assert!(clean_id(Some(&json!("a b"))).is_none());
}

/// 4 MiB 以上になったら、その日は追記しない
#[test]
fn append_stops_at_the_day_limit() {
    let fx = Fixture::new();
    let full = fs::File::create(fx.file()).unwrap();
    full.set_len(DAY_LIMIT).unwrap();
    drop(full);
    append(&fx.file(), "{\"late\":1}", unix_ms() / DAY_MS);
    assert_eq!(fs::metadata(fx.file()).unwrap().len(), DAY_LIMIT);
}

/// 1 KiB 以上の行は書かない
#[test]
fn oversized_line_is_dropped() {
    let fx = Fixture::new();
    append(&fx.file(), &"x".repeat(LINE_LIMIT), unix_ms() / DAY_MS);
    assert!(!fx.file().exists());
}

/// ハードリンク（リンク数 2 以上）のファイルへは書かない
#[test]
fn hard_linked_file_is_refused() {
    let fx = Fixture::new();
    let target = fx.0.join("target.txt");
    fs::write(&target, "keep").unwrap();
    fs::hard_link(&target, fx.file()).unwrap();
    append(&fx.file(), "{\"x\":1}", unix_ms() / DAY_MS);
    assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
}

/// シンボリックリンクは、リンク先へ書かない
#[test]
fn symlink_is_refused() {
    let fx = Fixture::new();
    let target = fx.0.join("target.txt");
    fs::write(&target, "keep").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, fx.file()).unwrap();
    // Windows のファイルのシンボリックリンクは特権が要るため、特権の要らないジャンクションで代える
    // （ジャンクションはフォルダー向けなので、リンク先のフォルダーに何も書かれないことだけを確かめる）
    #[cfg(windows)]
    {
        let dir = fx.0.join("dir");
        fs::create_dir(&dir).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(fx.file())
            .arg(&dir)
            .output()
            .unwrap();
        assert!(made.status.success(), "ジャンクションを作れる");
    }
    append(&fx.file(), "{\"x\":1}", unix_ms() / DAY_MS);
    assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
    #[cfg(windows)]
    assert_eq!(fs::read_dir(fx.0.join("dir")).unwrap().count(), 0);
}

/// 本文・パス・不正な ID は、記録に出ない。ID は英数字と `_` の 64 文字までだけ通す
#[test]
fn record_has_no_body_and_ids_are_filtered() {
    let marker = "SECRET-BODY-MARKER";
    let mut summary = Summary::default();
    summary.take_ids(&json!({
        "tool_use_id": "toolu_01ABC",
        "session_id": format!("bad id {marker}"),
        "tool_input": {"command": marker},
        "cwd": marker,
    }));
    let line = end_line(&summary, 1, 2, 3);
    assert!(!line.contains(marker), "{line}");
    let value: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(value["tool_use_id"], "toolu_01ABC");
    assert!(value["session_id"].is_null());
    assert!(clean_id(Some(&json!("a".repeat(65)))).is_none());
    assert!(clean_id(Some(&json!("a".repeat(64)))).is_some());
    assert!(line.len() < LINE_LIMIT);
}
