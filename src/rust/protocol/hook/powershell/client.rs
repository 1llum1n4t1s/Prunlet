//! 常駐 pwsh（analyzer.ps1）への接続・起動・期限・再試行。要求ごとに接続して1行を送り、1行を受ける。
//! 常駐が無ければ pwsh を切り離して起動し、パイプが現れるまで再試行する。期限を過ぎたら解析不能（S11）として None を返す。
use super::peer;
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// 解析器の本文（パイプ名の hash に入るため、本文を変えると別の常駐になる）
pub const SCRIPT: &str = include_str!("analyzer.ps1");
/// 出力の形の規約版（analyzer.ps1 の先頭コメントと揃える）
const CONVENTION: &str = "v1";
/// 常駐が最後の要求から自終了するまでの秒数
const IDLE_SECS: u32 = 600;
/// 起動後にパイプへ接続できるまでの上限（Linux ランナーの pwsh は初回起動が3秒を超えることがある）
const CONNECT: Duration = Duration::from_secs(6);
/// 接続後に応答を受けるまでの上限（初回の応答が2秒を超えることがある）
const REQUEST: Duration = Duration::from_secs(3);
/// 全体の上限（入口の安全網 `hook::DEADLINE` はこれより長くする）
const TOTAL: Duration = Duration::from_secs(8);
/// 未待受・混雑の再試行間隔
const RETRY: Duration = Duration::from_millis(20);

/// 接続の1回の結果
enum Attempt {
    Reply(String),
    /// パイプがまだ無い（常駐が未起動・起動中）
    Absent,
    /// パイプはあるが接続を受けられない（待受の再作成中など）
    Busy,
    Failed,
}

/// 計時の記録（`hook::timing`）へ渡す、常駐 pwsh との通信の統計の写し
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PsStats {
    /// 要求の回数
    pub calls: u32,
    /// pwsh を起動した回数
    pub spawned: u32,
    /// パイプが混雑していて再試行した回数
    pub busy: u32,
    /// 要求にかかった時間の合計（ミリ秒）
    pub ms: u64,
    /// 最後の要求の結末
    pub outcome: &'static str,
}

impl Default for PsStats {
    fn default() -> PsStats {
        PsStats {
            calls: 0,
            spawned: 0,
            busy: 0,
            ms: 0,
            outcome: "none",
        }
    }
}

/// 結末の名前（`Stats::outcome` の添字）
const OUTCOMES: [&str; 6] = [
    "none",
    "reply",
    "failed",
    "spawn_failed",
    "connect_timeout",
    "total_timeout",
];
const REPLY: u8 = 1;
const FAILED: u8 = 2;
const SPAWN_FAILED: u8 = 3;
const CONNECT_TIMEOUT: u8 = 4;
const TOTAL_TIMEOUT: u8 = 5;

/// 複製した Client・判定のスレッドの間で共有する統計
#[derive(Default)]
struct Stats {
    calls: AtomicU32,
    spawned: AtomicU32,
    busy: AtomicU32,
    ms: AtomicU64,
    outcome: AtomicU8,
}

#[derive(Clone)]
pub struct Client {
    pipe: String,
    idle_secs: u32,
    program: String,
    stats: Arc<Stats>,
}

impl Client {
    /// 既定の常駐。`salt` が違えば別の常駐になる（テストが本物の常駐と混ざらないように使う）
    pub fn new(salt: &str) -> Client {
        Client::with_idle(salt, IDLE_SECS)
    }

    pub fn with_idle(salt: &str, idle_secs: u32) -> Client {
        let digest = Sha256::digest(format!("{SCRIPT}\n{CONVENTION}\n{salt}"));
        let hash = hex::encode(digest);
        Client {
            pipe: format!("prunlet-psast-{}-{}", account_id(), &hash[..16]),
            idle_secs,
            program: "pwsh".into(),
            stats: Arc::default(),
        }
    }

    /// これまでの通信の統計の写し
    pub fn stats(&self) -> PsStats {
        let s = &self.stats;
        let outcome = OUTCOMES
            .get(usize::from(s.outcome.load(Ordering::Relaxed)))
            .copied()
            .unwrap_or("none");
        PsStats {
            calls: s.calls.load(Ordering::Relaxed),
            spawned: s.spawned.load(Ordering::Relaxed),
            busy: s.busy.load(Ordering::Relaxed),
            ms: s.ms.load(Ordering::Relaxed),
            outcome,
        }
    }

    /// 起動する実行ファイルを差し替える（pwsh が無い環境のテスト用）
    #[cfg(test)]
    pub fn with_program(mut self, program: &str) -> Client {
        self.program = program.into();
        self
    }

    /// 常駐がパイプで待受中か（接続だけ試し、要求は送らない）
    #[cfg(test)]
    pub fn is_listening(&self) -> bool {
        connect(&self.pipe).is_ok()
    }

    #[cfg(test)]
    pub fn pipe_name(&self) -> &str {
        &self.pipe
    }

    /// 要求を送って応答の1行を返す。常駐が無ければ起動する。期限内に得られなければ None
    pub fn request(&self, code: &str, sentinel: bool) -> Option<String> {
        self.run(code, sentinel, None)
    }

    /// テスト用: `request` と同じ動作で、試行ごとの経過を `trace` へ記録する
    #[cfg(test)]
    pub fn request_traced(&self, code: &str, sentinel: bool, trace: &mut Trace) -> Option<String> {
        self.run(code, sentinel, Some(trace))
    }

    /// 統計を更新しながら `exchange_loop` を行う
    fn run(&self, code: &str, sentinel: bool, trace: Option<&mut Trace>) -> Option<String> {
        let begun = Instant::now();
        self.stats.calls.fetch_add(1, Ordering::Relaxed);
        let (reply, outcome) = self.exchange_loop(code, sentinel, trace);
        let took = u64::try_from(begun.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.stats.ms.fetch_add(took, Ordering::Relaxed);
        self.stats.outcome.store(outcome, Ordering::Relaxed);
        reply
    }

    /// 応答（または None）と、結末の番号を返す
    fn exchange_loop(
        &self,
        code: &str,
        sentinel: bool,
        mut trace: Option<&mut Trace>,
    ) -> (Option<String>, u8) {
        let line = format!("{}\n", serde_json::json!({"code": code, "sent": sentinel}));
        let start = Instant::now();
        let mut spawned_at: Option<Instant> = None;
        while start.elapsed() < TOTAL {
            match self.attempt(&line, TOTAL - start.elapsed(), &mut trace) {
                Attempt::Reply(r) => return (Some(r), REPLY),
                Attempt::Failed => return (None, FAILED),
                Attempt::Absent => {
                    if spawned_at.is_none() {
                        // pwsh が無いなど起動できないときは、CONNECT まで待たずに拒否する
                        if !self.spawn(&mut trace) {
                            return (None, SPAWN_FAILED);
                        }
                        self.stats.spawned.fetch_add(1, Ordering::Relaxed);
                        spawned_at = Some(Instant::now());
                    }
                    let at = spawned_at.unwrap_or_else(Instant::now);
                    if at.elapsed() > CONNECT {
                        note(&mut trace, || "CONNECT の期限切れ".into());
                        return (None, CONNECT_TIMEOUT);
                    }
                }
                Attempt::Busy => {
                    self.stats.busy.fetch_add(1, Ordering::Relaxed);
                    note(&mut trace, || "connect: busy".into());
                }
            }
            std::thread::sleep(RETRY);
        }
        note(&mut trace, || "TOTAL の期限切れ".into());
        (None, TOTAL_TIMEOUT)
    }

    /// pwsh を切り離して起動する。標準入出力は null。起動できたかを返す
    fn spawn(&self, trace: &mut Option<&mut Trace>) -> bool {
        let mut cmd = self.command();
        detach(&mut cmd);
        if let Some(t) = trace.as_deref_mut() {
            t.redirect_stderr(&mut cmd);
        }
        let _guard = StdHandlesPrivate::new();
        let began = Instant::now();
        let result = cmd.spawn();
        let started = result.is_ok();
        if let Some(t) = trace.as_deref_mut() {
            t.spawned(result, began.elapsed());
        }
        started
    }

    /// 常駐の起動コマンド。作業フォルダーは固定の場所にし、フック起動時の作業フォルダーを常駐が握り続けて削除・改名を妨げないようにする
    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-NoLogo",
            "-Command",
            SCRIPT,
        ])
        .env("PRUNLET_PSAST_PIPE", &self.pipe)
        .env("PRUNLET_PSAST_IDLE", self.idle_secs.to_string())
        .current_dir(neutral_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        cmd
    }

    /// 接続できて、相手が自分と同じアカウントのプロセスのときだけ接続を返す。確認できなければ偽サーバーとして失敗にする
    fn connect_verified(&self, trace: &mut Option<&mut Trace>) -> Result<Stream, Attempt> {
        let stream = match connect_io(&self.pipe) {
            Ok(s) => s,
            Err(e) => {
                note(trace, || {
                    format!("connect: {:?} errno={:?}", e.kind(), e.raw_os_error())
                });
                return Err(classify(&e));
            }
        };
        let ok = peer::is_account(&stream, &account_id());
        note(trace, || format!("connected, peer_ok={ok}"));
        if ok { Ok(stream) } else { Err(Attempt::Failed) }
    }

    /// テスト用: 接続して、相手のアカウントが `expected` かを返す（接続できなければ None）
    #[cfg(test)]
    pub fn peer_matches(&self, expected: &str) -> Option<bool> {
        let start = Instant::now();
        loop {
            match connect(&self.pipe) {
                Ok(s) => return Some(peer::is_account(&s, expected)),
                Err(Attempt::Busy) if start.elapsed() < CONNECT => std::thread::sleep(RETRY),
                Err(_) => return None,
            }
        }
    }

    #[cfg(test)]
    pub fn spawn_command(&self) -> Command {
        self.command()
    }

    #[cfg(test)]
    pub fn own_account(&self) -> String {
        account_id()
    }

    fn attempt(&self, line: &str, left: Duration, trace: &mut Option<&mut Trace>) -> Attempt {
        let stream = match self.connect_verified(trace) {
            Ok(s) => s,
            Err(kind) => return kind,
        };
        let (tx, rx) = mpsc::channel();
        let data = line.to_string();
        // 応答が来ない常駐に塞がれないよう、入出力は別スレッドで行い、期限で見捨てる
        std::thread::spawn(move || {
            let _ = tx.send(exchange(stream, &data));
        });
        match rx.recv_timeout(REQUEST.min(left)) {
            Ok(Some(reply)) => {
                note(trace, || "exchange: 応答あり".into());
                Attempt::Reply(reply)
            }
            Ok(None) => {
                note(trace, || "exchange: EOF または入出力エラー".into());
                Attempt::Failed
            }
            Err(_) => {
                note(trace, || "exchange: REQUEST の期限切れ".into());
                Attempt::Failed
            }
        }
    }
}

/// 記録先があるときだけ文を作って記録する（本番では記録先が無い）
fn note(trace: &mut Option<&mut Trace>, text: impl FnOnce() -> String) {
    if let Some(t) = trace.as_deref_mut() {
        t.note(text());
    }
}

/// 本番では使わない記録先（`request` は None を渡す）
#[cfg(not(test))]
#[allow(dead_code)]
pub struct Trace;

#[cfg(not(test))]
impl Trace {
    fn note(&mut self, _: String) {}
    fn redirect_stderr(&mut self, _: &mut Command) {}
    fn spawned(&mut self, _: std::io::Result<std::process::Child>, _: Duration) {}
}

/// テスト用: 要求の試行ごとの経過と、起動した子・ソケットの状態を残し、失敗の診断文にする
#[cfg(test)]
pub struct Trace {
    start: Instant,
    lines: Vec<String>,
    child: Option<std::process::Child>,
    err_path: Option<std::path::PathBuf>,
    socket: std::path::PathBuf,
    program: String,
}

#[cfg(test)]
impl Trace {
    pub fn new(client: &Client) -> Trace {
        Trace {
            start: Instant::now(),
            lines: Vec::new(),
            child: None,
            err_path: None,
            socket: socket_path(&client.pipe),
            program: client.program.clone(),
        }
    }

    fn note(&mut self, text: String) {
        self.lines
            .push(format!("[{}ms] {text}", self.start.elapsed().as_millis()));
    }

    /// 子の stderr を TMPDIR 内のファイルへ向ける（Unix のみ。Windows は null のまま）
    fn redirect_stderr(&mut self, cmd: &mut Command) {
        #[cfg(unix)]
        {
            let path = std::env::temp_dir().join(format!(
                "psast-trace-{}-{}.err",
                std::process::id(),
                self.start.elapsed().as_nanos()
            ));
            if let Ok(file) = std::fs::File::create(&path) {
                cmd.stderr(Stdio::from(file));
                self.err_path = Some(path);
            }
        }
        #[cfg(not(unix))]
        let _ = cmd;
    }

    fn spawned(&mut self, result: std::io::Result<std::process::Child>, took: Duration) {
        match result {
            Ok(child) => {
                self.note(format!("spawn: ok pid={} took={took:?}", child.id()));
                self.child = Some(child);
            }
            Err(e) => self.note(format!("spawn: error {e} took={took:?}")),
        }
    }

    /// 試行の記録だけ（pwsh を起動しない）
    #[cfg(unix)]
    pub fn lines(&self) -> String {
        self.lines.join("\n")
    }

    /// 記録・子の終了状態・stderr の末尾・ソケットの有無・pwsh の版と所要時間をまとめる
    pub fn report(&mut self) -> String {
        let mut out = self.lines.join("\n");
        let child = self
            .child
            .as_mut()
            .map(|c| format!("pid={} try_wait={:?}", c.id(), c.try_wait()))
            .unwrap_or_else(|| "起動していない".into());
        out.push_str(&format!("\nchild: {child}"));
        let tail = self
            .err_path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .map(|b| String::from_utf8_lossy(&b[b.len().saturating_sub(2000)..]).into_owned());
        out.push_str(&format!("\nstderr tail: {tail:?}"));
        out.push_str(&format!(
            "\nsocket {:?} exists={}",
            self.socket,
            self.socket.exists()
        ));
        let began = Instant::now();
        let version = Command::new(&self.program)
            .args([
                "-NoProfile",
                "-Command",
                "$PSVersionTable.PSVersion.ToString()",
            ])
            .stdin(Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        out.push_str(&format!(
            "\npwsh version probe: {version:?} took={:?}",
            began.elapsed()
        ));
        out
    }
}

#[cfg(test)]
impl Drop for Trace {
    fn drop(&mut self) {
        if let Some(p) = &self.err_path {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// テスト用: 冷起動を行うテスト同士を直列にするロック。poison したら取り直す
#[cfg(test)]
pub fn cold_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn exchange(mut stream: Stream, data: &str) -> Option<String> {
    stream.write_all(data.as_bytes()).ok()?;
    stream.flush().ok()?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).ok()?;
    reply.ends_with('\n').then(|| reply.trim_end().to_string())
}

/// 常駐の作業フォルダー。Windows はシステムフォルダー、Unix は `/`
#[cfg(windows)]
pub fn neutral_dir() -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| r"C:\Windows".into());
    std::path::Path::new(&root).join("System32")
}

#[cfg(unix)]
pub fn neutral_dir() -> std::path::PathBuf {
    "/".into()
}

#[cfg(windows)]
type Stream = std::fs::File;
#[cfg(unix)]
type Stream = std::os::unix::net::UnixStream;

#[cfg(windows)]
fn account_id() -> String {
    crate::platform::windows::security::current_user_sid().unwrap_or_else(|_| "unknown".into())
}

#[cfg(unix)]
fn account_id() -> String {
    // SAFETY: getuid は引数も失敗もない
    unsafe { libc::getuid() }.to_string()
}

/// 常駐 pwsh の起動中だけ、このプロセスの標準入出力を子へ継承させない。
/// Windows の CreateProcess は継承可能なハンドルをすべて子へ渡すため、フックの標準出力のパイプが
/// 常駐 pwsh に残り、呼び出し側が EOF を待ち続ける（アイドル終了まで最大 600 秒）。
#[cfg(windows)]
struct StdHandlesPrivate {
    saved: Vec<(isize, u32)>,
    _lock: std::sync::MutexGuard<'static, ()>,
}

#[cfg(windows)]
impl StdHandlesPrivate {
    fn new() -> Self {
        use windows_sys::Win32::Foundation::{
            GetHandleInformation, HANDLE_FLAG_INHERIT, SetHandleInformation,
        };
        use windows_sys::Win32::System::Console::{
            GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
        };
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut saved = Vec::new();
        for id in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            // SAFETY: 取得したハンドルを読み書きするだけで、閉じない。無効値は GetHandleInformation が失敗する
            unsafe {
                let h = GetStdHandle(id);
                let mut flags = 0u32;
                if !h.is_null()
                    && GetHandleInformation(h, &mut flags) != 0
                    && flags & HANDLE_FLAG_INHERIT != 0
                {
                    SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
                    saved.push((h as isize, flags));
                }
            }
        }
        Self { saved, _lock: lock }
    }
}

#[cfg(windows)]
impl Drop for StdHandlesPrivate {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
        for (h, _) in &self.saved {
            // SAFETY: new で継承可能だったハンドルを元へ戻すだけ
            unsafe { SetHandleInformation(*h as _, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
        }
    }
}

#[cfg(not(windows))]
struct StdHandlesPrivate;

#[cfg(not(windows))]
impl StdHandlesPrivate {
    fn new() -> Self {
        Self
    }
}

#[cfg(windows)]
fn detach(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    // コンソール窓を出さないことだけを指定する（ジョブからの離脱・DETACHED_PROCESS は使わない）
    cmd.creation_flags(0x0800_0000);
}

#[cfg(unix)]
fn detach(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
}

/// テストの診断用: 接続先のパス
#[cfg(all(test, windows))]
fn socket_path(pipe: &str) -> std::path::PathBuf {
    format!(r"\\.\pipe\{pipe}").into()
}

/// .NET の名前付きパイプは Unix では一時フォルダーの CoreFxPipe_<名前> のソケットになる
#[cfg(unix)]
fn socket_path(pipe: &str) -> std::path::PathBuf {
    let dir = std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".into());
    std::path::Path::new(&dir).join(format!("CoreFxPipe_{pipe}"))
}

#[cfg(test)]
fn connect(pipe: &str) -> Result<Stream, Attempt> {
    connect_io(pipe).map_err(|e| classify(&e))
}

#[cfg(windows)]
fn connect_io(pipe: &str) -> std::io::Result<Stream> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!(r"\\.\pipe\{pipe}"))
}

#[cfg(windows)]
fn classify(e: &std::io::Error) -> Attempt {
    const FILE_NOT_FOUND: i32 = 2;
    const PIPE_BUSY: i32 = 231;
    const NO_DATA: i32 = 232;
    match e.raw_os_error() {
        Some(FILE_NOT_FOUND) => Attempt::Absent,
        Some(PIPE_BUSY | NO_DATA) => Attempt::Busy,
        _ => Attempt::Failed,
    }
}

#[cfg(unix)]
fn connect_io(pipe: &str) -> std::io::Result<Stream> {
    Stream::connect(socket_path(pipe))
}

#[cfg(unix)]
fn classify(e: &std::io::Error) -> Attempt {
    use std::io::ErrorKind;
    match e.kind() {
        // idle終了した常駐はソケットのファイルを残すため、接続拒否は未起動として扱う。
        // 新しく起動したpwshの.NETは古いソケットを消してからbindするので、再起動できる
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => Attempt::Absent,
        ErrorKind::WouldBlock => Attempt::Busy,
        _ => Attempt::Failed,
    }
}
