use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::Decision;
use dotori_connectors::peer::Book;
use dotori_connectors::peer::Peer;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::Keep;
use dotori_connectors::peer::hub::KeptInMemory;
use dotori_connectors::peer::lease::Keeper;
use dotori_link::Identity;
use dotori_link::window::ToWindow;
use tokio::sync::mpsc;

use super::*;
use crate::confirm;
use crate::room_cards::RoomCards;
use crate::settings::Settings;

fn bound() -> (Arc<Permits>, Arc<Asking>, Arc<AppChannel>) {
    let (app, _) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let settings = Settings::default();
    let asking = Arc::new(Asking::new(
        settings.asked(),
        Arc::new(crate::idle::NoTools),
        Arc::clone(&app),
        RoomCards::new(Arc::clone(&app)).0,
    ));
    let permits = Arc::new(Permits::default());
    asking.on_pc(String::from("desk"));
    permits.bind(Arc::clone(&asking), None);
    (permits, asking, app)
}

fn spec() -> SubSessionSpec {
    SubSessionSpec {
        title: String::from("Tidy the downloads"),
        brief: String::from("Tidy."),
        ..SubSessionSpec::default()
    }
}

fn removing() -> PermissionAsk {
    PermissionAsk {
        title: String::from("Remove old file"),
        kind: Some(String::from("Bash")),
        input: Some(json!({ "command": "rm -f old.txt", "description": "Remove old file" })),
        paths: vec![String::from("/w/old.txt")],
    }
}

fn shown(line: &str) -> ToWindow {
    serde_json::from_str(line).expect("a window line")
}

#[tokio::test]
async fn a_request_waits_for_the_owner_on_a_card_of_its_own() {
    let (permits, asking, app) = bound();
    let mut published = app.published();
    let asked = tokio::spawn({
        let permits = Arc::clone(&permits);
        async move { permits.approve(&spec(), removing()).await }
    });
    let ToWindow::Ask {
        id, tool, input, ..
    } = shown(&published.recv().await.expect("asked").line)
    else {
        panic!("an ask first");
    };
    assert_eq!(tool, SUB_SESSION_ASK);
    let input: Value = serde_json::from_str(&input).expect("json");
    assert_eq!(
        input,
        json!({
            "job": "Tidy the downloads",
            PURPOSE: "Remove old file",
            "command": "rm -f old.txt",
            "paths": ["/w/old.txt"],
        })
    );
    assert!(!asked.is_finished());

    assert!(asking.decide(id, true).await.is_none());
    assert!(asked.await.expect("answered"));
    assert_eq!(
        shown(&published.recv().await.expect("decided").line),
        ToWindow::Decided { id, ok: true }
    );
    assert_eq!(
        shown(&published.recv().await.expect("ran").line),
        ToWindow::Ran {
            id,
            text: String::new(),
            face: Some(dotori_link::window::RanFace::default()),
        }
    );
    assert!(
        asking.decide(id, true).await.is_none(),
        "a second click is ignored"
    );
}

#[tokio::test]
async fn a_decision_on_a_sub_sessions_card_never_reaches_the_main_session() {
    let (permits, asking, app) = bound();
    let mut published = app.published();
    let asked = tokio::spawn({
        let permits = Arc::clone(&permits);
        async move { permits.approve(&spec(), removing()).await }
    });
    let ToWindow::Ask { id, .. } = shown(&published.recv().await.expect("asked").line) else {
        panic!("an ask first");
    };
    let (outcomes, mut told) = mpsc::unbounded_channel();
    let decision = Decision {
        id,
        ok: false,
        app_wide: false,
    };
    confirm::decided(&asking, &outcomes, None, decision, false).await;
    assert!(!asked.await.expect("answered"));
    drop(outcomes);
    assert!(told.recv().await.is_none());
}

#[tokio::test]
async fn a_card_lapses_when_its_sub_session_stops_waiting() {
    let (permits, asking, app) = bound();
    let mut published = app.published();
    let asked = tokio::spawn({
        let permits = Arc::clone(&permits);
        async move { permits.approve(&spec(), removing()).await }
    });
    let ToWindow::Ask { id, .. } = shown(&published.recv().await.expect("asked").line) else {
        panic!("an ask first");
    };
    asked.abort();
    let _ = asked.await;
    assert_eq!(
        shown(&published.recv().await.expect("lapsed").line),
        ToWindow::Lapsed { id }
    );
    assert!(
        asking.decide(id, true).await.is_none(),
        "a late click tells the main session nothing"
    );
}

#[tokio::test]
async fn a_card_that_lapsed_with_the_main_session_asks_the_owner_again() {
    let (permits, asking, app) = bound();
    let mut published = app.published();
    let asked = tokio::spawn({
        let permits = Arc::clone(&permits);
        async move { permits.approve(&spec(), removing()).await }
    });
    let ToWindow::Ask { id: first, .. } = shown(&published.recv().await.expect("asked").line)
    else {
        panic!("an ask first");
    };

    asking.let_go().await;

    let again = loop {
        match shown(&published.recv().await.expect("asked again").line) {
            ToWindow::Ask { id, tool, .. } => {
                assert_eq!(tool, SUB_SESSION_ASK);
                break id;
            }
            ToWindow::Lapsed { id } => assert_eq!(id, first),
            other => panic!("{other:?}"),
        }
    };
    assert_ne!(again, first);
    assert!(!asked.is_finished());
    assert!(asking.decide(again, true).await.is_none());
    assert!(asked.await.expect("answered"));
}

#[tokio::test]
async fn a_card_names_the_pc_its_sub_session_runs_on() {
    let (permits, _, app) = bound();
    let mut published = app.published();
    let _here = tokio::spawn({
        let permits = Arc::clone(&permits);
        async move { permits.approve(&spec(), removing()).await }
    });
    let mut named = Vec::new();
    for asked in [None, Some(json!("laptop")), Some(Value::Null)] {
        if let Some(pc) = asked {
            let input = card_input(&spec(), &removing());
            assert!(permits.hear(&Heard {
                line: 0,
                public_key: String::from("laptop-key"),
                device: String::from("Laptop"),
                message: json!({ "kind": ASK, "id": named.len(), "input": input, "pc": pc }),
            }));
        }
        let line = published.recv().await.expect("a card of its own").line;
        let ToWindow::Ask {
            face: Some(face), ..
        } = shown(&line)
        else {
            panic!("an ask");
        };
        named.push(face.pc);
    }

    assert_eq!(
        named,
        [
            Some(String::from("desk")),
            Some(String::from("laptop")),
            None
        ]
    );
}

#[tokio::test]
async fn a_card_asked_for_by_an_older_pc_names_it_as_the_owner_calls_it() {
    let (_, asking, app) = bound();
    let keep = KeptInMemory::default();
    keep.edit_book(&mut |book: &mut Book| {
        book.approve(Peer {
            name: String::from("laptop"),
            public_key: String::from("laptop-key"),
            ..Peer::default()
        })
    })
    .expect("kept");
    let config = HubConfig {
        identity: Identity::generate().expect("key"),
        device: String::from("desk"),
        name: String::from("desk"),
        address: None,
        listen: None,
        keep: Arc::new(keep),
    };
    let (hub, _heard) = Hub::start(config).await.expect("started");
    let own = hub.own().to_owned();
    let linked = Linked {
        keeper: Keeper::start(Arc::clone(&hub), own.clone(), &[]),
        hub,
        own,
    };
    let permits = Permits::default();
    permits.bind(asking, Some(linked));
    let mut published = app.published();

    assert!(permits.hear(&Heard {
        line: 0,
        public_key: String::from("laptop-key"),
        device: String::from("Laptop"),
        message: json!({ "kind": ASK, "id": 1, "input": card_input(&spec(), &removing()) }),
    }));

    let line = published.recv().await.expect("a card").line;
    let ToWindow::Ask {
        face: Some(face), ..
    } = shown(&line)
    else {
        panic!("an ask");
    };
    assert_eq!(face.pc.as_deref(), Some("laptop"));
}

#[tokio::test]
async fn a_request_from_another_pc_whose_card_lapsed_shows_again_when_it_asks_again() {
    let (permits, asking, app) = bound();
    let mut published = app.published();
    let heard = Heard {
        line: 0,
        public_key: String::from("laptop"),
        device: String::from("Laptop"),
        message: json!({ "kind": ASK, "id": 9, "input": card_input(&spec(), &removing()) }),
    };
    assert!(permits.hear(&heard));
    let ToWindow::Ask { id: first, .. } = shown(&published.recv().await.expect("asked").line)
    else {
        panic!("an ask first");
    };

    asking.let_go().await;
    while locked(&permits.shown)
        .open
        .contains_key(&(String::from("laptop"), 9))
    {
        tokio::task::yield_now().await;
    }
    assert!(permits.hear(&heard));

    let again = loop {
        match shown(&published.recv().await.expect("asked again").line) {
            ToWindow::Ask { id, .. } => break id,
            ToWindow::Lapsed { id } => assert_eq!(id, first),
            other => panic!("{other:?}"),
        }
    };
    assert_ne!(again, first);
}

#[tokio::test]
async fn a_request_the_owner_answered_shows_no_second_card_when_it_is_asked_again() {
    let (permits, asking, app) = bound();
    let mut published = app.published();
    let heard = Heard {
        line: 0,
        public_key: String::from("laptop"),
        device: String::from("Laptop"),
        message: json!({ "kind": ASK, "id": 9, "input": card_input(&spec(), &removing()) }),
    };
    assert!(permits.hear(&heard));
    let ToWindow::Ask { id, .. } = shown(&published.recv().await.expect("asked").line) else {
        panic!("an ask first");
    };
    assert!(asking.decide(id, true).await.is_none());
    assert_eq!(
        shown(&published.recv().await.expect("decided").line),
        ToWindow::Decided { id, ok: true }
    );
    assert_eq!(
        shown(&published.recv().await.expect("ran").line),
        ToWindow::Ran {
            id,
            text: String::new(),
            face: Some(dotori_link::window::RanFace::default()),
        }
    );
    while locked(&permits.shown).answered.is_empty() {
        tokio::task::yield_now().await;
    }

    assert!(permits.hear(&heard));
    tokio::task::yield_now().await;

    assert!(published.try_recv().is_err(), "no second card");
    assert!(locked(&permits.shown).open.is_empty());
}

#[tokio::test]
async fn a_request_before_dotori_is_ready_is_refused() {
    let permits = Permits::default();
    assert!(!permits.approve(&spec(), removing()).await);
}

#[tokio::test]
async fn an_answer_from_the_main_pc_reaches_the_request_sent_there() {
    let (permits, _, _) = bound();
    let (answer, mut answered) = oneshot::channel();
    permits.lock_sent().insert(
        7,
        Waiting {
            to: Some(String::from("main")),
            answer,
        },
    );
    let stranger = Heard {
        line: 0,
        public_key: String::from("laptop"),
        device: String::from("Laptop"),
        message: json!({ "kind": ANSWER, "id": 7, "ok": true }),
    };
    assert!(permits.hear(&stranger));
    assert!(
        answered.try_recv().is_err(),
        "only the PC that was asked answers"
    );
    let heard = Heard {
        line: 0,
        public_key: String::from("main"),
        device: String::from("Desk"),
        message: json!({ "kind": ANSWER, "id": 7, "ok": true }),
    };
    assert!(permits.hear(&heard));
    assert_eq!(answered.await, Ok(true));
    let other = Heard {
        line: 0,
        message: json!({ "kind": "decide", "id": 7, "ok": true }),
        ..heard
    };
    assert!(!permits.hear(&other));
}

#[tokio::test]
async fn a_request_from_another_pc_shows_here_and_lapses_when_dropped() {
    let (permits, _, app) = bound();
    let mut published = app.published();
    let input = card_input(&spec(), &removing());
    let heard = Heard {
        line: 0,
        public_key: String::from("laptop"),
        device: String::from("Laptop"),
        message: json!({ "kind": ASK, "id": 9, "input": input }),
    };
    assert!(permits.hear(&heard));
    let ToWindow::Ask { id, tool, .. } = shown(&published.recv().await.expect("asked").line) else {
        panic!("an ask first");
    };
    assert_eq!(tool, SUB_SESSION_ASK);
    assert!(permits.hear(&heard), "a request heard twice shows once");
    let dropped = Heard {
        line: 0,
        message: json!({ "kind": DROP, "id": 9 }),
        ..heard
    };
    assert!(permits.hear(&dropped));
    assert_eq!(
        shown(&published.recv().await.expect("lapsed").line),
        ToWindow::Lapsed { id }
    );
}

#[test]
fn the_card_says_a_handed_out_job_asks() {
    let face = crate::asked::face(SUB_SESSION_ASK, &card_input(&spec(), &removing()), None);
    assert!(
        face.title.contains("맡긴 일") || face.title.contains("handed out"),
        "{}",
        face.title
    );
    assert!(face.rows.iter().all(|row| row.value != SUB_SESSION_ASK));
}

#[tokio::test]
async fn another_pc_keeps_only_so_many_cards_open() {
    let (permits, _, _) = bound();
    for id in 0..40 {
        let heard = Heard {
            line: 0,
            public_key: String::from("laptop"),
            device: String::from("Laptop"),
            message: json!({ "kind": ASK, "id": id, "input": "{}" }),
        };
        assert!(permits.hear(&heard));
    }
    assert_eq!(locked(&permits.shown).open.len(), OPEN_PER_PC);
}

#[test]
fn the_card_shows_what_else_comes_with_a_command() {
    let ask = PermissionAsk {
        input: Some(
            json!({ "command": "ls", "description": "List", "dangerouslyDisableSandbox": true }),
        ),
        ..removing()
    };
    let input: Value = serde_json::from_str(&card_input(&spec(), &ask)).expect("json");
    assert_eq!(input["command"], "ls");
    assert_eq!(
        input["details"],
        json!({ "dangerouslyDisableSandbox": true })
    );
}

#[test]
fn the_card_lifts_common_agent_fields_and_drops_internal_control_keys() {
    let edit_ask = PermissionAsk {
        title: String::from("Edit notes"),
        kind: Some(String::from("Edit")),
        input: Some(json!({
            "file_path": "/w/notes.md",
            "old_string": "old line",
            "new_string": "new line",
            "replace_all": false,
            "timeout": 5000,
            "run_in_background": false,
        })),
        paths: vec![String::from("/w/notes.md")],
    };
    let input: Value = serde_json::from_str(&card_input(&spec(), &edit_ask)).expect("json");
    assert_eq!(
        input,
        json!({
            "job": "Tidy the downloads",
            PURPOSE: "Edit notes",
            "path": "/w/notes.md",
            "old": "old line",
            "new": "new line",
        })
    );
}
