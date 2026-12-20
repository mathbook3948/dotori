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
fn a_named_limit_above_the_window_is_not_a_reason_to_resend() {
    let window = Capacity::new(Some(100_000));

    assert!(!window.shrink(&refused(
        "anthropic answered 400 Bad Request: prompt is too long: 212345 tokens > 200000 maximum",
    )));
    assert_eq!(window.tokens(), 100_000);
}
