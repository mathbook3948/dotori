use super::*;

fn scratch(name: &str) -> std::path::PathBuf {
    let folder = env::temp_dir().join(format!("dotori-autostart-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    folder
}

#[test]
fn an_entry_is_written_into_a_new_folder_and_taken_away_again() {
    let folder = scratch("place");
    let path = folder.join("deep").join("entry");

    place(&path, Some(b"one".as_slice())).expect("written");
    place(&path, Some(b"one".as_slice())).expect("left as it is");
    assert_eq!(fs::read_to_string(&path).expect("read"), "one");
    place(&path, Some(b"two".as_slice())).expect("written again");
    assert_eq!(fs::read_to_string(&path).expect("read"), "two");
    place(&path, None).expect("taken away");
    assert!(!path.exists());
    place(&path, None).expect("nothing to take away");

    let _ = fs::remove_dir_all(&folder);
}

#[cfg(target_os = "linux")]
#[test]
fn the_desktop_entry_runs_the_program_as_one_quoted_argument() {
    let entry = desktop_entry(Path::new("/opt/my apps/dotori"), None).expect("an entry");

    assert!(entry.starts_with("[Desktop Entry]\n"), "{entry}");
    assert!(
        entry.contains("\nExec=\"/opt/my apps/dotori\"\n"),
        "{entry}"
    );
    assert!(entry.contains("\nStartupWMClass=dotori\n"), "{entry}");
}

#[cfg(target_os = "linux")]
#[test]
fn the_start_at_login_stays_in_the_tray_and_the_launcher_does_not() {
    let program = Path::new("/opt/dotori");
    let login = desktop_entry(program, Some(IN_TRAY)).expect("an entry");
    let launcher = desktop_entry(program, None).expect("an entry");

    assert!(
        login.contains(&format!("\nExec=\"/opt/dotori\" {IN_TRAY}\n")),
        "{login}"
    );
    assert!(launcher.contains("\nExec=\"/opt/dotori\"\n"), "{launcher}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_program_whose_path_breaks_the_line_gets_no_desktop_entry() {
    assert!(desktop_entry(Path::new("/opt/a\nExec=other/dotori"), None).is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn characters_the_desktop_reads_as_its_own_are_escaped_in_the_program() {
    assert_eq!(
        exec_quoted("/a\"b`c$d\\e%f"),
        "\"/a\\\\\"b\\\\`c\\\\$d\\\\\\\\e%%f\""
    );
}

#[cfg(target_os = "macos")]
#[test]
fn the_launch_agent_runs_the_program_at_login_with_its_path_escaped() {
    let agent = launch_agent("/Applications/a&b<c>.app/Contents/MacOS/dotori");

    assert!(
        agent.contains("<string>/Applications/a&amp;b&lt;c&gt;.app/Contents/MacOS/dotori</string>"),
        "{agent}"
    );
    assert!(agent.contains("<key>RunAtLoad</key>\n\t<true/>"), "{agent}");
    assert!(
        agent.contains(&format!(
            "</string>\n\t\t<string>{IN_TRAY}</string>\n\t</array>"
        )),
        "{agent}"
    );
    assert!(
        agent.contains(&format!("<string>{AGENT}</string>")),
        "{agent}"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn a_program_macos_runs_from_a_moved_copy_is_not_written_into_login() {
    let refused = write(
        Path::new("/private/var/folders/x/AppTranslocation/y/d/dotori.app/Contents/MacOS/dotori"),
        true,
    );

    assert!(refused.is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn a_program_run_from_its_disk_image_is_not_written_into_login() {
    let refused = write(
        Path::new("/Volumes/dotori/dotori.app/Contents/MacOS/dotori"),
        true,
    );

    assert!(refused.is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn a_program_a_package_installed_is_listed_by_the_package() {
    assert!(listed_by_package(Path::new("/usr/bin/dotori")));
    assert!(!listed_by_package(Path::new("/home/a/dotori/dotori")));
    assert!(!listed_by_package(Path::new("/usrlocal/dotori")));
    assert!(!listed_by_package(Path::new("/usr/local/bin/dotori")));
}
