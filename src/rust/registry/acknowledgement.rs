//! レジストリ記録の「止まり」を、本人が対象を指定したときだけ解除する確認記録（registry-acknowledge）。
//!
//! 結果不明（ambiguous）の記録、または所有予約のないpending本文を持つ記録が1件でもあると、容量を確定できず
//! レジストリ削除が無期限に止まる。ここでは記録を消さず、記録ディレクトリ全体の束縛（identity・security・
//! 長さ・sha256）を確認記録として公開する。束縛が一致する間だけ止まりを解除し、崩れたら元の止まりへ戻す。
//! 確認はcommitの結果を決めない。restore・purge・期限整理は拒否のまま、記録は無期限に保全する。
//! 束縛が崩れた後に再実行すると、止まったままなら現在の中身へ束縛し直し（reacknowledged）、
//! 止まっていなければ確認記録を取り除く（acknowledgement_retired）。どちらも排他ロックの下で判定から書込みまで行う。
use super::{
    migration::{self, Intent, MigrationFile},
    model::*,
    storage::{self, Held, MANIFEST, MoveIdentity, SNAPSHOT, Store},
};
use crate::platform::windows::{self as win, security as sec};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::Read,
    path::{Path, PathBuf},
};

pub const SUFFIX: &str = ".registry-acknowledgement.json";
const PENDING_SUFFIX: &str = ".registry-acknowledgement.json.pending";
const LOCK: &str = "operation.lock";
const PENDING_PREFIX: &str = ".registry-pending-";
const AMBIGUOUS: &str = "ambiguous";
const UNRESERVED: &str = "unreserved_pending";
// 予約・pendingが残る記録でも収まる上限。移行記録（16件）より大きく取る。
const MAX_MEMBERS: usize = 32;
const NOTE: &str = "Acknowledgement does not decide the outcome of the commit. Restore and purge stay refused and the record is retained.";
const RETIRE_NOTE: &str = "The record is no longer stopped. The acknowledgement is retired and the record is unchanged; restore and purge follow the record's own state.";
const LEGACY_NOTE: &str = "Run migrate --apply to reassess registry readiness.";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Acknowledgement {
    pub schema: u32,
    pub operation_id: String,
    pub location: String,
    pub reasons: Vec<String>,
    pub unreserved_pending: Vec<String>,
    pub binding: Intent,
}

fn control(store: &Store, id: &str) -> PathBuf {
    store.root.join(format!("{id}{SUFFIX}"))
}
fn location_path(store: &Store, id: &str, location: &str) -> Result<PathBuf> {
    match location {
        "records" => Ok(store.root.join(id)),
        "legacy" => Ok(Path::new(&store.config.data.backup_directory).join(id)),
        _ => anyhow::bail!("Unknown registry acknowledgement location."),
    }
}
/// 正式な確認記録があるか。restore・purgeの拒否に使う（壊れた確認記録も保全のため拒否する）。
pub fn present(store: &Store, id: &str) -> Result<bool> {
    operation_id(id)?;
    storage::exists(&control(store, id))
}
// 確認記録の本文を読み、store・操作IDとの結び付きと構造を検証する。ディレクトリの照合は含まない。
fn load(store: &Store, id: &str) -> Result<Option<Acknowledgement>> {
    operation_id(id)?;
    let path = control(store, id);
    if !storage::exists(&path)? {
        return Ok(None);
    }
    ensure!(
        !storage::exists(&store.root.join(format!("{id}{PENDING_SUFFIX}")))?,
        "Registry acknowledgement has pending and final controls; both retained."
    );
    let ack: Acknowledgement = Held::read(&path)?.lifecycle()?;
    validate(store, id, &ack)?;
    Ok(Some(ack))
}
/// 確認記録があり、束縛が記録ディレクトリと完全に一致するときだけSomeを返す。崩れていればErr。
pub fn matching(store: &Store, id: &str) -> Result<Option<Acknowledgement>> {
    let Some(ack) = load(store, id)? else {
        return Ok(None);
    };
    migration::verify_directory(
        store,
        &location_path(store, id, &ack.location)?,
        &ack.binding,
        false,
    )?;
    Ok(Some(ack))
}
fn validate(store: &Store, id: &str, ack: &Acknowledgement) -> Result<()> {
    let b = &ack.binding;
    ensure!(
        ack.schema == 1
            && ack.operation_id == id
            && matches!(ack.location.as_str(), "records" | "legacy")
            && b.schema == 1
            && b.operation_id == id
            && b.metadata_root_identity == store.state.metadata_root_identity
            && b.registry_root_identity == store.state.registry_root_identity
            && b.machine_name == store.state.machine_name
            && b.owner_sid == store.state.owner_sid
            && b.directory_identity.valid()
            && !b.directory_security.is_empty()
            && (1..=MAX_MEMBERS).contains(&b.files.len()),
        "Registry acknowledgement binding differs."
    );
    // 理由は固定順（ambiguous、unreserved_pending）で、重複と未知の値を許さない。
    let canonical: Vec<&str> = [AMBIGUOUS, UNRESERVED]
        .into_iter()
        .filter(|r| ack.reasons.iter().any(|x| x == r))
        .collect();
    ensure!(
        !canonical.is_empty()
            && canonical.len() == ack.reasons.len()
            && canonical.iter().zip(&ack.reasons).all(|(a, b)| a == b)
            && canonical.contains(&UNRESERVED) == !ack.unreserved_pending.is_empty(),
        "Invalid registry acknowledgement reasons."
    );
    let mut names = BTreeSet::new();
    for file in &b.files {
        ensure!(
            !file.name.contains(['\\', '/', ':', '\0'])
                && !matches!(file.name.as_str(), "." | "..")
                && names.insert(file.name.as_str())
                && file.identity.valid()
                && file.length <= MAX_BYTES as u64
                && (file.name != LOCK || file.length == 0)
                // 長さ0を許すのはlockとpending本文だけ。予約のあるpending（公開中に止まった本文0バイト）も
                // 含める。束縛そのもの（identity・security・sha256）は全memberで保つ。
                && (file.length > 0
                    || file.name == LOCK
                    || file.name.starts_with(PENDING_PREFIX))
                && digest(&file.sha256)
                && !file.security.is_empty(),
            "Invalid registry acknowledgement member binding."
        );
    }
    ensure!(
        names.contains(LOCK),
        "Registry acknowledgement lacks the operation lock."
    );
    ensure!(
        ack.unreserved_pending.windows(2).all(|w| w[0] < w[1]),
        "Registry acknowledgement pending names are not canonical."
    );
    for name in &ack.unreserved_pending {
        let final_name = name
            .strip_prefix(PENDING_PREFIX)
            .filter(|f| storage::is_final(f))
            .context("Invalid unreserved registry pending name.")?;
        ensure!(
            names.contains(name.as_str())
                && !names.contains(storage::owner_name(final_name).as_str()),
            "Registry acknowledgement pending name has a reservation or is not bound."
        );
    }
    // manifestを持たない記録は、所有予約のないpendingだけが理由の通常の記録に限る。旧領域では扱わない。
    ensure!(
        names.contains(MANIFEST) || (ack.location == "records" && canonical == [UNRESERVED]),
        "Registry acknowledgement of a record without a manifest is invalid."
    );
    ensure!(
        ack.location == "records" || ack.unreserved_pending.is_empty(),
        "Registry acknowledgement of a legacy record cannot cover unreserved pending bodies."
    );
    Ok(())
}
// 確認済みとして容量に数える長さ。snapshotとそのpending本文だけを数える。
fn capacity(ack: &Acknowledgement) -> u64 {
    let pending = storage::pending_name(SNAPSHOT);
    ack.binding
        .files
        .iter()
        .filter(|f| f.name == SNAPSHOT || f.name == pending)
        .map(|f| f.length)
        .sum()
}

/// scanが確認記録を見たときの結果。
pub enum Scan {
    /// 確認記録がない。従来どおり扱う。
    None,
    /// 束縛が一致している。確認済みの容量（バイト）。記録には一切触れない。
    Held(u64),
    /// 確認記録はあるが照合できない。元の止まりに戻し、制御記録と記録の両方を保全する。
    Broken(String),
}
pub fn scan_record(store: &Store, id: &str) -> Scan {
    match present(store, id) {
        Ok(false) => return Scan::None,
        Ok(true) => {}
        Err(e) => return Scan::Broken(e.to_string()),
    }
    match matching(store, id) {
        Ok(Some(ack)) if ack.location == "records" => Scan::Held(capacity(&ack)),
        Ok(_) => Scan::Broken("The acknowledgement does not describe a registry record.".into()),
        Err(e) => Scan::Broken(e.to_string()),
    }
}
/// storeルートの確認記録の名前を走査するときの照合。旧領域（legacy）を指す確認記録だけを扱う。
/// 記録ディレクトリがstoreルートにないため、通常の場所と同じ束縛の照合をここで行う。
/// 通常の場所の確認記録は、記録ディレクトリが消えているときだけBroken（守る記録がないまま止まりが残るため）。
/// 確認記録でない名前・本文が読めない確認記録・ディレクトリがある通常の場所の確認記録はNone
/// （呼出元が従来どおり解析する。ディレクトリがあれば記録の走査が照合する）。
pub fn scan_control(store: &Store, name: &str) -> Option<Scan> {
    let id = name.strip_suffix(SUFFIX)?;
    operation_id(id).ok()?;
    let ack = load(store, id).ok()??;
    if ack.location != "legacy" {
        return match storage::exists(&store.root.join(id)) {
            Ok(true) => None,
            Ok(false) => Some(Scan::Broken("The record directory is absent.".into())),
            Err(e) => Some(Scan::Broken(e.to_string())),
        };
    }
    Some(match matching(store, id) {
        Ok(Some(ack)) => Scan::Held(capacity(&ack)),
        Ok(None) => Scan::Broken("The acknowledgement is absent.".into()),
        Err(e) => Scan::Broken(e.to_string()),
    })
}
/// storeルートにある確認記録の操作ID。旧領域の確認記録はディレクトリを持たないため、一覧に別途加える。
pub fn control_ids(store: &Store) -> Result<Vec<String>> {
    let mut ids = vec![];
    for name in win::directory_names(store.registry.raw())? {
        if let Some(id) = name.strip_suffix(SUFFIX)
            && operation_id(id).is_ok()
        {
            ids.push(id.to_string());
        }
    }
    Ok(ids)
}
/// storeルートの制御名なら解析だけ行う（削除・整理はしない）。対象外の名前はfalse。
/// pendingだけなら何もしない記録として受け入れ、finalとの共存・不正な本文はErrにする。
pub fn inspect_member(store: &Store, name: &str) -> Result<bool> {
    if let Some(id) = name.strip_suffix(SUFFIX) {
        operation_id(id)?;
        load(store, id)?;
        return Ok(true);
    }
    if let Some(id) = name.strip_suffix(PENDING_SUFFIX) {
        operation_id(id)?;
        return Ok(true);
    }
    Ok(false)
}
/// operationsの1件分。確認記録が一致していれば`acknowledged`、照合できなければErr（unreadable経路）。
pub fn summary(store: &Store, id: &str) -> Result<Option<Value>> {
    if !present(store, id)? {
        return Ok(None);
    }
    let ack = matching(store, id)?.context("Registry acknowledgement is absent.")?;
    Ok(Some(json!({
        "operationId": id,
        "lifecycleState": "acknowledged",
        "originalSchema": 5,
        "terminalReason": null,
        "acknowledgedReasons": ack.reasons,
    })))
}

struct Found {
    reasons: Vec<&'static str>,
    unreserved: Vec<String>,
}
// 記録が止まっている理由を分類する。止まっていない（読めて、結果不明でも予約なしpendingでもない）記録は
// Noneを返す。読めない記録・解除できない形はErrで拒否する。
fn classify(store: &Store, id: &str, location: &str, path: &Path) -> Result<Option<Found>> {
    let names = win::directory_names(storage::directory(path)?.raw())?;
    let mut unreserved = vec![];
    for name in &names {
        if name.starts_with(PENDING_PREFIX) {
            let final_name =
                storage::publication_final(name)?.context("Invalid registry pending name.")?;
            if !names.contains(&storage::owner_name(&final_name)) {
                unreserved.push(name.clone());
            }
        }
    }
    unreserved.sort();
    ensure!(
        location == "records" || unreserved.is_empty(),
        "A legacy registry record with an unreserved pending body cannot be acknowledged; it is retained."
    );
    let mut reasons = vec![];
    if names.iter().any(|n| n == MANIFEST) {
        let record = store.record_at_skipping(id, path, &unreserved)?;
        if record.ambiguous() {
            reasons.push(AMBIGUOUS);
        }
    } else {
        ensure!(
            location == "records",
            "A legacy registry record without a manifest cannot be acknowledged."
        );
        store.unpublished_skipping(id, &unreserved)?;
    }
    if !unreserved.is_empty() {
        reasons.push(UNRESERVED);
    }
    if reasons.is_empty() {
        return Ok(None);
    }
    Ok(Some(Found {
        reasons,
        unreserved,
    }))
}
// 記録ディレクトリを直接列挙し、全memberのidentity・security・長さ・sha256を取る。
// 0バイトのoperation.lockと予約のないpendingも同じ形で記録する（予約が壊れた記録は`record_at`で読めない）。
fn capture(store: &Store, id: &str, path: &Path) -> Result<Intent> {
    let parent = storage::directory(path)?;
    let mut names = win::directory_names(parent.raw())?;
    names.sort();
    let mut files = vec![];
    for name in names {
        let pin = sec::open_lifecycle_metadata(&path.join(&name))?;
        storage::verify(&pin, false)?;
        let identity = MoveIdentity::of(pin.raw())?;
        let security = sec::read_member_security(pin.raw())?;
        let mut reader = storage::file(pin.raw())?;
        let length = reader.metadata()?.len();
        ensure!(
            length <= MAX_BYTES as u64,
            "Registry member is too large to acknowledge."
        );
        let mut bytes = Vec::with_capacity(length as usize);
        reader.read_to_end(&mut bytes)?;
        pin.require_unchanged()?;
        pin.verify_named()?;
        ensure!(
            bytes.len() as u64 == length,
            "Registry member length changed while reading."
        );
        files.push(MigrationFile {
            name,
            identity,
            length,
            sha256: hash(&bytes),
            security,
        });
    }
    Ok(Intent {
        schema: 1,
        operation_id: id.into(),
        metadata_root_identity: store.state.metadata_root_identity.clone(),
        registry_root_identity: store.state.registry_root_identity.clone(),
        machine_name: store.state.machine_name.clone(),
        owner_sid: store.state.owner_sid.clone(),
        directory_identity: MoveIdentity::of(parent.raw())?,
        directory_security: sec::read_member_security(parent.raw())?,
        files,
    })
}
// 旧領域の親（backupDirectory）が見えているフォルダーであることを確かめる。
// 名前の変更・外れたボリューム・落ちた共有などで親が見えないと、`storage::exists`は旧領域の記録を「ない」と答える。
// その結果を根拠に確認記録を取り除かないよう、旧領域を判定できないものとして拒否する。reparse pointは受け付けない。
fn ensure_legacy_base(base: &Path) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    const REPARSE_POINT: u32 = 0x400;
    let metadata = std::fs::symlink_metadata(base).map_err(|e| {
        anyhow::anyhow!("The legacy registry location cannot be determined; the recovery metadata directory is not accessible: {e}")
    })?;
    ensure!(
        metadata.is_dir() && metadata.file_attributes() & REPARSE_POINT == 0,
        "The legacy registry location cannot be determined; the recovery metadata directory is not a plain directory."
    );
    Ok(())
}
// 置き場所を決める。terminal・移行の制御がある記録と、置き場所が曖昧な記録は拒否する。
// どちらにも記録がなければNone（呼出元が確認記録の有無で扱いを分ける）。
// `base`は旧領域の親（通常はbackupDirectory。テストだけが見えない親を指定して競合を再現する）。
fn locate(store: &Store, id: &str, base: &Path) -> Result<Option<(&'static str, PathBuf)>> {
    operation_id(id)?;
    for suffix in [
        ".terminal.json",
        ".terminal.json.pending",
        ".registry-migration.json",
        ".registry-migration.json.pending",
    ] {
        ensure!(
            !storage::exists(&store.root.join(format!("{id}{suffix}")))?,
            "Registry operation has a {suffix} control; it is not acknowledged."
        );
    }
    let records = store.root.join(id);
    ensure_legacy_base(base)?;
    let legacy = base.join(id);
    match (storage::exists(&records)?, storage::exists(&legacy)?) {
        (true, true) => anyhow::bail!(
            "Registry operation exists in both the record store and the legacy location; both retained."
        ),
        (false, false) => Ok(None),
        (true, false) => Ok(Some(("records", records))),
        (false, true) => Ok(Some(("legacy", legacy))),
    }
}
struct Outcome {
    // 取り除いた場合（acknowledgement_retired）は新しい確認記録がない。
    ack: Option<Acknowledgement>,
    sha256: Option<String>,
    status: &'static str,
    // 既存の確認記録が現在の記録と合わなかった理由（再束縛・取り除きのとき）。
    reason: Option<String>,
}
// 現在の記録を束縛する確認記録と、その決定的な本文・sha256を作る。
fn build(
    store: &Store,
    id: &str,
    location: &str,
    path: &Path,
    found: Found,
) -> Result<(Acknowledgement, Vec<u8>, String)> {
    let ack = Acknowledgement {
        schema: 1,
        operation_id: id.into(),
        location: location.into(),
        reasons: found.reasons.iter().map(|r| r.to_string()).collect(),
        unreserved_pending: found.unreserved,
        binding: capture(store, id, path)?,
    };
    validate(store, id, &ack)?;
    let bytes = storage::serialize(&ack)?;
    let sha256 = hash(&bytes);
    Ok((ack, bytes, sha256))
}
// 確認記録を公開し、公開した本文を読み直して同じ束縛が現在の記録と一致することを確かめる。
fn publish(store: &Store, id: &str, ack: &Acknowledgement, bytes: &[u8]) -> Result<()> {
    storage::recovery_control(&control(store, id), ack)?;
    let published = matching(store, id)?.context("Registry acknowledgement was not published.")?;
    ensure!(
        storage::serialize(&published)? == bytes,
        "Published registry acknowledgement differs from the expected bytes."
    );
    Ok(())
}
// 確認記録だけを取り除く（dry-runでは何もしない）。守る記録が残っていない、または止まっていない場合に使う。
fn retire(store: &Store, id: &str, apply: bool, reason: String) -> Result<Outcome> {
    ensure!(
        !storage::exists(&store.root.join(format!("{id}{PENDING_SUFFIX}")))?,
        "Registry acknowledgement has pending and final controls; both retained."
    );
    if apply {
        storage::remove(&control(store, id))?;
        ensure!(
            !present(store, id)?,
            "The registry acknowledgement remained after retirement."
        );
    }
    Ok(Outcome {
        ack: None,
        sha256: None,
        status: if apply {
            "acknowledgement_retired"
        } else {
            "would_retire_acknowledgement"
        },
        reason: Some(reason),
    })
}
// 既存の確認記録がある記録の処理。排他ロックの下で、現在の状態の判定から書込みまで続けて行う。
// 止まったままなら現在の中身へ束縛し直し、止まっていなければ確認記録を取り除く。
// 確認記録が読めない・壊れている場合も、この2通りのどちらかになる。
fn run_existing(
    store: &Store,
    id: &str,
    location: &'static str,
    path: &Path,
    apply: bool,
) -> Result<Outcome> {
    ensure!(
        !storage::exists(&store.root.join(format!("{id}{PENDING_SUFFIX}")))?,
        "Registry acknowledgement has pending and final controls; both retained."
    );
    let existing = matching(store, id)
        .and_then(|a| a.context("Registry acknowledgement is absent."))
        .and_then(|a| {
            ensure!(
                a.location == location,
                "The existing acknowledgement describes another location."
            );
            Ok(a)
        });
    // 読めない記録・解除できない形はここでErrになり、確認記録と記録を変えずに拒否する。
    let Some(found) = classify(store, id, location, path)? else {
        let reason = match &existing {
            Err(e) => e.to_string(),
            Ok(_) => "The record is no longer stopped.".to_string(),
        };
        return retire(store, id, apply, reason);
    };
    if let Ok(ack) = existing {
        let sha256 = hash(&Held::read(&control(store, id))?.bytes);
        return Ok(Outcome {
            ack: Some(ack),
            sha256: Some(sha256),
            status: "already_acknowledged",
            reason: None,
        });
    }
    let reason = existing.err().map(|e| e.to_string());
    let (ack, bytes, sha256) = build(store, id, location, path, found)?;
    if apply {
        // 取り除いてから同じ本文の規則で公開し直す。途中で止まっても元の止まりへ戻るだけで、記録は変えない。
        storage::remove(&control(store, id))?;
        publish(store, id, &ack, &bytes)?;
    }
    Ok(Outcome {
        ack: Some(ack),
        sha256: Some(sha256),
        status: if apply {
            "reacknowledged"
        } else {
            "would_reacknowledge"
        },
        reason,
    })
}
fn run(store: &Store, id: &str, apply: bool, base: &Path) -> Result<(Outcome, PathBuf)> {
    let Some((location, path)) = locate(store, id, base)? else {
        // どちらの場所にも記録がない。確認記録が残っていれば守る記録がないため、確認記録だけを取り除く。
        ensure!(present(store, id)?, "Registry operation was not found.");
        let outcome = retire(
            store,
            id,
            apply,
            "The record directory is absent.".to_string(),
        )?;
        return Ok((outcome, store.root.join(id)));
    };
    if present(store, id)? {
        let outcome = run_existing(store, id, location, &path, apply)?;
        return Ok((outcome, path));
    }
    let found = classify(store, id, location, &path)?.with_context(|| {
        format!(
            "Registry operation {id} is not blocked; there is nothing to acknowledge. Use purge to dispose of it."
        )
    })?;
    let (ack, bytes, sha256) = build(store, id, location, &path, found)?;
    if apply {
        publish(store, id, &ack, &bytes)?;
    }
    Ok((
        Outcome {
            ack: Some(ack),
            sha256: Some(sha256),
            status: if apply {
                "acknowledged"
            } else {
                "would_acknowledge"
            },
            reason: None,
        },
        path,
    ))
}
// 単体テスト用。公開しない本文（dry-runと同じ証拠）を返し、途中公開の再開を再現する。
#[cfg(test)]
pub fn expected_bytes(store: &Store, id: &str) -> Result<Vec<u8>> {
    let (outcome, _) = run(
        store,
        id,
        false,
        Path::new(&store.config.data.backup_directory),
    )?;
    storage::serialize(
        &outcome
            .ack
            .context("No acknowledgement would be written.")?,
    )
}
// 表示用。読めなくても確認の成否には影響させない。
fn manifest_of(path: &Path) -> Option<Manifest> {
    Held::read(&path.join(MANIFEST)).ok()?.decode().ok()
}
/// `registry-acknowledge`のCore。拒否は例外にせず、failedの項目として返す。
pub fn execute(store: &Store, id: &str, apply: bool) -> Result<Value> {
    execute_at(
        store,
        id,
        apply,
        Path::new(&store.config.data.backup_directory),
    )
}
// 旧領域の親を指定して実行する。通常はbackupDirectoryで、テストだけが見えない親を渡す。
pub(super) fn execute_at(store: &Store, id: &str, apply: bool, base: &Path) -> Result<Value> {
    let mut result = json!({
        "operationId": id,
        "dryRun": !apply,
        "items": [{"kind":null,"path":null,"status":"","error":null,"backupPath":null,"sha256":null,"size":null}],
        "acknowledgement": null,
        "warnings": [],
    });
    match run(store, id, apply, base) {
        Ok((outcome, path)) => {
            if let Some(manifest) = manifest_of(&path) {
                if let Ok(target) = Target::new(
                    &manifest.path,
                    &manifest.view,
                    manifest.value_name.clone(),
                    "normal",
                ) {
                    result["items"][0] = super::item(&target);
                }
                result["items"][0]["backupPath"] = json!(path.join(SNAPSHOT));
                result["items"][0]["sha256"] = json!(manifest.sha256);
                result["items"][0]["size"] = json!(manifest.size);
            }
            result["items"][0]["status"] = json!(outcome.status);
            if let Some(ack) = &outcome.ack {
                let receipts: Vec<&str> = ack
                    .binding
                    .files
                    .iter()
                    .filter(|f| storage::receipt_parts(&f.name).is_some())
                    .map(|f| f.name.as_str())
                    .collect();
                result["acknowledgement"] = json!({
                    "path": control(store, id),
                    "sha256": outcome.sha256,
                    "location": ack.location,
                    "reasons": ack.reasons,
                    "unreservedPending": ack.unreserved_pending,
                    "receipts": receipts,
                    "capacityBytes": capacity(ack),
                    "previousMismatch": outcome.reason,
                });
                super::warning(&mut result, NOTE);
                if ack.location == "legacy" {
                    super::warning(&mut result, LEGACY_NOTE);
                }
            } else {
                // 取り除いた確認記録。記録はもう止まっていないため、restore・purgeは通常の判定に戻る。
                result["acknowledgement"] = json!({
                    "path": control(store, id),
                    "sha256": null,
                    "previousMismatch": outcome.reason,
                });
                super::warning(&mut result, RETIRE_NOTE);
            }
        }
        Err(e) => {
            result["items"][0]["status"] = json!("failed");
            result["items"][0]["error"] = json!(e.to_string());
            super::warning(&mut result, NOTE);
        }
    }
    Ok(result)
}
