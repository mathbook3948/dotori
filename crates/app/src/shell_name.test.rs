use super::*;

fn scratch(name: &str) -> std::path::PathBuf {
    let folder =
        std::env::temp_dir().join(format!("dotori-shell-name-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).expect("folder made");
    folder
}

fn shortcut(id: &str) -> Vec<u8> {
    let mut file = b"L\0\0\0 target".to_vec();
    file.extend(id.encode_utf16().flat_map(u16::to_le_bytes));
    file.extend_from_slice(b"\0\0 rest");
    file
}

#[test]
fn a_name_keeps_what_a_file_name_can_hold() {
    assert_eq!(file_name("도토리"), "도토리");
    assert_eq!(file_name("  별: 작은 비서?. "), "별 작은 비서");
    assert_eq!(file_name("a/b\\c|d*e\"f<g>h"), "abcdefgh");
}

#[test]
fn a_name_that_cannot_name_a_file_falls_back() {
    for name in ["", "  ", "...", "???", "con", "NUL.txt", "Com1", "lpt9"] {
        assert_eq!(file_name(name), FALLBACK, "{name:?}");
    }
    assert_eq!(file_name("COM0"), "COM0");
    assert_eq!(file_name("Console"), "Console");
}

#[test]
fn the_shortcut_is_renamed_after_the_assistant() {
    let folder = scratch("rename");
    fs::write(folder.join("dotori.lnk"), shortcut(APP_ID)).expect("written");

    let now = rename(&folder, "dotori", "도토리").expect("renamed");

    assert_eq!(now.as_deref(), Some("도토리"));
    assert!(!folder.join("dotori.lnk").exists());
    assert_eq!(
        fs::read(folder.join("도토리.lnk")).expect("read"),
        shortcut(APP_ID)
    );
}

#[test]
fn an_older_shortcut_of_ours_gives_way_to_the_one_the_setup_made_again() {
    let folder = scratch("again");
    fs::write(folder.join("dotori.lnk"), shortcut(APP_ID)).expect("written");
    fs::write(
        folder.join("도토리.lnk"),
        b"old"
            .iter()
            .chain(&shortcut(APP_ID))
            .copied()
            .collect::<Vec<_>>(),
    )
    .expect("written");

    let now = rename(&folder, "dotori", "도토리").expect("renamed");

    assert_eq!(now.as_deref(), Some("도토리"));
    assert_eq!(
        fs::read(folder.join("도토리.lnk")).expect("read"),
        shortcut(APP_ID)
    );
    assert!(!folder.join("dotori.lnk").exists());
}

#[test]
fn another_programs_shortcut_is_never_replaced() {
    let folder = scratch("theirs");
    fs::write(folder.join("dotori.lnk"), shortcut(APP_ID)).expect("written");
    fs::write(folder.join("Chrome.lnk"), shortcut("Chrome")).expect("written");

    let now = rename(&folder, "dotori", "Chrome").expect("looked");

    assert_eq!(now, None);
    assert_eq!(
        fs::read(folder.join("Chrome.lnk")).expect("read"),
        shortcut("Chrome")
    );
    assert!(folder.join("dotori.lnk").exists());
}

#[test]
fn a_shortcut_the_owner_took_away_stays_away() {
    let folder = scratch("gone");

    let now = rename(&folder, "dotori", "도토리").expect("looked");

    assert_eq!(now.as_deref(), Some("도토리"));
    assert!(!folder.join("도토리.lnk").exists());
}
