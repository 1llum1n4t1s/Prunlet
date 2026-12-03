//! 捕捉後に親ディレクトリを別実体へ差し替えられても、処分の前に止まることの検証。

use super::*;

#[test]
pub(in crate::files::recordless) fn native_permanent_parent_replacement_preserves_both_aliases()
-> Result<()> {
    let root = fixture("permanent-parent-swap")?;
    let _cleanup = Cleanup(root.clone());
    let target = root.join("target");
    let replacement = root.join("replacement");
    let parked = root.join("parked");
    let metadata = root.join("metadata");
    for path in [&target, &replacement, &metadata] {
        std::fs::create_dir(path)?;
    }
    let content: &[u8] = b"parent identity must remain fixed";
    std::fs::write(target.join("same.dat"), content)?;
    std::fs::write(replacement.join("same.dat"), content)?;
    let config = Config {
        path: root.join("config.json"),
        data: crate::config::ConfigData {
            backup_directory: metadata.to_string_lossy().into(),
            ..Default::default()
        },
    };
    let mut prepared = prepare(&config, &target, true)
        .map_err(|e| e.context("native parent test: preparing original directory"))?
        .ok_or_else(|| anyhow::anyhow!("Missing native fixture target"))?;
    prepared.root.take();
    let attempted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let checkpoint_attempted = attempted.clone();
    let source = target.clone();
    let parked_copy = parked.clone();
    let replacement_copy = replacement.clone();
    let injected = probe(move |phase, _| {
        if phase != Phase::PermanentAfterCapture {
            return Ok(());
        }
        checkpoint_attempted.store(true, std::sync::atomic::Ordering::SeqCst);
        let parent = PinnedFile::open(
            source.parent().unwrap(),
            FILE_READ_ATTRIBUTES | FILE_ADD_SUBDIRECTORY,
            3,
        )?;
        let original = PinnedFile::open(&source, DELETE | FILE_READ_ATTRIBUTES, 7)?;
        security::rename_fixed(
            original.raw(),
            parent.raw(),
            parked_copy.file_name().unwrap().to_str().unwrap(),
        )?;
        let replacement = PinnedFile::open(&replacement_copy, DELETE | FILE_READ_ATTRIBUTES, 7)?;
        security::rename_fixed(
            replacement.raw(),
            parent.raw(),
            source.file_name().unwrap().to_str().unwrap(),
        )?;
        Ok(())
    });
    let mut started = false;
    let outcome = permanent_delete_probed(&config, &mut prepared, true, &mut started, &injected);
    eprintln!(
        "Native parent replacement outcome: {outcome:?}; parked exists={}",
        parked.exists()
    );
    assert!(outcome.is_err());
    assert!(
        attempted.load(std::sync::atomic::Ordering::SeqCst),
        "Parent replacement checkpoint must actually be attempted"
    );
    assert!(
        !started,
        "Parent replacement must stop before any disposition call"
    );
    assert_eq!(std::fs::read(target.join("same.dat"))?, content);
    if parked.exists() {
        assert_eq!(std::fs::read(parked.join("same.dat"))?, content);
    } else {
        let error = outcome.unwrap_err();
        assert!(error.chain().any(|cause| {
            cause
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| matches!(e.raw_os_error(), Some(5 | 32 | 33)))
        }));
        assert_eq!(std::fs::read(replacement.join("same.dat"))?, content);
    }
    Ok(())
}
