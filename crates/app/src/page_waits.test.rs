use std::collections::VecDeque;
use std::sync::Mutex;

use super::*;

/// Answers each look with the next of the looks it was given, and with the last of them, or
/// "not yet" when it was given none, from then on.
pub(crate) struct Scripted {
    looks: Mutex<VecDeque<Result<Look, String>>>,
    tabs: Mutex<Vec<Tab>>,
}

impl Scripted {
    pub(crate) fn new(looks: Vec<Result<Look, String>>) -> Arc<Self> {
        Arc::new(Self {
            looks: Mutex::new(looks.into()),
            tabs: Mutex::default(),
        })
    }
}

impl Looks for Scripted {
    fn look(&self, tab: Tab, _call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        self.tabs.lock().expect("unpoisoned").push(tab);
        let next = {
            let mut looks = self.looks.lock().expect("unpoisoned");
            if looks.len() > 1 {
                looks.pop_front()
            } else {
                looks.front().cloned()
            }
        }
        .unwrap_or(Ok(Look::NotYet));
        Box::pin(async move {
            match next {
                Ok(look) => Ok(ToolOutput::from(
                    serde_json::to_string(&look).expect("a look"),
                )),
                Err(detail) => Err(ToolError { detail }),
            }
        })
    }
}

fn asked(minutes: u64) -> Asked {
    Asked::parse(
        &json!({
            "title": "Deploy",
            "url": "https://ci.test/run/7",
            "until": "return await page.getByText('Done').count() > 0;",
            "minutes": minutes,
        })
        .to_string(),
    )
    .expect("a wait")
}

fn call(id: &str, input: &serde_json::Value) -> ToolCall {
    ToolCall {
        id: ToolCallId::new(id),
        name: WAIT.into(),
        input: input.to_string(),
    }
}

fn met() -> Look {
    Look::Met {
        page: String::from("Done [1] Logs"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_wait_looks_in_one_tab_of_its_own_until_the_condition_holds() {
    let looks = Scripted::new(vec![Ok(Look::NotYet), Ok(Look::NotYet), Ok(met())]);

    let end = watch(looks.as_ref(), 7, &asked(60), SystemTime::now(), false).await;

    assert_eq!(end, End::Met(String::from("Done [1] Logs")));
    assert_eq!(
        *looks.tabs.lock().expect("unpoisoned"),
        vec![Tab::Run(String::from("wait-7")); 3]
    );
}

#[tokio::test(start_paused = true)]
async fn a_condition_that_cannot_be_told_at_the_first_look_ends_the_wait_with_why() {
    let faulty = Scripted::new(vec![Ok(Look::Faulty {
        why: String::from("`locator.click` is refused"),
    })]);
    let unreachable = Scripted::new(vec![Err(String::from("no PC holds the browser"))]);

    assert_eq!(
        watch(faulty.as_ref(), 1, &asked(60), SystemTime::now(), false).await,
        End::Refused(String::from("`locator.click` is refused"))
    );
    assert_eq!(
        watch(
            unreachable.as_ref(),
            2,
            &asked(60),
            SystemTime::now(),
            false
        )
        .await,
        End::Refused(String::from("no PC holds the browser"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_look_that_fails_after_one_that_worked_does_not_end_the_wait() {
    let looks = Scripted::new(vec![
        Ok(Look::NotYet),
        Err(String::from("the browser moved to another PC")),
        Ok(met()),
    ]);

    let end = watch(looks.as_ref(), 3, &asked(60), SystemTime::now(), false).await;

    assert_eq!(end, End::Met(String::from("Done [1] Logs")));
}

#[tokio::test(start_paused = true)]
async fn a_wait_ends_when_its_time_is_up_and_tells_why_the_last_look_told_nothing() {
    let long_ago = SystemTime::now() - Duration::from_secs(120);
    let quiet = Scripted::new(vec![Ok(Look::NotYet)]);
    let broken = Scripted::new(vec![Ok(Look::NotYet), Err(String::from("unreachable"))]);
    let asked = asked(1);

    assert_eq!(
        watch(quiet.as_ref(), 4, &asked, long_ago, false).await,
        End::Late(None)
    );
    let nearly = SystemTime::now() - Duration::from_millis(59_900);
    assert_eq!(
        watch(broken.as_ref(), 5, &asked, nearly, false).await,
        End::Late(Some(String::from("unreachable")))
    );
}

#[test]
fn only_a_wait_whose_condition_held_is_told_as_one() {
    let asked = asked(60);
    let waited = Duration::from_secs(125);

    let held = told(&asked, &End::Met(String::from("Done")), waited);
    let late = told(
        &asked,
        &End::Late(Some(String::from("unreachable"))),
        waited,
    );
    let refused = told(&asked, &End::Refused(String::from("bad code")), waited);

    assert!(held.contains(HOLDS) && held.contains("3 min") && held.ends_with("Done"));
    assert!(!late.contains(HOLDS) && late.contains("unreachable"));
    assert!(!refused.contains(HOLDS) && refused.contains("bad code"));
}

#[test]
fn a_wait_names_a_page_a_condition_and_a_time_within_a_day() {
    let wait = |change: serde_json::Value| {
        let mut input =
            json!({ "title": "Deploy", "url": "https://ci.test/", "until": "return true;" });
        for (key, value) in change.as_object().expect("an object") {
            input[key] = value.clone();
        }
        Asked::parse(&input.to_string())
    };

    assert_eq!(wait(json!({})).expect("a wait").minutes, 60);
    assert!(wait(json!({ "minutes": 1440 })).is_ok());
    for bad in [
        json!({ "minutes": 0 }),
        json!({ "minutes": 1441 }),
        json!({ "until": " " }),
        json!({ "title": "" }),
        json!({ "url": "not an address" }),
    ] {
        assert!(wait(bad.clone()).is_err(), "{bad}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_started_wait_returns_at_once_and_its_end_reaches_the_main_session() {
    let (outcomes, mut heard) = mpsc::unbounded_channel();
    let looks = Scripted::new(vec![Ok(Look::NotYet), Ok(met())]);
    let waits = PageWaits::new(looks, Arc::new(Delegated::default()), outcomes);
    let input = json!({ "title": "Deploy", "url": "https://ci.test/", "until": "return true;" });

    waits.start(9, &call("call-1", &input)).expect("started");
    let outcome = heard.recv().await.expect("an outcome");

    assert_eq!(outcome.id, 9);
    assert_eq!(outcome.call, Some(ToolCallId::new("call-1")));
    assert_eq!(outcome.tool, WAIT);
    assert!(outcome.text.contains(HOLDS), "{}", outcome.text);
}

#[tokio::test(start_paused = true)]
async fn no_more_pages_are_waited_on_at_once_than_there_is_room_for() {
    let (outcomes, _heard) = mpsc::unbounded_channel();
    let waits = PageWaits::new(
        Scripted::new(Vec::new()),
        Arc::new(Delegated::default()),
        outcomes,
    );
    let input = json!({ "title": "Deploy", "url": "https://ci.test/", "until": "return false;" });

    for n in 0..MOST {
        waits
            .start(n as u64, &call(&format!("call-{n}"), &input))
            .expect("started");
    }
    let refused = waits
        .start(99, &call("call-late", &input))
        .expect_err("no room");

    assert!(refused.detail.contains("already waits"), "{refused:?}");
}

fn record(at: SystemTime, entry: Entry) -> Record {
    Record { at, entry }
}

fn begun(at: SystemTime, id: &str, minutes: u64) -> [Record; 2] {
    let input = json!({
        "title": format!("Deploy {id}"),
        "url": "https://ci.test/",
        "until": "return true;",
        "minutes": minutes,
    });
    [
        record(
            at,
            Entry::Acted {
                actions: vec![Action::UseTool(call(id, &input))],
                answered: 0,
                trace: None,
            },
        ),
        record(
            at,
            Entry::ToolReturned {
                call: ToolCallId::new(id),
                result: Ok(ToolOutput::from("dotori now watches the page.")),
            },
        ),
    ]
}

fn ended(at: SystemTime, outcome: u64, id: &str) -> Record {
    use dotori_core::id::ChannelId;
    use dotori_core::id::ExternalMessageId;
    use dotori_core::id::ExternalUserId;
    use dotori_core::message::Address;
    use dotori_core::message::Audience;
    use dotori_core::message::Content;
    use dotori_core::message::Message;
    use dotori_core::message::Place;
    use dotori_core::message::Role;
    use dotori_core::message::Sender;

    record(
        at,
        Entry::Heard {
            thread: dotori_core::conversation::ThreadRef::new(1),
            message: Message {
                id: ExternalMessageId::new(format!("{DECISION}-{outcome}-{id}")),
                address: Address {
                    channel: ChannelId::parse(DECISION).expect("a channel"),
                    place: Place::new(WAIT),
                },
                sender: Sender {
                    id: ExternalUserId::new(DECISION),
                    name: String::from(DECISION),
                    role: Role::Owner,
                },
                content: Content::parse(String::from("over")).expect("text"),
                audience: Some(Audience::Owner),
                at: None,
                host: None,
                pc: None,
            },
        },
    )
}

#[tokio::test(start_paused = true)]
async fn waits_with_no_end_in_the_record_are_taken_up_and_the_ended_ones_are_left() {
    let now = SystemTime::now();
    let long_ago = now - Duration::from_secs(3 * 60 * 60);
    let mut records = Vec::new();
    records.extend(begun(long_ago, "over", 60));
    records.extend(begun(long_ago, "late", 60));
    records.extend(begun(now, "open", 60));
    records.push(ended(now, 1, "over"));
    let (outcomes, mut heard) = mpsc::unbounded_channel();
    let looks = Scripted::new(vec![Err(String::from("the browser is starting"))]);
    let waits = PageWaits::new(looks, Arc::new(Delegated::default()), outcomes);
    let mut next = 10;

    waits.take_up(&records, || {
        next += 1;
        next
    });
    let late = heard.recv().await.expect("an outcome");

    assert_eq!(late.call, Some(ToolCallId::new("late")));
    assert!(late.text.contains("never holding"), "{}", late.text);
    assert!(
        late.text.contains("the browser is starting"),
        "{}",
        late.text
    );
    assert_eq!(
        waits
            .running
            .lock()
            .expect("unpoisoned")
            .keys()
            .collect::<Vec<_>>(),
        [&ToolCallId::new("open")]
    );

    waits.take_up(&records, || 99);
    waits.hand_over();
    tokio::task::yield_now().await;

    assert!(waits.running.lock().expect("unpoisoned").is_empty());
    assert!(heard.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn unsettled_waits_past_the_limit_end_their_job_cards_and_hand_over_frees_room_at_once() {
    use dotori_connectors::channel::app::AppChannel;

    let now = SystemTime::now();
    let mut records = Vec::new();
    for n in 0..MOST + 2 {
        records.extend(begun(now, &format!("w-{n}"), 60));
    }
    let (app, _door) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let delegated = Arc::new(Delegated::default());
    delegated.serve(Arc::clone(&app));
    let (outcomes, mut heard) = mpsc::unbounded_channel();
    let waits = PageWaits::new(Scripted::new(Vec::new()), delegated, outcomes);
    let mut next = 20;

    waits.take_up(&records, || {
        next += 1;
        next
    });

    assert_eq!(waits.running.lock().expect("unpoisoned").len(), MOST);
    let mut overflow = Vec::new();
    while let Ok(outcome) = heard.try_recv() {
        overflow.push(outcome.call.expect("call id"));
    }
    assert_eq!(
        overflow,
        vec![
            ToolCallId::new(format!("w-{MOST}")),
            ToolCallId::new(format!("w-{}", MOST + 1)),
        ]
    );
    let jobs = app.jobs_now();
    for n in 0..MOST {
        let id = format!("wait-w-{n}");
        let job = jobs.iter().find(|job| job.id == id).expect("running job");
        assert!(job.ended.is_none(), "{job:?}");
    }
    for n in MOST..MOST + 2 {
        let id = format!("wait-w-{n}");
        let job = jobs.iter().find(|job| job.id == id).expect("ended job");
        assert!(
            job.ended.is_some_and(|end| !end.finished),
            "overflow wait card should end instead of staying pending: {job:?}"
        );
    }

    waits.hand_over();
    let input = json!({ "title": "After", "url": "https://ci.test/", "until": "return false;" });
    for n in 0..MOST {
        waits
            .start(100 + n as u64, &call(&format!("after-{n}"), &input))
            .expect("room freed immediately without polling aborted tasks");
    }
}
