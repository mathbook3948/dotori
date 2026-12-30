use super::*;

#[test]
fn a_damaged_model_file_is_removed_so_it_is_downloaded_again() {
    let folder = std::env::temp_dir().join(format!("dotori-voice-damaged-{}", std::process::id()));
    let models = Models::new(&folder);
    std::fs::create_dir_all(&models.folder).expect("made");
    let path = models.folder.join(KOREAN.name);
    std::fs::File::create(&path)
        .and_then(|file| file.set_len(KOREAN.pinned.size))
        .expect("made");

    let refused = models.loaded(Language::Korean).err().expect("damaged");

    assert!(refused.contains("damaged"), "{refused}");
    assert!(!path.exists());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_unused_model_is_unloaded_and_a_used_one_kept() {
    let idle = Duration::from_secs(300);
    let start = Instant::now();
    let mut held = Held {
        loaded: None,
        used: Some(start + Duration::from_secs(200)),
        sweeping: true,
    };
    assert_eq!(
        swept(&mut held, start + idle, idle),
        Some(Duration::from_secs(200)),
        "a model used since the sweep began waits out the rest"
    );
    assert!(held.sweeping);

    assert_eq!(
        swept(&mut held, start + Duration::from_secs(500), idle),
        None
    );
    assert!(!held.sweeping);
}
