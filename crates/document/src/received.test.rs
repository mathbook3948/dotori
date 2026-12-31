use std::io::Write;
use std::time::Duration;

use super::*;

fn work(name: &str) -> PathBuf {
    dotori_testing::folder(&format!("received-{name}"))
}

fn keep(work: &Path, set: &str, name: &str, bytes: &[u8]) -> PathBuf {
    let mut partial = Partial::new(work, set, name).expect("started");
    partial.write_all(bytes).expect("written");
    partial.finish(None).expect("kept")
}

#[test]
fn a_name_that_leaves_its_folder_names_no_place() {
    let work = Path::new("/work");
    for name in [
        "../a", "a/b", "a\\b", "..", ".", "", "c:a", ".hidden", "nul.txt", "a.",
    ] {
        assert_eq!(path(work, "job", name), None, "{name}");
        assert!(path(work, "job", &safe_name(name)).is_some(), "{name}");
    }
    for set in ["..", "", "a/b", "a.b"] {
        assert_eq!(path(work, set, "a.png"), None, "{set}");
    }
    assert_eq!(
        path(work, "job", "내 보고서 (1).pdf"),
        Some(PathBuf::from("/work/received/job/내 보고서 (1).pdf"))
    );
}

#[test]
fn two_files_never_share_a_name() {
    let mut taken = HashSet::new();
    assert_eq!(free_name("a.png", &mut taken), "a.png");
    assert_eq!(free_name("A.png", &mut taken), "A-2.png");
    assert_eq!(free_name("a.png", &mut taken), "a-3.png");
    assert_eq!(free_name("notes", &mut taken), "notes");
}

#[test]
fn a_file_has_its_name_only_once_it_is_whole() {
    let work = work("whole");
    let to = path(&work, "job", "a.txt").expect("a place");
    let mut partial = Partial::new(&work, "job", "a.txt").expect("started");
    partial.write_all(b"half").expect("written");
    assert!(!to.exists());
    drop(partial);
    assert_eq!(
        std::fs::read_dir(to.parent().expect("a folder"))
            .expect("listed")
            .count(),
        0
    );
    let changed = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let mut partial = Partial::new(&work, "job", "a.txt").expect("started");
    partial.write_all(b"whole").expect("written");
    assert_eq!(partial.finish(Some(changed)).expect("kept"), to);
    assert_eq!(std::fs::read(&to).expect("read"), b"whole");
    let meta = std::fs::metadata(&to).expect("there");
    assert_eq!(meta.modified().expect("a time"), changed);
}

#[test]
fn files_that_come_at_the_same_time_leave_each_others_folders_alone() {
    let work = work("together");
    for round in 0..20 {
        std::thread::scope(|scope| {
            for n in 0..8 {
                let work = &work;
                scope.spawn(move || {
                    let set = format!("{round}-{n}");
                    let mut partial = Partial::new(work, &set, "shot.png").expect("started");
                    partial.write_all(b"shot").expect("written");
                    let kept = partial.finish(None).expect("kept");
                    assert_eq!(std::fs::read(kept).expect("read"), b"shot");
                });
            }
        });
    }
}

#[test]
fn the_longest_unused_files_go_first_and_the_newest_stay() {
    let work = work("tidy");
    let received = work.join(RECEIVED);
    let now = SystemTime::now();
    let ages = [("old", 40), ("mid", 20), ("new", 1)];
    for (set, days) in ages {
        let at = keep(&work, set, "a.bin", &[0; 10]);
        let used = now - Duration::from_secs(days * 24 * 60 * 60);
        let file = OpenOptions::new().write(true).open(at).expect("opened");
        file.set_times(FileTimes::new().set_accessed(used).set_modified(used))
            .expect("set");
    }
    tidy(&received, now, 100, "new");
    assert!(!received.join("old").exists());
    assert!(received.join("mid").exists());
    tidy(&received, now, 15, "new");
    assert!(!received.join("mid").exists());
    tidy(&received, now, 5, "new");
    assert!(received.join("new").exists());
}

#[cfg(unix)]
#[test]
fn a_set_that_is_a_link_is_not_written_through() {
    let work = work("linked");
    let elsewhere = self::work("linked-elsewhere");
    std::fs::create_dir_all(work.join(RECEIVED)).expect("made");
    std::os::unix::fs::symlink(&elsewhere, work.join(RECEIVED).join("job")).expect("linked");
    assert!(Partial::new(&work, "job", "a.txt").is_err());
    assert_eq!(std::fs::read_dir(&elsewhere).expect("listed").count(), 0);
}

#[test]
fn a_kept_file_is_found_by_its_place_and_by_its_name() {
    let work = work("found");
    let first = keep(&work, "job-1", "shot.png", b"1");
    let second = keep(&work, "job-2", "shot.png", b"2");
    keep(&work, "job-2", "other.png", b"3");
    let earlier = SystemTime::now() - Duration::from_secs(60);
    let file = OpenOptions::new().write(true).open(&first).expect("opened");
    file.set_times(FileTimes::new().set_modified(earlier))
        .expect("set");

    assert_eq!(
        parts(&work, &first),
        Some((String::from("job-1"), String::from("shot.png")))
    );
    assert_eq!(parts(&work, &work.join("shot.png")), None);
    assert_eq!(parts(&work, &first.join("deeper")), None);
    assert_eq!(called(&work, "shot.png"), [second, first]);
    assert!(called(&work, "none.png").is_empty());
}
