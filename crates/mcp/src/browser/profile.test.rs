use super::*;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("dotori-profile-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder");
    folder
}

#[cfg(unix)]
fn marked(host: &str, pid: u32) -> Mark {
    Mark {
        host: host.to_owned(),
        pid,
    }
}

#[cfg(unix)]
#[test]
fn a_mark_under_an_older_host_name_whose_process_is_gone_is_stale() {
    let mark = marked("owners-laptop.local", 4242);

    let found = left(Some(&mark), |_| false, |_| false);

    assert_eq!(found, Left::Stale);
}

#[cfg(unix)]
#[test]
fn a_browser_still_running_under_an_older_host_name_is_ended_not_shared() {
    let mark = marked("owners-laptop.local", 4242);

    let found = left(Some(&mark), |_| true, |_| true);

    assert_eq!(found, Left::Browser(4242));
}

#[cfg(unix)]
#[test]
fn a_mark_whose_process_is_gone_is_stale() {
    let mark = marked("owners-laptop", 4242);

    let found = left(Some(&mark), |_| false, |_| true);

    assert_eq!(found, Left::Stale);
}

#[cfg(unix)]
#[test]
fn a_mark_whose_process_id_now_names_another_program_is_stale() {
    let mark = marked("owners-laptop", 4242);

    let found = left(Some(&mark), |_| true, |_| false);

    assert_eq!(found, Left::Stale);
}

#[cfg(unix)]
#[test]
fn a_browser_still_running_on_the_profile_is_ended() {
    let mark = marked("owners-laptop", 4242);

    let found = left(Some(&mark), |_| true, |_| true);

    assert_eq!(found, Left::Browser(4242));
}

#[cfg(unix)]
#[test]
fn no_mark_leaves_nothing_to_do() {
    assert_eq!(left(None, |_| true, |_| true), Left::Nothing);
}

#[cfg(unix)]
#[cfg(unix)]
#[test]
fn the_mark_is_read_from_the_link_the_browser_leaves() {
    let folder = folder("mark");
    std::os::unix::fs::symlink("owners-laptop.local-98835", folder.join("SingletonLock"))
        .expect("a link");

    assert_eq!(mark(&folder), Some(marked("owners-laptop.local", 98835)));
}

#[cfg(unix)]
#[test]
fn a_profile_in_use_says_dotori_could_not_free_it_and_never_blames_the_owners_browser() {
    use std::os::unix::process::ExitStatusExt;

    let why = why_ended(Some(ExitStatus::from_raw(21 << 8)), &[], false);

    assert!(why.contains("holds dotori's own browser profile"), "{why}");
    assert!(
        why.contains("apart from any browser the owner uses"),
        "{why}"
    );
}

#[cfg(unix)]
#[test]
fn another_end_names_the_code_and_the_browsers_last_error() {
    use std::os::unix::process::ExitStatusExt;
    let said = [
        String::from("[1:1:1221/074641.562561:WARNING:some/file.cc:9] not this"),
        String::from(
            "[1:1:1221/074641.562561:ERROR:chrome/app/main.cc:635] Could not open the profile.",
        ),
        String::from("trailing noise"),
    ];

    let why = why_ended(Some(ExitStatus::from_raw(3 << 8)), &said, false);

    assert_eq!(
        why,
        "the browser ended as it started, with exit code 3: Could not open the profile."
    );
}

#[test]
fn a_browser_the_system_keeps_from_protecting_the_pc_asks_for_chrome_only_where_it_helps() {
    let said = [
        String::from(
            "[7:7:1223/112142.166165:FATAL:content/browser/zygote_host/zygote_host_impl_linux.cc:145] \
             No usable sandbox! If you are running on Ubuntu 23.10+ or another Linux distro",
        ),
        String::from("trailing noise"),
    ];

    let with_chrome = why_ended(None, &said, true);
    let without = why_ended(None, &said, false);

    assert!(with_chrome.contains(INSTALL_CHROME), "{with_chrome}");
    assert!(!without.contains("install"), "{without}");
    for why in [with_chrome, without] {
        assert!(why.contains("protect the PC from web pages"), "{why}");
        assert!(!why.contains("sandbox"), "{why}");
        assert!(!why.contains("Never"), "{why}");
    }
}

#[test]
fn a_second_claim_on_the_same_profile_is_refused_until_the_first_ends() {
    let folder = folder("claim");
    let first = claim(&folder).expect("the first claim");

    let second = claim(&folder);

    assert!(
        second
            .as_ref()
            .is_err_and(|error| error.contains("another dotori process")),
        "{second:?}"
    );
    drop(first);
    claim(&folder).expect("a claim once the first ended");
}

#[cfg(unix)]
#[test]
fn the_kept_lines_stop_at_the_last_ones() {
    let said = Said::default();
    for n in 0..SAID_LINES + 5 {
        said.push(n.to_string());
    }

    let lines = said.lines();

    assert_eq!(lines.len(), SAID_LINES);
    assert_eq!(lines.first().map(String::as_str), Some("5"));
}
