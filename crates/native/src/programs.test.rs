use super::*;

fn folder(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("dotori-programs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("made");
    folder
}

#[cfg(unix)]
#[test]
fn the_path_is_read_past_what_the_startup_files_print() {
    let said = format!("Welcome back!\n{MARK}\n/opt/tools/bin:/usr/bin\n");
    assert_eq!(
        path_after_mark(said.as_bytes()),
        Some(vec![
            PathBuf::from("/opt/tools/bin"),
            PathBuf::from("/usr/bin")
        ])
    );
    assert_eq!(path_after_mark(&b"no mark here\n"[..]), None);
    assert_eq!(path_after_mark(format!("{MARK}\n\n").as_bytes()), None);
}

#[test]
fn a_program_is_found_in_the_first_folder_that_has_it() {
    let empty = folder("empty");
    let first = folder("first");
    let second = folder("second");
    let file = if cfg!(windows) { "agent.cmd" } else { "agent" };
    dotori_testing::program(&first.join(file), "");
    dotori_testing::program(&second.join(file), "");
    std::fs::create_dir_all(empty.join(if cfg!(windows) { "tool.exe" } else { "tool" }))
        .expect("made");
    let folders = [empty.clone(), first.clone(), second];
    assert_eq!(
        find_in(Path::new("agent"), &folders),
        Some(first.join(file)),
        "a Windows name without an extension finds the shim npm writes"
    );
    assert_eq!(
        find_in(Path::new("tool"), &folders),
        None,
        "a folder of that name is no program"
    );
}

#[test]
fn only_a_name_without_a_folder_is_looked_for() {
    assert!(bare(Path::new("claude")));
    assert!(bare(Path::new("claude.cmd")));
    assert!(!bare(Path::new("./claude")));
    assert!(!bare(Path::new("bin/claude")));
    assert!(!bare(std::env::temp_dir().join("claude").as_path()));
}

#[test]
fn the_shell_folders_come_first_and_each_folder_once() {
    let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
    assert_eq!(
        merged(
            &paths(&["/home/me/.local/bin", "/usr/bin"]),
            &paths(&["/usr/bin", "", "/bin"]),
            &paths(&["/opt/homebrew/bin", "/home/me/.local/bin"]),
        ),
        paths(&[
            "/home/me/.local/bin",
            "/usr/bin",
            "/bin",
            "/opt/homebrew/bin"
        ])
    );
}

#[cfg(unix)]
fn shell(name: &str, body: &str) -> PathBuf {
    let path = folder(name).join("shell");
    dotori_testing::program(&path, &format!("#!/bin/sh\n{body}"));
    path
}

#[cfg(unix)]
#[test]
fn a_login_shell_gives_the_folders_its_startup_files_add() {
    let shell = shell(
        "profile",
        "echo 'loading my prompt'\nPATH=/from/my/profile:$PATH\nexport PATH\nexec /bin/sh -c \"$4\"\n",
    );
    let folders = read_shell(&shell, Duration::from_secs(10)).expect("read");
    assert_eq!(folders.first(), Some(&PathBuf::from("/from/my/profile")));
}

#[cfg(unix)]
#[test]
fn a_program_the_startup_files_leave_running_does_not_hold_the_answer() {
    let shell = shell("lingering", "sleep 30 &\nexec /bin/sh -c \"$4\"\n");
    let started = std::time::Instant::now();
    let folders = read_shell(&shell, Duration::from_secs(10)).expect("read");
    assert!(!folders.is_empty());
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "took {:?}",
        started.elapsed()
    );
}

#[cfg(unix)]
#[test]
fn a_shell_that_never_answers_is_ended() {
    let shell = shell("stuck", "sleep 30\n");
    let started = std::time::Instant::now();
    assert!(read_shell(&shell, Duration::from_millis(300)).is_err());
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "took {:?}",
        started.elapsed()
    );
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_run_is_passed_over_as_a_shell_does() {
    let first = folder("unrunnable");
    let second = folder("runnable");
    std::fs::write(first.join("agent"), "").expect("written");
    dotori_testing::program(&second.join("agent"), "");
    assert_eq!(
        find_in(Path::new("agent"), &[first, second.clone()]),
        Some(second.join("agent"))
    );
}

#[cfg(windows)]
#[test]
fn a_dotted_name_still_finds_its_exe() {
    let folder = folder("dotted");
    std::fs::write(folder.join("python3.11.exe"), "").expect("written");
    std::fs::write(folder.join("tool.cmd"), "").expect("written");
    assert_eq!(
        find_in(Path::new("python3.11"), std::slice::from_ref(&folder)),
        Some(folder.join("python3.11.exe"))
    );
    assert_eq!(
        find_in(Path::new("tool.cmd"), std::slice::from_ref(&folder)),
        Some(folder.join("tool.cmd"))
    );
}
