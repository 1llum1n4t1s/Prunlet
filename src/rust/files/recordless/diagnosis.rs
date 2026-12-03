//! 失敗した項目の診断文。使用中のプロセスの照会はRestart Manager（`lock_holders`）だけで行う。

use super::*;

#[derive(Debug)]
pub(super) struct FailureEntry(pub(super) PathBuf);
impl std::fmt::Display for FailureEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Failure entry: {}",
            serde_json::json!(self.0.to_string_lossy())
        )
    }
}

impl std::error::Error for FailureEntry {}

pub fn diagnose(path: &Path, error: &anyhow::Error) -> String {
    diagnose_with(path, error, true)
}
pub(super) fn diagnose_with(path: &Path, error: &anyhow::Error, inspect_locks: bool) -> String {
    let failure_path = error
        .downcast_ref::<FailureEntry>()
        .map(|e| e.0.as_path())
        .unwrap_or(path);
    let code = error.chain().find_map(|e| {
        e.downcast_ref::<std::io::Error>()
            .and_then(|e| e.raw_os_error())
    });
    let message = format!("{error:#}");
    let target = path.to_string_lossy();
    let mut result = decide::format_diagnostic(&decide::DiagnosticInput {
        target: &target,
        error: &message,
        code,
    });
    if inspect_locks && decide::should_query_holders(code, &message.to_uppercase()) {
        let holders = native::diagnostics::lock_holders(failure_path).map_err(|e| e.to_string());
        result.push_str(&decide::lock_diagnostic(
            &failure_path.to_string_lossy(),
            &holders,
        ));
    }
    result
}
