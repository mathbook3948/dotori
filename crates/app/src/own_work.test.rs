use dotori_core::message::Role;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::tool::Told;
use dotori_mcp::browser::FILL_LOGIN;
use serde_json::Value;
use serde_json::json;

use super::*;
use crate::judge::tests::said;

struct Answers(Result<ToolOutput, ToolError>);

impl Toolbox for Answers {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, _call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        let answer = self.0.clone();
        Box::pin(async move { answer })
    }
}

fn call(id: &str, name: &str, input: Value) -> Action {
    Action::UseTool(ToolCall {
        id: ToolCallId::new(id),
        name: name.to_owned(),
        input: input.to_string(),
    })
}

fn page(id: &str) -> Action {
    call(id, READ, json!({ "url": "https://news.example/a" }))
}

fn asked(channel: &str, role: Role) -> Entry {
    said(channel, "m", role, "compare these")
}

fn passed_on(place: &str) -> Entry {
    let mut heard = asked(crate::topics::TOPIC, Role::Dotori);
    if let Entry::Heard { message, .. } = &mut heard {
        message.address.place = dotori_core::message::Place::new(place);
    }
    heard
}

async fn told(
    topic: Option<&str>,
    mut conversation: Vec<Entry>,
    replies: Vec<Vec<Action>>,
    can_hand_off: bool,
    answer: Result<ToolOutput, ToolError>,
) -> Vec<(String, String)> {
    let own_work = Arc::new(OwnWork::default());
    let tools = Counted {
        own_work: Arc::clone(&own_work),
        rest: Arc::new(Answers(answer)),
    };
    let mut told = Vec::new();
    for actions in replies {
        own_work.acts(topic, Made::of(&conversation), &actions, can_hand_off);
        conversation.push(Entry::Acted {
            actions: actions.clone(),
            answered: 1,
            trace: None,
            more: false,
        });
        for made in calls(&actions) {
            let run = tools.run(made.clone());
            let result = dotori_core::tool::in_topic(topic.map(str::to_owned), run).await;
            let next = match &result {
                Ok(output) => output.next.clone(),
                Err(error) => error.next.clone(),
            };
            told.extend(next.map(|next| (made.id.as_str().to_owned(), next)));
            conversation.push(Entry::ToolReturned {
                call: made.id.clone(),
                result,
            });
        }
    }
    told
}

async fn counts(conversation: Vec<Entry>, replies: Vec<Vec<Action>>) -> Vec<(String, usize)> {
    told(None, conversation, replies, true, Ok("read".into()))
        .await
        .into_iter()
        .map(|(call, next)| {
            let made = next
                .split_whitespace()
                .find_map(|word| word.parse().ok())
                .expect("a count");
            (call, made)
        })
        .collect()
}

fn pages(count: usize) -> Vec<Vec<Action>> {
    (1..=count).map(|n| vec![page(&n.to_string())]).collect()
}

fn at(told: &[(&str, usize)]) -> Vec<(String, usize)> {
    told.iter()
        .map(|(call, made)| ((*call).to_owned(), *made))
        .collect()
}

#[tokio::test]
async fn the_count_comes_with_the_third_result_and_every_fifth_after_it() {
    let owner = vec![asked("app", Role::Owner)];
    assert_eq!(counts(owner.clone(), pages(2)).await, at(&[]));
    assert_eq!(
        counts(owner, pages(14)).await,
        at(&[("3", 3), ("8", 8), ("13", 13)])
    );
}

#[tokio::test]
async fn calls_made_at_once_bring_the_count_once_with_the_last_of_them() {
    let at_once = vec![
        (1..=6).map(|n| page(&n.to_string())).collect(),
        vec![page("7")],
        vec![page("8"), call("own", "search_memory", json!({}))],
    ];
    assert_eq!(
        counts(vec![asked("app", Role::Owner)], at_once).await,
        at(&[("6", 6), ("8", 8)])
    );
}

#[tokio::test]
async fn going_back_and_forth_with_a_page_or_the_owner_is_not_counted() {
    let click = |id: &str| call(id, RUN, json!({ "code": "await page.click('#next')" }));
    let look = |id: &str| call(id, READ, json!({}));
    let owner = vec![asked("app", Role::Owner)];
    let clicks = (1..=5)
        .flat_map(|n| [vec![click(&format!("c{n}"))], vec![look(&format!("l{n}"))]])
        .collect();
    assert_eq!(counts(owner.clone(), clicks).await, at(&[]));

    let mut signed_in = vec![vec![call("in", FILL_LOGIN, json!({}))]];
    signed_in.extend(pages(6));
    assert_eq!(counts(owner.clone(), signed_in).await, at(&[]));

    let connector = (1..=5)
        .map(|n| vec![call(&n.to_string(), "calendar__list_events", json!({}))])
        .collect();
    assert_eq!(counts(owner, connector).await, at(&[]));
}

#[tokio::test]
async fn a_script_that_only_opens_a_page_and_reads_it_counts_as_reading() {
    let code = "await page.goto('https://news.example/a'); return await page.innerText('body');";
    let reads = (1..=3)
        .map(|n| vec![call(&n.to_string(), RUN, json!({ "code": code }))])
        .collect();
    assert_eq!(
        counts(vec![asked("app", Role::Owner)], reads).await,
        at(&[("3", 3)])
    );
}

#[tokio::test]
async fn only_new_words_and_a_job_handed_off_start_the_count_over() {
    let mut conversation = vec![asked("app", Role::Owner)];
    conversation.extend(pages(2).into_iter().map(|actions| Entry::Acted {
        actions,
        answered: 1,
        trace: None,
        more: false,
    }));
    let after = |entry: Entry| {
        let mut conversation = conversation.clone();
        conversation.push(entry);
        conversation
    };

    let decided = after(asked(crate::confirm::DECISION, Role::Owner));
    assert_eq!(counts(decided, pages(1)).await, at(&[("1", 3)]));
    let spoke = after(asked("app", Role::Owner));
    assert_eq!(counts(spoke, pages(2)).await, at(&[]));
    let answered = after(passed_on("reply:dev"));
    assert_eq!(counts(answered, pages(1)).await, at(&[("1", 3)]));
    let handed = after(Entry::Acted {
        actions: vec![Action::Delegate(SubSessionSpec::default())],
        answered: 1,
        trace: None,
        more: false,
    });
    assert_eq!(counts(handed, pages(2)).await, at(&[]));
    let other_job_came_back = after(Entry::SubSessionReturned {
        spec: SubSessionSpec::default(),
        outcome: SubSessionOutcome::Failed(String::from("it did not answer")),
        session: None,
        files: dotori_core::sub_session::ResultFiles::default(),
        ran: None,
    });
    assert_eq!(counts(other_job_came_back, pages(1)).await, at(&[("1", 3)]));
}

#[tokio::test]
async fn work_on_a_page_counts_in_a_job_passed_to_a_channel_and_is_never_called_small() {
    let signs_in_and_clicks = || {
        let mut replies = vec![vec![call("in", FILL_LOGIN, json!({}))]];
        replies.extend((1..=3).map(|n| {
            let click = json!({ "code": "await page.click('#next')" });
            vec![call(&n.to_string(), RUN, click)]
        }));
        replies
    };
    let passed = vec![passed_on("req:default:dev:1")];
    let ran = told(
        Some("dev"),
        passed,
        signs_in_and_clicks(),
        true,
        Ok("read".into()),
    )
    .await;
    let [(call_id, go_on)] = ran.as_slice() else {
        panic!("told once: {ran:?}");
    };
    assert_eq!(call_id, "3");
    assert!(!go_on.contains("finish it yourself"), "{go_on}");

    let direct = vec![passed_on("req:default:dev:1"), asked("app", Role::Owner)];
    assert_eq!(counts(direct, signs_in_and_clicks()).await, at(&[]));
}

#[tokio::test]
async fn a_job_that_grew_is_told_to_be_handed_off_not_finished() {
    let owner = vec![asked("app", Role::Owner)];
    let told = told(None, owner, pages(8), true, Ok("read".into())).await;
    let finishes: Vec<bool> = told
        .iter()
        .map(|(_, go_on)| go_on.contains("finish it yourself"))
        .collect();
    assert_eq!(finishes, [true, false]);
}

#[tokio::test]
async fn a_reply_that_hands_the_job_off_is_not_told_to() {
    let mut replies = pages(3);
    replies[2].push(Action::Delegate(SubSessionSpec::default()));
    let owner = vec![asked("app", Role::Owner)];
    assert_eq!(counts(owner, replies).await, at(&[]));
}

#[tokio::test]
async fn nothing_is_told_while_no_provider_could_take_a_job() {
    let owner = vec![asked("app", Role::Owner)];
    let told = told(None, owner, pages(9), false, Ok("read".into())).await;
    assert_eq!(told, Vec::new());
}

#[tokio::test]
async fn what_the_tool_itself_says_next_stays_and_a_failed_call_carries_the_count_too() {
    let owner = vec![asked("app", Role::Owner)];
    let failed = Told::happened("no page").next("Try another address.");
    let told = told(None, owner, pages(3), true, Err(failed.into())).await;
    let (_, last) = told.last().expect("the third");
    assert!(last.starts_with("Try another address.\n"), "{last}");
    assert!(last.contains("3 calls"), "{last}");
}
