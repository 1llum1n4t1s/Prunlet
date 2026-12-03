//! 外部検証スクリプトから呼ばれるテスト用の入口。

use super::*;

#[cfg(test)]
pub(in crate::files) fn verification_native_contract(
    case: &str,
    fixture_root: &str,
) -> Result<Value> {
    let fixture = path::absolute(Path::new(fixture_root))?;
    let _parents = path::pin_directories(&fixture)?;
    match case {
        case if case.starts_with("file-root-pin-") => {
            return tests::root_pin_contract(case.trim_start_matches("file-root-pin-"), &fixture);
        }
        case if case.starts_with("file-before-recycle-") => {
            return tests::before_recycle_contract(
                case.trim_start_matches("file-before-recycle-"),
                &fixture,
            );
        }
        "file-parent-replacement" => {
            tests::native_permanent_parent_replacement_preserves_both_aliases()?
        }
        "file-post-shell-result-fault" => tests::native_post_shell_at(&fixture)?,
        "file-immediate-delete-replacement" => {
            return tests::immediate_replacement_contract(&fixture);
        }
        "file-size-permanent-spawn-fault" => {
            return tests::shell_permanent_spawn_fault(&fixture, false);
        }
        "file-setting-permanent-spawn-fault" => {
            return tests::shell_permanent_spawn_fault(&fixture, true);
        }
        "file-oversize-replace-root" => {
            return tests::oversize_root_race_contract("replace", &fixture);
        }
        "file-oversize-lock-root" => return tests::oversize_root_race_contract("lock", &fixture),
        case if case.starts_with("file-oversize-") => {
            return tests::oversize_native_contract(
                case.trim_start_matches("file-oversize-"),
                &fixture,
            );
        }
        "file-immediate-delete-setting" => {
            let setting = ImmediateDeleteSetting::capture(&fixture);
            return Ok(match setting {
                Some(setting) => {
                    setting.revalidate(&fixture)?;
                    serde_json::json!({"passed":true,"confirmed":true,"sid":setting.sid(),"volume":setting.volume(),"path":fixture})
                }
                None => serde_json::json!({"passed":true,"confirmed":false,"path":fixture}),
            });
        }
        _ => bail!("Unknown native file verification case: {case}"),
    }
    Ok(
        serde_json::json!({"passed":true,"case":case,"scope":"actual Windows native handles and candidate-source cfg(test) Core; shipping CLI/MCP verified separately","fixtureRoot":fixture,"retainedTempRoot":std::env::var_os("TEMP").map(PathBuf::from),"productFaultInjection":false}),
    )
}
#[cfg(test)]
pub(in crate::files) fn verification_independence(
    case: &str,
    fixture_root: &str,
    config: &Config,
) -> Result<Value> {
    tests::independence_contract(case, &path::absolute(Path::new(fixture_root))?, config)
}
