//! 対象の観測（inspect・保護root・事前の固定）。

use super::*;

pub fn inspect(path: &Path) -> Result<Option<PinnedFile>> {
    match PinnedFile::open(path, FILE_READ_ATTRIBUTES, 7) {
        Ok(f) => Ok(Some(f)),
        Err(error) if missing(&error) => Ok(None),
        Err(error) => Err(error),
    }
}
/// 互換設定`volumeRecoveryDirectories`の値が、現在存在しないドライブ上かを返す。
/// 取り外したドライブの設定が残っていても、無関係なボリューム上の削除まで止めないための判定で、
/// 値のドライブrootを開こうとして「ドライブ・パスなし」（Win32 2/3）を確認できた場合だけ真にする。
/// 値が不正な形・ドライブ未準備（21）・アクセス拒否などの確認できない失敗は偽のままにし、
/// 従来どおり検証失敗（fail-closed）として扱う。存在するドライブ上の値は偽で、必ず検証される。
pub(super) fn recovery_volume_absent(value: &str) -> bool {
    let Ok(absolute) = path::absolute(Path::new(value)) else {
        return false;
    };
    let text = absolute.to_string_lossy();
    // `absolute`は`X:\`形のドライブ絶対パスだけを返す。先頭3文字がドライブroot。
    let Some(drive_root) = text.get(..3) else {
        return false;
    };
    match path::resolve(Path::new(drive_root), false, false) {
        Ok(_) => false,
        Err(error) => decide::recovery_volume_absent_code(
            error
                .downcast_ref::<std::io::Error>()
                .and_then(|e| e.raw_os_error()),
        ),
    }
}
/// 検証から除外された、存在しないドライブ上の互換復元ディレクトリ設定を警告文にして返す。
/// 削除要求ごとに1回だけ結果へ添える。保護対象の判定（`protected_roots`）と同じ判定を使う。
pub(super) fn absent_recovery_warnings(config: &Config) -> Vec<String> {
    config
        .data
        .volume_recovery_directories
        .values()
        .filter(|value| recovery_volume_absent(value))
        .map(|value| {
            format!(
                "Configured recovery directory was not evaluated because its drive is not present: {value}"
            )
        })
        .collect()
}
pub(super) fn protected_roots(config: &Config, target: &Path) -> Result<Vec<PathBuf>> {
    let mut roots = vec![path::resolve(
        Path::new(&config.data.backup_directory),
        false,
        false,
    )?];
    let sid = security::current_user_sid()?;
    let parent = target
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Missing target parent"))?;
    let mount = native::volume_mount_root(parent)?;
    if mount.to_string_lossy().trim_start_matches("\\\\?\\").len() != 3 {
        bail!("Recovery stores require a local drive-root volume mount");
    }
    let mount = path::absolute(&mount)?;
    for prefix in [".Prunlet-Recovery-", ".Prunlet-Restore-"] {
        roots.push(path::resolve(
            &mount.join(format!("{prefix}{sid}")),
            true,
            false,
        )?);
    }
    for (key, value) in &config.data.volume_recovery_directories {
        // 値のドライブ自体が存在しない設定は、その上に今回の対象は存在し得ない。評価から除外する
        // （警告は`absent_recovery_warnings`）。値が存在するボリューム上にある設定は、キーが別でも検証する。
        if !recovery_volume_absent(value) {
            roots.extend(configured_recovery_roots(key, value)?);
        }
    }
    roots.push(mount.join("$Recycle.Bin"));
    Ok(roots)
}
/// 互換設定1件（キーのボリュームと、値の復元ディレクトリ・その`.restore`）の保護rootを検証して返す。
fn configured_recovery_roots(key: &str, value: &str) -> Result<Vec<PathBuf>> {
    let expected = path::absolute(Path::new(key))?;
    ["", ".restore"]
        .into_iter()
        .map(|suffix| {
            let root = path::resolve(Path::new(&format!("{value}{suffix}")), true, false).map_err(
                |error| {
                    error.context(format!(
                        "Configured recovery directory could not be validated: {value}{suffix}"
                    ))
                },
            )?;
            let actual = native::volume_mount_root(&root).map_err(|error| {
                error.context(format!(
                    "Configured recovery directory volume could not be validated: {value}{suffix}"
                ))
            })?;
            if !actual
                .to_string_lossy()
                .trim_start_matches("\\\\?\\")
                .eq_ignore_ascii_case(&expected.to_string_lossy())
            {
                bail!("Configured recovery directory must remain on its configured volume");
            }
            Ok(root)
        })
        .collect()
}
pub(super) fn check_target(config: &Config, path: &Path, directory: bool) -> Result<()> {
    // 位置関係だけを観測し、拒否の文言は`decide::protection_violation`で決める。
    let hits: Vec<decide::RootHit> = protected_roots(config, path)?
        .into_iter()
        .enumerate()
        .map(|(index, root)| decide::RootHit {
            kind: if index == 0 {
                decide::RootKind::Metadata
            } else if root
                .file_name()
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("$Recycle.Bin"))
            {
                decide::RootKind::RecycleBin
            } else {
                decide::RootKind::Recovery
            },
            target_inside: path::within(path, &root),
            target_contains: path::within(&root, path),
        })
        .collect();
    if let Some(message) = decide::protection_violation(directory, &hits) {
        bail!(message);
    }
    Ok(())
}
pub(super) fn kind(id: &FileIdentity) -> Result<&'static str> {
    Ok(decide::kind_of(id.reparse_tag, id.is_directory())?.as_str())
}
pub(super) struct Prepared {
    pub(super) path: PathBuf,
    pub(super) parents: DirectoryLease,
    pub(super) original: Option<PinnedFile>,
    pub(super) identity: FileIdentity,
    pub(super) parent_identity: FileIdentity,
    pub(super) root: Option<PinnedFile>,
    /// 投入前の判断（`WouldRecycle`か`WouldPermanentlyDelete`）。
    pub(super) decision: decide::Decision,
    pub(super) reparse: Option<Vec<u8>>,
}
pub(super) fn verify_handle(
    fixed: &PinnedFile,
    path: &Path,
    expected: &FileIdentity,
) -> Result<()> {
    let actual = fixed.identity()?;
    if !expected.same_object(&actual)
        || expected.attributes != actual.attributes
        || fixed.final_path()? != path
    {
        bail!(
            "Fixed filesystem identity, parent, name or attributes changed: {}",
            path.display()
        );
    }
    Ok(())
}
pub(super) fn empty_directory(path: &Path) -> Result<bool> {
    let _lease = path::pin_directories(path)?;
    let fixed = PinnedFile::open(path, FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY, 3)?;
    native::directory_is_empty(fixed.raw())
}
/// 対象を観測し、投入前の判断（`decide::preflight_decision`）を得る。拒否はErrで返す。
fn observe_decision(path: &Path, id: &FileIdentity, recursive: bool) -> Result<decide::Decision> {
    let reserved = path::is_reserved_name(path.file_name().and_then(|x| x.to_str()).unwrap_or(""));
    let dir_empty = if id.is_directory() && !id.is_reparse() && !recursive {
        Some(empty_directory(path)?)
    } else {
        None
    };
    let decision = decide::preflight_decision(
        &decide::TargetObservation {
            present: true,
            is_dir: id.is_directory(),
            is_reparse: id.is_reparse(),
            reparse_tag: id.reparse_tag,
            reserved_name: reserved,
            dir_empty,
        },
        recursive,
    );
    if let decide::Decision::Reject(message) = decision {
        bail!(message);
    }
    Ok(decision)
}
pub(super) fn prepare(config: &Config, path: &Path, recursive: bool) -> Result<Option<Prepared>> {
    let original = inspect(path)?;
    check_target(
        config,
        path,
        original
            .as_ref()
            .is_some_and(|entry| entry.initial_identity().is_directory()),
    )?;
    let Some(original) = original else {
        return Ok(None);
    };
    let id = original.identity()?;
    let decision = observe_decision(path, &id, recursive)?;
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Missing target parent"))?;
    let parents = path::pin_directories(parent)?;
    let parent_identity = parents
        .handles
        .last()
        .ok_or_else(|| anyhow::anyhow!("Missing fixed parent"))?
        .identity()?;
    verify_handle(&original, path, &id)?;
    let reparse = if id.is_reparse() {
        Some(native::read_reparse(original.raw())?)
    } else {
        None
    };
    let root = PinnedFile::open(path, DELETE | FILE_READ_ATTRIBUTES, 1)?;
    verify_handle(&root, path, &id)?;
    Ok(Some(Prepared {
        path: path.to_owned(),
        parents,
        original: Some(original),
        identity: id,
        parent_identity,
        root: Some(root),
        decision,
        reparse,
    }))
}
