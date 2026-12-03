//! MCPのlauncher job所属の確認と、scope付きスレッドの起動。
use super::{OwnedHandle, wide};
use anyhow::{Result, bail};
use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::HANDLE,
    System::{
        JobObjects::{
            AssignProcessToJobObject, IsProcessInJob, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            OpenJobObjectW, QueryInformationJobObject,
        },
        SystemServices::{JOB_OBJECT_ASSIGN_PROCESS, JOB_OBJECT_QUERY},
        Threading::GetCurrentProcess,
    },
};

const MCP_LAUNCHER_JOB: &str = "PRUNLET_MCP_LAUNCHER_JOB";

fn belongs_to_job(process: HANDLE, job: &OwnedHandle) -> Result<bool> {
    let mut member = 0;
    if unsafe { IsProcessInJob(process, job.raw(), &mut member) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(member != 0)
}

/// launcherが環境変数で渡したjob名を検証し、UTF-16へ変換する。名前がなければNone。
fn launcher_job_name() -> Result<Option<Vec<u16>>> {
    let Some(name) = std::env::var_os(MCP_LAUNCHER_JOB) else {
        return Ok(None);
    };
    let valid = name
        .to_str()
        .and_then(|name| name.strip_prefix(r"Local\Prunlet.McpLauncher."))
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()));
    if !valid {
        bail!("Invalid Prunlet MCP launcher job name; deletion was not started");
    }
    Ok(Some(wide(&name)?))
}

fn kill_on_close(job: &OwnedHandle) -> Result<bool> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    if unsafe {
        QueryInformationJobObject(
            job.raw(),
            JobObjectExtendedLimitInformation,
            (&mut limits as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            null_mut(),
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(limits.BasicLimitInformation.LimitFlags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE != 0)
}

/// MCPの起動直後に、launcherのjobへ自分を入れる。
///
/// launcher（start-prunlet-mcp.ps1）は自分をKILL_ON_JOB_CLOSEのjobへ入れてからMCPを起動し、子が同じjobを
/// 継承することで「launcherが終わればMCPも止まる」を保証している。ところがMicrosoft Store版（MSIX）の
/// PowerShellが起動した子は、パッケージアプリの子プロセス生成の扱いにより親のjobを継承しない
/// （BREAKAWAY_OKの有無に関係なく外れることを実測した）。そのままでは寿命の保証がない。
///
/// ここでは名前で開いたjobがKILL_ON_JOB_CLOSEを持つことを確かめてから自分を入れ、開いたhandleはすぐ閉じる。
/// MCPがhandleを持ち続けると、launcherの終了後もjobが閉じず、終了時の停止が働かなくなるため。
/// 入れなかった場合も起動は続ける（通常の削除は使える）。
pub fn join_mcp_launcher_job() -> Result<()> {
    let Some(name) = launcher_job_name()? else {
        return Ok(());
    };
    let job = unsafe {
        OwnedHandle::from_raw(OpenJobObjectW(
            JOB_OBJECT_QUERY | JOB_OBJECT_ASSIGN_PROCESS,
            0,
            name.as_ptr(),
        ))?
    };
    if belongs_to_job(unsafe { GetCurrentProcess() }, &job)? {
        return Ok(());
    }
    if !kill_on_close(&job)? {
        bail!("Prunlet MCP launcher job does not stop its processes on close; it was not joined");
    }
    if unsafe { AssignProcessToJobObject(job.raw(), GetCurrentProcess()) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if !belongs_to_job(unsafe { GetCurrentProcess() }, &job)? {
        bail!("Prunlet MCP could not confirm its launcher job membership");
    }
    drop(job);
    Ok(())
}

// 起動失敗は通常のResultにし、起動済みworkerをscopeのpanicで失わない。
pub(crate) fn spawn_scoped<'scope, 'env, F, T>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    name: &str,
    run: F,
) -> std::io::Result<std::thread::ScopedJoinHandle<'scope, T>>
where
    F: FnOnce() -> T + Send + 'scope,
    T: Send + 'scope,
{
    std::thread::Builder::new()
        .name(name.into())
        .spawn_scoped(scope, run)
}
