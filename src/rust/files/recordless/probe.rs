//! 削除の途中段階を観測・妨害するProbe。呼び出しごとに`DeleteContext`で渡し、グローバルな注入を持たない。

use super::*;

/// Probeが呼ばれる段階。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Shellへ投入する直前（固定元の再検査を終えた後）。
    BeforeShell,
    /// Shellが返した移動先を観測した直後。
    ShellResultObserved,
    /// 移動先が固定元と同じ実体だと確認した直後。
    ShellResultVerified,
    /// Shellが永久削除を許した直後（理由を問わない）。
    ShellPermanentPermitted,
    /// Shellがサイズ超過で永久削除を許した直後。
    ShellSizePermanentPermitted,
    /// Shellが即時削除設定で永久削除を許した直後。
    ShellSettingPermanentPermitted,
    /// Shell完了後、元の固定handleを調べる直前。
    AfterShellVerification,
    /// 永久削除の対象1件の開始直前。
    PermanentRootStart,
    /// 永久削除の対象1件の完了直後。
    PermanentRootFinished,
    /// 永久削除のツリー捕捉直後。
    PermanentAfterCapture,
    /// 永久削除の各entryを固定した直後（削除の直前）。
    PermanentChildPinned,
    /// 永久削除の各entryの削除を確認した直後。
    PermanentChildFinished,
    /// Shell workerのthreadを起動する直前。`Err`は起動失敗として扱う。
    SpawnShellWorker,
    /// 永久削除workerのthreadを起動する直前。`Err`は起動失敗として扱う。
    SpawnPermanentWorker,
}

/// 削除の途中段階で呼ばれる。本番は何もしない（`NoProbe`）。`Err`はその段階の失敗として扱う。
pub(crate) trait Probe: Send + Sync {
    fn at(&self, phase: Phase, path: &Path) -> Result<()>;
}

/// 本番で使う、何もしないProbe。
pub(crate) struct NoProbe;
impl Probe for NoProbe {
    fn at(&self, _phase: Phase, _path: &Path) -> Result<()> {
        Ok(())
    }
}

/// 1回の削除要求の文脈。呼び出しごとに作り、グローバルな状態を持たない。
pub(crate) struct DeleteContext<'a> {
    pub(crate) config: &'a Config,
    pub(crate) progress: Option<Progress>,
    pub(crate) probe: &'a dyn Probe,
    /// workerの上限を数える枠。
    pub(crate) workers: &'a WorkerPool,
}
