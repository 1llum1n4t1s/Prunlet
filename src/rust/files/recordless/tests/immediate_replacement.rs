//! 即時削除時の置換の検証。

use super::*;

pub(in crate::files::recordless) fn immediate_replacement_contract(data: &Path) -> Result<Value> {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let _parents = path::pin_directories(data)?;
    let setting = ImmediateDeleteSetting::capture(data).ok_or_else(|| {
        anyhow::anyhow!("Explicit immediate-delete setting is required for this native boundary")
    })?;
    setting.revalidate(data)?;
    let root = data.join(format!(
        "immediate-replacement-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir(&root)?;
    let source = root.join("source");
    let moved = root.join("original-moved");
    std::fs::write(&source, b"owned original")?;
    let metadata_scope = fixture("immediate-replacement-metadata")?;
    let metadata = metadata_scope.join("metadata");
    std::fs::create_dir(&metadata)?;
    let config = Config {
        path: metadata_scope.join("config.json"),
        data: crate::config::ConfigData {
            backup_directory: metadata.to_string_lossy().into(),
            ..Default::default()
        },
    };
    let original = PinnedFile::open(&source, FILE_READ_ATTRIBUTES, 7)?;
    let identity = original.identity()?;
    let count = Arc::new(AtomicUsize::new(0));
    let observed = count.clone();
    let selected = source.clone();
    let destination = moved.clone();
    let injected = probe(move |phase, path| {
        if phase == Phase::ShellPermanentPermitted && path == selected {
            std::fs::rename(&selected, &destination)?;
            std::fs::write(&selected, b"replacement must survive")?;
            observed.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    });
    let result = delete_probed(
        &config,
        std::slice::from_ref(&source),
        false,
        false,
        &injected,
    )?;
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert_eq!(result.items[0].status, "ambiguous");
    assert_eq!(std::fs::read(&source)?, b"replacement must survive");
    assert_eq!(std::fs::read(&moved)?, b"owned original");
    let actual = PinnedFile::open(&moved, FILE_READ_ATTRIBUTES, 7)?;
    assert!(identity.same_object(&actual.identity()?));
    Ok(
        serde_json::json!({"passed":true,"result":result,"checkpointCount":1,"source":source,"originalMoved":moved,"originalAndReplacementPreserved":true,"metadataRoot":metadata,"productFaultInjection":false}),
    )
}
