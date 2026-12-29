use super::*;

fn work(name: &str) -> PathBuf {
    let work = std::env::temp_dir().join(format!("dotori-outbox-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).expect("made");
    work
}

fn names(files: &ResultFiles) -> Vec<&str> {
    files.kept.iter().map(|file| file.name.as_str()).collect()
}

#[test]
fn only_the_files_put_in_the_folder_are_kept() {
    let work = work("kept");
    let outbox = Outbox::new().expect("made");
    std::fs::write(outbox.path().join("화면 1.png"), b"picture").expect("written");
    std::fs::write(outbox.path().join(".DS_Store"), b"x").expect("written");
    std::fs::create_dir(outbox.path().join("node_modules")).expect("made");
    let files = outbox.collect(&work, "job-1");
    assert_eq!(names(&files), ["화면 1.png"]);
    assert_eq!(files.kept[0].size, 7);
    assert_eq!(files.missed.len(), 1);
    assert_eq!(files.missed[0].name, "node_modules");
    let kept = received::path(&work, "job-1", "화면 1.png").expect("a place");
    let folder = outbox.path().to_path_buf();
    drop(outbox);
    assert!(!folder.exists());
    assert_eq!(std::fs::read(kept).expect("read"), b"picture");
}

#[cfg(unix)]
#[test]
fn a_link_put_in_the_folder_is_not_followed() {
    let work = work("link");
    let secret = work.join("secret");
    std::fs::write(&secret, b"key").expect("written");
    let outbox = Outbox::new().expect("made");
    std::os::unix::fs::symlink(&secret, outbox.path().join("a.txt")).expect("linked");
    std::fs::hard_link(&secret, outbox.path().join("b.txt")).expect("linked");
    assert!(plain(&outbox.path().join("a.txt")).is_err());
    let files = outbox.collect(&work, "job-1");
    assert!(files.kept.is_empty(), "{files:?}");
    assert_eq!(files.missed.len(), 2);
    assert!(received::path(&work, "job-1", "a.txt").is_some_and(|kept| !kept.exists()));
}

#[test]
fn files_past_the_count_and_a_run_without_a_safe_id_are_named_as_missed() {
    let work = work("count");
    let outbox = Outbox::new().expect("made");
    for n in 0..=FILES {
        std::fs::write(outbox.path().join(format!("{n:03}.txt")), b"x").expect("written");
    }
    let files = outbox.collect(&work, "job-1");
    assert_eq!(files.kept.len(), FILES);
    assert_eq!(files.missed.len(), 1);
    let files = outbox.collect(&work, "../job");
    assert!(files.kept.is_empty());
    assert_eq!(files.missed.len(), FILES + 1);
}
