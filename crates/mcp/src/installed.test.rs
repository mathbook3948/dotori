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
fn chrome_is_looked_for_before_edge() {
    let order = order();
    let chrome = chrome();

    assert!(chrome.len() <= order.len());
    assert_eq!(&order[..chrome.len()], &chrome[..]);
    assert_eq!(&order[chrome.len()..], &edge()[..]);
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
        assert!(chrome().iter().any(|path| path.ends_with("google-chrome")));
        assert!(edge().iter().any(|path| path.ends_with("microsoft-edge")));
    }
}
