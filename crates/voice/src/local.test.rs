use super::*;

fn folder(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("dotori-voice-{name}-{}", std::process::id()))
}

fn tokens() -> Vec<String> {
    ["<blk>", "<|ko|>", "\u{2581}내일", "세", "\u{2581}시에", "."]
        .map(String::from)
        .to_vec()
}

#[test]
fn repeats_and_blanks_are_dropped_and_tags_say_nothing() {
    assert_eq!(
        spelled(&[1, 0, 2, 2, 0, 3, 4, 4, 5], &tokens()),
        "내일세 시에."
    );
    assert_eq!(spelled(&[2, 0, 2], &tokens()), "내일 내일");
    assert_eq!(spelled(&[], &tokens()), "");
}

#[test]
fn a_model_not_downloaded_yet_hears_nothing() {
    let local = Local::new(&folder("missing"));
    assert!(!local.ready());
    let refused = local
        .transcribe(&[0.; 16_000], Language::Korean)
        .expect_err("no model");
    assert!(refused.contains("not downloaded"), "{refused}");
}

#[test]
fn a_damaged_model_file_is_removed_so_the_next_prepare_downloads_it_again() {
    let models = folder("damaged");
    let local = Local::new(&models);
    for source in [&SENSE_VOICE.weights, &SENSE_VOICE.tokens] {
        let path = local.folder.join(source.path);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
        std::fs::File::create(&path)
            .and_then(|file| file.set_len(source.pinned.size))
            .expect("made");
    }
    assert!(local.ready());
    let refused = local.load().expect_err("damaged");
    assert!(refused.contains("damaged"), "{refused}");
    assert!(!local.ready());
    let _ = std::fs::remove_dir_all(&models);
}

#[test]
fn tokens_are_read_by_their_ids() {
    let models = folder("tokens");
    std::fs::create_dir_all(&models).expect("made");
    let path = models.join("tokens.txt");
    std::fs::write(&path, "<blk> 0\n\u{2581}the 2\ns 1\n").expect("written");
    assert_eq!(
        read_tokens(&path).expect("read"),
        ["<blk>", "s", "\u{2581}the"]
    );
    std::fs::write(&path, "<blk> 0\nx 5\n").expect("written");
    assert!(read_tokens(&path).is_err());
    let _ = std::fs::remove_dir_all(&models);
}

#[test]
fn an_unused_model_is_unloaded_and_a_used_one_kept() {
    let idle = Duration::from_secs(1);
    let held = Mutex::new(Held {
        loaded: None,
        used: Some(Instant::now()),
        sweeping: true,
    });
    let mut waits = Vec::new();
    unload_when_idle(&held, idle, |wait| {
        waits.push(wait);
        let mut state = lock(&held);
        assert!(state.sweeping);
        state.used = if waits.len() == 1 {
            Some(Instant::now())
        } else {
            Instant::now().checked_sub(idle)
        };
    });
    assert_eq!(waits.len(), 2, "{waits:?}");
    assert_eq!(waits[0], idle);
    assert!(waits[1] <= idle, "{waits:?}");
    let held = lock(&held);
    assert!(held.loaded.is_none());
    assert!(!held.sweeping);
}

#[test]
#[ignore = "needs the downloaded speech model in DOTORI_SPEECH_MODELS"]
fn the_model_on_this_pc_hears_korean() {
    let models = PathBuf::from(std::env::var("DOTORI_SPEECH_MODELS").expect("a folder"));
    let local = Local::new(&models);
    let wav = std::fs::read(models.join("ko.wav")).expect("a recording");
    let samples: Vec<f32> = wav[44..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32_768.)
        .collect();
    let heard = local.transcribe(&samples, Language::Korean).expect("heard");
    assert!(heard.contains("훨씬 편할 거야"), "{heard}");
}
