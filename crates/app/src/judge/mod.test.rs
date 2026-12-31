use dotori_core::BoxFuture;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::message::Role;
use dotori_core::tool::ToolCallId;

pub(crate) use super::history::tests::said;
use super::*;

#[derive(Default)]
pub(crate) struct Scripted {
    answers: Mutex<Vec<Result<String, ModelError>>>,
    asked: Mutex<Vec<TaskRequest>>,
}

impl Scripted {
    /// The PC each call was said to work on, oldest first.
    pub(crate) fn told_pcs(&self) -> Vec<Value> {
        locked(&self.asked)
            .iter()
            .filter_map(|asked| asked.input.lines().next())
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .map(|line| line["pc"].clone())
            .collect()
    }

    /// What was under review each time, oldest first.
    pub(crate) fn reviewed(&self) -> Vec<Value> {
        locked(&self.asked)
            .iter()
            .filter_map(|asked| asked.input.lines().last())
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .map(|line| line["review"].clone())
            .collect()
    }
}

impl Model for Scripted {
    fn complete(&self, _: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        Box::pin(async { panic!("the judge never talks in the conversation") })
    }

    fn task(&self, request: TaskRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        locked(&self.asked).push(request);
        let answer = locked(&self.answers).pop();
        Box::pin(async move {
            match answer {
                Some(answer) => answer,
                None => std::future::pending().await,
            }
        })
    }
}

pub(crate) fn says(verdict: &str) -> Result<String, ModelError> {
    Ok(json!({ "why": "it deletes the photos", "verdict": verdict }).to_string())
}

pub(crate) fn judge(answers: Vec<Result<String, ModelError>>) -> (Judge, Arc<Scripted>) {
    let model = Arc::new(Scripted {
        answers: Mutex::new(answers.into_iter().rev().collect()),
        ..Scripted::default()
    });
    let work = dotori_testing::place("judges");
    let judge = Judge::new(
        Arc::clone(&model) as Arc<dyn Model>,
        Arc::new(Attach::new(
            work.join("settings.sqlite3"),
            crate::topics::Topics::new(work.join("topics.sqlite3")),
        )),
        Ground::new(Reach::here(None), work),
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
    let asked = locked(&model.asked);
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
    assert!(locked(&model.asked).is_empty());
}

#[tokio::test]
async fn a_file_outside_the_work_folder_is_judged() {
    let (judge, model) = judge(vec![says("allow")]);
    let write = call(WRITE_FILE, json!({ "path": "../a.txt", "content": "x" }));
    assert_eq!(judge.verdict(&write, None).await, Verdict::Runs);
    assert_eq!(locked(&model.asked).len(), 1);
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
    assert!(locked(&model.asked).is_empty());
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

fn passed_on(place: &str, text: &str) -> Entry {
    let mut entry = said(crate::topics::TOPIC, "t", Role::Owner, text);
    if let Entry::Heard { message, .. } = &mut entry {
        message.address.place = dotori_core::message::Place::new(place);
    }
    entry
}

async fn read_for(judge: &Judge, model: &Scripted, topic: Option<&str>) -> Vec<Value> {
    dotori_core::tool::in_topic(topic.map(str::to_owned), judge.verdict(&delete(), None)).await;
    locked(&model.asked)
        .pop()
        .expect("asked")
        .input
        .lines()
        .map(|line| serde_json::from_str(line).expect("one object a line"))
        .collect()
}

#[tokio::test]
async fn a_request_passed_on_comes_with_what_the_owner_said_where_it_started() {
    let (judge, model) = judge(vec![says("allow"), says("allow"), says("allow")]);
    judge.heard(None, &[said("app", "m", Role::Owner, "delete my photos")]);
    judge.heard(
        Some("dev"),
        &[passed_on("req:default:dev:1", "delete the photos")],
    );
    judge.heard(
        Some("trip"),
        &[passed_on("req:dev:trip:2", "delete the photos")],
    );
    judge.heard(
        Some("home"),
        &[said("app", "h", Role::Owner, "water the plants")],
    );

    let owner = json!({ "passed_from": [{ "from": "owner", "said": "delete my photos" }] });
    assert!(read_for(&judge, &model, Some("dev")).await.contains(&owner));
    assert!(
        read_for(&judge, &model, Some("trip"))
            .await
            .contains(&owner),
        "a request passed on twice still comes with the owner's words"
    );
    assert!(
        !read_for(&judge, &model, Some("home"))
            .await
            .iter()
            .any(|line| line.get("passed_from").is_some()),
        "nothing was passed on there"
    );
}

fn unfinished() -> Result<String, ModelError> {
    Err(ModelError {
        failure: Failure::Unfinished,
        detail: String::from("did not call the tool"),
    })
}

#[tokio::test(start_paused = true)]
async fn a_review_never_asks_the_owner() {
    let (judge, model) = judge(vec![
        says("allow"),
        says("block"),
        Err(ModelError::other("down")),
    ]);
    assert_eq!(judge.review(&None, &delete(), None).await, None);
    assert_eq!(
        judge.review(&None, &delete(), None).await.as_deref(),
        Some("it deletes the photos")
    );
    assert_eq!(judge.review(&None, &delete(), None).await, None);
    assert_eq!(judge.review(&None, &delete(), None).await, None);
    assert_eq!(locked(&model.asked).len(), 4);
    let long = call(RUN_SHELL, json!({ "command": "x".repeat(LONGEST) }));
    assert!(judge.review(&None, &long, None).await.is_some());
}

#[tokio::test]
async fn a_call_that_keeps_a_working_judge_from_answering_is_stopped() {
    let (working, _) = judge(vec![says("allow"), unfinished(), unfinished()]);
    assert_eq!(working.review(&None, &delete(), None).await, None);
    assert!(working.review(&None, &delete(), None).await.is_some());

    let (again, _) = judge(vec![unfinished(), says("allow")]);
    assert_eq!(again.review(&None, &delete(), None).await, None);

    let (never, _) = judge(vec![unfinished(), unfinished()]);
    assert_eq!(never.review(&None, &delete(), None).await, None);
}

#[tokio::test]
async fn a_command_with_a_secret_is_always_judged_with_the_hosts_the_secret_is_for() {
    let (judge, model) = judge(vec![says("block")]);
    let (tools, _) = crate::pc_tools::tests::tools_of("judged-vault");
    judge.looks_through(Arc::new(tools));
    let shell = |vault: Value| call(RUN_SHELL, json!({ "command": "echo hi", "vault": vault }));
    assert_eq!(judge.verdict(&shell(json!({})), None).await, Verdict::Runs);
    assert!(locked(&model.asked).is_empty());

    assert!(matches!(
        judge.verdict(&shell(json!({ "PW": "server" })), None).await,
        Verdict::Stopped(_)
    ));
    assert!(matches!(
        judge.verdict(&shell(json!({ "PW": "mail" })), None).await,
        Verdict::Fails(_)
    ));
    let asked = locked(&model.asked);
    assert_eq!(asked.len(), 1);
    let last = asked[0].input.lines().last().expect("the call");
    let review: Value = serde_json::from_str(last).expect("json");
    assert_eq!(
        review["review"]["vault"],
        json!([{ "name": "server", "id": "mina", "hosts": ["10.0.0.8"] }])
    );
    assert!(!asked[0].input.contains("pw-tulip"));
}

#[tokio::test]
async fn words_passed_on_by_a_channels_id_show_its_name() {
    let work = dotori_testing::place("judged-channel");
    let topics = crate::topics::Topics::new(work.join("topics.sqlite3"));
    let made = topics.add("Trips", 1).expect("made");
    let model = Arc::new(Scripted {
        answers: Mutex::new(vec![says("allow")]),
        ..Scripted::default()
    });
    let judge = Judge::new(
        Arc::clone(&model) as Arc<dyn Model>,
        Arc::new(Attach::new(work.join("settings.sqlite3"), topics)),
        Ground::new(Reach::here(None), work),
    );
    let words = call(
        topics::SAY,
        json!({ "topic": made.id, "message": "book it" }),
    );
    assert_eq!(judge.review(&None, &words, None).await, None);
    assert_eq!(model.reviewed()[0]["channel"], "Trips");
}
