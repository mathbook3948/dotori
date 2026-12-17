use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use super::*;

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn scratch() -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("dotori-installed-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn a_browser_is_taken_only_where_one_is_really_installed() {
    let folder = scratch();
    std::fs::create_dir_all(&folder).expect("made");
    let there = folder.join("chrome.exe");
    std::fs::write(&there, "").expect("written");
    let missing = folder.join("msedge.exe");

    assert_eq!(pick([missing.clone(), there.clone()]), Some(there));
    assert_eq!(pick([missing]), None);
    assert_eq!(pick(Vec::new()), None);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_folder_is_not_a_browser() {
    let folder = scratch();
    std::fs::create_dir_all(folder.join("chrome.exe")).expect("made");

    assert_eq!(pick([folder.join("chrome.exe")]), None);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn chrome_is_taken_before_edge_and_each_keeps_its_own_kind() {
    let folder = scratch();
    std::fs::create_dir_all(&folder).expect("made");
    let chrome = folder.join("chrome");
    let edge = folder.join("msedge");
    std::fs::write(&chrome, "").expect("written");
    std::fs::write(&edge, "").expect("written");

    let both = first(vec![chrome.clone()], vec![edge.clone()]).expect("found");
    assert_eq!((both.executable, both.kind), (chrome.clone(), Kind::Chrome));
    let only_edge = first(vec![folder.join("none")], vec![edge.clone()]).expect("found");
    assert_eq!((only_edge.executable, only_edge.kind), (edge, Kind::Edge));
    assert_eq!(first(vec![folder.join("none")], Vec::new()), None);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn each_browser_is_looked_for_where_it_is_installed() {
    #[cfg(windows)]
    {
        assert!(chrome().iter().all(|path| path.ends_with("chrome.exe")));
        assert!(edge().iter().all(|path| path.ends_with("msedge.exe")));
        assert!(!chrome().is_empty());
        assert!(!edge().is_empty());
    }
    #[cfg(target_os = "macos")]
    {
        assert!(chrome().iter().all(|path| path.ends_with("Google Chrome")));
        assert!(edge().iter().all(|path| path.ends_with("Microsoft Edge")));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let named = |path: &PathBuf, names: &[&str]| names.iter().any(|name| path.ends_with(name));
        assert!(
            chrome()
                .iter()
                .all(|path| named(path, &["google-chrome", "google-chrome-stable", "chrome"]))
        );
        assert!(
            edge()
                .iter()
                .all(|path| named(path, &["microsoft-edge", "microsoft-edge-stable", "msedge"]))
        );
        assert!(chrome().contains(&PathBuf::from("/opt/google/chrome/chrome")));
        assert!(edge().contains(&PathBuf::from("/opt/microsoft/msedge/msedge")));
    }
}
