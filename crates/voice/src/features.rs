//! What the speech model reads: log mel filter bank energies, 25 ms frames every 10 ms the way
//! Kaldi computes them, stacked seven at a time every six frames and normalized.

use std::f32::consts::PI;
use std::sync::Arc;

use rustfft::Fft;
use rustfft::FftPlanner;
use rustfft::num_complex::Complex;

/// Samples per second the features are made from.
pub const RATE: u32 = 16_000;

const FRAME: usize = 400;
const SHIFT: usize = 160;
const PADDED: usize = 512;
const BINS: usize = 80;
const LOWEST: f32 = 20.;
const PREEMPHASIS: f32 = 0.97;
const STACKED: usize = 7;
const STEP: usize = 6;

/// Turns sound into the stacked rows the model reads.
pub(crate) struct Features {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    banks: Vec<(usize, Vec<f32>)>,
}

impl Features {
    pub(crate) fn new() -> Self {
        let window = (0..FRAME)
            .map(|at| 0.54 - 0.46 * (2. * PI * at as f32 / (FRAME - 1) as f32).cos())
            .collect();
        Self {
            fft: FftPlanner::new().plan_fft_forward(PADDED),
            window,
            banks: banks(),
        }
    }

    /// One row of `BINS` log energies per 10 ms of `samples`, which are 16 kHz and between -1
    /// and 1.
    pub(crate) fn energies(&self, samples: &[f32]) -> Vec<[f32; BINS]> {
        let count = (samples.len() + SHIFT / 2) / SHIFT;
        let mut spectrum = vec![Complex::new(0., 0.); PADDED];
        let mut frame = [0_f32; FRAME];
        (0..count)
            .map(|index| {
                let start = (index * SHIFT) as isize - ((FRAME - SHIFT) / 2) as isize;
                for (at, sample) in frame.iter_mut().enumerate() {
                    *sample = reflected(samples, start + at as isize) * 32_768.;
                }
                let mean = frame.iter().sum::<f32>() / FRAME as f32;
                frame.iter_mut().for_each(|sample| *sample -= mean);
                for at in (1..FRAME).rev() {
                    frame[at] -= PREEMPHASIS * frame[at - 1];
                }
                frame[0] -= PREEMPHASIS * frame[0];
                for (at, slot) in spectrum.iter_mut().enumerate() {
                    *slot = Complex::new(
                        frame.get(at).map_or(0., |sample| sample * self.window[at]),
                        0.,
                    );
                }
                self.fft.process(&mut spectrum);
                let mut row = [0_f32; BINS];
                for (energy, (first, weights)) in row.iter_mut().zip(&self.banks) {
                    let sum: f32 = weights
                        .iter()
                        .zip(&spectrum[*first..])
                        .map(|(weight, value)| weight * value.norm_sqr())
                        .sum();
                    *energy = sum.max(f32::EPSILON).ln();
                }
                row
            })
            .collect()
    }

    /// The model's input: rows of seven frames side by side, one every six frames, each value
    /// moved by `shift` and scaled by `scale` at its place in the row.
    pub(crate) fn stacked(&self, samples: &[f32], shift: &[f32], scale: &[f32]) -> Vec<f32> {
        let energies = self.energies(samples);
        if energies.len() < STACKED {
            return Vec::new();
        }
        let rows = (energies.len() - STACKED) / STEP + 1;
        let mut stacked = Vec::with_capacity(rows * STACKED * BINS);
        for row in 0..rows {
            for frame in &energies[row * STEP..row * STEP + STACKED] {
                stacked.extend_from_slice(frame);
            }
        }
        let width = STACKED * BINS;
        for (at, value) in stacked.iter_mut().enumerate() {
            let column = at % width;
            *value = (*value + shift[column]) * scale[column];
        }
        stacked
    }
}

/// The width of one row of [`Features::stacked`].
pub(crate) const WIDTH: usize = STACKED * BINS;

fn reflected(samples: &[f32], at: isize) -> f32 {
    let length = samples.len() as isize;
    if length == 0 {
        return 0.;
    }
    let mut at = at;
    while at < 0 || at >= length {
        at = if at < 0 { -at - 1 } else { 2 * length - 1 - at };
    }
    samples[at as usize]
}

fn mel(frequency: f32) -> f32 {
    1127. * (1. + frequency / 700.).ln()
}

fn banks() -> Vec<(usize, Vec<f32>)> {
    let nyquist = RATE as f32 / 2.;
    let width = RATE as f32 / PADDED as f32;
    let low = mel(LOWEST);
    let step = (mel(nyquist) - low) / (BINS + 1) as f32;
    (0..BINS)
        .map(|bank| {
            let left = low + bank as f32 * step;
            let center = left + step;
            let right = center + step;
            let weights: Vec<(usize, f32)> = (0..PADDED / 2)
                .filter_map(|bin| {
                    let at = mel(bin as f32 * width);
                    (at > left && at < right).then(|| {
                        let weight = if at <= center {
                            (at - left) / (center - left)
                        } else {
                            (right - at) / (right - center)
                        };
                        (bin, weight)
                    })
                })
                .collect();
            let first = weights.first().map_or(0, |(bin, _)| *bin);
            (
                first,
                weights.into_iter().map(|(_, weight)| weight).collect(),
            )
        })
        .collect()
}

#[cfg(test)]
#[path = "features.test.rs"]
mod tests;
