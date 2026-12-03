//! recordlessの単体テストと、外部検証スクリプト向けの契約。

use super::*;

mod before_recycle;
mod case_sensitive;
mod failure_reports;
mod immediate_replacement;
mod independence;
mod overlap;
mod oversize;
mod oversize_race;
mod parent_swap;
mod post_shell;
mod recovery_volume;
mod root_pin;
mod spawn_fault;
mod trailing_name;
mod tree_delete;

pub(super) use before_recycle::*;
use case_sensitive::*;
pub(super) use immediate_replacement::*;
pub(super) use independence::*;
pub(super) use oversize::*;
pub(super) use oversize_race::*;
pub(super) use parent_swap::*;
pub(super) use post_shell::*;
pub(super) use root_pin::*;
pub(super) use spawn_fault::*;
use trailing_name::verbatim;
use tree_delete::*;

/// 呼び出しごとに渡すテスト用のProbe。グローバルな状態を持たないため、テストは並列に走れる。
type ProbeCallback = Box<dyn Fn(Phase, &Path) -> Result<()> + Send + Sync>;
pub(super) struct FnProbe(ProbeCallback);
impl Probe for FnProbe {
    fn at(&self, phase: Phase, path: &Path) -> Result<()> {
        (self.0)(phase, path)
    }
}
pub(super) fn probe(
    callback: impl Fn(Phase, &Path) -> Result<()> + Send + Sync + 'static,
) -> FnProbe {
    FnProbe(Box::new(callback))
}
/// 指定のProbeで削除する。
pub(super) fn delete_probed(
    config: &Config,
    paths: &[PathBuf],
    dry_run: bool,
    recursive: bool,
    probe: &dyn Probe,
) -> Result<DeleteResult> {
    let workers = WorkerPool::new();
    let ctx = DeleteContext {
        config,
        progress: None,
        probe,
        workers: &workers,
    };
    delete_with(&ctx, paths, dry_run, recursive)
}
/// 指定のProbeで永久削除だけを実行する（`prepare`済みのrootを使うテスト用）。
pub(super) fn permanent_delete_probed(
    config: &Config,
    root: &mut Prepared,
    recursive: bool,
    started: &mut bool,
    probe: &dyn Probe,
) -> Result<()> {
    let workers = WorkerPool::new();
    let ctx = DeleteContext {
        config,
        progress: None,
        probe,
        workers: &workers,
    };
    permanent_delete(&ctx, root, recursive, None, started)
}

pub(super) fn fixture(label: &str) -> Result<PathBuf> {
    // TEMPはドライブ文字を問わず、リポジトリとCodex homeの外にある通常のドライブ絶対パスだけを使う。
    let temp = path::external_test_temp()?;
    let _parents = path::pin_directories(&temp)?;
    let root = temp.join(format!("{label}-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&root)?;
    eprintln!(
        "Retained native fixture for Prunlet cleanup: {}",
        root.display()
    );
    Ok(root)
}
