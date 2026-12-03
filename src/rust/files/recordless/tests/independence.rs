//! 独立rootの検証入口。

use super::*;

// 既存fixtureのCore境界だけを実行し、実Shell報告と名前・IDを確認する。
pub(in crate::files::recordless) fn independence_contract(
    case: &str,
    fixture: &Path,
    config: &Config,
) -> Result<Value> {
    use std::{
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
        sync::{
            Condvar,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        time::Duration,
    };
    let _fixture = path::pin_directories(fixture)?;
    let is_parallel = case == "file-independent-roots";
    anyhow::ensure!(
        is_parallel || case == "file-recycled-alias-independent",
        "Unknown independence case"
    );
    let paths = if is_parallel {
        vec![fixture.join("root-0"), fixture.join("root-1")]
    } else {
        vec![
            fixture.join("recycled-small.txt"),
            fixture.join("huge-root"),
        ]
    };
    let first_child = paths[0].join("small.txt");
    let second_child = paths[1].join("small.txt");
    let id = |path: &Path| -> Result<FileIdentity> {
        PinnedFile::open(path, FILE_READ_ATTRIBUTES, 7)?.identity()
    };
    anyhow::ensure!(
        ImmediateDeleteSetting::capture(&paths[1]).is_none(),
        "Independence requires a recyclable fixture volume"
    );
    let alias_path = fixture.join("external-alias.txt");
    let alias_id = if is_parallel {
        anyhow::ensure!(
            ImmediateDeleteSetting::capture(&paths[0]).is_none(),
            "Both roots require a recyclable fixture volume"
        );
        let first = id(&first_child)?;
        for candidate in [
            &second_child,
            &paths[1].join("huge-sparse"),
            &paths[1].join("external-link"),
        ] {
            anyhow::ensure!(
                !first.same_object(&id(candidate)?),
                "Independent root child identities must be distinct"
            );
        }
        None
    } else {
        let original = id(&paths[0])?;
        let alias = id(&alias_path)?;
        anyhow::ensure!(
            original.same_object(&alias)
                && alias.links == 2
                && !id(&second_child)?.same_object(&alias),
            "Recycled alias fixture identities differ"
        );
        Some(alias)
    };
    let shell = Arc::new(AtomicUsize::new(0));
    let attempted = Arc::new(AtomicBool::new(false));
    let identity_matched = Arc::new(AtomicBool::new(false));
    let gate = Arc::new((Mutex::new((false, false, false)), Condvar::new()));
    let shell_gate = Arc::new((Mutex::new(BTreeSet::<PathBuf>::new()), Condvar::new()));
    let shell_gate_cb = shell_gate.clone();
    let shell_cb = shell.clone();
    let attempted_cb = attempted.clone();
    let identity_cb = identity_matched.clone();
    let gate_cb = gate.clone();
    let targets = paths.clone();
    let first = first_child.clone();
    let second = second_child.clone();
    let alias = alias_path.clone();
    let baseline = alias_id.clone();
    let injected = probe(move |phase, current| {
        if is_parallel && phase == Phase::BeforeShell && targets.iter().any(|p| p == current) {
            let mut ready = shell_gate_cb
                .0
                .lock()
                .map_err(|_| anyhow::anyhow!("Shell gate unavailable"))?;
            anyhow::ensure!(
                ready.insert(current.to_owned()),
                "Shell pre-submit checkpoint repeated"
            );
            shell_gate_cb.1.notify_all();
            let (ready, timed) = shell_gate_cb
                .1
                .wait_timeout_while(ready, Duration::from_secs(10), |ready| ready.len() < 2)
                .map_err(|_| anyhow::anyhow!("Shell gate unavailable"))?;
            anyhow::ensure!(
                !timed.timed_out() || ready.len() == 2,
                "Both independent Shell workers did not reach submission"
            );
        }
        if phase == Phase::ShellSizePermanentPermitted && targets.iter().any(|p| p == current) {
            shell_cb.fetch_add(1, Ordering::SeqCst);
        }
        if phase != Phase::PermanentChildPinned {
            return Ok(());
        }
        if is_parallel && (current == first || current == second) {
            anyhow::ensure!(
                shell_cb.load(Ordering::SeqCst) == 2,
                "Both actual size refusals must precede disposition"
            );
            let mut state = gate_cb
                .0
                .lock()
                .map_err(|_| anyhow::anyhow!("Pin gate unavailable"))?;
            if current == first {
                anyhow::ensure!(!state.0, "First pin checkpoint repeated");
                state.0 = true;
                gate_cb.1.notify_all();
                let (mut state, timed) = gate_cb
                    .1
                    .wait_timeout_while(state, Duration::from_secs(10), |s| !s.1)
                    .map_err(|_| anyhow::anyhow!("Pin gate unavailable"))?;
                anyhow::ensure!(
                    !timed.timed_out() || state.1,
                    "Independent second child did not pin while first was held"
                );
                state.2 = true;
                gate_cb.1.notify_all();
            } else {
                let (mut state, timed) = gate_cb
                    .1
                    .wait_timeout_while(state, Duration::from_secs(10), |s| !s.0)
                    .map_err(|_| anyhow::anyhow!("Pin gate unavailable"))?;
                anyhow::ensure!(
                    !timed.timed_out() || state.0,
                    "First child pin was not observed"
                );
                anyhow::ensure!(
                    !state.1 && !state.2,
                    "Independent child did not arrive while first remained pinned"
                );
                state.1 = true;
                gate_cb.1.notify_all();
            }
        } else if !is_parallel && current == second {
            anyhow::ensure!(
                shell_cb.load(Ordering::SeqCst) == 1 && !targets[0].exists(),
                "Shell results were not completed before unrelated child pin"
            );
            anyhow::ensure!(
                !attempted_cb.swap(true, Ordering::SeqCst),
                "Alias open checkpoint repeated"
            );
            let writer = std::fs::OpenOptions::new()
                .write(true)
                .share_mode(7)
                .open(&alias)?;
            let actual = native::identity(writer.as_raw_handle())?;
            anyhow::ensure!(
                baseline
                    .as_ref()
                    .is_some_and(|expected| expected.same_object(&actual)),
                "Surviving alias identity changed"
            );
            identity_cb.store(true, Ordering::SeqCst);
            drop(writer);
        }
        Ok(())
    });
    let result = delete_probed(config, &paths, false, true, &injected)?;
    let observed = *gate
        .0
        .lock()
        .map_err(|_| anyhow::anyhow!("Pin gate unavailable"))?;
    if is_parallel {
        anyhow::ensure!(
            shell.load(Ordering::SeqCst) == 2
                && shell_gate
                    .0
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Shell gate unavailable"))?
                    .len()
                    == 2
                && observed == (true, true, true),
            "Independent simultaneous child pins were not verified"
        );
        anyhow::ensure!(
            result.items.len() == 2
                && result
                    .items
                    .iter()
                    .zip(&paths)
                    .all(|(item, path)| item.path == path.to_string_lossy()
                        && item.status == "permanently_deleted"
                        && !path.exists()),
            "Independent roots did not complete in input order: {result:?}"
        );
    } else {
        anyhow::ensure!(
            shell.load(Ordering::SeqCst) == 1
                && attempted.load(Ordering::SeqCst)
                && identity_matched.load(Ordering::SeqCst),
            "Surviving alias write-open was not verified"
        );
        anyhow::ensure!(
            result.items.len() == 2
                && result.items[0].path == paths[0].to_string_lossy()
                && result.items[0].status == "recycled"
                && result.items[1].path == paths[1].to_string_lossy()
                && result.items[1].status == "permanently_deleted"
                && !paths[0].exists()
                && !paths[1].exists(),
            "Mixed Shell outcomes differ: {result:?}"
        );
    }
    Ok(
        serde_json::json!({"passed":true,"result":result,"sizeRefusals":shell.load(Ordering::SeqCst),"parallelShellReady":is_parallel && shell_gate.0.lock().map_err(|_| anyhow::anyhow!("Shell gate unavailable"))?.len() == 2,"firstPinned":observed.0,"secondPinnedWhileFirstHeld":observed.1,"firstReleased":observed.2,"aliasWriteOpen":attempted.load(Ordering::SeqCst),"aliasIdentityMatched":identity_matched.load(Ordering::SeqCst),"scope":"actual Shell plus same-source cfg(test) Core; shipping CLI/MCP verified separately"}),
    )
}
