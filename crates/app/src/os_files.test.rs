use super::*;

fn scratch(name: &str) -> std::path::PathBuf {
    let folder = env::temp_dir().join(format!("dotori-os-files-{name}-{}", std::process::id()));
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
