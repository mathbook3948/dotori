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
        let mut writer = dotori_native::spawn(
            dotori_native::command("sh")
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
