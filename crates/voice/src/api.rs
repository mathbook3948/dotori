//! A transcription API in the OpenAI `/audio/transcriptions` shape, such as OpenAI's, Groq's or
//! OpenRouter's. The sound goes to it as a WAV file.

use std::time::Duration;

use dotori_secret::Secret;
use serde::Deserialize;

use crate::Language;
use crate::features::RATE;

const WAIT: Duration = Duration::from_secs(120);

/// Where the API is and which of its models transcribes.
#[derive(Clone, Debug)]
pub struct Api {
    pub base_url: String,
    pub model: String,
    pub key: Option<Secret<String>>,
}

#[derive(Deserialize)]
struct Heard {
    text: String,
}

impl Api {
    /// What was said in `samples`, 16 kHz between -1 and 1, in `language`.
    pub async fn transcribe(&self, samples: &[f32], language: Language) -> Result<String, String> {
        let file = reqwest::multipart::Part::bytes(wav(samples))
            .file_name("speech.wav")
            .mime_str("audio/wav")
            .map_err(|error| error.to_string())?;
        let form = reqwest::multipart::Form::new()
            .part("file", file)
            .text("model", self.model.clone())
            .text("language", language.code())
            .text("response_format", "json");
        let client = reqwest::Client::builder()
            .timeout(WAIT)
            .build()
            .map_err(|error| error.to_string())?;
        let mut request = client
            .post(format!(
                "{}/audio/transcriptions",
                self.base_url.trim_end_matches('/')
            ))
            .multipart(form);
        if let Some(key) = &self.key {
            request = request.bearer_auth(key.expose());
        }
        let response = request.send().await.map_err(|error| {
            format!(
                "the transcription API is not reachable: {}",
                error.without_url()
            )
        })?;
        let status = response.status();
        let body = response.text().await.map_err(|error| {
            format!(
                "the transcription API stopped answering: {}",
                error.without_url()
            )
        })?;
        if !status.is_success() {
            return Err(format!(
                "the transcription API refused ({status}): {}",
                body.chars().take(300).collect::<String>()
            ));
        }
        serde_json::from_str::<Heard>(&body)
            .map(|heard| heard.text.trim().to_owned())
            .map_err(|error| format!("the transcription API answered something else: {error}"))
    }
}

/// `samples` as a 16-bit mono WAV file.
pub(crate) fn wav(samples: &[f32]) -> Vec<u8> {
    let data = u32::try_from(samples.len() * 2).unwrap_or(u32::MAX);
    let mut file = Vec::with_capacity(44 + samples.len() * 2);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + data).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16_u32.to_le_bytes());
    file.extend_from_slice(&1_u16.to_le_bytes());
    file.extend_from_slice(&1_u16.to_le_bytes());
    file.extend_from_slice(&RATE.to_le_bytes());
    file.extend_from_slice(&(RATE * 2).to_le_bytes());
    file.extend_from_slice(&2_u16.to_le_bytes());
    file.extend_from_slice(&16_u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        let level = (sample.clamp(-1., 1.) * f32::from(i16::MAX)).round() as i16;
        file.extend_from_slice(&level.to_le_bytes());
    }
    file
}

#[cfg(test)]
#[path = "api.test.rs"]
mod tests;
