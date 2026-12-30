use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use super::*;

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn root() -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("dotori-folder-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    root
}

fn asked(path: &Path) -> Option<String> {
    Some(path.display().to_string())
}

fn dotori(root: &Path) -> Private {
    Private {
        folder: root.join("dotori"),
        open: root.join("dotori").join("agents").join("work"),
    }
}

fn worked_in(private: &Private, asked: Option<&str>) -> Result<PathBuf, String> {
    working_folder(private, asked).map(|place| place.path().to_path_buf())
}

#[test]
fn a_job_without_a_folder_works_in_a_new_folder_outside_dotori_that_goes_with_the_job() {
    let root = root();
    let private = dotori(&root);
    std::fs::create_dir_all(&private.open).expect("made");

    let place = working_folder(&private, None).expect("a folder");
    let path = place.path().to_path_buf();

    assert!(path.is_dir());
    assert!(std::fs::read_dir(&path).expect("listed").next().is_none());
    assert!(
        !path.starts_with(&root),
        "{path:?} is not in dotori's folder"
    );
    drop(place);
    assert!(!path.exists(), "the folder dotori made goes after the job");
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn a_project_folder_and_a_folder_inside_the_work_folder_are_worked_in() {
    let root = root();
    let private = dotori(&root);
    let project = root.join("project");
    let scratch = private.open.join("scratch");
    std::fs::create_dir_all(&project).expect("made");
    std::fs::create_dir_all(&scratch).expect("made");

    let there = worked_in(&private, asked(&project).as_deref());
    let inside = worked_in(&private, asked(&scratch).as_deref());

    assert_eq!(there, Ok(project.canonicalize().expect("exists")));
    assert_eq!(inside, Ok(scratch.canonicalize().expect("exists")));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_folder_whose_name_starts_with_a_dot_is_worked_in() {
    let root = root();
    let private = dotori(&root);
    let tree = root.join("project").join(".worktrees").join("fix");
    std::fs::create_dir_all(&tree).expect("made");

    let folder = worked_in(&private, asked(&tree).as_deref()).expect("taken");

    assert!(folder.ends_with(".worktrees/fix"), "{folder:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_folder_that_is_not_on_this_pc_is_refused() {
    let root = root();
    let private = dotori(&root);
    std::fs::create_dir_all(root.join("project")).expect("made");
    std::fs::write(root.join("file.txt"), "a file").expect("written");

    for refused in [
        asked(&root.join("nowhere")),
        asked(&root.join("file.txt")),
        Some(String::from("project")),
    ] {
        let folder = worked_in(&private, refused.as_deref());
        assert!(
            folder
                .as_ref()
                .is_err_and(|error| error.contains("is not a folder on this PC")),
            "{refused:?} gave {folder:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn dotori_its_own_folders_home_keys_and_the_root_are_refused_with_the_reason() {
    let root = root();
    let private = dotori(&root);
    let dotori = private.folder.clone();
    let record = dotori.join("data").join("record");
    std::fs::create_dir_all(&private.open).expect("made");
    std::fs::create_dir_all(&record).expect("made");
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .expect("a home folder");
    let top = home.ancestors().last().expect("a root").to_path_buf();
    let mut all = vec![
        (dotori, "its own files"),
        (record, "its own files"),
        (home.clone(), "the whole home folder"),
        (top, "the whole home folder"),
    ];
    let keys = home.join(".ssh");
    if keys.is_dir() {
        all.push((keys, "keys"));
    }

    for (refused, why) in all {
        let folder = worked_in(&private, asked(&refused).as_deref());
        assert!(
            folder.as_ref().is_err_and(|error| error.contains(why)),
            "{refused:?} gave {folder:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_folders_of_the_system_are_refused() {
    let root = root();
    let private = dotori(&root);
    let system = if cfg!(windows) {
        std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .expect("a system root")
    } else {
        PathBuf::from("/etc")
    };
    let inside = std::fs::read_dir(&system)
        .expect("read")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| {
            path.is_dir()
                && path
                    .file_name()
                    .is_some_and(|name| !name.to_string_lossy().starts_with('.'))
        })
        .expect("a folder inside");

    for refused in [system, inside] {
        let folder = worked_in(&private, asked(&refused).as_deref());
        assert!(
            folder
                .as_ref()
                .is_err_and(|error| error.contains("not a folder a sub-session may work in")),
            "{refused:?} gave {folder:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_verbatim_windows_path_is_worked_in_as_a_plain_one() {
    assert_eq!(
        plain(PathBuf::from(r"\\?\C:\Users\me\project")),
        PathBuf::from(r"C:\Users\me\project")
    );
    assert_eq!(
        plain(PathBuf::from(r"\\?\UNC\server\share")),
        PathBuf::from(r"\\?\UNC\server\share")
    );
    assert_eq!(
        plain(PathBuf::from("/home/me/project")),
        PathBuf::from("/home/me/project")
    );
}
