use std::time::Duration;

use dotori_core::sub_session::JobLine;
use dotori_core::sub_session::SubSessionOutcome;

use super::super::AllowAll;
use super::super::fake;
use super::super::fake::Answer;
use super::super::fake::Protocol;
use super::super::fake::Setup;
use super::super::wire::ANSWER_LIMIT;
use super::*;

async fn talk(answer: Answer) -> (SubSessionOutcome, Vec<Value>) {
    let setup = Setup {
        protocol: Protocol::Pi,
        approver: &AllowAll,
        mcp: None,
        outbox: None,
        model: None,
        silence: Duration::from_secs(60),
        inbox: JobLine::new().1,
    };
    fake::talk(setup, answer).await
}

fn on_prompt(said: Vec<Value>) -> Answer {
    Box::new(move |message| match message["type"].as_str() {
        Some("prompt") => said.clone(),
        _ => Vec::new(),
    })
}

fn ended(message: Value) -> Value {
    json!({ "type": "message_end", "message": message })
}

fn settled() -> Value {
    json!({ "type": "agent_settled", "aborted": false })
}

#[tokio::test]
async fn the_last_message_before_pi_settles_is_the_answer() {
    let said = |text: &str| {
        ended(json!({
            "role": "assistant",
            "content": [{ "type": "thinking", "thinking": "Hm" }, { "type": "text", "text": text }],
            "stopReason": "stop",
        }))
    };
    let (outcome, heard) = talk(on_prompt(vec![
        json!({ "id": PROMPT_ID, "type": "response", "command": "prompt", "success": true }),
        said("Let me look."),
        ended(json!({ "role": "toolResult", "content": [{ "type": "text", "text": "a.txt" }] })),
        json!({ "type": "agent_end", "messages": [], "willRetry": false }),
        said(" Tidied it. "),
        settled(),
    ]))
    .await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Finished(String::from("Tidied it."))
    );
    assert_eq!(heard[0]["message"], "# Tidy\n\nTidy the folder.");
}

#[tokio::test]
async fn a_try_that_failed_counts_only_when_none_after_it_worked() {
    let failed = ended(json!({
        "role": "assistant", "content": [], "stopReason": "error", "errorMessage": "overloaded",
    }));
    let worked = ended(json!({
        "role": "assistant", "content": [{ "type": "text", "text": "Done." }], "stopReason": "stop",
    }));
    let (outcome, _) = talk(on_prompt(vec![failed.clone(), worked, settled()])).await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("Done.")));
    let (outcome, _) = talk(on_prompt(vec![failed, settled()])).await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Failed(String::from("pi failed: overloaded"))
    );
}

#[tokio::test]
async fn a_refused_prompt_fails_the_job() {
    let (outcome, _) = talk(on_prompt(vec![json!({
        "id": PROMPT_ID, "type": "response", "command": "prompt", "success": false,
        "error": "No API key",
    })]))
    .await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Failed(String::from("pi failed: No API key"))
    );
}

#[tokio::test]
async fn a_record_of_the_whole_run_too_long_to_keep_is_passed_over() {
    let (outcome, _) = talk(on_prompt(vec![
        ended(json!({ "role": "assistant", "content": [{ "type": "text", "text": "Done." }] })),
        json!({ "type": "agent_end", "messages": ["x".repeat(ANSWER_LIMIT * 9)] }),
        settled(),
    ]))
    .await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("Done.")));
}
