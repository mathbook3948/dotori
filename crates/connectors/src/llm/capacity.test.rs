use dotori_core::llm::Failure;

use super::*;

fn refused(detail: &str) -> ModelError {
    ModelError {
        failure: Failure::Other,
        detail: detail.to_owned(),
    }
}

#[test]
fn an_unset_window_is_the_default() {
    assert_eq!(Capacity::new(None).tokens(), DEFAULT_CONTEXT_WINDOW);
    assert_eq!(Capacity::new(Some(400_000)).tokens(), 400_000);
}

#[test]
fn anthropic_names_the_most_after_the_count() {
    let window = Capacity::new(None);

    let shrunk = window.shrink(&refused(
        "anthropic answered 400 Bad Request: invalid_request_error prompt is too long: 212345 tokens > 200000 maximum",
    ));

    assert!(shrunk);
    assert_eq!(window.tokens(), 200_000);
    assert_eq!(window.room(16_000), Room::for_window(200_000, 16_000));
}

#[test]
fn openai_style_servers_name_the_most_before() {
    let window = Capacity::new(None);

    window.shrink(&refused(
        "openai-compatible answered 400 Bad Request: invalid_request_error This model's maximum context length is 32768 tokens. However, you requested 260000 tokens.",
    ));

    assert_eq!(window.tokens(), 32_768);
}

#[test]
fn llama_cpp_names_its_context_size() {
    let window = Capacity::new(None);

    window.shrink(&refused(
        "openai-compatible answered 400 Bad Request: the request exceeds the available context size (8,192 tokens)",
    ));

    assert_eq!(window.tokens(), 8_192);
}

#[test]
fn a_refusal_naming_no_limit_takes_a_quarter_off() {
    let window = Capacity::new(None);

    let shrunk = window.shrink(&refused(
        "openai answered 400 Bad Request: invalid_request_error Your input exceeds the context window of this model.",
    ));

    assert!(shrunk);
    assert_eq!(window.tokens(), DEFAULT_CONTEXT_WINDOW / 4 * 3);
}

#[test]
fn other_refusals_leave_the_window() {
    let window = Capacity::new(Some(300_000));

    assert!(!window.shrink(&refused(
        "anthropic answered 400 Bad Request: invalid_request_error max_tokens: 200000 > 128000, which is the maximum allowed",
    )));
    assert_eq!(window.tokens(), 300_000);
}

#[test]
fn a_refusal_at_the_named_limit_keeps_shrinking_by_a_quarter() {
    let window = Capacity::new(None);
    let refusal = refused(
        "openai-compatible answered 400 Bad Request: This model's maximum context length is 32768 tokens.",
    );

    assert!(window.shrink(&refusal));
    assert_eq!(window.tokens(), 32_768);
    assert!(window.shrink(&refusal));
    assert_eq!(window.tokens(), 24_576);
    assert!(window.shrink(&refusal));
    assert_eq!(window.tokens(), 18_432);
}

#[test]
fn a_held_limit_lowers_the_window_and_never_raises_it() {
    let window = Capacity::new(None);

    window.hold(300_000);
    assert_eq!(window.tokens(), DEFAULT_CONTEXT_WINDOW);
    window.hold(200_000);
    assert_eq!(window.tokens(), 200_000);
    window.hold(250_000);
    assert_eq!(window.tokens(), 200_000);
}

#[test]
fn a_listing_gives_the_window_of_the_model_it_names() {
    let body =
        r#"{"data":[{"id":"other","max_model_len":8192},{"id":"qwen","max_model_len":32768}]}"#;
    assert_eq!(listed(body, "qwen"), Some(32_768));
    assert_eq!(
        listed(r#"{"data":[{"id":"m","context_length":131072}]}"#, "m"),
        Some(131_072)
    );
    assert_eq!(listed(r#"{"data":[{"id":"m"}]}"#, "m"), None);
}

#[test]
fn llama_cpp_props_give_the_running_window() {
    assert_eq!(
        served(r#"{"default_generation_settings":{"n_ctx":8192}}"#),
        Some(8_192)
    );
    assert_eq!(served(r#"{"build_info":"b1"}"#), None);
}

#[test]
fn anthropic_describes_the_input_limit() {
    assert_eq!(
        described(r#"{"id":"claude-haiku-4-5","max_input_tokens":200000,"max_tokens":64000}"#),
        Some(200_000)
    );
}

const NO_ROOM: &str = "openai answered 400: context_length_exceeded";

#[test]
fn a_request_that_gets_no_smaller_is_not_sent_again_and_the_window_stays() {
    let window = Capacity::new(Some(100_000));
    let mut resizing = window.resizing();

    let again = resizing.smaller(&refused(NO_ROOM), "one long message", || {
        Ok(String::from("one long message"))
    });

    assert_eq!(again, None);
    assert_eq!(window.tokens(), 100_000);
}

#[test]
fn windows_guessed_for_a_request_that_failed_anyway_are_let_go() {
    let window = Capacity::new(Some(100_000));
    let mut resizing = window.resizing();
    let mut sent = String::from("a conversation, whole");

    let mut sends = 0;
    while let Some(next) = resizing.smaller(&refused(NO_ROOM), &sent, || {
        Ok(format!("a conversation at {}", window.tokens()))
    }) {
        sent = next;
        sends += 1;
    }

    assert_eq!(sends, 4);
    assert_eq!(window.tokens(), 100_000);
}

#[test]
fn a_window_guessed_for_a_request_that_then_went_through_stays() {
    let window = Capacity::new(Some(100_000));
    let mut resizing = window.resizing();

    let again = resizing.smaller(&refused(NO_ROOM), "long", || Ok(String::from("short")));

    assert_eq!(again.as_deref(), Some("short"));
    assert_eq!(window.tokens(), 75_000);
}

#[test]
fn a_window_the_provider_named_stays_though_the_request_gets_no_smaller() {
    let window = Capacity::new(Some(100_000));
    let mut resizing = window.resizing();
    let named = refused("This model's maximum context length is 8192 tokens.");

    let again = resizing.smaller(&named, "one long message", || {
        Ok(String::from("one long message"))
    });

    assert_eq!(again, None);
    assert_eq!(window.tokens(), 8192);
}

#[test]
fn a_failure_that_is_not_about_room_ends_the_request_and_lets_guesses_go() {
    let window = Capacity::new(Some(100_000));
    let mut resizing = window.resizing();
    resizing
        .smaller(&refused(NO_ROOM), "long", || Ok(String::from("short")))
        .expect("smaller");

    let again = resizing.smaller(&refused("the provider is down"), "short", || {
        Ok(String::from("shorter"))
    });

    assert_eq!(again, None);
    assert_eq!(window.tokens(), 100_000);
}
