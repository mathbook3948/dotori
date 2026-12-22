use dotori_core::llm::CheckError;

use super::*;

fn values(choices: &Choices) -> Vec<&str> {
    choices
        .all
        .iter()
        .map(|choice| choice.value.as_str())
        .collect()
}

#[test]
fn the_default_model_is_kept_as_nothing_and_a_name_no_list_has_stands_for_itself() {
    let usual = chat_models(Provider::Anthropic, DEFAULT_MODEL, &Served::Unasked);
    assert_eq!(usual.chosen, "");
    assert_eq!(usual.shown(), Some("Claude Sonnet 5.5"));
    assert!(!usual.unnamed);

    let own = chat_models(Provider::Anthropic, "claude-next", &Served::NoKey);
    assert!(own.unnamed);
    assert_eq!(own.shown(), Some("claude-next"));
}

#[test]
fn another_provider_offers_only_what_it_lists_and_the_summary_can_follow_the_chat() {
    let served = Served::Found(vec![(String::from("m1"), String::from("m1"))]);

    assert_eq!(
        values(&chat_models(Provider::Openai, "m1", &served)),
        ["m1"]
    );
    assert_eq!(
        values(&summary_models(Provider::Openai, "", &served)),
        ["", "m1"]
    );
    let failed = Served::Failed(CheckError::NoAnswer);
    assert_eq!(chat_models(Provider::Openai, "", &failed).shown(), None);
}

#[test]
fn the_usual_effort_depends_on_the_model() {
    assert_eq!(values(&efforts("", ""))[2], "");
    assert_eq!(values(&efforts("claude-opus-5-5", "high"))[1], "");
    assert_eq!(efforts("claude-opus-5-5", "high").chosen, "high");
}

#[test]
fn an_agent_carries_the_conversation_only_when_it_can_and_is_on_this_pc_or_chosen() {
    let registered = [RunnerKind::Pi, RunnerKind::Codex];

    assert_eq!(values(&chat_by(None, registered)), ["", "codex"]);
    assert_eq!(
        values(&chat_by(Some(RunnerKind::Gemini), registered)),
        ["", "codex", "gemini"]
    );
    assert_eq!(chat_by(Some(RunnerKind::Pi), registered).chosen, "");
}

#[test]
fn every_runner_goes_by_a_name_of_its_own() {
    assert_eq!(free_label(String::from("Codex"), &[]), "Codex");
    assert_eq!(
        free_label(String::from("Codex"), &["codex", "Codex 2"]),
        "Codex 3"
    );
    assert_eq!(runner_label(" Mine ", ["Codex"]), Ok(String::from("Mine")));
    assert!(runner_label("CODEX", ["Codex"]).is_err());
    assert!(runner_label("  ", []).is_err());
}

#[test]
fn a_size_is_a_whole_number_within_its_range() {
    assert_eq!(typed_count(" ", 10), Ok(None));
    assert_eq!(typed_count(" 10 ", 10), Ok(Some(10)));
    for typed in ["0", "11", "1.5", "ten"] {
        assert_eq!(typed_count(typed, 10), Err(()), "{typed}");
    }
}
