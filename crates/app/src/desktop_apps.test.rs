use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use super::*;

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn settings() -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let folder =
        std::env::temp_dir().join(format!("dotori-desktop-apps-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("folder");
    folder.join("settings.sqlite3")
}

#[test]
fn an_allowed_app_is_let_without_sends_until_the_owner_turns_them_on() {
    let path = settings();
    assert_eq!(leave_of(&path, "C:\\KakaoTalk.exe"), None);

    allow(&path, "C:\\KakaoTalk.exe", "KakaoTalk").expect("allowed");
    assert_eq!(
        leave_of(&path, "C:\\KakaoTalk.exe"),
        Some(Leave { sends: false })
    );
    assert_eq!(leave_of(&path, "C:\\Notepad.exe"), None);

    set_sends(&path, "C:\\KakaoTalk.exe", true).expect("sends");
    allow(&path, "C:\\KakaoTalk.exe", "KakaoTalk").expect("allowed again");
    assert_eq!(
        leave_of(&path, "C:\\KakaoTalk.exe"),
        Some(Leave { sends: true }),
        "allowing again keeps what was let"
    );
    let kept = Settings::load(&path).expect("loaded");
    assert_eq!(apps(&kept).len(), 1);
}

#[test]
fn a_removed_app_asks_again_and_leaves_no_empty_part() {
    let path = settings();
    allow(&path, "com.kakao.KakaoTalkMac", "KakaoTalk").expect("allowed");
    remove(&path, "com.kakao.KakaoTalkMac").expect("removed");
    assert_eq!(leave_of(&path, "com.kakao.KakaoTalkMac"), None);
    assert_eq!(Settings::load(&path).expect("loaded").desktop, None);
}

#[test]
fn a_program_the_system_does_not_name_is_never_allowed() {
    let path = settings();
    assert!(allow(&path, "", "Unknown").is_err());
    assert_eq!(leave_of(&path, ""), None);
}
