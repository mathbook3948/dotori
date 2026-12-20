use super::*;

fn tones(count: usize) -> Vec<f32> {
    (0..count)
        .map(|at| {
            let at = at as f32;
            0.3 * (2. * PI * 440. * at / 16_000.).sin()
                + 0.2 * (2. * PI * 1234.5 * at / 16_000. + 0.7).sin()
                + 0.05 * (at * at * 0.0001).sin()
        })
        .collect()
}

#[test]
fn energies_match_kaldi_filter_banks() {
    let rows = Features::new().energies(&tones(5000));
    assert_eq!(rows.len(), 31);
    let expected = [
        (0, [15.567, 17.0957, 18.5259, 19.8531, 12.9049]),
        (1, [14.1564, 17.3829, 12.8037, 14.5951, 12.8488]),
        (15, [13.757, 13.4624, 14.4547, 13.5883, 11.5957]),
        (30, [14.5853, 16.4374, 18.7353, 15.2539, 10.4997]),
    ];
    for (row, values) in expected {
        for (bin, value) in [0, 5, 20, 40, 79].into_iter().zip(values) {
            let found = rows[row][bin];
            assert!(
                (found - value).abs() < 0.02,
                "row {row} bin {bin}: {found} against {value}"
            );
        }
    }
}

#[test]
fn rows_stack_seven_frames_every_six() {
    let features = Features::new();
    let samples = tones(16_000);
    let energies = features.energies(&samples);
    let shift = vec![1.; WIDTH];
    let scale = vec![2.; WIDTH];
    let stacked = features.stacked(&samples, &shift, &scale);
    let rows = (energies.len() - 7) / 6 + 1;
    assert_eq!(stacked.len(), rows * WIDTH);
    assert_eq!(stacked[WIDTH + 80 * 2 + 3], (energies[8][3] + 1.) * 2.);
}

#[test]
fn too_little_sound_makes_no_rows() {
    let features = Features::new();
    assert!(
        features
            .stacked(&tones(800), &[0.; WIDTH], &[1.; WIDTH])
            .is_empty()
    );
    assert!(features.stacked(&[], &[0.; WIDTH], &[1.; WIDTH]).is_empty());
}
