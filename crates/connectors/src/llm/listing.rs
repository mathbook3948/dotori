use serde::Deserialize;

const NOT_FOR_TEXT: [&str; 12] = [
    "embedding",
    "tts",
    "whisper",
    "transcribe",
    "dall-e",
    "gpt-image",
    "sora",
    "moderation",
    "realtime",
    "audio",
    "babbage",
    "davinci",
];

#[derive(Deserialize)]
struct Listed {
    data: Vec<ListedModel>,
}

#[derive(Deserialize)]
struct ListedModel {
    id: String,
}

/// The model ids in a `GET /models` answer in the OpenAI form, sorted by name with repeats left
/// out. `None` when the answer is not that form.
pub(crate) fn model_ids(text: &str) -> Option<Vec<String>> {
    let listed: Listed = serde_json::from_str(text).ok()?;
    let mut ids: Vec<String> = listed
        .data
        .into_iter()
        .map(|model| model.id)
        .filter(|id| !id.trim().is_empty())
        .collect();
    ids.sort();
    ids.dedup();
    Some(ids)
}

/// Whether an OpenAI model id names a family that answers in text, going by the families
/// OpenAI lists beside its text models: embeddings, speech, images, video, moderation, realtime
/// audio and the old completion-only models.
pub(crate) fn writes_text(id: &str) -> bool {
    !NOT_FOR_TEXT.iter().any(|family| id.contains(family))
}

#[cfg(test)]
#[path = "listing.test.rs"]
mod tests;
