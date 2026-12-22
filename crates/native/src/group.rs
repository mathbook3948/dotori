//! A program started together with everything it starts, ended as one.
//!
//! A server run through a wrapper, such as `npx` or a `.cmd` file, is the wrapper's child, and
//! ending the wrapper alone leaves the server running. On Unix the program leads a process group
//! of its own and the whole group is ended. On Windows it runs in a job that ends every program
//! in it when the job closes.

use std::io;

use tokio::process::Child;
use tokio::process::Command;

/// The programs one [`spawn_grouped`] call started. Dropping it ends them all.
#[derive(Debug)]
pub struct Group {
    #[cfg(unix)]
    leader: Option<i32>,
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
}

/// Starts `command` as [`crate::spawn_async`] does, in a group of its own. Keep the group as
/// long as the program should run, and drop it before the child so that the group is ended
/// while the child still holds its id.
pub fn spawn_grouped(command: &mut Command) -> io::Result<(Child, Group)> {
    #[cfg(unix)]
    {
        command.process_group(0);
        let child = crate::spawn_async(command)?;
        let leader = child.id().and_then(|id| i32::try_from(id).ok());
        Ok((child, Group { leader }))
    }
    #[cfg(windows)]
    {
        let job = windows_group::job()?;
        let child = crate::spawn_async(command)?;
        windows_group::hold(&job, &child)?;
        Ok((child, Group { _job: job }))
    }
}

#[cfg(unix)]
impl Drop for Group {
    fn drop(&mut self) {
        if let Some(leader) = self.leader.filter(|leader| *leader > 1) {
            // ast-grep-ignore
            // SAFETY: kill takes no pointers, and the negative id names only the group this made.
            unsafe {
                libc::kill(-leader, libc::SIGKILL);
            }
        }
    }
}

#[cfg(windows)]
mod windows_group {
    use std::io;
    use std::os::windows::io::FromRawHandle;
    use std::os::windows::io::OwnedHandle;

    use tokio::process::Child;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::AssignProcessToJobObject;
    use windows::Win32::System::JobObjects::CreateJobObjectW;
    use windows::Win32::System::JobObjects::JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    use windows::Win32::System::JobObjects::JOBOBJECT_EXTENDED_LIMIT_INFORMATION;
    use windows::Win32::System::JobObjects::JobObjectExtendedLimitInformation;
    use windows::Win32::System::JobObjects::SetInformationJobObject;
    use windows::core::PCWSTR;

    pub(super) fn job() -> io::Result<OwnedHandle> {
        // ast-grep-ignore
        // SAFETY: a job with no name and default security, owned by the handle made below.
        let job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(io::Error::from)?;
        // ast-grep-ignore
        // SAFETY: CreateJobObjectW just made the handle, and only this owner closes it.
        let owned = unsafe { OwnedHandle::from_raw_handle(job.0) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // ast-grep-ignore
        // SAFETY: `limits` is a live struct of the class named and of the size given.
        unsafe {
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        }
        .map_err(io::Error::from)?;
        Ok(owned)
    }

    pub(super) fn hold(job: &OwnedHandle, child: &Child) -> io::Result<()> {
        use std::os::windows::io::AsRawHandle;

        let process = child
            .raw_handle()
            .ok_or_else(|| io::Error::other("the program already ended"))?;
        // ast-grep-ignore
        // SAFETY: both handles are open: the job is owned by the caller and the child is not yet awaited.
        unsafe { AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(process)) }
            .map_err(io::Error::from)
    }
}
