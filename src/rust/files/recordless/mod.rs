use super::{
    PathLimit,
    coordination::{self, GLOBAL_WORKERS, WorkerPool, WorkerSlot},
};
use crate::{
    config::Config,
    platform::windows::{
        self as native, FileIdentity, PinnedFile,
        path::{self, DirectoryLease},
        recycle::{self, ImmediateDeleteSetting, RecycleOutcome},
        security,
    },
    service::Progress,
};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(test)]
use std::sync::{Arc, Mutex};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};
#[cfg(test)]
use windows_sys::Win32::Foundation::GENERIC_WRITE;
use windows_sys::Win32::Storage::FileSystem::*;

mod diagnosis;
mod observe;
mod probe;
mod recycle_step;
#[cfg(test)]
mod tests;
mod tree;
#[cfg(test)]
mod verification;

use super::decide;
pub use diagnosis::*;
pub use observe::*;
pub(crate) use probe::*;
use recycle_step::*;
use tree::*;
#[cfg(test)]
pub(super) use verification::*;

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DeleteItem {
    pub path: String,
    pub kind: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DeleteResult {
    pub dry_run: bool,
    pub items: Vec<DeleteItem>,
    pub warnings: Vec<String>,
}
pub fn validate_config(config: &Config) -> Result<()> {
    let root = path::absolute(Path::new(&config.data.backup_directory))?;
    let actual = path::resolve(&root, false, false)?;
    let lease = path::pin_directories(&actual)?;
    for fixed in lease.handles {
        fixed.reject_case_sensitive()?;
    }
    let mut roots = BTreeSet::new();
    for (key, value) in &config.data.volume_recovery_directories {
        let key = path::absolute(Path::new(key))?;
        if key.to_string_lossy().len() != 3 || !roots.insert(key.to_string_lossy().to_uppercase()) {
            bail!("Volume recovery keys must be distinct local drive roots");
        }
        path::absolute(Path::new(value))?;
    }
    Ok(())
}
fn missing(error: &anyhow::Error) -> bool {
    error.chain().any(|e| {
        e.downcast_ref::<std::io::Error>()
            .is_some_and(|e| matches!(e.raw_os_error(), Some(2 | 3)))
    })
}
pub fn normalize_paths(config: &Config, args: &Value, limit: PathLimit) -> Result<Vec<PathBuf>> {
    let input = args
        .get("paths")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("paths must be an array"))?;
    if input.is_empty() || input.len() > limit.count() {
        bail!(match limit {
            PathLimit::Sync => super::sync_count_error(limit.count()),
        });
    }
    let metadata = path::resolve(Path::new(&config.data.backup_directory), false, false)?;
    let result = input
        .iter()
        .map(|value| normalize_one(&metadata, value))
        .collect::<Result<Vec<_>>>()?;
    reject_overlapping(&result)?;
    Ok(result)
}
/// 要求の1件を、祖先の解決先に置き換えた絶対パスへ正規化し、中央metadataとの関係を拒否する。
fn normalize_one(metadata: &Path, value: &Value) -> Result<PathBuf> {
    let value = value
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("Each path must be a string"))?;
    let normalized = path::file_delete_absolute(Path::new(value))?;
    if normalized.to_string_lossy().len() == 3 {
        bail!("Drive root deletion is not permitted");
    }
    let (final_path, directory) = resolve_target(&normalized)?;
    // 共通lockを新設する前に中央metadataとその祖先を拒否する。
    if path::within(&final_path, metadata) || (directory && path::within(metadata, &final_path)) {
        bail!("Target path is inside or contains the metadata recovery directory");
    }
    Ok(final_path)
}
/// 祖先を解決し、対象が実在すればその最終パスと、フォルダーかどうかを返す。
fn resolve_target(normalized: &Path) -> Result<(PathBuf, bool)> {
    let parent = path::resolve(
        normalized
            .parent()
            .ok_or_else(|| anyhow::anyhow!("Target has no parent"))?,
        true,
        false,
    )?;
    let final_path = parent.join(
        normalized
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("Target has no name"))?,
    );
    let Some(fixed) = inspect(&final_path)? else {
        return Ok((final_path, false));
    };
    // `final_path`は列挙名用の緩い規則で返すため、要求rootには外部入力用の規則を改めて課す。
    let actual = path::file_delete_absolute(&fixed.final_path()?)?;
    Ok((actual, fixed.initial_identity().is_directory()))
}
/// 重複・親子関係にある対象を拒否する。判定は`path::within`と同じで、正規化は対象ごとに1回だけ行う。
fn reject_overlapping(paths: &[PathBuf]) -> Result<()> {
    let keys: Vec<path::OverlapKey> = paths.iter().map(|p| path::OverlapKey::new(p)).collect();
    let overlapping = keys
        .iter()
        .enumerate()
        .any(|(i, a)| keys[i + 1..].iter().any(|b| a.within(b) || b.within(a)));
    if overlapping {
        bail!("Duplicate or overlapping target paths are not allowed");
    }
    Ok(())
}
pub fn execute(config: &Config, args: &Value, progress: Option<Progress>) -> Result<Value> {
    let paths = normalize_paths(config, args, PathLimit::Sync)?;
    let result = delete(
        config,
        &paths,
        args["dryRun"].as_bool().unwrap_or(false),
        args["recursive"].as_bool().unwrap_or(false),
        progress,
    )?;
    Ok(serde_json::to_value(result)?)
}
pub fn delete(
    config: &Config,
    paths: &[PathBuf],
    dry_run: bool,
    recursive: bool,
    progress: Option<Progress>,
) -> Result<DeleteResult> {
    let ctx = DeleteContext {
        config,
        progress,
        probe: &NoProbe,
        workers: &GLOBAL_WORKERS,
    };
    delete_with(&ctx, paths, dry_run, recursive)
}
/// 呼び出しごとのProbeを持つ文脈で削除する。
pub(crate) fn delete_with(
    ctx: &DeleteContext,
    paths: &[PathBuf],
    dry_run: bool,
    recursive: bool,
) -> Result<DeleteResult> {
    match preflight(ctx, paths, dry_run, recursive)? {
        Preflight::Finished(result) => Ok(result),
        Preflight::Ready(ready) => submit(ctx, recursive, ready),
    }
}
