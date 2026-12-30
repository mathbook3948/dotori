use super::*;

fn tone(frequency: f32, rate: u32, seconds: f32) -> Vec<f32> {
    let count = (rate as f32 * seconds) as usize;
    (0..count)
        .map(|at| (2. * PI * frequency * at as f32 / rate as f32).sin())
        .collect()
}

fn resampled(samples: &[f32], rate: u32, piece: usize) -> Vec<f32> {
    let mut resampler = Resampler::new(rate);
    let mut made: Vec<f32> = samples
        .chunks(piece)
        .flat_map(|piece| resampler.push(piece))
        .collect();
    made.extend(resampler.finish());
    made
}

fn loudness(samples: &[f32]) -> f32 {
    let middle = &samples[samples.len() / 4..samples.len() * 3 / 4];
    (middle.iter().map(|sample| sample * sample).sum::<f32>() / middle.len() as f32).sqrt()
}

#[test]
fn sound_from_48_khz_keeps_its_length_and_speech_tones() {
    let made = resampled(&tone(440., 48_000, 1.), 48_000, 480);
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
fn sound_in_pieces_comes_out_as_it_does_whole() {
    let sound = tone(440., 44_100, 0.5);
    let whole = resampled(&sound, 44_100, sound.len());
    assert_eq!(resampled(&sound, 44_100, 441), whole);
    assert_eq!(resampled(&sound, 44_100, 7), whole);
}

#[test]
fn tones_above_8_khz_do_not_fold_back() {
    let made = resampled(&tone(12_000., 44_100, 1.), 44_100, 512);
    assert!(loudness(&made) < 0.05, "{}", loudness(&made));
}

#[test]
fn sound_already_at_16_khz_is_kept() {
    let samples = tone(300., 16_000, 0.1);
    let made = resampled(&samples, 16_000, 100);
    assert_eq!(made.len(), samples.len());
    assert!(
        made.iter()
            .zip(&samples)
            .all(|(made, sample)| (made - sample).abs() < 1e-4)
    );
}
