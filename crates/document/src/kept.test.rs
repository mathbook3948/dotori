use std::time::Duration;
use std::time::SystemTime;

use super::*;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("dotori-kept-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("made");
    folder
}

#[test]
fn a_name_keeps_only_what_every_system_allows() {
    assert_eq!(stem("공고문", "file"), "공고문");
    assert_eq!(stem("report 2026.v2", "file"), "report_2026_v2");
    assert_eq!(stem("../../etc/passwd", "file"), "etc_passwd");
    assert_eq!(stem("con", "file"), "file");
    assert_eq!(stem("...", "file"), "file");
    assert_eq!(stem(&"a".repeat(300), "file").len(), 80);
}

#[test]
fn a_name_splits_off_a_short_extension() {
    assert_eq!(
        split("회의록 3월.DOCX", "file"),
        ("회의록_3월".to_owned(), "docx".to_owned())
    );
    assert_eq!(
        split("archive.tar.gz", "file"),
        ("archive_tar".to_owned(), "gz".to_owned())
    );
    assert_eq!(
        split(".bashrc", "file"),
        ("bashrc".to_owned(), String::new())
    );
    assert_eq!(split("notes", "file"), ("notes".to_owned(), String::new()));
    assert_eq!(split("a.b c", "file"), ("a_b_c".to_owned(), String::new()));
    assert_eq!(split("x.verylongextension", "file").1, "");
}

#[test]
fn a_new_file_never_takes_the_name_of_one_there() {
    let work = folder("same-name");
    let (first, _) = create(&work, ATTACHMENTS, "photo", "jpg").expect("made");
    let (second, _) = create(&work, ATTACHMENTS, "photo", "jpg").expect("made");
    let (bare, _) = create(&work, ATTACHMENTS, "notes", "").expect("made");
    assert_eq!(first, work.join("attachments").join("photo.jpg"));
    assert_eq!(second, work.join("attachments").join("photo-2.jpg"));
    assert_eq!(bare, work.join("attachments").join("notes"));
}

#[cfg(unix)]
#[test]
fn a_folder_that_is_a_link_is_not_written_through() {
    let work = folder("linked");
    let elsewhere = folder("linked-elsewhere");
    std::os::unix::fs::symlink(&elsewhere, work.join(ATTACHMENTS)).expect("linked");
    assert!(create(&work, ATTACHMENTS, "a", "pdf").is_err());
    assert_eq!(std::fs::read_dir(&elsewhere).expect("listed").count(), 0);
}

#[test]
fn files_unused_for_a_month_are_dropped() {
    let work = folder("tidy");
    let downloads = work.join(DOWNLOADS);
    std::fs::create_dir_all(&downloads).expect("made");
    std::fs::write(downloads.join("old.pdf"), b"old").expect("written");
    let later = SystemTime::now() + KEPT_FOR + Duration::from_secs(60);
    tidy(&downloads, later);
    assert!(!downloads.join("old.pdf").exists());
    std::fs::write(downloads.join("new.pdf"), b"new").expect("written");
    tidy(&downloads, SystemTime::now());
    assert!(downloads.join("new.pdf").exists());
}

#[test]
fn a_file_read_lately_is_kept_however_long_ago_it_changed() {
    let work = folder("tidy-read");
    let attachments = work.join(ATTACHMENTS);
    std::fs::create_dir_all(&attachments).expect("made");
    let shot = attachments.join("pasted.png");
    std::fs::write(&shot, b"png").expect("written");
    let changed = SystemTime::now() - KEPT_FOR - Duration::from_secs(60);
    std::fs::File::options()
        .write(true)
        .open(&shot)
        .expect("opened")
        .set_times(
            std::fs::FileTimes::new()
                .set_modified(changed)
                .set_accessed(SystemTime::now()),
        )
        .expect("set");
    tidy(&attachments, SystemTime::now());
    assert!(shot.exists());
}
