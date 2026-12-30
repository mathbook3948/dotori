//! Listening to the PC's default microphone. The device's own thread only mixes the sound to mono
//! and puts it by, so nothing heavy runs there.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::mpsc;
use std::time::Duration;

use cpal::traits::DeviceTrait;
use cpal::traits::HostTrait;
use cpal::traits::StreamTrait;

/// Mono sound between -1 and 1 that came since it was last taken.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Sound {
    pub(crate) samples: Vec<f32>,
    /// Samples a second, or 0 until the microphone is open.
    pub(crate) rate: u32,
}

/// Listening to the default microphone. The device is opened, held, and closed on a thread of
/// its own, so whoever listens never waits on it.
pub(crate) struct Recording {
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

/// Starts listening to the default microphone, keeping at most `longest` of sound not yet
/// taken. A microphone that cannot be opened shows as the recording's failure.
pub(crate) fn listen(longest: Duration) -> Result<Recording, String> {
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

impl Recording {
    /// How loud the latest sound is, from 0 to 1.
    pub(crate) fn level(&self) -> f32 {
        lock(&self.heard).level
    }

    /// Why the microphone stopped giving sound, if it did.
    pub(crate) fn failure(&self) -> Option<String> {
        lock(&self.heard).failure.clone()
    }

    /// The sound that came since this was last asked.
    pub(crate) fn take(&self) -> Sound {
        let mut heard = lock(&self.heard);
        Sound {
            samples: std::mem::take(&mut heard.samples),
            rate: heard.rate,
        }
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
