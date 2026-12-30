//! Making sound of any rate 16 kHz as it comes, filtered first so nothing above 8 kHz folds back
//! down.

use std::collections::VecDeque;
use std::f32::consts::PI;

use tinyasr::SAMPLE_RATE;

const TAPS: i64 = 16;

/// Turns sound of one rate into 16 kHz piece by piece, the same as if it had come whole.
pub(crate) struct Resampler {
    step: f64,
    kept: VecDeque<f32>,
    dropped: i64,
    made: u64,
}

impl Resampler {
    pub(crate) fn new(rate: u32) -> Self {
        Self {
            step: f64::from(rate) / f64::from(SAMPLE_RATE),
            kept: VecDeque::new(),
            dropped: 0,
            made: 0,
        }
    }

    /// What `samples` add at 16 kHz. The last few wait for the sound after them.
    pub(crate) fn push(&mut self, samples: &[f32]) -> Vec<f32> {
        self.kept.extend(samples);
        let end = self.end();
        self.make(|center| center + TAPS < end)
    }

    /// The samples that were still waiting, once no more sound comes.
    pub(crate) fn finish(&mut self) -> Vec<f32> {
        let end = self.end();
        self.make(|center| center < end)
    }

    fn end(&self) -> i64 {
        self.dropped + self.kept.len() as i64
    }

    fn make(&mut self, ready: impl Fn(i64) -> bool) -> Vec<f32> {
        let mut made = Vec::new();
        loop {
            let at = self.made as f64 * self.step;
            let center = at.floor() as i64;
            if !ready(center) {
                break;
            }
            made.push(self.sample(center, (at - at.floor()) as f32));
            self.made += 1;
        }
        let next = (self.made as f64 * self.step).floor() as i64;
        let unneeded = (next - TAPS - self.dropped).clamp(0, self.kept.len() as i64);
        self.kept.drain(..unneeded as usize);
        self.dropped += unneeded;
        made
    }

    fn sample(&self, center: i64, offset: f32) -> f32 {
        let cutoff = (1. / self.step).min(1.) as f32;
        let mut sum = 0.;
        let mut weights = 0.;
        for tap in -TAPS + 1..=TAPS {
            let Some(&sample) = usize::try_from(center + tap - self.dropped)
                .ok()
                .and_then(|place| self.kept.get(place))
            else {
                continue;
            };
            let distance = tap as f32 - offset;
            let weight = cutoff * sinc(cutoff * distance) * hann(distance / TAPS as f32);
            sum += sample * weight;
            weights += weight;
        }
        if weights.abs() > f32::EPSILON {
            sum / weights
        } else {
            0.
        }
    }
}

fn sinc(x: f32) -> f32 {
    if x.abs() < 1e-6 {
        1.
    } else {
        (PI * x).sin() / (PI * x)
    }
}

fn hann(x: f32) -> f32 {
    if x.abs() >= 1. {
        0.
    } else {
        0.5 + 0.5 * (PI * x).cos()
    }
}

#[cfg(test)]
#[path = "resample.test.rs"]
mod tests;
