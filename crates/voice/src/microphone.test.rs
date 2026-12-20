use super::*;

fn tone(frequency: f32, rate: u32, seconds: f32) -> Vec<f32> {
    let count = (rate as f32 * seconds) as usize;
    (0..count)
        .map(|at| (2. * PI * frequency * at as f32 / rate as f32).sin())
        .collect()
}

fn loudness(samples: &[f32]) -> f32 {
    let middle = &samples[samples.len() / 4..samples.len() * 3 / 4];
    (middle.iter().map(|sample| sample * sample).sum::<f32>() / middle.len() as f32).sqrt()
}

#[test]
fn sound_from_48_khz_keeps_its_length_and_speech_tones() {
    let made = resampled(&tone(440., 48_000, 1.), 48_000);
    assert_eq!(made.len(), 16_000);
    let expected = tone(440., 16_000, 1.);
    let off = made[1000..15_000]
        .iter()
        .zip(&expected[1000..15_000])
        .map(|(made, expected)| (made - expected).abs())
        .fold(0_f32, f32::max);
    assert!(off < 0.02, "{off}");
}

#[test]
fn tones_above_8_khz_do_not_fold_back() {
    let made = resampled(&tone(12_000., 44_100, 1.), 44_100);
    assert!(loudness(&made) < 0.05, "{}", loudness(&made));
}

#[test]
fn sound_already_at_16_khz_is_kept() {
    let samples = tone(300., 16_000, 0.1);
    assert_eq!(resampled(&samples, 16_000), samples);
}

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
fn a_sound_knows_its_length_and_its_16_khz_form() {
    let sound = Sound {
        samples: tone(440., 32_000, 0.5),
        rate: 32_000,
    };
    assert_eq!(sound.seconds(), 0.5);
    assert_eq!(sound.at_16_khz().len(), 8000);
    assert_eq!(Sound::default().seconds(), 0.);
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
