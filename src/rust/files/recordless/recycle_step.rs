//! ゴミ箱への移動の試行と、Shell・永久削除への投入段階。
//!
//! 流れは、観測（`observe`の`prepare`）→判断（`decide`）→実行（この段階）。
//! 結果の状態は観測の構造体を`decide`へ渡して決め、ここでは判断を重ねない。

use super::*;
use decide::{
    Decision, ItemResult, RecycleObservation, RecycleStep, ShellOutcome, permanent_item_result,
    permanent_spawn_failure, permanent_worker_stopped, recycle_item_result,
};

/// Shell投入前に、固定した元実体がそのまま残っていることを確かめる。
fn verify_fixed_source(entry: &Prepared, recursive: bool) -> Result<PinnedFile> {
    let listable = is_plain_directory(&entry.identity) && !recursive;
    let fixed = PinnedFile::open(
        &entry.path,
        DELETE | FILE_READ_ATTRIBUTES | if listable { FILE_LIST_DIRECTORY } else { 0 },
        1,
    )?;
    verify_handle(&fixed, &entry.path, &entry.identity)?;
    verify_reparse_bytes(entry, &fixed)?;
    if listable && !native::directory_is_empty(fixed.raw())? {
        bail!("Nonrecursive directory is no longer empty");
    }
    Ok(fixed)
}
fn is_plain_directory(identity: &FileIdentity) -> bool {
    identity.is_directory() && !identity.is_reparse()
}
fn verify_reparse_bytes(entry: &Prepared, fixed: &PinnedFile) -> Result<()> {
    match &entry.reparse {
        Some(bytes) if native::read_reparse(fixed.raw())? != *bytes => {
            bail!("Reparse metadata changed before recycling")
        }
        _ => Ok(()),
    }
}
/// Shellの8.3表記は通常実体だけ正規化し、名前の完全一致を要求する。
fn verify_shell_name(entry: &Prepared, physical: &Path) -> Result<()> {
    if physical != entry.path
        && (entry.identity.is_reparse() || path::resolve(physical, false, false)? != entry.path)
    {
        bail!("Shell source name differs from the fixed source");
    }
    Ok(())
}
/// Shellへ投入する直前の再検査。成功して投入へ進むときだけ`started`を立てる。
fn before_shell(
    ctx: &DeleteContext,
    entry: &Prepared,
    recursive: bool,
    physical: &Path,
    started: &mut bool,
) -> Result<()> {
    let original = entry
        .original
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("Source inspection was not retained"))?;
    verify_shell_name(entry, physical)?;
    verify_handle(original, &entry.path, &entry.identity)?;
    for parent in &entry.parents.handles {
        parent.verify_named()?;
    }
    drop(verify_fixed_source(entry, recursive)?);
    *started = true;
    ctx.probe.at(Phase::BeforeShell, &entry.path)
}
/// Shellが返した移動先が、固定した元実体と同じことを確かめる。
fn verify_recycled(ctx: &DeleteContext, entry: &Prepared, destination: &Path) -> Result<()> {
    ctx.probe.at(Phase::ShellResultObserved, destination)?;
    let recycled = PinnedFile::open(destination, FILE_READ_ATTRIBUTES, 7)?;
    if !entry.identity.same_object(&recycled.identity()?) {
        bail!("Recycled object differs from the retained source identity");
    }
    ctx.probe.at(Phase::ShellResultVerified, &entry.path)
}
pub(super) fn attempt_recycle(
    ctx: &DeleteContext,
    entry: &mut Prepared,
    recursive: bool,
) -> (Result<RecycleOutcome>, bool) {
    let mut started = false;
    let action = (|| -> Result<RecycleOutcome> {
        let _slot = WorkerSlot::acquire(ctx.workers);
        let original = entry
            .original
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Source inspection was not retained"))?;
        verify_handle(original, &entry.path, &entry.identity)?;
        // beforeは別名を「非reparseかつ解決後に正規名と完全一致」の場合だけ受理するため、
        // その別名をFileFailure照合にも使い、8.3表記のサイズ超過通知を固定元として扱う。
        recycle::recycle_accepting_resolved_alias(
            &entry.path,
            is_plain_directory(&entry.identity),
            |physical| before_shell(ctx, entry, recursive, physical, &mut started),
            |destination| verify_recycled(ctx, entry, destination),
        )
    })();
    (action, started)
}
/// 投入前段階の結果。`Ready`はShell投入に必要な状態と、要求全体の排他を保持し続ける。
pub(super) enum Preflight {
    /// dry-runは投入せずに結果を返す。
    Finished(DeleteResult),
    Ready(Ready),
}
pub(super) struct Ready {
    // 投入段階の終わりまで共通・対象別のロックを保持する。早く解放すると並行削除と競合する。
    pub(super) coordination: Option<coordination::Coordination>,
    pub(super) result: DeleteResult,
    pub(super) prepared: Vec<Option<Prepared>>,
    pub(super) token: native::EffectiveToken,
}
/// 対象1件の観測の結果。
enum Observed {
    Absent,
    // Preparedが大きいため、列挙型全体の大きさを抑えるようBoxに包む。
    Ready(Box<Prepared>),
    Failed {
        /// 実体の種別を判定できた場合だけ。
        kind: Option<&'static str>,
        error: String,
    },
}
fn observe_target(ctx: &DeleteContext, path: &Path, recursive: bool, dry_run: bool) -> Observed {
    let _slot = WorkerSlot::acquire(ctx.workers);
    match prepare(ctx.config, path, recursive) {
        Ok(Some(entry)) => Observed::Ready(Box::new(entry)),
        Ok(None) => Observed::Absent,
        Err(error) => Observed::Failed {
            // 既定値の"file"のままだと、非空フォルダーの拒否などでフォルダーを"file"と報告してしまう。
            // 読取属性だけでリンク先を辿らずに開き直し、実体の種別を判定できた場合だけ反映する。
            // 判定できない場合（対象が開けない・未対応のreparse）は従来どおり"file"を返す。
            kind: inspect(path)
                .ok()
                .flatten()
                .and_then(|entry| kind(entry.initial_identity()).ok()),
            error: diagnose_with(path, &error, !dry_run),
        },
    }
}
/// 観測の結果を項目へ写す。`Ready`のときだけ、投入用の状態を返す。
fn record_observation(
    item: &mut DeleteItem,
    observed: Observed,
    decisions: &mut Vec<Decision>,
) -> Result<Option<Prepared>> {
    Ok(match observed {
        Observed::Ready(entry) => {
            let entry = *entry;
            item.kind = kind(&entry.identity)?.into();
            decisions.push(entry.decision);
            item.status = entry.decision.status().unwrap_or("failed").into();
            Some(entry)
        }
        Observed::Absent => {
            item.status = Decision::AlreadyAbsent.status().unwrap_or("").into();
            None
        }
        Observed::Failed { kind, error } => {
            if let Some(kind) = kind {
                item.kind = kind.into();
            }
            item.error = Some(error);
            None
        }
    })
}
fn initial_result(config: &Config, paths: &[PathBuf], dry_run: bool) -> DeleteResult {
    DeleteResult {
        dry_run,
        items: paths
            .iter()
            .map(|p| DeleteItem {
                path: p.to_string_lossy().into(),
                kind: "file".into(),
                status: "failed".into(),
                error: None,
            })
            .collect(),
        warnings: absent_recovery_warnings(config),
    }
}
/// Shellへ何も投入しない段階。ここで返るErrはすべて元対象を保持したまま止まっている。
pub(super) fn preflight(
    ctx: &DeleteContext,
    paths: &[PathBuf],
    dry_run: bool,
    recursive: bool,
) -> Result<Preflight> {
    let coordination = if dry_run {
        None
    } else {
        Some(coordination::acquire(
            ctx.config,
            Some(paths),
            ctx.progress.as_ref(),
        )?)
    };
    let mut result = initial_result(ctx.config, paths, dry_run);
    let mut prepared = vec![];
    let mut decisions = vec![];
    for (index, path) in paths.iter().enumerate() {
        let observed = observe_target(ctx, path, recursive, dry_run);
        prepared.push(record_observation(
            &mut result.items[index],
            observed,
            &mut decisions,
        )?);
    }
    if dry_run {
        result.warnings.extend(decide::dry_run_warnings(&decisions));
        return Ok(Preflight::Finished(result));
    }
    let failed: Vec<Option<&str>> = result
        .items
        .iter()
        .filter(|x| x.status == "failed")
        .map(|x| x.error.as_deref())
        .collect();
    if let Some(message) = decide::preflight_blocked(&failed) {
        bail!(message);
    }
    let token = native::EffectiveToken::capture()?;
    Ok(Preflight::Ready(Ready {
        coordination,
        result,
        prepared,
        token,
    }))
}
fn apply(item: &mut DeleteItem, result: ItemResult) {
    item.status = result.status.as_str().into();
    item.error = result.error;
}
type ShellRun = (Result<RecycleOutcome>, bool);
/// workerを起動できなかった項目。Shellへは何も投入していない。
fn shell_spawn_failure(error: std::io::Error) -> ShellRun {
    (
        Err(anyhow::anyhow!(
            "Shell worker could not be started; this item was not submitted to Windows: {error}"
        )),
        false,
    )
}
/// workerの終了を結果へ写す。予期せぬ停止は結果不明（投入済み扱い）にする。
fn shell_join_result(joined: std::thread::Result<Result<ShellRun>>) -> ShellRun {
    match joined {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(error)) => (Err(error), false),
        Err(_) => (
            Err(anyhow::anyhow!(
                "Deletion worker stopped unexpectedly; outcome is unknown"
            )),
            true,
        ),
    }
}
/// 4件までのShell投入を並列に実行する。`base`はこのchunkの先頭の添字。
fn run_shell_chunk(
    ctx: &DeleteContext,
    recursive: bool,
    token: &native::EffectiveToken,
    base: usize,
    chunk: &mut [Option<Prepared>],
) -> Result<Vec<(usize, ShellRun)>> {
    std::thread::scope(|scope| {
        let mut tasks = vec![];
        let mut done = vec![];
        let targets = chunk
            .iter_mut()
            .enumerate()
            .filter_map(|(offset, entry)| Some((base + offset, entry.as_mut()?)))
            .map(|(index, entry)| {
                // 固定したrootはShell投入の前に手放す（永久削除へ進む項目も同じ）。
                entry.root.take();
                (index, entry)
            })
            .filter(|(_, entry)| entry.decision != Decision::WouldPermanentlyDelete);
        for (index, entry) in targets {
            let spawned = ctx
                .probe
                .at(Phase::SpawnShellWorker, &entry.path)
                .map_err(|error| std::io::Error::other(format!("{error:#}")))
                .and_then(|()| {
                    native::process::spawn_scoped(scope, "file-shell-worker", move || {
                        token.run(|| Ok(attempt_recycle(ctx, entry, recursive)))
                    })
                });
            match spawned {
                Ok(task) => tasks.push((index, task)),
                Err(error) => done.push((index, shell_spawn_failure(error))),
            }
        }
        done.extend(
            tasks
                .into_iter()
                .map(|(index, task)| (index, shell_join_result(task.join()))),
        );
        Ok(done)
    })
}
/// Shellへ投入し、各項目の結果を観測する（項目は最大4 workerで並列）。
fn run_shell_workers(
    ctx: &DeleteContext,
    recursive: bool,
    token: &native::EffectiveToken,
    prepared: &mut [Option<Prepared>],
) -> Result<BTreeMap<usize, ShellRun>> {
    let mut concurrent = BTreeMap::new();
    for (chunk_index, chunk) in prepared.chunks_mut(4).enumerate() {
        concurrent.extend(run_shell_chunk(
            ctx,
            recursive,
            token,
            chunk_index * 4,
            chunk,
        )?);
    }
    Ok(concurrent)
}
/// Shellが永久削除を許した直後のProbe。失敗は文言にして、結果不明として扱わせる。
fn permanent_permitted_probe(
    ctx: &DeleteContext,
    path: &Path,
    allowed: &Option<ImmediateDeleteSetting>,
) -> Option<String> {
    let size_or_setting = if allowed.is_none() {
        Phase::ShellSizePermanentPermitted
    } else {
        Phase::ShellSettingPermanentPermitted
    };
    ctx.probe
        .at(Phase::ShellPermanentPermitted, path)
        .and_then(|()| ctx.probe.at(size_or_setting, path))
        .err()
        .map(|error| format!("{error:#}"))
}
/// Shell完了後に、返却実体の確認と元名の消失を確かめる。失敗は文言で返す。
fn recycled_final_check(ctx: &DeleteContext, entry: &mut Prepared) -> Result<(), String> {
    (|| -> Result<()> {
        ctx.probe.at(Phase::AfterShellVerification, &entry.path)?;
        entry.original.take().ok_or_else(|| {
            anyhow::anyhow!("Original inspection was not retained after Shell completion")
        })?;
        if inspect(&entry.path)?.is_some() {
            bail!("Source name is still present after confirmed Shell completion");
        }
        Ok(())
    })()
    .map_err(|error| format!("{error:#}"))
}
/// Shellの結果を観測の構造体へ集め、判断は`decide`に任せる。永久削除へ進む項目の設定も返す。
fn observe_shell_result(
    ctx: &DeleteContext,
    entry: &mut Prepared,
    action: Result<RecycleOutcome>,
    started: bool,
) -> (RecycleObservation, Option<ImmediateDeleteSetting>) {
    let (outcome, setting) = match action {
        Ok(RecycleOutcome::PermanentAllowed(allowed)) => (
            ShellOutcome::PermanentAllowed {
                probe_failure: permanent_permitted_probe(ctx, &entry.path, &allowed),
            },
            allowed,
        ),
        Ok(RecycleOutcome::Recycled) => (
            ShellOutcome::Recycled {
                final_check: recycled_final_check(ctx, entry),
            },
            None,
        ),
        Err(error) => (
            ShellOutcome::Failed {
                diagnostic: diagnose(&entry.path, &error),
            },
            None,
        ),
    };
    (RecycleObservation { started, outcome }, setting)
}
/// 永久削除の対象1件。rootの消失確認は`permanent_delete`（tree）が済ませる。
fn permanent_one(
    ctx: &DeleteContext,
    token: &native::EffectiveToken,
    mut entry: Prepared,
    recursive: bool,
    setting: Option<ImmediateDeleteSetting>,
    started: bool,
) -> ItemResult {
    let mut started = started;
    let action = token.run(|| {
        let _slot = WorkerSlot::acquire(ctx.workers);
        ctx.probe.at(Phase::PermanentRootStart, &entry.path)?;
        permanent_delete(ctx, &mut entry, recursive, setting.as_ref(), &mut started)?;
        ctx.probe.at(Phase::PermanentRootFinished, &entry.path)
    });
    match action {
        Ok(()) => permanent_item_result(started, Ok(())),
        Err(error) => permanent_item_result(started, Err(&diagnose(&entry.path, &error))),
    }
}
/// 永久削除へ進む項目を、最大4 workerで並列に実行する。
fn run_permanent_workers(
    ctx: &DeleteContext,
    recursive: bool,
    token: &native::EffectiveToken,
    prepared: &mut [Option<Prepared>],
    permanent: Vec<(usize, Option<ImmediateDeleteSetting>, bool)>,
    result: &mut DeleteResult,
) {
    let mut permanent = permanent.into_iter().peekable();
    while permanent.peek().is_some() {
        let chunk: Vec<_> = permanent.by_ref().take(4).collect();
        let completed = std::thread::scope(|scope| {
            let mut tasks = vec![];
            let mut done = vec![];
            for (index, setting, started) in chunk {
                let Some(entry) = prepared[index].take() else {
                    continue;
                };
                let spawned = ctx
                    .probe
                    .at(Phase::SpawnPermanentWorker, &entry.path)
                    .map_err(|error| std::io::Error::other(format!("{error:#}")))
                    .and_then(|()| {
                        native::process::spawn_scoped(scope, "file-permanent-worker", move || {
                            permanent_one(ctx, token, entry, recursive, setting, started)
                        })
                    });
                match spawned {
                    Ok(task) => tasks.push((index, task)),
                    Err(error) => {
                        done.push((index, permanent_spawn_failure(started, &error.to_string())))
                    }
                }
            }
            done.extend(tasks.into_iter().map(|(index, task)| {
                (
                    index,
                    task.join().unwrap_or_else(|_| permanent_worker_stopped()),
                )
            }));
            done
        });
        for (index, item) in completed {
            apply(&mut result.items[index], item);
        }
    }
}
/// Shell・永久削除へ投入する段階。ここで返るErrは投入の有無を確定できないため結果不明とする。
pub(super) fn submit(ctx: &DeleteContext, recursive: bool, ready: Ready) -> Result<DeleteResult> {
    let Ready {
        coordination: _coordination,
        mut result,
        mut prepared,
        token,
    } = ready;
    let mut permanent: Vec<(usize, Option<ImmediateDeleteSetting>, bool)> = vec![];
    let mut concurrent = run_shell_workers(ctx, recursive, &token, &mut prepared)?;
    for index in 0..prepared.len() {
        let Some(entry) = prepared[index].as_mut() else {
            continue;
        };
        entry.root.take();
        if entry.decision == Decision::WouldPermanentlyDelete {
            permanent.push((index, None, false));
            continue;
        }
        let (action, started) = concurrent
            .remove(&index)
            .unwrap_or_else(|| (Err(anyhow::anyhow!("Shell result is missing")), false));
        let (observation, setting) = observe_shell_result(ctx, entry, action, started);
        match recycle_item_result(&observation) {
            RecycleStep::Finished(item) => apply(&mut result.items[index], item),
            RecycleStep::Permanent => permanent.push((index, setting, true)),
        }
    }
    // rootは最大4 workerで並列実行し、disposition後の確定までは個別に行う。
    run_permanent_workers(
        ctx,
        recursive,
        &token,
        &mut prepared,
        permanent,
        &mut result,
    );
    Ok(result)
}
