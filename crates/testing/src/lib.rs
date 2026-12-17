//! Helpers the other crates' tests share.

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
pub fn program(path: &std::path::Path, script: &str) {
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
