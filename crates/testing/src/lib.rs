//! Helpers the other crates' tests share.

use std::cell::RefCell;
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

static NEXT: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static PLACES: RefCell<Places> = const { RefCell::new(Places(Vec::new())) };
}

struct Places(Vec<PathBuf>);

impl Drop for Places {
    fn drop(&mut self) {
        for place in &self.0 {
            cleared(place);
        }
    }
}

fn cleared(place: &Path) {
    let _ = std::fs::remove_dir_all(place).or_else(|_| std::fs::remove_file(place));
}

/// A new, empty folder for the test that calls this. It is deleted when the thread of that test
/// ends, also after a failure, so call it on that thread and leave the cleanup to it.
///
/// # Panics
///
/// When the folder cannot be made.
pub fn folder(name: &str) -> PathBuf {
    let folder = place(name);
    std::fs::create_dir_all(&folder).expect("a folder for the test is made");
    folder
}

/// A path like the one of [`folder`] with nothing there yet, for a test that has a file or a
/// folder made at it. What a killed run with the same process id left there is deleted.
pub fn place(name: &str) -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let place = std::env::temp_dir().join(format!("dotori-{name}-{}-{n}", std::process::id()));
    cleared(&place);
    PLACES.with_borrow_mut(|places| places.0.push(place.clone()));
    place
}

/// Writes `script` to `path` as a program a test runs.
///
/// On Unix a child process writes the file and marks it executable, so this process never holds
/// it open for writing. A test binary runs tests on many threads, and a thread that starts a
/// program copies every open file into its child until that child runs. Had this process written
/// the file, running it in that moment would fail with "Text file busy". Windows gives a child
/// only the handles marked for it, so there the file is written directly.
///
/// # Panics
///
/// When the file cannot be written.
pub fn program(path: &Path, script: &str) {
    #[cfg(unix)]
    {
        use std::io::Write;
        #[expect(
            clippy::disallowed_methods,
            reason = "dotori_native::command would link that crate into its own tests twice, and sh is on every PATH"
        )]
        let mut shell = std::process::Command::new("sh");
        let mut writer = dotori_starts::spawn(
            shell
                .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
                .arg(path)
                .stdin(std::process::Stdio::piped()),
        )
        .expect("sh starts");
        writer
            .stdin
            .take()
            .expect("piped")
            .write_all(script.as_bytes())
            .expect("the script is sent");
        assert!(
            writer.wait().expect("sh ends").success(),
            "cannot write {}",
            path.display()
        );
    }
    #[cfg(not(unix))]
    std::fs::write(path, script).expect("the script is written");
}

/// Writes `script`, a Node.js program, next to `path` and at `path` the `.cmd` file npm makes on
/// Windows for a program it installs. Running it needs `node`, as it does for npm's.
///
/// # Panics
///
/// When a file cannot be written.
#[cfg(windows)]
pub fn npm_shim(path: &Path, script: &str) {
    let script_path = path.with_extension("js");
    std::fs::write(&script_path, script).expect("the script is written");
    let target = script_path.file_name().expect("a name").to_string_lossy();
    let lines = [
        "@ECHO off",
        "GOTO start",
        ":find_dp0",
        "SET dp0=%~dp0",
        "EXIT /b",
        ":start",
        "SETLOCAL",
        "CALL :find_dp0",
        "",
        "IF EXIST \"%dp0%\\node.exe\" (",
        "  SET \"_prog=%dp0%\\node.exe\"",
        ") ELSE (",
        "  SET \"_prog=node\"",
        "  SET PATHEXT=%PATHEXT:;.JS;=;%",
        ")",
        "",
        &format!(
            "endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\{target}\" %*"
        ),
        "",
    ];
    std::fs::write(path, lines.join("\r\n")).expect("the shim is written");
}

/// Waits until the process `pid` has ended, for a test that had it stopped, and gives its line of
/// `/proc` when it still runs ten seconds later. Start one that would run far longer on its own.
///
/// A stopped process is not gone at once: on a busy PC it first waits for its turn, and then
/// spends a moment in the kernel giving back what it held. This blocks its thread meanwhile.
#[cfg(target_os = "linux")]
pub fn left_running(pid: &str) -> Option<String> {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let state = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        if state
            .rsplit_once(')')
            .is_none_or(|(_, rest)| rest.trim_start().starts_with(['Z', 'X']))
        {
            return None;
        }
        if std::time::Instant::now() >= until {
            return Some(state);
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Runs `work` on a thread that holds back every signal, as the threads macOS lends a program for
/// its background work do. A program started there without more care holds them back too.
///
/// # Panics
///
/// When the signals cannot be held back, or when `work` panics.
#[cfg(unix)]
pub fn holding_signals<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                nix::sys::signal::SigSet::all()
                    .thread_block()
                    .expect("the signals are held back");
                work()
            })
            .join()
            .expect("the work ends")
    })
}
