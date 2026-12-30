use super::*;

#[test]
fn frames_are_made_mono_and_the_level_follows_the_loudest() {
    let heard = Mutex::new(Heard {
        limit: usize::MAX,
        ..Heard::default()
    });
    take(&heard, [0.5, 0.1, -0.8, -0.2].into_iter(), 2);
    let heard = lock(&heard);
    assert_eq!(heard.samples, [0.3, -0.5]);
    assert_eq!(heard.level, 0.5);
}

#[test]
fn sound_past_the_longest_recording_is_not_kept() {
    let heard = Mutex::new(Heard {
        limit: 3,
        ..Heard::default()
    });
    take(&heard, [0.1, 0.2, 0.3, 0.4, 0.5].into_iter(), 1);
    take(&heard, [0.6].into_iter(), 1);
    let heard = heard.lock().expect("held");
    assert_eq!(heard.samples, [0.1, 0.2, 0.3]);
    assert!(
        (heard.level - 0.6).abs() < 1e-6,
        "the level still follows the sound"
    );
}
