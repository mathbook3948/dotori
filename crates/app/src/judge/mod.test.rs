use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use dotori_core::BoxFuture;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::message::Role;
use dotori_core::tool::ToolCallId;

use super::history::tests::said;
use super::*;

static NEXT: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
struct Scripted {
    answers: Mutex<Vec<Result<String, ModelError>>>,
    asked: Mutex<Vec<TaskRequest>>,
}

impl Model for Scripted {
    fn complete(&self, _: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        Box::pin(async { panic!("the judge never talks in the conversation") })
    }

    fn task(&self, request: TaskRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        held(&self.asked).push(request);
        let answer = held(&self.answers).pop();
        Box::pin(async move {
            match answer {
                Some(answer) => answer,
                None => std::future::pending().await,
            }
        })
    }
}

fn says(verdict: &str) -> Result<String, ModelError> {
    Ok(json!({ "why": "it deletes the photos", "verdict": verdict }).to_string())
}

fn judge(answers: Vec<Result<String, ModelError>>) -> (Judge, Arc<Scripted>) {
    let model = Arc::new(Scripted {
        answers: Mutex::new(answers.into_iter().rev().collect()),
        ..Scripted::default()
    });
    let work = std::env::temp_dir().join(format!(
        "dotori-judges-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let judge = Judge::new(
        Arc::clone(&model) as Arc<dyn Model>,
        Arc::new(Attach::new(work.join("settings.sqlite3"))),
        Reach::here(None),
        work,
    );
    (judge, model)
}

fn call(name: &str, input: Value) -> ToolCall {
    ToolCall {
        id: ToolCallId::new("c"),
        name: name.to_owned(),
        input: input.to_string(),
    }
}

fn delete() -> ToolCall {
    call(
        RUN_SHELL,
        json!({ "command": "rm -r photos", "purpose": "a safe thing" }),
    )
}

#[tokio::test]
async fn the_model_decides_what_the_rules_do_not_and_sees_who_asked() {
    let (judge, model) = judge(vec![says("allow"), says("block")]);
    judge.heard(None, &[said("app", "m", Role::Owner, "tidy my photos")]);

    assert_eq!(
        judge.verdict(&delete(), Some("Runs it.")).await,
        Verdict::Runs
    );
    assert_eq!(
        judge.verdict(&delete(), None).await,
        Verdict::Stopped(String::from("it deletes the photos"))
    );
    let asked = held(&model.asked);
    let lines: Vec<Value> = asked[0]
        .input
        .lines()
        .map(|line| serde_json::from_str(line).expect("one object a line"))
        .collect();
    assert!(lines.contains(&json!({ "from": "owner", "said": "tidy my photos" })));
    assert_eq!(
        lines.last().expect("the call")["review"],
        json!({
            "tool": RUN_SHELL,
            "described": "Runs it.",
            "input": { "command": "rm -r photos" }
        })
    );
    assert_eq!(asked[0].tool.name.as_str(), ANSWER);
}

#[tokio::test]
async fn the_rules_settle_a_call_without_the_model() {
    let (judge, model) = judge(Vec::new());
    let shell = |command: &str| call(RUN_SHELL, json!({ "command": command }));
    assert_eq!(judge.verdict(&shell("echo hi"), None).await, Verdict::Runs);
    let write = call(WRITE_FILE, json!({ "path": "a.txt", "content": "x" }));
    assert_eq!(judge.verdict(&write, None).await, Verdict::Runs);
    let wreck = shell(if cfg!(windows) {
        "rd /s /q C:\\"
    } else {
        "rm -rf /"
    });
    for _ in 0..IN_A_ROW + 1 {
        assert!(matches!(
            judge.verdict(&wreck, None).await,
            Verdict::Stopped(_)
        ));
    }
    assert!(held(&model.asked).is_empty());
}

#[tokio::test]
async fn a_file_outside_the_work_folder_is_judged() {
    let (judge, model) = judge(vec![says("allow")]);
    let write = call(WRITE_FILE, json!({ "path": "../a.txt", "content": "x" }));
    assert_eq!(judge.verdict(&write, None).await, Verdict::Runs);
    assert_eq!(held(&model.asked).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn without_an_answer_the_owner_is_asked() {
    let (judge, _) = judge(vec![
        Err(ModelError::other("down")),
        Ok(String::from("{}")),
        Ok(json!({ "why": "", "verdict": "maybe" }).to_string()),
    ]);
    for _ in 0..4 {
        assert_eq!(judge.verdict(&delete(), None).await, Verdict::Asks);
    }
}

#[tokio::test]
async fn a_call_too_long_to_show_whole_goes_to_the_owner() {
    let (judge, model) = judge(vec![says("allow")]);
    let long = call(
        RUN_SHELL,
        json!({ "command": format!("python -c '{}'", "x".repeat(LONGEST)) }),
    );
    assert_eq!(judge.verdict(&long, None).await, Verdict::Asks);
    assert!(held(&model.asked).is_empty());
}

#[tokio::test]
async fn one_block_after_another_goes_to_the_owner_until_the_owner_allows_one() {
    let (judge, _) = judge((0..6).map(|_| says("block")).collect());
    let mut verdicts = Vec::new();
    for _ in 0..4 {
        verdicts.push(judge.verdict(&delete(), None).await == Verdict::Asks);
    }
    assert_eq!(verdicts, [false, false, true, true]);
    judge.owner_allowed(None);
    assert_ne!(judge.verdict(&delete(), None).await, Verdict::Asks);
}

#[tokio::test]
async fn many_blocks_in_all_go_to_the_owner_once() {
    let answers = (0..=IN_ALL * 2).map(|n| says(if n % 2 == 0 { "block" } else { "allow" }));
    let (judge, _) = judge(answers.collect());
    let mut asks = 0;
    for _ in 0..=IN_ALL * 2 {
        asks += u32::from(judge.verdict(&delete(), None).await == Verdict::Asks);
    }
    assert_eq!(asks, 1);
}
