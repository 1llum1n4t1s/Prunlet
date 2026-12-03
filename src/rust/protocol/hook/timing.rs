//! フックの計時の記録（`docs/agents/hook-timing-log.md`）。時間切れが Prunlet の内側か外側かを、あとから切り分けるための追記専用の記録。
//! 保存先は config.json と同じフォルダーの `.prunlet-hook-timing.<UTC曜日0-6>.jsonl`。フォルダーは作らず、config.json は読まない。
//! コマンド本文・パス・環境変数は記録しない。記録の失敗はすべて無視し、判定・stdout・終了コードへ影響させない。
use super::powershell::PsStats;
use serde_json::{Value, json};
use std::{
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// 1日（曜日ごとの1ファイル）に追記してよい大きさの上限。超えたらその日は追記しない
const DAY_LIMIT: u64 = 4 * 1024 * 1024;
/// 1行の大きさの上限。超える行は書かない（1回の write_all が混ざらない範囲に収める）
const LINE_LIMIT: usize = 1024;
/// ID（tool_use_id・session_id）の最大文字数
const ID_LIMIT: usize = 64;
const DAY_MS: u64 = 86_400_000;

/// 1回のフックの要約（end 行の中身）
pub struct Summary {
    pub tool: &'static str,
    pub mode: &'static str,
    pub bytes: usize,
    pub stdin_ms: u64,
    pub inspect_ms: u64,
    pub ps: PsStats,
    pub verdict: &'static str,
    pub rule: Option<String>,
    pub deadline: bool,
    pub tool_use_id: Option<String>,
    pub session_id: Option<String>,
}

impl Default for Summary {
    /// 判定に至らなかった場合の値（入力の不正などは拒否）
    fn default() -> Summary {
        Summary {
            tool: "other",
            mode: "none",
            bytes: 0,
            stdin_ms: 0,
            inspect_ms: 0,
            ps: PsStats::default(),
            verdict: "deny",
            rule: None,
            deadline: false,
            tool_use_id: None,
            session_id: None,
        }
    }
}

impl Summary {
    /// 入力の `tool_use_id`・`session_id` を、安全な文字だけのときに限って取り込む
    pub fn take_ids(&mut self, input: &Value) {
        self.tool_use_id = clean_id(input.get("tool_use_id"));
        self.session_id = clean_id(input.get("session_id"));
    }
}

/// 英数字・`_`・`-`（UUID を通す）だけの 64 文字までの文字列だけを通す。それ以外は None
fn clean_id(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    let ok = !text.is_empty()
        && text.chars().count() <= ID_LIMIT
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    ok.then(|| text.to_owned())
}

/// 道具名を、記録してよい4種かそれ以外（`other`）にする
pub fn tool_label(name: &str) -> &'static str {
    match name {
        "Bash" => "Bash",
        "PowerShell" => "PowerShell",
        "exec_command" => "exec_command",
        "functions.exec_command" => "functions.exec_command",
        _ => "other",
    }
}

/// 1回のフックの計時。`begin` で入口の時刻を取り、`end` で要約を記録する
pub struct Timing {
    path: Option<PathBuf>,
    started: Instant,
    /// begin 行の記録までにかかった時間（入口から stdin の読取を始めるまで）
    startup_ms: u64,
    /// begin の UTC の日（UNIX 日数）。保存先の曜日と切り詰めの判定は end でも begin の日で行い、日付をまたいでも前日のファイルを切り詰めない
    day: u64,
}

impl Timing {
    /// 入口で呼ぶ。`config` の親フォルダーが無ければ記録しない（作らない）
    pub fn begin(config: &Path) -> Timing {
        let started = Instant::now();
        let now = unix_ms();
        let day = now / DAY_MS;
        let path = config
            .parent()
            .filter(|dir| dir.is_dir())
            .map(|dir| dir.join(file_name(now)));
        if let Some(path) = &path {
            append(path, &begin_line(now), day);
        }
        Timing {
            path,
            started,
            startup_ms: ms(started.elapsed()),
            day,
        }
    }

    /// 入口の時刻。判定の期限はここから数える
    pub fn started(&self) -> Instant {
        self.started
    }

    /// stdout を書き終えたあとに呼ぶ
    pub fn end(self, summary: &Summary) {
        let Some(path) = &self.path else { return };
        let now = unix_ms();
        let line = end_line(summary, self.startup_ms, ms(self.started.elapsed()), now);
        append(path, &line, self.day);
    }
}

fn ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, ms)
}

/// UNIX ミリ秒から UTC の曜日（日曜 0）。1970-01-01 は木曜
fn weekday(unix_ms: u64) -> u64 {
    (unix_ms / DAY_MS + 4) % 7
}

fn file_name(unix_ms: u64) -> String {
    format!(".prunlet-hook-timing.{}.jsonl", weekday(unix_ms))
}

fn begin_line(now: u64) -> String {
    json!({
        "v": 1, "ev": "begin", "pid": std::process::id(),
        "ver": env!("CARGO_PKG_VERSION"), "t": now, "created": process_created_ms(),
    })
    .to_string()
}

fn end_line(s: &Summary, startup_ms: u64, total_ms: u64, now: u64) -> String {
    json!({
        "v": 1, "ev": "end", "pid": std::process::id(), "t": now,
        "tool": s.tool, "mode": s.mode, "bytes": s.bytes,
        "ms": {"startup": startup_ms, "stdin": s.stdin_ms, "inspect": s.inspect_ms, "total": total_ms},
        "ps": {"calls": s.ps.calls, "spawned": s.ps.spawned, "busy": s.ps.busy, "ms": s.ps.ms, "outcome": s.ps.outcome},
        "verdict": s.verdict, "rule": s.rule, "deadline": s.deadline,
        "tool_use_id": s.tool_use_id, "session_id": s.session_id,
    })
    .to_string()
}

/// プロセスの作成時刻（UNIX ミリ秒）。Windows だけ取れる
#[cfg(windows)]
fn process_created_ms() -> Option<u64> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exit, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: 疑似ハンドルと有効な書き込み先だけを渡す
    let ok = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    };
    let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    // FILETIME は 1601 年からの 100ns。1970 年までの差は 11644473600 秒
    (ok != 0)
        .then_some(ticks / 10_000)
        .and_then(|t| t.checked_sub(11_644_473_600_000))
}

#[cfg(not(windows))]
fn process_created_ms() -> Option<u64> {
    None
}

/// 通常のファイルで、シンボリックリンク・reparse point・ハードリンク（数 2 以上）でないか
#[cfg(windows)]
fn is_plain(file: &File) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        GetFileInformationByHandle,
    };
    // SAFETY: 構造体は 0 で初期化でき、ハンドルは開いた File のもの
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), &mut info) };
    ok != 0
        && info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) == 0
        && info.nNumberOfLinks == 1
}

#[cfg(unix)]
fn is_plain(file: &File) -> bool {
    use std::os::unix::fs::MetadataExt;
    file.metadata().is_ok_and(|m| m.is_file() && m.nlink() == 1)
}

/// リンクをたどらずに開き、通常のファイルだと確かめられたものだけを返す
fn open_plain(path: &Path, append: bool) -> Option<File> {
    let mut options = OpenOptions::new();
    if append {
        options.append(true).create(true);
    } else {
        options.write(true);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT: リンク先ではなくリンク自体を開き、属性で弾く
        options.custom_flags(0x0020_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options.open(path).ok()?;
    is_plain(&file).then_some(file)
}

/// 1行を追記する。`today` は UTC の日（UNIX 日数）。ファイルの更新日が今日でなければ、先に切り詰める（削除はしない）。
/// 大きさが上限以上なら何もしない。失敗はすべて無視する
fn append(path: &Path, line: &str, today: u64) {
    if line.len() >= LINE_LIMIT {
        return;
    }
    let _ = try_append(path, line, today);
}

fn try_append(path: &Path, line: &str, today: u64) -> Option<()> {
    let file = open_plain(path, true)?;
    let meta = file.metadata().ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let mut size = meta.len();
    if ms(modified) / DAY_MS != today {
        // 古い日の記録。別の開き方（書込み）で通常のファイルかを確かめ直してから切り詰める
        open_plain(path, false)?.set_len(0).ok()?;
        size = 0;
    }
    if size >= DAY_LIMIT {
        return None;
    }
    let mut text = String::with_capacity(line.len() + 1);
    text.push_str(line);
    text.push('\n');
    // 1回の書込みで1行を追記する（追記モードなので、並行して動く別プロセスの行と混ざらない）
    (&file).write_all(text.as_bytes()).ok()
}

#[cfg(test)]
mod tests;
