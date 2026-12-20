//! Listening to the PC's default microphone. Sound is kept as the device gives it and made 16 kHz
//! mono only when the owner stops, so nothing heavy runs while they speak.

use std::f32::consts::PI;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::mpsc;
use std::time::Duration;

use cpal::traits::DeviceTrait;
use cpal::traits::HostTrait;
use cpal::traits::StreamTrait;

use crate::features::RATE;

const TAPS: isize = 16;

/// Sound being heard. It stops when finished or dropped.
pub trait Listening {
    /// How loud the latest sound is, from 0 to 1.
    fn level(&self) -> f32;
    /// Why the microphone stopped giving sound, if it did.
    fn failure(&self) -> Option<String>;
    /// Stops listening and gives what was heard.
    fn finish(self: Box<Self>) -> Sound;
}

/// Mono sound between -1 and 1, as many samples a second as `rate`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    pub samples: Vec<f32>,
    pub rate: u32,
}

impl Sound {
    /// How long the sound lasts, in seconds.
    pub fn seconds(&self) -> f32 {
        if self.rate == 0 {
            return 0.;
        }
        self.samples.len() as f32 / self.rate as f32
    }

    /// The sound at 16 kHz, which the recognizers read. Filtering takes a moment for a long
    /// sound, so it runs off the window's thread.
    pub fn at_16_khz(&self) -> Vec<f32> {
        resampled(&self.samples, self.rate)
    }
}

/// Listening to the default microphone. The device is opened, held, and closed on a thread of
/// its own, so whoever listens never waits on it.
pub struct Recording {
    heard: Arc<Mutex<Heard>>,
    _stop: mpsc::Sender<()>,
}

impl std::fmt::Debug for Recording {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Recording")
            .field("rate", &lock(&self.heard).rate)
            .finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Heard {
    samples: Vec<f32>,
    rate: u32,
    limit: usize,
    level: f32,
    failure: Option<String>,
}

/// Starts listening to the default microphone, keeping at most `longest` of sound. A microphone
/// that cannot be opened shows as the recording's failure.
pub fn listen(longest: Duration) -> Result<Recording, String> {
    let heard = Arc::new(Mutex::new(Heard::default()));
    let (stop, stopped) = mpsc::channel::<()>();
    let opening = Arc::clone(&heard);
    std::thread::Builder::new()
        .name(String::from("dotori-microphone"))
        .spawn(move || match open(&opening, longest) {
            Ok(stream) => {
                let _ = stopped.recv();
                drop(stream);
            }
            Err(error) => lock(&opening).failure = Some(error),
        })
        .map_err(|error| format!("the microphone cannot be opened: {error}"))?;
    Ok(Recording { heard, _stop: stop })
}

fn open(heard: &Arc<Mutex<Heard>>, longest: Duration) -> Result<cpal::Stream, String> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or("this PC has no microphone")?;
    let config = device
        .default_input_config()
        .map_err(|error| format!("the microphone cannot be opened: {error}"))?;
    let rate = config.sample_rate();
    let channels = usize::from(config.channels()).max(1);
    {
        let mut heard = lock(heard);
        heard.rate = rate;
        heard.limit = (f64::from(rate) * longest.as_secs_f64()) as usize;
    }
    let failed = Arc::clone(heard);
    let failure = move |error: cpal::Error| {
        if !matches!(
            error.kind(),
            cpal::ErrorKind::DeviceChanged | cpal::ErrorKind::RealtimeDenied
        ) {
            lock(&failed).failure = Some(format!("the microphone stopped: {error}"));
        }
    };
    let taken = Arc::clone(heard);
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            config.config(),
            move |data: &[f32], _: &_| take(&taken, data.iter().copied(), channels),
            failure,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            config.config(),
            move |data: &[i16], _: &_| {
                take(
                    &taken,
                    data.iter().map(|&sample| f32::from(sample) / 32_768.),
                    channels,
                );
            },
            failure,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_input_stream(
            config.config(),
            move |data: &[u16], _: &_| {
                take(
                    &taken,
                    data.iter()
                        .map(|&sample| (f32::from(sample) - 32_768.) / 32_768.),
                    channels,
                );
            },
            failure,
            None,
        ),
        other => {
            return Err(format!(
                "the microphone gives sound as {other}, which dotori cannot read"
            ));
        }
    }
    .map_err(|error| format!("the microphone cannot be opened: {error}"))?;
    stream
        .play()
        .map_err(|error| format!("the microphone cannot start: {error}"))?;
    Ok(stream)
}

fn take(heard: &Mutex<Heard>, data: impl Iterator<Item = f32>, channels: usize) {
    let mut heard = lock(heard);
    let mut loudest = 0_f32;
    let mut frame = 0_f32;
    for (at, sample) in data.enumerate() {
        frame += sample;
        if (at + 1) % channels == 0 {
            let mono = frame / channels as f32;
            loudest = loudest.max(mono.abs());
            if heard.samples.len() < heard.limit {
                heard.samples.push(mono);
            }
            frame = 0.;
        }
    }
    heard.level = loudest.min(1.);
}

impl Listening for Recording {
    fn level(&self) -> f32 {
        lock(&self.heard).level
    }

    fn failure(&self) -> Option<String> {
        lock(&self.heard).failure.clone()
    }

    fn finish(self: Box<Self>) -> Sound {
        let mut heard = lock(&self.heard);
        Sound {
            samples: std::mem::take(&mut heard.samples),
            rate: heard.rate,
        }
    }
}

/// `samples` at `rate` made 16 kHz, filtered first so nothing above 8 kHz folds back down.
pub(crate) fn resampled(samples: &[f32], rate: u32) -> Vec<f32> {
    if rate == RATE || samples.is_empty() {
        return samples.to_vec();
    }
    let step = rate as f64 / f64::from(RATE);
    let cutoff = (1. / step).min(1.) as f32;
    let count = (samples.len() as f64 / step).floor() as usize;
    (0..count)
        .map(|index| {
            let at = index as f64 * step;
            let center = at.floor() as isize;
            let offset = (at - at.floor()) as f32;
            let mut sum = 0.;
            let mut weights = 0.;
            for tap in -TAPS + 1..=TAPS {
                let Some(&sample) = usize::try_from(center + tap)
                    .ok()
                    .and_then(|place| samples.get(place))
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
        })
        .collect()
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

fn lock(heard: &Mutex<Heard>) -> MutexGuard<'_, Heard> {
    heard
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
#[path = "microphone.test.rs"]
mod tests;
