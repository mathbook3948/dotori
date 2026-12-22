//! A program started together with everything it starts, ended as one.
//!
//! A server run through a wrapper, such as `npx` or a `.cmd` file, is the wrapper's child, and
//! ending the wrapper alone leaves the server running. On Unix the program leads a process group
//! of its own and the whole group is ended. On Windows it runs in a job that ends every program
//! in it when the job closes, and it starts held back until it is in the job, so nothing it
//! starts is outside.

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
/// while the child still holds its id. Never wait for the child before the group is dropped:
/// once the child is reaped, the id may name another program's group. On Windows this sets the
/// command's creation flags, in place of any the caller set.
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
        command.creation_flags(windows_group::held_back());
        let child = crate::spawn_async(command)?;
        windows_group::hold(&job, &child)?;
        windows_group::let_run(&child)?;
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
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Diagnostics::ToolHelp::CreateToolhelp32Snapshot;
    use windows::Win32::System::Diagnostics::ToolHelp::TH32CS_SNAPTHREAD;
    use windows::Win32::System::Diagnostics::ToolHelp::THREADENTRY32;
    use windows::Win32::System::Diagnostics::ToolHelp::Thread32First;
    use windows::Win32::System::Diagnostics::ToolHelp::Thread32Next;
    use windows::Win32::System::JobObjects::AssignProcessToJobObject;
    use windows::Win32::System::JobObjects::CreateJobObjectW;
    use windows::Win32::System::JobObjects::JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    use windows::Win32::System::JobObjects::JOBOBJECT_EXTENDED_LIMIT_INFORMATION;
    use windows::Win32::System::JobObjects::JobObjectExtendedLimitInformation;
    use windows::Win32::System::JobObjects::SetInformationJobObject;
    use windows::Win32::System::Threading::CREATE_NO_WINDOW;
    use windows::Win32::System::Threading::CREATE_SUSPENDED;
    use windows::Win32::System::Threading::OpenThread;
    use windows::Win32::System::Threading::ResumeThread;
    use windows::Win32::System::Threading::THREAD_SUSPEND_RESUME;
    use windows::core::PCWSTR;

    pub(super) fn held_back() -> u32 {
        (CREATE_SUSPENDED | CREATE_NO_WINDOW).0
    }

    pub(super) fn let_run(child: &Child) -> io::Result<()> {
        let process = child
            .id()
            .ok_or_else(|| io::Error::other("the program already ended"))?;
        // ast-grep-ignore
        // SAFETY: a snapshot of the threads running now, closed below.
        let threads =
            unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }.map_err(io::Error::from)?;
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..THREADENTRY32::default()
        };
        let mut resumed = false;
        // ast-grep-ignore
        // SAFETY: `entry` is a live struct that says its own size, and `threads` is open.
        let mut more = unsafe { Thread32First(threads, &raw mut entry) }.is_ok();
        while more {
            if entry.th32OwnerProcessID == process {
                // ast-grep-ignore
                // SAFETY: the thread id comes from the snapshot, and the handle is closed below.
                if let Ok(thread) =
                    unsafe { OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID) }
                {
                    // ast-grep-ignore
                    // SAFETY: `thread` is the handle opened above, closed once here.
                    unsafe {
                        resumed |= ResumeThread(thread) != u32::MAX;
                        let _ = CloseHandle(thread);
                    }
                }
            }
            // ast-grep-ignore
            // SAFETY: as for the first entry.
            more = unsafe { Thread32Next(threads, &raw mut entry) }.is_ok();
        }
        // ast-grep-ignore
        // SAFETY: `threads` is the snapshot made above, closed once here.
        let _ = unsafe { CloseHandle(threads) };
        if resumed {
            Ok(())
        } else {
            Err(io::Error::other(
                "the program's thread could not be started",
            ))
        }
    }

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
