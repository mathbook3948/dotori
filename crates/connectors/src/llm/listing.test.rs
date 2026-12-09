use super::*;

#[test]
fn the_listed_models_come_back_sorted_by_name() {
    let ids = model_ids(
        r#"{"object":"list","data":[{"id":"qwen3","object":"model"},{"id":"gemma4","object":"model"},{"id":"gemma4"},{"id":" "}]}"#,
    );

    assert_eq!(
        ids,
        Some(vec![String::from("gemma4"), String::from("qwen3")])
    );
}

#[test]
fn a_list_that_does_not_read_gives_no_models() {
    assert_eq!(model_ids("<html>not found</html>"), None);
}

#[test]
fn only_models_that_write_text_are_kept() {
    let kept: Vec<&str> = [
        "gpt-5.6",
        "gpt-5.6-mini",
        "o4-mini",
        "text-embedding-3-large",
        "tts-1",
        "gpt-4o-mini-tts",
        "whisper-1",
        "gpt-4o-transcribe",
        "dall-e-3",
        "gpt-image-1",
        "sora-2",
        "omni-moderation-latest",
        "gpt-realtime",
        "gpt-audio",
        "babbage-002",
        "davinci-002",
    ]
    .into_iter()
    .filter(|id| writes_text(id))
    .collect();

    assert_eq!(kept, ["gpt-5.6", "gpt-5.6-mini", "o4-mini"]);
}
