//! The only place in dotori with `unsafe` code: the calls into the operating system that have no
//! safe binding, each behind a safe function that checks what it is given. Every other crate
//! forbids `unsafe`.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod desktop;
mod group;
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod input_method;
pub mod notice;
#[cfg(target_os = "macos")]
mod password;
#[cfg(target_os = "windows")]
mod pipes;
mod programs;
mod stall;
mod visitor;

pub use group::Group;
pub use group::spawn_grouped;
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub use input_method::forget_composition;
pub use programs::find_program;
pub use programs::read_search_path_soon;
pub use programs::search_folders;
pub use stall::Stall;
pub use stall::watch_for_stalls;
pub use visitor::opened_by_this_user;

#[cfg(target_os = "macos")]
pub use password::PasswordTyping;
#[cfg(target_os = "windows")]
pub use pipes::PipedChild;
#[cfg(target_os = "windows")]
pub use pipes::spawn_with_pipes;

use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::Duration;

const LOOK_AGAIN: Duration = Duration::from_millis(10);
const PURGE_DELAY: libmimalloc_sys::mi_option_t = 15;
const RESERVE: &str = "MIMALLOC_RESERVE_OS_MEMORY";
const ONLY_RESERVED: &str = "MIMALLOC_DISALLOW_OS_ALLOC";

/// The environment a helper process starts with to take at most `memory` bytes: mimalloc
/// reserves that much up front and takes nothing more from the operating system, so an
/// allocation past it fails and the process ends.
#[must_use]
pub fn memory_cap(memory: u64) -> [(&'static str, String); 2] {
    [
        (RESERVE, format!("{}KiB", memory.div_ceil(1024))),
        (ONLY_RESERVED, String::from("1")),
    ]
}

/// Whether this process started with an environment [`memory_cap`] gives, so a helper may run
/// in it.
#[must_use]
pub fn memory_capped() -> bool {
    std::env::var(ONLY_RESERVED).is_ok_and(|only| only == "1")
        && std::env::var(RESERVE).is_ok_and(|reserve| {
            reserve
                .strip_suffix("KiB")
                .and_then(|kib| kib.parse::<u64>().ok())
                .is_some_and(|kib| kib > 0)
        })
}

/// Holds this process to `memory` bytes in all, what the operating system allocates for it
/// included, past which an allocation fails. On Windows it puts the process in a job with that
/// limit. Elsewhere it does nothing, and only [`memory_cap`] holds what Rust allocates.
pub fn limit_process_memory(memory: u64) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        windows_job::limit(memory)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = memory;
        Ok(())
    }
}

/// The processor time the calling thread has used since it started, so that a limit on how long
/// code may compute holds however busy the machine is with other work. None if the system does
/// not give it.
#[must_use]
pub fn thread_cpu_time() -> Option<Duration> {
    #[cfg(unix)]
    {
        let mut now = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // ast-grep-ignore
        // SAFETY: clock_gettime writes one timespec through a pointer to a live local.
        let read = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut now) };
        if read != 0 {
            return None;
        }
        Some(Duration::new(
            u64::try_from(now.tv_sec).ok()?,
            u32::try_from(now.tv_nsec).ok()?,
        ))
    }
    #[cfg(target_os = "windows")]
    {
        windows_thread::cpu_time()
    }
}

/// Hands the memory mimalloc holds but no longer uses back to the operating system, such as what
/// a large unloaded model leaves behind. Where mimalloc is not the allocator, it has nothing to
/// hand back.
pub fn return_unused_memory() {
    // ast-grep-ignore
    // SAFETY: mi_collect takes no pointers and only frees pages that hold no live allocation.
    unsafe { libmimalloc_sys::mi_collect(true) }
}

/// From now on, has mimalloc hand freed memory back to the operating system at once rather than
/// after its purge delay, so that loading a large model peaks lower. Where mimalloc is not the
/// allocator, it changes nothing.
pub fn return_freed_memory_at_once() {
    // ast-grep-ignore
    // SAFETY: mi_option_set takes no pointers, and mimalloc reads the purge delay again at every purge.
    unsafe { libmimalloc_sys::mi_option_set(PURGE_DELAY, 0) }
}

/// While any is held, mimalloc hands freed memory back to the operating system at once, as after
/// [`return_freed_memory_at_once`]. Dropping the last one brings back the delay from before the
/// first.
#[derive(Debug)]
#[must_use]
pub struct ReturningMemory(());

struct Returning {
    held: usize,
    delay: std::ffi::c_long,
}

static RETURNING: Mutex<Returning> = Mutex::new(Returning { held: 0, delay: 0 });

impl ReturningMemory {
    pub fn start() -> Self {
        let mut returning = RETURNING.lock().unwrap_or_else(PoisonError::into_inner);
        if returning.held == 0 {
            // ast-grep-ignore
            // SAFETY: mi_option_get takes no pointers and only reads the option.
            returning.delay = unsafe { libmimalloc_sys::mi_option_get(PURGE_DELAY) };
            return_freed_memory_at_once();
        }
        returning.held += 1;
        Self(())
    }
}

impl Drop for ReturningMemory {
    fn drop(&mut self) {
        let mut returning = RETURNING.lock().unwrap_or_else(PoisonError::into_inner);
        returning.held -= 1;
        if returning.held == 0 {
            // ast-grep-ignore
            // SAFETY: as in return_freed_memory_at_once.
            unsafe { libmimalloc_sys::mi_option_set(PURGE_DELAY, returning.delay) }
        }
    }
}

/// Shows `small` and `big`, whole PNG images of their side in pixels, as the icon of the window
/// with the Win32 handle `window`: in its corner and on its taskbar button. Elsewhere than on
/// Windows it does nothing, since the desktop finds the app's own icon.
pub fn set_window_icon(
    window: isize,
    small: (&[u8], u32),
    big: (&[u8], u32),
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        windows_icon::set(window, small, big)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, small, big);
        Ok(())
    }
}

/// Shows `png`, a whole PNG image, as the app's icon in the Dock on macOS, in place of the one
/// macOS gives a program without an app bundle. It must be called on the main thread once the
/// app has started. Elsewhere it does nothing, since the desktop finds the app's own icon.
pub fn set_dock_icon(png: &[u8]) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        macos_app::set_icon(png)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = png;
        Ok(())
    }
}

/// Runs the operating system's event loop on this thread for an app that has no windows and shows
/// only in the tray, calling `tick` about every `every` until it returns false. On macOS this must
/// be the main thread, and the app is kept out of the Dock and the app switcher from before it
/// starts. The app bundle already starts every process that way, so macOS is asked only where it
/// has not, and a Dock tile that stays is said and never ends the app. `tick` hears `true` once
/// each time macOS asks the running app to open again, as it does
/// when the owner opens the app while it runs, instead of starting a second copy. On Windows the
/// loop also ends when the system asks the thread to quit, and elsewhere it only calls `tick`,
/// since the tray needs no event loop there. Elsewhere than on macOS `tick` always hears `false`,
/// since opening the app again starts another process.
pub fn run_tray_loop(every: Duration, tick: impl FnMut(bool) -> bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        macos_app::run_tray_loop(every, tick)
    }
    #[cfg(target_os = "windows")]
    {
        let mut tick = tick;
        windows_loop::run(every, || tick(false));
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let mut tick = tick;
        while tick(false) {
            std::thread::sleep(every);
        }
        Ok(())
    }
}

/// Names this process to the Windows shell as `id`, so its windows group on the taskbar under the
/// Start menu shortcut that carries the same id and take that shortcut's name. It must be called
/// before the process opens a window. Elsewhere than on Windows it does nothing, since the desktop
/// names the windows by their app id.
pub fn set_shell_app_id(id: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
        // ast-grep-ignore
        // SAFETY: `wide` ends in a zero and outlives the call, which copies it.
        unsafe {
            windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(
                windows::core::PCWSTR(wide.as_ptr()),
            )
        }
        .map_err(|error| error.to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = id;
        Ok(())
    }
}

/// Lets whichever process next asks to come to the front do so, until the owner next types or
/// clicks, on Windows. A process the owner just started may come to the front, but a window it asks
/// another process to show would only flash on the taskbar without this. Elsewhere it does
/// nothing, since the windows come to the front when asked.
pub fn let_any_process_come_to_front() {
    #[cfg(target_os = "windows")]
    {
        // ast-grep-ignore
        // SAFETY: the call takes no pointers and fails harmlessly when this process has no right.
        let _ = unsafe {
            windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
            )
        };
    }
}

/// The file this program runs from. Linux names a file that was replaced while it runs, as an
/// update does, with ` (deleted)` at its end; the file now at that place is given instead.
pub fn own_program() -> std::io::Result<std::path::PathBuf> {
    std::env::current_exe().map(|program| in_place(program, |path| path.is_file()))
}

/// The program to start for a helper that talks with this process. On Linux it is this
/// process's own image, so the helper is the same build even after an update replaced the file.
pub fn same_program() -> std::io::Result<std::path::PathBuf> {
    let image = std::path::Path::new("/proc/self/exe");
    if cfg!(target_os = "linux") && image.exists() {
        return Ok(image.to_path_buf());
    }
    own_program()
}

/// A command that starts [`same_program`], named to the system as this program in its place, so
/// what it starts is listed under the program's own name.
pub fn same_command() -> std::io::Result<std::process::Command> {
    #[cfg_attr(
        not(unix),
        expect(unused_mut, reason = "only Unix names a command apart")
    )]
    let mut command = command(same_program()?);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::arg0(&mut command, own_program()?);
    Ok(command)
}

fn in_place(
    program: std::path::PathBuf,
    there: impl Fn(&std::path::Path) -> bool,
) -> std::path::PathBuf {
    const REPLACED: &str = " (deleted)";
    if !cfg!(target_os = "linux") || there(&program) {
        return program;
    }
    match program
        .to_str()
        .and_then(|text| text.strip_suffix(REPLACED))
    {
        Some(place) if there(std::path::Path::new(place)) => std::path::PathBuf::from(place),
        _ => program,
    }
}

/// A command that runs `program` the way dotori starts every other program: found by
/// [`find_program`] when it names no folder, with [`search_folders`] as its `PATH`, and on
/// Windows without a console window of its own, since dotori is a windowed program with no
/// console for it to share. A program that writes nothing to a console, such as a browser, shows
/// no difference.
#[must_use]
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let (program, path, (read, yes)) = programs::placed(program.as_ref());
    #[expect(
        clippy::disallowed_methods,
        reason = "the one place that makes a command, and it keeps the console window closed"
    )]
    let mut command = std::process::Command::new(program);
    if let Some(path) = path {
        command.env("PATH", path).env(read, yes);
    }
    without_console(&mut command);
    command
}

static STARTS: std::sync::RwLock<()> = std::sync::RwLock::new(());

fn starts_shared() -> std::sync::RwLockReadGuard<'static, ()> {
    STARTS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(windows)]
fn starts_alone() -> std::sync::RwLockWriteGuard<'static, ()> {
    STARTS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Starts `command`, made with [`command`], and returns once the program runs. No program starts
/// while [`writing`] runs.
pub fn spawn(command: &mut std::process::Command) -> std::io::Result<std::process::Child> {
    let _start = starts_shared();
    #[expect(
        clippy::disallowed_methods,
        reason = "the one place that starts a program, so no program starts while writing runs"
    )]
    command.spawn()
}

/// Whether this Linux lets only the programs its AppArmor profiles name set up a user namespace,
/// as Ubuntu does since 23.10. Browsers and bubblewrap protect the PC with one.
#[must_use]
pub fn user_namespaces_restricted() -> bool {
    cfg!(target_os = "linux")
        && std::fs::read_to_string("/proc/sys/kernel/apparmor_restrict_unprivileged_userns")
            .is_ok_and(|value| value.trim() == "1")
}

/// Runs `command` through [`spawn`] to its end, with what it prints as `command` sets it.
pub fn status(command: &mut std::process::Command) -> std::io::Result<std::process::ExitStatus> {
    spawn(command)?.wait()
}

/// How `command` ended and what it wrote to its standard output, or nothing when it had not ended
/// `within` that time and was stopped.
pub fn said_within(
    command: &mut std::process::Command,
    within: Duration,
) -> std::io::Result<Option<(std::process::ExitStatus, String)>> {
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let mut child = spawn(command)?;
    let saying = child.stdout.take().map(|mut out| {
        std::thread::spawn(move || {
            let mut said = Vec::new();
            std::io::Read::read_to_end(&mut out, &mut said).map(|_| said)
        })
    });
    let asked = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if asked.elapsed() >= within {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(LOOK_AGAIN);
    };
    let said = saying.and_then(|saying| saying.join().ok()?.ok());
    Ok(said.map(|said| (status, String::from_utf8_lossy(&said).into_owned())))
}

/// Runs `command` through [`spawn`] to its end with nothing to read and takes what it prints.
pub fn output(command: &mut std::process::Command) -> std::io::Result<std::process::Output> {
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    spawn(command)?.wait_with_output()
}

/// Starts `command` as [`spawn`] does, for a program awaited on the async runtime.
pub fn spawn_async(
    command: &mut tokio::process::Command,
) -> std::io::Result<tokio::process::Child> {
    let _start = starts_shared();
    #[expect(
        clippy::disallowed_methods,
        reason = "the one place that starts a program, so no program starts while writing runs"
    )]
    command.spawn()
}

/// Runs `write`, which opens a file, writes it, and closes it, while no program starts. Use it
/// for a file a program may run right after, and leave slow work such as syncing the file to
/// disk outside it. On Unix a program that starts while the file is open for writing keeps it
/// open in the child until that child runs, and running the file meanwhile fails with "Text
/// file busy". Windows gives a child only the handles marked for it, so there nothing waits.
/// `write` must not start a program itself, since that would wait for this forever.
pub fn writing<T>(write: impl FnOnce() -> T) -> T {
    let _written = cfg!(unix).then(|| {
        STARTS
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    });
    write()
}

/// Syncs the file at `path`, closed by [`writing`], to disk without holding it open for writing
/// on Unix, so programs may start meanwhile. Windows syncs only a handle open for writing.
pub fn sync_written(path: &std::path::Path) -> std::io::Result<()> {
    std::fs::OpenOptions::new()
        .read(cfg!(unix))
        .write(!cfg!(unix))
        .open(path)?
        .sync_all()
}

#[cfg(target_os = "windows")]
fn without_console(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(target_os = "windows"))]
fn without_console(_: &mut std::process::Command) {}

/// Sends what this process prints to the console of the terminal that started it, on Windows,
/// where a windowed program has none of its own. Output already sent to a file or a pipe stays
/// there. Elsewhere, or when no terminal started it, it does nothing.
pub fn print_to_terminal() {
    #[cfg(target_os = "windows")]
    windows_console::attach();
}

/// Reads `bytes` that a console program wrote, such as `cmd`, in the code page Windows gives
/// console programs, when they are not UTF-8. Elsewhere than on Windows, or when Windows cannot
/// read them, it gives nothing.
pub fn console_text(bytes: &[u8]) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        windows_text::read(bytes)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = bytes;
        None
    }
}

/// Whether a process with this id runs now, as this user can see it.
#[cfg(unix)]
#[must_use]
pub fn process_runs(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    // ast-grep-ignore
    // SAFETY: signal 0 only checks that the process exists and may be signalled.
    let sent = unsafe { libc::kill(pid, 0) };
    sent == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Whether a process with this id runs now, as this user can see it.
#[cfg(windows)]
#[must_use]
pub fn process_runs(pid: u32) -> bool {
    windows_process::runs(pid)
}

/// When the process with this id started, as text that is the same for that process every time
/// it is read and differs for a later process given the same id, so a kept id is never taken
/// for another program.
#[must_use]
pub fn process_started(pid: u32) -> Option<String> {
    #[cfg(windows)]
    {
        windows_process::started(pid)
    }
    #[cfg(unix)]
    {
        let mut command = command("ps");
        command.args(["-o", "lstart=", "-p", &pid.to_string()]);
        let read = output(&mut command).ok()?;
        let started = String::from_utf8(read.stdout).ok()?.trim().to_owned();
        (read.status.success() && !started.is_empty()).then_some(started)
    }
}

/// Asks the process with this id to end, or ends it at once when `now`. Windows has no asking,
/// so there it always ends at once.
#[cfg(unix)]
pub fn end_process(pid: u32, now: bool) -> std::io::Result<()> {
    let pid = libc::pid_t::try_from(pid).map_err(std::io::Error::other)?;
    if pid <= 0 {
        return Err(std::io::Error::other("not one process"));
    }
    let signal = if now { libc::SIGKILL } else { libc::SIGTERM };
    // ast-grep-ignore
    // SAFETY: the id names one process, checked above to be neither a group nor every process.
    if unsafe { libc::kill(pid, signal) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Asks the process with this id to end, or ends it at once when `now`. Windows has no asking,
/// so there it always ends at once.
#[cfg(windows)]
pub fn end_process(pid: u32, _now: bool) -> std::io::Result<()> {
    windows_process::end(pid)
}

#[cfg(windows)]
mod windows_process {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Foundation::WAIT_TIMEOUT;
    use windows::Win32::System::Threading::GetProcessTimes;
    use windows::Win32::System::Threading::OpenProcess;
    use windows::Win32::System::Threading::PROCESS_ACCESS_RIGHTS;
    use windows::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION;
    use windows::Win32::System::Threading::PROCESS_SYNCHRONIZE;
    use windows::Win32::System::Threading::PROCESS_TERMINATE;
    use windows::Win32::System::Threading::TerminateProcess;
    use windows::Win32::System::Threading::WaitForSingleObject;

    fn with_process<T>(
        pid: u32,
        access: PROCESS_ACCESS_RIGHTS,
        use_it: impl FnOnce(HANDLE) -> T,
    ) -> Option<T> {
        // ast-grep-ignore
        // SAFETY: OpenProcess takes no pointers; the handle it gives is closed below.
        let process = unsafe { OpenProcess(access, false, pid) }.ok()?;
        let used = use_it(process);
        // ast-grep-ignore
        // SAFETY: `process` is the handle opened above, closed once here.
        let _ = unsafe { CloseHandle(process) };
        Some(used)
    }

    pub(super) fn runs(pid: u32) -> bool {
        with_process(pid, PROCESS_SYNCHRONIZE, |process| {
            // ast-grep-ignore
            // SAFETY: `process` is open for the length of this call.
            let waited = unsafe { WaitForSingleObject(process, 0) };
            waited == WAIT_TIMEOUT
        })
        .unwrap_or(false)
    }

    pub(super) fn started(pid: u32) -> Option<String> {
        with_process(pid, PROCESS_QUERY_LIMITED_INFORMATION, |process| {
            let mut times = [FILETIME::default(); 4];
            let [created, exited, kernel, user] = &mut times;
            // ast-grep-ignore
            // SAFETY: `process` is open, and the four FILETIMEs are live locals the call fills.
            unsafe { GetProcessTimes(process, created, exited, kernel, user) }
                .ok()
                .map(|()| {
                    (u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime))
                        .to_string()
                })
        })
        .flatten()
    }

    pub(super) fn end(pid: u32) -> std::io::Result<()> {
        with_process(pid, PROCESS_TERMINATE, |process| {
            // ast-grep-ignore
            // SAFETY: `process` is open with the right to end it.
            unsafe { TerminateProcess(process, 1) }.map_err(std::io::Error::from)
        })
        .unwrap_or_else(|| Err(std::io::Error::last_os_error()))
    }
}

#[cfg(target_os = "macos")]
mod macos_app {
    use std::cell::Cell;
    use std::time::Duration;

    use objc2::AnyThread;
    use objc2::DefinedClass;
    use objc2::MainThreadMarker;
    use objc2::MainThreadOnly;
    use objc2::define_class;
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::rc::autoreleasepool;
    use objc2::runtime::NSObject;
    use objc2::runtime::NSObjectProtocol;
    use objc2::runtime::ProtocolObject;
    use objc2_app_kit::NSApplication;
    use objc2_app_kit::NSApplicationActivationPolicy;
    use objc2_app_kit::NSApplicationDelegate;
    use objc2_app_kit::NSEventMask;
    use objc2_app_kit::NSImage;
    use objc2_foundation::NSData;
    use objc2_foundation::NSDate;
    use objc2_foundation::NSDefaultRunLoopMode;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

    fn app() -> Result<objc2::rc::Retained<NSApplication>, String> {
        MainThreadMarker::new()
            .map(NSApplication::sharedApplication)
            .ok_or_else(|| String::from("only the main thread may change the Dock"))
    }

    pub(super) fn set_icon(png: &[u8]) -> Result<(), String> {
        if !png.starts_with(PNG) {
            return Err(String::from("the Dock icon must be a PNG"));
        }
        let app = app()?;
        let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png))
            .ok_or_else(|| String::from("macOS cannot read the icon"))?;
        // ast-grep-ignore
        // SAFETY: the image is a live NSImage, never nil, and the app keeps its own reference to it.
        unsafe { app.setApplicationIconImage(Some(&image)) };
        Ok(())
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "DotoriTrayDelegate"]
        #[ivars = Cell<bool>]
        struct TrayDelegate;

        unsafe impl NSObjectProtocol for TrayDelegate {}

        unsafe impl NSApplicationDelegate for TrayDelegate {
            #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
            fn should_handle_reopen(&self, _: &NSApplication, _: bool) -> bool {
                self.ivars().set(true);
                false
            }
        }
    );

    impl TrayDelegate {
        fn new(main: MainThreadMarker) -> Retained<Self> {
            let this = Self::alloc(main).set_ivars(Cell::new(false));
            // ast-grep-ignore
            // SAFETY: NSObject's init takes nothing and returns the object it was given.
            unsafe { msg_send![super(this), init] }
        }
    }

    pub(super) fn run_tray_loop(
        every: Duration,
        mut tick: impl FnMut(bool) -> bool,
    ) -> Result<(), String> {
        let main = MainThreadMarker::new()
            .ok_or_else(|| String::from("only the main thread may run the tray"))?;
        let app = NSApplication::sharedApplication(main);
        let accessory = NSApplicationActivationPolicy::Accessory;
        if app.activationPolicy() != accessory && !app.setActivationPolicy(accessory) {
            eprintln!("dotori: macOS keeps the app in the Dock");
        }
        let delegate = TrayDelegate::new(main);
        app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        app.finishLaunching();
        // ast-grep-ignore
        // SAFETY: NSDefaultRunLoopMode is a constant string AppKit sets up before any code runs.
        let mode = unsafe { NSDefaultRunLoopMode };
        loop {
            let going = autoreleasepool(|_| {
                let mut until = NSDate::dateWithTimeIntervalSinceNow(every.as_secs_f64());
                while let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(
                    NSEventMask::Any,
                    Some(&until),
                    mode,
                    true,
                ) {
                    app.sendEvent(&event);
                    until = NSDate::distantPast();
                }
                tick(delegate.ivars().replace(false))
            });
            if !going {
                return Ok(());
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod windows_thread {
    use std::time::Duration;

    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Threading::GetCurrentThread;
    use windows::Win32::System::Threading::GetThreadTimes;

    pub(super) fn cpu_time() -> Option<Duration> {
        // ast-grep-ignore
        // SAFETY: the call takes nothing, and its pseudo handle needs no closing.
        cpu_time_of(unsafe { GetCurrentThread() })
    }

    pub(super) fn cpu_time_of(thread: HANDLE) -> Option<Duration> {
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // ast-grep-ignore
        // SAFETY: a handle that is no thread's fails the call, and four FILETIMEs go to live locals.
        let read = unsafe {
            GetThreadTimes(
                thread,
                &raw mut created,
                &raw mut exited,
                &raw mut kernel,
                &raw mut user,
            )
        };
        read.ok()?;
        let ticks =
            |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
        Some(Duration::from_nanos(
            (ticks(kernel) + ticks(user)).saturating_mul(100),
        ))
    }
}

#[cfg(target_os = "windows")]
mod windows_job {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::JobObjects::AssignProcessToJobObject;
    use windows::Win32::System::JobObjects::CreateJobObjectW;
    use windows::Win32::System::JobObjects::JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    use windows::Win32::System::JobObjects::JOBOBJECT_EXTENDED_LIMIT_INFORMATION;
    use windows::Win32::System::JobObjects::JobObjectExtendedLimitInformation;
    use windows::Win32::System::JobObjects::SetInformationJobObject;
    use windows::Win32::System::Threading::GetCurrentProcess;
    use windows::core::PCWSTR;

    pub(super) fn limit(memory: u64) -> Result<(), String> {
        let memory = usize::try_from(memory).map_err(|error| error.to_string())?;
        // ast-grep-ignore
        // SAFETY: a job with no name and default security, whose handle is closed below.
        let job =
            unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(|error| error.message())?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        limits.ProcessMemoryLimit = memory;
        // ast-grep-ignore
        // SAFETY: `limits` is a live struct of the class named and of the size given.
        let set = unsafe {
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        // ast-grep-ignore
        // SAFETY: `job` is the handle made above, and GetCurrentProcess names this process.
        let assigned =
            set.and_then(|()| unsafe { AssignProcessToJobObject(job, GetCurrentProcess()) });
        // ast-grep-ignore
        // SAFETY: `job` is the handle made above, closed once here; the job lives on with this process in it.
        let _ = unsafe { CloseHandle(job) };
        assigned.map_err(|error| error.message())
    }
}

#[cfg(target_os = "windows")]
mod windows_text {
    use windows::Win32::Globalization::CP_OEMCP;
    use windows::Win32::Globalization::MB_ERR_INVALID_CHARS;
    use windows::Win32::Globalization::MultiByteToWideChar;

    pub(super) fn read(bytes: &[u8]) -> Option<String> {
        if bytes.is_empty() || i32::try_from(bytes.len()).is_err() {
            return None;
        }
        // ast-grep-ignore
        // SAFETY: `bytes` fits an i32, checked above, and with no buffer the call only counts.
        let wide = unsafe { MultiByteToWideChar(CP_OEMCP, MB_ERR_INVALID_CHARS, bytes, None) };
        let wide = usize::try_from(wide).ok().filter(|wide| *wide > 0)?;
        let mut text = vec![0u16; wide];
        // ast-grep-ignore
        // SAFETY: `text` holds as many units as the call counted for the same `bytes`.
        let written =
            unsafe { MultiByteToWideChar(CP_OEMCP, MB_ERR_INVALID_CHARS, bytes, Some(&mut text)) };
        let written = usize::try_from(written)
            .ok()
            .filter(|written| *written > 0)?;
        Some(String::from_utf16_lossy(&text[..written.min(wide)]))
    }
}

#[cfg(target_os = "windows")]
mod windows_console {
    use windows::Win32::System::Console::ATTACH_PARENT_PROCESS;
    use windows::Win32::System::Console::AttachConsole;
    use windows::Win32::System::Console::GetStdHandle;
    use windows::Win32::System::Console::STD_ERROR_HANDLE;
    use windows::Win32::System::Console::STD_OUTPUT_HANDLE;

    pub(super) fn attach() {
        for which in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            // ast-grep-ignore
            // SAFETY: GetStdHandle takes only the number of a standard handle of this process.
            let handle = unsafe { GetStdHandle(which) };
            if handle.is_ok_and(|handle| !handle.is_invalid()) {
                return;
            }
        }
        // ast-grep-ignore
        // SAFETY: AttachConsole takes a process id, here the constant for the parent, and no pointer.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}

#[cfg(target_os = "windows")]
mod windows_loop {
    use std::time::Duration;

    use windows::Win32::UI::WindowsAndMessaging::DispatchMessageW;
    use windows::Win32::UI::WindowsAndMessaging::MSG;
    use windows::Win32::UI::WindowsAndMessaging::MsgWaitForMultipleObjects;
    use windows::Win32::UI::WindowsAndMessaging::PM_REMOVE;
    use windows::Win32::UI::WindowsAndMessaging::PeekMessageW;
    use windows::Win32::UI::WindowsAndMessaging::QS_ALLINPUT;
    use windows::Win32::UI::WindowsAndMessaging::TranslateMessage;
    use windows::Win32::UI::WindowsAndMessaging::WM_QUIT;

    pub(super) fn run(every: Duration, mut tick: impl FnMut() -> bool) {
        let wait = u32::try_from(every.as_millis()).unwrap_or(u32::MAX);
        let mut message = MSG::default();
        loop {
            // ast-grep-ignore
            // SAFETY: with no handles the call only waits for this thread's messages or the time.
            let _ = unsafe { MsgWaitForMultipleObjects(None, false, wait, QS_ALLINPUT) };
            // ast-grep-ignore
            // SAFETY: `message` is a live MSG the call fills, for any window of this thread.
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                if message.message == WM_QUIT {
                    return;
                }
                // ast-grep-ignore
                // SAFETY: `message` was just filled by PeekMessageW on this thread.
                let _ = unsafe { TranslateMessage(&message) };
                // ast-grep-ignore
                // SAFETY: `message` was just filled by PeekMessageW on this thread.
                unsafe { DispatchMessageW(&message) };
            }
            if !tick() {
                return;
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod windows_icon {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::Foundation::WPARAM;
    use windows::Win32::UI::WindowsAndMessaging::CreateIconFromResourceEx;
    use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;
    use windows::Win32::UI::WindowsAndMessaging::HICON;
    use windows::Win32::UI::WindowsAndMessaging::ICON_BIG;
    use windows::Win32::UI::WindowsAndMessaging::ICON_SMALL;
    use windows::Win32::UI::WindowsAndMessaging::IsWindow;
    use windows::Win32::UI::WindowsAndMessaging::LR_DEFAULTCOLOR;
    use windows::Win32::UI::WindowsAndMessaging::SendMessageW;
    use windows::Win32::UI::WindowsAndMessaging::WM_SETICON;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    const ICON_VERSION: u32 = 0x0003_0000;

    pub(super) fn set(window: isize, small: (&[u8], u32), big: (&[u8], u32)) -> Result<(), String> {
        let hwnd = HWND(window as *mut _);
        // ast-grep-ignore
        // SAFETY: IsWindow takes any value and only answers whether it names a live window.
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return Err(String::from("no window has this handle"));
        }
        for (which, (png, side)) in [(ICON_SMALL, small), (ICON_BIG, big)] {
            if !png.starts_with(PNG) || side == 0 || side > 256 {
                return Err(String::from(
                    "an icon must be a PNG from 1 to 256 pixels square",
                ));
            }
            let side = side as i32;
            // ast-grep-ignore
            // SAFETY: `png` is a whole PNG, checked above, that the call copies into a new icon.
            let icon = unsafe {
                CreateIconFromResourceEx(png, true, ICON_VERSION, side, side, LR_DEFAULTCOLOR)
            }
            .map_err(|error| format!("the icon cannot be made: {error}"))?;
            // ast-grep-ignore
            // SAFETY: `hwnd` names a live window, checked above, and `icon` was made just now.
            let previous = unsafe {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(which as usize)),
                    Some(LPARAM(icon.0 as isize)),
                )
            };
            if previous.0 != 0 {
                // ast-grep-ignore
                // SAFETY: only this function sets icons by message, so the one handed back is ours and unset.
                let _ = unsafe { DestroyIcon(HICON(previous.0 as *mut _)) };
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
