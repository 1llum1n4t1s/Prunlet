//! 削除の判断を行う純粋関数。観測の構造体を受け取って結果だけを返し、入出力やOS依存の呼び出しをしない。
//! 全OSでビルドと単体テストの対象にする（呼び出すのはWindowsのCoreだけ）。

#![cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "呼び出すのはWindowsのCoreだけで、他OSでもビルドと単体テストの対象にする"
    )
)]

use anyhow::{Result, bail};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::PathBuf};

/// 対象の種別（結果のJSONの`kind`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    Directory,
    Junction,
    Symlink,
}
impl Kind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Kind::File => "file",
            Kind::Directory => "directory",
            Kind::Junction => "junction",
            Kind::Symlink => "symlink",
        }
    }
}
/// reparse tagと属性から種別を決める。未対応のreparse pointは拒否する。
pub(crate) fn kind_of(reparse_tag: u32, is_dir: bool) -> Result<Kind> {
    Ok(match reparse_tag {
        0 if is_dir => Kind::Directory,
        0 => Kind::File,
        0xA0000003 => Kind::Junction,
        0xA000000C => Kind::Symlink,
        _ => bail!("Unsupported reparse point"),
    })
}

/// 保護領域の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RootKind {
    /// 設定の中央metadata領域。
    Metadata,
    /// ボリュームごとの復元領域。
    Recovery,
    /// `$Recycle.Bin`。
    RecycleBin,
}
/// 保護領域1つと対象の位置関係の観測。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RootHit {
    pub(crate) kind: RootKind,
    /// 対象が保護領域の中にある。
    pub(crate) target_inside: bool,
    /// 保護領域が対象の中にある。
    pub(crate) target_contains: bool,
}
/// 対象が保護領域に触れるときの拒否文。最初に触れた領域で決める（観測は`Metadata`、他の順）。
pub(crate) fn protection_violation(is_dir: bool, roots: &[RootHit]) -> Option<&'static str> {
    let hit = roots
        .iter()
        .find(|root| root.target_inside || (is_dir && root.target_contains))?;
    Some(match hit.kind {
        RootKind::Metadata => "Target is inside or contains the metadata recovery directory",
        RootKind::RecycleBin => {
            "Windows Recycle Bin storage is protected; use the Windows Recycle Bin to manage its contents"
        }
        RootKind::Recovery => "Target is inside or contains a volume recovery directory",
    })
}

/// 投入前の対象1件の観測。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TargetObservation {
    pub(crate) present: bool,
    pub(crate) is_dir: bool,
    pub(crate) is_reparse: bool,
    pub(crate) reparse_tag: u32,
    pub(crate) reserved_name: bool,
    /// 通常のフォルダーを再帰なしで削除するときだけ観測する。未観測は空と見なさない（拒否側）。
    pub(crate) dir_empty: Option<bool>,
}
/// 投入前の判断。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decision {
    AlreadyAbsent,
    WouldRecycle,
    WouldPermanentlyDelete,
    Reject(&'static str),
}
impl Decision {
    /// 結果JSONの`status`。拒否は項目の失敗として別に扱うため`None`。
    pub(crate) fn status(self) -> Option<&'static str> {
        match self {
            Decision::AlreadyAbsent => Some("already_absent"),
            Decision::WouldRecycle => Some("would_recycle"),
            Decision::WouldPermanentlyDelete => Some("would_permanently_delete"),
            Decision::Reject(_) => None,
        }
    }
}
/// 予約名・予約名のフォルダーやリンク・再帰なしの非空フォルダーを拒否し、残りをゴミ箱か永久削除に振り分ける。
pub(crate) fn preflight_decision(obs: &TargetObservation, recursive: bool) -> Decision {
    if !obs.present {
        return Decision::AlreadyAbsent;
    }
    if let Some(reason) = rejection(obs, recursive) {
        return Decision::Reject(reason);
    }
    if obs.reserved_name {
        Decision::WouldPermanentlyDelete
    } else {
        Decision::WouldRecycle
    }
}
/// 拒否の理由。表の上から最初に当たったものを返す。
fn rejection(obs: &TargetObservation, recursive: bool) -> Option<&'static str> {
    let ordinary_directory = obs.is_dir && !obs.is_reparse;
    [
        (
            kind_of(obs.reparse_tag, obs.is_dir).is_err(),
            "Unsupported reparse point",
        ),
        (
            obs.reserved_name && (obs.is_dir || obs.is_reparse),
            "Reserved names are supported only for ordinary files",
        ),
        (
            ordinary_directory && !recursive && obs.dir_empty != Some(true),
            "Nonempty directories require explicit recursive deletion",
        ),
    ]
    .into_iter()
    .find_map(|(hit, reason)| hit.then_some(reason))
}
/// dry-runの警告。ゴミ箱へ送る見込みの項目があるときだけ、実際は永久削除になり得ることを添える。
pub(crate) fn dry_run_warnings(decisions: &[Decision]) -> Vec<String> {
    if decisions.contains(&Decision::WouldRecycle) {
        vec!["Dry-run cannot determine whether Windows will recycle an item; an oversized file or directory, or an item on a volume configured for immediate deletion, may be permanently deleted.".into()]
    } else {
        vec![]
    }
}

/// 投入前に失敗した項目（診断文。無いものは`None`）が1件でもあれば、何も投入せず止める文言。
pub(crate) fn preflight_blocked(failed: &[Option<&str>]) -> Option<String> {
    if failed.is_empty() {
        return None;
    }
    let details: Vec<&str> = failed.iter().flatten().copied().collect();
    Some(format!(
        "Deletion preflight failed; original targets were retained. {}",
        details.join(" ")
    ))
}

/// 項目の最終状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Recycled,
    PermanentlyDeleted,
    Ambiguous,
    Failed,
}
impl Status {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Status::Recycled => "recycled",
            Status::PermanentlyDeleted => "permanently_deleted",
            Status::Ambiguous => "ambiguous",
            Status::Failed => "failed",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ItemResult {
    pub(crate) status: Status,
    pub(crate) error: Option<String>,
}
fn item(status: Status, error: impl Into<String>) -> ItemResult {
    ItemResult {
        status,
        error: Some(error.into()),
    }
}
const NOT_RETRIED: &str =
    " The operation was not retried. Inspect source and Windows Recycle Bin before further action.";

/// Shellへ投入した結果の観測。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ShellOutcome {
    /// Shellがゴミ箱へ移した。`final_check`は返却実体と元名の消失の最終確認（失敗は文言）。
    Recycled { final_check: Result<(), String> },
    /// Shellが永久削除を許した。`probe_failure`は永久削除へ進む直前の検査の失敗（文言）。
    PermanentAllowed { probe_failure: Option<String> },
    /// 失敗。`diagnostic`は診断文。
    Failed { diagnostic: String },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecycleObservation {
    /// Shellへ投入した（結果が不明になり得る）。
    pub(crate) started: bool,
    pub(crate) outcome: ShellOutcome,
}
/// Shell投入後の次の段階。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RecycleStep {
    Finished(ItemResult),
    /// 永久削除へ進む。
    Permanent,
}
pub(crate) fn recycle_item_result(obs: &RecycleObservation) -> RecycleStep {
    match &obs.outcome {
        ShellOutcome::Recycled {
            final_check: Ok(()),
        } => RecycleStep::Finished(ItemResult {
            status: Status::Recycled,
            error: None,
        }),
        ShellOutcome::Recycled {
            final_check: Err(error),
        } => RecycleStep::Finished(item(
            Status::Ambiguous,
            format!(
                "Windows returned a recycled object but final verification failed: {error}. Inspect source and Windows Recycle Bin; do not resend deletion."
            ),
        )),
        ShellOutcome::PermanentAllowed {
            probe_failure: Some(error),
        } => RecycleStep::Finished(item(
            Status::Ambiguous,
            format!("{error}. Do not resend deletion."),
        )),
        ShellOutcome::PermanentAllowed {
            probe_failure: None,
        } => RecycleStep::Permanent,
        ShellOutcome::Failed { diagnostic } if obs.started => RecycleStep::Finished(item(
            Status::Ambiguous,
            format!("{diagnostic}{NOT_RETRIED}"),
        )),
        ShellOutcome::Failed { diagnostic } => {
            RecycleStep::Finished(item(Status::Failed, diagnostic.clone()))
        }
    }
}
/// 永久削除の結果。`Err`は診断文。`started`は削除の呼び出し後（一部が消えた可能性がある）を表す。
pub(crate) fn permanent_item_result(started: bool, result: Result<(), &str>) -> ItemResult {
    match result {
        Ok(()) => ItemResult {
            status: Status::PermanentlyDeleted,
            error: None,
        },
        Err(diagnostic) if started => item(
            Status::Ambiguous,
            format!("{diagnostic} Some entries may have been permanently deleted.{NOT_RETRIED}"),
        ),
        Err(diagnostic) => item(Status::Failed, diagnostic),
    }
}
/// 永久削除のworkerを起動できなかった項目の結果。
pub(crate) fn permanent_spawn_failure(started: bool, error: &str) -> ItemResult {
    let prefix = format!(
        "Permanent deletion worker could not be started; no permanent deletion was attempted by this worker: {error}."
    );
    if started {
        item(
            Status::Ambiguous,
            format!(
                "{prefix} Windows was already called for this item. The operation was not retried. Inspect source and Windows Recycle Bin before further action; do not resend deletion."
            ),
        )
    } else {
        item(
            Status::Failed,
            format!("{prefix} Earlier completed items were not retried."),
        )
    }
}
/// 永久削除のworkerが予期せず止まった項目の結果。
pub(crate) fn permanent_worker_stopped() -> ItemResult {
    item(
        Status::Ambiguous,
        "Permanent deletion worker stopped unexpectedly. Inspect source and Windows Recycle Bin; do not resend deletion.",
    )
}

/// 共通lockのslotの要求。対象と祖先を名前のhashでslotに割り当て、対象は排他、祖先は共有で要求する。
/// 同じslotへの要求は排他を優先する。`normalize`は名前の大文字化（OS依存なので注入する）。
pub(crate) fn claim_slots(
    targets: &[PathBuf],
    normalize: impl Fn(&str) -> Result<String>,
) -> Result<BTreeMap<u32, bool>> {
    let mut claims: BTreeMap<u32, bool> = BTreeMap::new();
    for target in targets {
        let mut current = Some(target.as_path());
        let mut exclusive = true;
        while let Some(path) = current {
            let name = normalize(path.to_string_lossy().trim_end_matches('\\'))?;
            let hash = Sha256::digest(name.as_bytes());
            let slot = u16::from_le_bytes([hash[0], hash[1]]) as u32;
            claims
                .entry(slot)
                .and_modify(|e| *e |= exclusive)
                .or_insert(exclusive);
            exclusive = false;
            current = path.parent();
        }
    }
    Ok(claims)
}

/// 失敗の診断文の入力。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DiagnosticInput<'a> {
    /// 要求した対象のパス。
    pub(crate) target: &'a str,
    /// エラー連鎖の文言（`{error:#}`）。
    pub(crate) error: &'a str,
    /// エラー連鎖にあるWin32コード。
    pub(crate) code: Option<i32>,
}
const LOCK_HRESULTS: [&str; 6] = [
    "0X80270021",
    "0X80270027",
    "0X80270028",
    "0X80070005",
    "0X80070020",
    "0X80070021",
];
/// 使用中のプロセスを調べる価値がある失敗か。`error_upper`は大文字化したエラー文言。
pub(crate) fn should_query_holders(code: Option<i32>, error_upper: &str) -> bool {
    matches!(code, Some(5 | 32 | 33))
        || LOCK_HRESULTS
            .iter()
            .any(|value| error_upper.contains(value))
}
/// 診断文（使用中プロセスの照会結果を除く）を組み立てる。
pub(crate) fn format_diagnostic(input: &DiagnosticInput) -> String {
    let mut result = format!(
        "Target: {}. {}",
        serde_json::json!(input.target),
        input.error
    );
    if let Some(code) = input.code {
        result.push_str(&code_text(code));
    }
    result.push_str(code_guidance(input.code));
    let text = input.error.to_uppercase();
    if input.code == Some(5) {
        result.push_str(ACCESS_DENIED_CAUSE);
    }
    result.push_str(&text_notes(&text, input.code == Some(5)));
    result
}
const ACCESS_DENIED_CAUSE: &str = " Windows access denial can result from security restrictions, pending deletion, or other access conditions; error 5 alone does not identify the cause.";
/// Win32コードの表記。CLR例外の固定番号は再現せず、Win32値から導出したことを明示する。
/// COM/Shellが実際に返したHRESULTは元のerror内にそのまま保持する。
fn code_text(code: i32) -> String {
    let mut text = format!("; native error {code}.");
    if code > 0 {
        let hresult = 0x8007_0000_u32 | (code as u32 & 0xffff);
        text.push_str(&format!(
            " HRESULT 0x{hresult:08X} (derived from Win32 error {code})."
        ));
    }
    text
}
fn code_guidance(code: Option<i32>) -> &'static str {
    match code {
        Some(32 | 33) => {
            " Windows reported a sharing or lock violation; close the application using the target before a new manual request."
        }
        Some(5) => " Windows reported access denied. No permissions or owner were changed.",
        _ => "",
    }
}
/// エラー文言（大文字）に含まれるHRESULTごとの注記。`denied`は既にアクセス拒否の注記を付けた。
fn text_notes(text: &str, denied: bool) -> String {
    const NOTES: [(&str, &str); 3] = [
        ("0X80070005", ACCESS_DENIED_CAUSE),
        (
            "(HRESULT 0X80270021)",
            " Windows denied access to the source (COPYENGINE_E_ACCESS_DENIED_SRC); this does not identify a locking process.",
        ),
        (
            "(HRESULT 0X80270022)",
            " Windows denied access to the destination (COPYENGINE_E_ACCESS_DENIED_DEST); this does not identify a locking process.",
        ),
    ];
    NOTES
        .iter()
        .filter(|(key, note)| text.contains(key) && !(denied && *note == ACCESS_DENIED_CAUSE))
        .map(|(_, note)| *note)
        .collect()
}

/// Restart Managerが返した、対象を使用中のプロセス。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Holder {
    pub(crate) pid: u32,
    pub(crate) name: String,
}
const LOCK_NOTE: &str = "This is a current, non-exhaustive observation; it does not prove the cause of the original deletion failure.";
/// 使用中のプロセスの照会結果を、失敗の診断文へ添える文にする。`Err`は照会しなかった・できなかった理由。
pub(crate) fn lock_diagnostic(target: &str, holders: &Result<Vec<Holder>, String>) -> String {
    match holders {
        Err(reason) => format!(
            " Lock diagnostics unavailable ({reason}); the original deletion result is unchanged."
        ),
        Ok(found) if found.is_empty() => {
            format!(
                " Lock diagnostics: no current Restart Manager file user was identified. {LOCK_NOTE}"
            )
        }
        Ok(found) => {
            let users: Vec<String> = found
                .iter()
                .map(|holder| {
                    format!(
                        "PID {} ({}), Restart Manager file user {}",
                        holder.pid,
                        serde_json::json!(holder.name),
                        serde_json::json!(target)
                    )
                })
                .collect();
            format!(
                " Lock diagnostics observed: {}. {LOCK_NOTE}",
                users.join("; ")
            )
        }
    }
}

/// 即時削除設定の観測（レジストリ・ボリューム名）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ImmediateObservation {
    /// ボリューム名が`\\?\Volume{GUID}\`の形。
    pub(crate) volume_guid_form: bool,
    /// `NoRecycleFiles`ポリシーが存在する（ゴミ箱を使わない設定が別の経路で強制されている）。
    pub(crate) no_recycle_files_policy: bool,
    /// `NukeOnDelete`の（種別, 値）。
    pub(crate) nuke_on_delete: Option<(u32, Vec<u8>)>,
}
const REG_DWORD: u32 = 4;
/// 本人がボリュームのゴミ箱を無効にした（`NukeOnDelete`=1）と確認できるときだけ真。
pub(crate) fn accepts_immediate_delete(obs: &ImmediateObservation) -> bool {
    obs.volume_guid_form
        && !obs.no_recycle_files_policy
        && matches!(&obs.nuke_on_delete, Some((REG_DWORD, data)) if data[..] == 1u32.to_le_bytes())
}
/// 取り外したドライブ（Win32 2・3）を確認できたコードか。
pub(crate) fn recovery_volume_absent_code(code: Option<i32>) -> bool {
    matches!(code, Some(2 | 3))
}
/// FileFailure通知の項目が、投入した固定元そのものかの判定。
/// 物理パスは正規完全名`expected`か、投入前に受理した別名`accepted`との完全一致だけを認める。
/// `name`が通知された場合は、通知された物理パスの葉名との完全一致も要求する。
pub(crate) fn failure_item_matches(
    actual: &std::path::Path,
    name: Option<&str>,
    expected: &std::path::Path,
    accepted: Option<&std::path::Path>,
) -> bool {
    if actual != expected && accepted != Some(actual) {
        return false;
    }
    match name {
        Some(name) => actual.file_name().and_then(|x| x.to_str()) == Some(name),
        None => true,
    }
}
/// Shellの失敗が、永久削除へ進んでよい「サイズ超過・利用不可」か。
/// 作成済み・結果不明・別の失敗が混ざる場合は進まない。
pub(crate) fn permits_permanent_failure(
    uncertain: bool,
    failure: Option<i32>,
    code: i32,
    created: bool,
    permitted: &[i32],
) -> bool {
    !created
        && !uncertain
        && failure.is_none_or(|failure| failure == code)
        && permitted.contains(&code)
}

#[cfg(test)]
mod tests {
    //! cognitive complexityが基準を超える`preflight_decision`と`format_diagnostic`だけを、1テスト1例で確かめる。
    use super::*;

    fn file() -> TargetObservation {
        TargetObservation {
            present: true,
            is_dir: false,
            is_reparse: false,
            reparse_tag: 0,
            reserved_name: false,
            dir_empty: None,
        }
    }
    fn dir(dir_empty: Option<bool>) -> TargetObservation {
        TargetObservation {
            is_dir: true,
            dir_empty,
            ..file()
        }
    }
    fn junction() -> TargetObservation {
        TargetObservation {
            is_dir: true,
            is_reparse: true,
            reparse_tag: 0xA0000003,
            ..file()
        }
    }

    #[test]
    fn preflight_absent_target_is_already_absent() {
        let obs = TargetObservation {
            present: false,
            ..file()
        };
        assert_eq!(preflight_decision(&obs, false), Decision::AlreadyAbsent);
    }
    #[test]
    fn preflight_unsupported_reparse_is_rejected() {
        let obs = TargetObservation {
            is_reparse: true,
            reparse_tag: 0x8000_0017,
            ..file()
        };
        assert_eq!(
            preflight_decision(&obs, true),
            Decision::Reject("Unsupported reparse point")
        );
    }
    #[test]
    fn preflight_reserved_directory_is_rejected() {
        let obs = TargetObservation {
            reserved_name: true,
            ..dir(Some(true))
        };
        assert_eq!(
            preflight_decision(&obs, true),
            Decision::Reject("Reserved names are supported only for ordinary files")
        );
    }
    #[test]
    fn preflight_reserved_junction_is_rejected() {
        let obs = TargetObservation {
            reserved_name: true,
            ..junction()
        };
        assert_eq!(
            preflight_decision(&obs, true),
            Decision::Reject("Reserved names are supported only for ordinary files")
        );
    }
    #[test]
    fn preflight_nonempty_directory_without_recursive_is_rejected() {
        assert_eq!(
            preflight_decision(&dir(Some(false)), false),
            Decision::Reject("Nonempty directories require explicit recursive deletion")
        );
    }
    #[test]
    fn preflight_unobserved_directory_without_recursive_is_rejected() {
        assert_eq!(
            preflight_decision(&dir(None), false),
            Decision::Reject("Nonempty directories require explicit recursive deletion")
        );
    }
    #[test]
    fn preflight_empty_directory_without_recursive_is_recycled() {
        assert_eq!(
            preflight_decision(&dir(Some(true)), false),
            Decision::WouldRecycle
        );
    }
    #[test]
    fn preflight_nonempty_directory_with_recursive_is_recycled() {
        assert_eq!(
            preflight_decision(&dir(Some(false)), true),
            Decision::WouldRecycle
        );
    }
    #[test]
    fn preflight_junction_without_recursive_is_recycled() {
        assert_eq!(
            preflight_decision(&junction(), false),
            Decision::WouldRecycle
        );
    }
    #[test]
    fn preflight_reserved_file_is_permanently_deleted() {
        let obs = TargetObservation {
            reserved_name: true,
            ..file()
        };
        assert_eq!(
            preflight_decision(&obs, false),
            Decision::WouldPermanentlyDelete
        );
    }
    #[test]
    fn preflight_ordinary_file_is_recycled() {
        assert_eq!(preflight_decision(&file(), false), Decision::WouldRecycle);
    }

    fn diagnostic(error: &str, code: Option<i32>) -> String {
        format_diagnostic(&DiagnosticInput {
            target: "t",
            error,
            code,
        })
    }
    #[test]
    fn diagnostic_without_code_keeps_only_target_and_error() {
        assert_eq!(diagnostic("boom", None), "Target: \"t\". boom");
    }
    #[test]
    fn diagnostic_zero_code_has_no_derived_hresult() {
        assert_eq!(
            diagnostic("boom", Some(0)),
            "Target: \"t\". boom; native error 0."
        );
    }
    #[test]
    fn diagnostic_plain_code_derives_hresult_without_guidance() {
        assert_eq!(
            diagnostic("boom", Some(2)),
            "Target: \"t\". boom; native error 2. HRESULT 0x80070002 (derived from Win32 error 2)."
        );
    }
    #[test]
    fn diagnostic_sharing_violation_adds_lock_guidance() {
        assert_eq!(
            diagnostic("boom", Some(32)),
            "Target: \"t\". boom; native error 32. HRESULT 0x80070020 (derived from Win32 error 32). Windows reported a sharing or lock violation; close the application using the target before a new manual request."
        );
    }
    #[test]
    fn diagnostic_access_denied_adds_both_notes() {
        assert_eq!(
            diagnostic("boom", Some(5)),
            "Target: \"t\". boom; native error 5. HRESULT 0x80070005 (derived from Win32 error 5). Windows reported access denied. No permissions or owner were changed. Windows access denial can result from security restrictions, pending deletion, or other access conditions; error 5 alone does not identify the cause."
        );
    }
    #[test]
    fn diagnostic_access_denied_hresult_text_adds_cause_note() {
        assert_eq!(
            diagnostic("boom 0x80070005", None),
            "Target: \"t\". boom 0x80070005 Windows access denial can result from security restrictions, pending deletion, or other access conditions; error 5 alone does not identify the cause."
        );
    }
    #[test]
    fn diagnostic_copy_engine_source_denial_is_explained() {
        assert_eq!(
            diagnostic("boom (HRESULT 0x80270021)", None),
            "Target: \"t\". boom (HRESULT 0x80270021) Windows denied access to the source (COPYENGINE_E_ACCESS_DENIED_SRC); this does not identify a locking process."
        );
    }
    #[test]
    fn diagnostic_copy_engine_destination_denial_is_explained() {
        assert_eq!(
            diagnostic("boom (HRESULT 0x80270022)", None),
            "Target: \"t\". boom (HRESULT 0x80270022) Windows denied access to the destination (COPYENGINE_E_ACCESS_DENIED_DEST); this does not identify a locking process."
        );
    }
}
