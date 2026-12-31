//! Starting a program on Windows with two anonymous pipes as the only handles it inherits.
//!
//! The standard library starts a program with every inheritable handle of this process, so a
//! pipe end made inheritable for one child would also reach any program another thread starts
//! at the same moment. Here the child gets an explicit list of the two ends, the ends are
//! inheritable only while no other program starts through this crate, and the parent closes its
//! copies of them once the child runs. The child also runs in a job that ends it, and every
//! program it starts, when this process ends, however it ends, so it never outlives the
//! process that drives it.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::os::windows::io::FromRawHandle;
use std::os::windows::io::OwnedHandle;
use std::os::windows::process::ExitStatusExt;
use std::process::Command;
use std::process::ExitStatus;
use std::sync::OnceLock;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Foundation::HANDLE_FLAG_INHERIT;
use windows::Win32::Foundation::SetHandleInformation;
use windows::Win32::Foundation::WAIT_OBJECT_0;
use windows::Win32::Foundation::WAIT_TIMEOUT;
use windows::Win32::System::JobObjects::AssignProcessToJobObject;
use windows::Win32::System::JobObjects::CreateJobObjectW;
use windows::Win32::System::JobObjects::JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
use windows::Win32::System::JobObjects::JOBOBJECT_EXTENDED_LIMIT_INFORMATION;
use windows::Win32::System::JobObjects::JobObjectExtendedLimitInformation;
use windows::Win32::System::JobObjects::SetInformationJobObject;
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::System::Threading::CREATE_SUSPENDED;
use windows::Win32::System::Threading::CREATE_UNICODE_ENVIRONMENT;
use windows::Win32::System::Threading::CreateProcessW;
use windows::Win32::System::Threading::DeleteProcThreadAttributeList;
use windows::Win32::System::Threading::EXTENDED_STARTUPINFO_PRESENT;
use windows::Win32::System::Threading::GetExitCodeProcess;
use windows::Win32::System::Threading::InitializeProcThreadAttributeList;
use windows::Win32::System::Threading::LPPROC_THREAD_ATTRIBUTE_LIST;
use windows::Win32::System::Threading::PROC_THREAD_ATTRIBUTE_HANDLE_LIST;
use windows::Win32::System::Threading::PROCESS_INFORMATION;
use windows::Win32::System::Threading::ResumeThread;
use windows::Win32::System::Threading::STARTF_USESTDHANDLES;
use windows::Win32::System::Threading::STARTUPINFOEXW;
use windows::Win32::System::Threading::TerminateProcess;
use windows::Win32::System::Threading::UpdateProcThreadAttribute;
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::core::PCWSTR;
use windows::core::PWSTR;

/// A program started by [`spawn_with_pipes`]. Dropping it ends the program.
#[derive(Debug)]
pub struct PipedChild {
    process: OwnedHandle,
    id: u32,
}

impl PipedChild {
    /// The program's process id.
    #[must_use]
    pub fn id(&self) -> u32 {
        self.id
    }

    /// How the program ended, or nothing while it runs.
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let process = HANDLE(self.process.as_raw_handle());
        // ast-grep-ignore
        // SAFETY: `process` is this child's process handle, open while `self` lives.
        let waited = unsafe { WaitForSingleObject(process, 0) };
        if waited == WAIT_TIMEOUT {
            return Ok(None);
        }
        if waited != WAIT_OBJECT_0 {
            return Err(io::Error::last_os_error());
        }
        let mut code = 0u32;
        // ast-grep-ignore
        // SAFETY: `process` is open, and `code` is a live u32 the call fills.
        unsafe { GetExitCodeProcess(process, &raw mut code) }.map_err(io::Error::from)?;
        Ok(Some(ExitStatus::from_raw(code)))
    }

    /// Ends the program unless it has ended already.
    pub fn kill(&mut self) -> io::Result<()> {
        if self.try_wait()?.is_some() {
            return Ok(());
        }
        // ast-grep-ignore
        // SAFETY: `process` is this child's process handle, open while `self` lives.
        unsafe { TerminateProcess(HANDLE(self.process.as_raw_handle()), 1) }
            .map_err(io::Error::from)
    }
}

impl Drop for PipedChild {
    fn drop(&mut self) {
        let _ = self.kill();
    }
}

/// Starts `command`, made with [`crate::command`], with two pipes of its own: one it reads and
/// one it writes. They are the only handles it inherits, and it learns their numbers from the
/// argument `named(read, write)` makes, added after the command's own arguments. Gives the
/// program, the end that writes to what it reads, and the end that reads what it writes. The
/// program gets this process's environment as `command` changes it one variable at a time; a
/// command whose environment was cleared cannot be told apart and is not supported.
pub fn spawn_with_pipes(
    command: &Command,
    named: impl FnOnce(usize, usize) -> OsString,
) -> io::Result<(PipedChild, File, File)> {
    let alone = dotori_starts::alone();
    let (child_reads, to_child) = pipe()?;
    let (from_child, child_writes) = pipe()?;
    for end in [&child_reads, &child_writes] {
        // ast-grep-ignore
        // SAFETY: `end` is a pipe handle made above and still open.
        unsafe {
            SetHandleInformation(
                HANDLE(end.as_raw_handle()),
                HANDLE_FLAG_INHERIT.0,
                HANDLE_FLAG_INHERIT,
            )
        }
        .map_err(io::Error::from)?;
    }
    let inherited = [
        HANDLE(child_reads.as_raw_handle()),
        HANDLE(child_writes.as_raw_handle()),
    ];
    let mut line = command_line(
        command.get_program(),
        command
            .get_args()
            .chain([named(inherited[0].0 as usize, inherited[1].0 as usize).as_os_str()]),
    )?;
    let program = wide(command.get_program())?;
    let environment = environment(command)?;
    let folder = command
        .get_current_dir()
        .map(|folder| wide(folder.as_os_str()))
        .transpose()?;
    let started = with_handle_list(&inherited, |list| {
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = u32::try_from(size_of::<STARTUPINFOEXW>()).unwrap_or(u32::MAX);
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.lpAttributeList = list;
        let mut started = PROCESS_INFORMATION::default();
        // ast-grep-ignore
        // SAFETY: the strings, the two-NUL-ended environment block and the attribute list in `startup` outlive the call.
        unsafe {
            CreateProcessW(
                PCWSTR(program.as_ptr()),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                true,
                CREATE_NO_WINDOW
                    | CREATE_UNICODE_ENVIRONMENT
                    | EXTENDED_STARTUPINFO_PRESENT
                    | CREATE_SUSPENDED,
                Some(environment.as_ptr().cast()),
                folder
                    .as_ref()
                    .map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr())),
                &raw const startup.StartupInfo,
                &raw mut started,
            )
        }
        .map_err(io::Error::from)?;
        Ok(started)
    })?;
    drop((child_reads, child_writes));
    drop(alone);
    // ast-grep-ignore
    // SAFETY: CreateProcessW handed back these two handles for this process to close.
    let (process, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(started.hProcess.0),
            OwnedHandle::from_raw_handle(started.hThread.0),
        )
    };
    let tied = tie(&process);
    // ast-grep-ignore
    // SAFETY: `thread` is the suspended first thread CreateProcessW handed back, still open.
    let resumed = unsafe { ResumeThread(HANDLE(thread.as_raw_handle())) };
    let running = match tied {
        Err(error) => Err(error),
        Ok(()) if resumed == u32::MAX => Err(io::Error::last_os_error()),
        Ok(()) => Ok(()),
    };
    if let Err(error) = running {
        // ast-grep-ignore
        // SAFETY: `process` is the child's handle, open here; a child that cannot run as started is not left behind.
        let _ = unsafe { TerminateProcess(HANDLE(process.as_raw_handle()), 1) };
        return Err(error);
    }
    Ok((
        PipedChild {
            process,
            id: started.dwProcessId,
        },
        File::from(to_child),
        File::from(from_child),
    ))
}

fn tie(process: &OwnedHandle) -> io::Result<()> {
    static JOB: OnceLock<Result<usize, String>> = OnceLock::new();
    let job = JOB
        .get_or_init(|| {
            // ast-grep-ignore
            // SAFETY: a job with no name and default security, kept open for this process's life.
            let job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }
                .map_err(|error| error.message())?;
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
            .map_err(|error| error.message())?;
            Ok(job.0 as usize)
        })
        .clone()
        .map_err(io::Error::other)?;
    // ast-grep-ignore
    // SAFETY: `job` is the job made above, never closed, and `process` is open.
    unsafe {
        AssignProcessToJobObject(
            HANDLE(job as *mut std::ffi::c_void),
            HANDLE(process.as_raw_handle()),
        )
    }
    .map_err(io::Error::from)
}

fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let mut read = HANDLE::default();
    let mut write = HANDLE::default();
    // ast-grep-ignore
    // SAFETY: both are live HANDLEs the call fills; with no attributes neither is inheritable.
    unsafe { CreatePipe(&raw mut read, &raw mut write, None, 0) }.map_err(io::Error::from)?;
    // ast-grep-ignore
    // SAFETY: CreatePipe just made both handles, and only these owners close them.
    Ok(unsafe {
        (
            OwnedHandle::from_raw_handle(read.0),
            OwnedHandle::from_raw_handle(write.0),
        )
    })
}

fn with_handle_list<T>(
    handles: &[HANDLE; 2],
    start: impl FnOnce(LPPROC_THREAD_ATTRIBUTE_LIST) -> io::Result<T>,
) -> io::Result<T> {
    let mut size = 0usize;
    // ast-grep-ignore
    // SAFETY: with no list the call only writes the size one attribute needs into `size`.
    let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &raw mut size) };
    let mut memory = vec![0usize; size.div_ceil(size_of::<usize>())];
    let list = LPPROC_THREAD_ATTRIBUTE_LIST(memory.as_mut_ptr().cast());
    // ast-grep-ignore
    // SAFETY: `memory` is at least `size` bytes, aligned for pointers, and outlives the list.
    unsafe { InitializeProcThreadAttributeList(Some(list), 1, None, &raw mut size) }
        .map_err(io::Error::from)?;
    // ast-grep-ignore
    // SAFETY: `list` was initialized above, and `handles` outlives it, as the call requires.
    let listed = unsafe {
        UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            Some(handles.as_ptr().cast()),
            size_of_val(handles),
            None,
            None,
        )
    }
    .map_err(io::Error::from);
    let started = listed.and_then(|()| start(list));
    // ast-grep-ignore
    // SAFETY: `list` was initialized above and is deleted once, before `memory` is freed.
    unsafe { DeleteProcThreadAttributeList(list) };
    started
}

fn wide(text: &OsStr) -> io::Result<Vec<u16>> {
    let mut wide: Vec<u16> = text.encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a program's name or argument holds a NUL",
        ));
    }
    wide.push(0);
    Ok(wide)
}

fn command_line<'a>(
    program: &'a OsStr,
    args: impl Iterator<Item = &'a OsStr>,
) -> io::Result<Vec<u16>> {
    let mut line = Vec::new();
    for (index, arg) in std::iter::once(program).chain(args).enumerate() {
        if index > 0 {
            line.push(u16::from(b' '));
        }
        quote(&mut line, &wide(arg)?);
    }
    line.push(0);
    Ok(line)
}

fn quote(line: &mut Vec<u16>, arg: &[u16]) {
    let arg = &arg[..arg.len() - 1];
    let special = |unit: &u16| b" \t\n\x0b\"".map(u16::from).contains(unit);
    if !arg.is_empty() && !arg.iter().any(special) {
        line.extend_from_slice(arg);
        return;
    }
    let backslash = u16::from(b'\\');
    let mark = u16::from(b'"');
    line.push(mark);
    let mut slashes = 0;
    for &unit in arg {
        if unit == backslash {
            slashes += 1;
            continue;
        }
        let doubled = if unit == mark {
            slashes * 2 + 1
        } else {
            slashes
        };
        line.extend(std::iter::repeat_n(backslash, doubled));
        line.push(unit);
        slashes = 0;
    }
    line.extend(std::iter::repeat_n(backslash, slashes * 2));
    line.push(mark);
}

fn environment(command: &Command) -> io::Result<Vec<u16>> {
    let mut variables: BTreeMap<String, (OsString, OsString)> = std::env::vars_os()
        .map(|(name, value)| (name.to_string_lossy().to_uppercase(), (name, value)))
        .collect();
    for (name, value) in command.get_envs() {
        let key = name.to_string_lossy().to_uppercase();
        match value {
            Some(value) => variables.insert(key, (name.to_owned(), value.to_owned())),
            None => variables.remove(&key),
        };
    }
    let mut block = Vec::new();
    for (name, value) in variables.values() {
        let mut pair = name.clone();
        pair.push("=");
        pair.push(value);
        block.extend(wide(&pair)?);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}
