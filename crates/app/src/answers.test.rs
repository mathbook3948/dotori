use std::time::SystemTime;

use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Address;
use dotori_core::message::Audience;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place;
use dotori_core::message::Sender;
use dotori_core::sub_session::ResultFiles;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolOutput;

use super::*;

fn heard(thread: u32, channel: &str, place: &str, id: &str) -> Entry {
    let channel = ChannelId::parse(channel).expect("valid");
    Entry::Heard {
        thread: ThreadRef::new(thread),
        message: Message {
            id: ExternalMessageId::new(id),
            sender: Sender {
                id: ExternalUserId::new("me"),
                name: String::from("me"),
                role: Role::on(&channel),
            },
            address: Address {
                channel,
                place: Place::new(place),
            },
            content: Content::parse("words").expect("words"),
            audience: Some(Audience::Owner),
            at: Some(SystemTime::UNIX_EPOCH),
            pc: None,
            host: None,
        },
    }
}

fn pass(conversation: &mut Vec<Entry>, to: &str) {
    let id = ToolCallId::new(format!("call-{}", conversation.len()));
    conversation.push(Entry::Acted {
        actions: vec![Action::UseTool(ToolCall {
            id: id.clone(),
            name: String::from(topics::SAY),
            input: String::from("{}"),
        })],
        answered: conversation.len(),
        trace: None,
        more: false,
    });
    conversation.push(Entry::ToolReturned {
        call: id,
        result: Ok(ToolOutput::from(format!(
            r#"{{"sent":true,"to":"{to}","name":"Trips"}}"#
        ))),
    });
}

fn told(topic: Option<&str>, conversation: &[Entry]) -> Vec<String> {
    notes(topic, conversation)
        .into_iter()
        .map(|note| {
            assert_eq!(note.kind, Added::Next);
            note.text
        })
        .collect()
}

#[test]
fn an_answer_to_a_job_asked_in_the_chat_window_or_on_the_phone_is_already_read() {
    let mut conversation = vec![heard(0, "app", "main", "m1")];
    pass(&mut conversation, "trips");
    conversation.push(heard(1, "topic", "reply:trips", "a1"));

    let notes = notes(None, &conversation);

    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].message.id, ExternalMessageId::new("a1"));
    assert_eq!(notes[0].text, READ);
}

#[test]
fn an_answer_to_a_job_asked_in_a_messenger_is_to_be_told_on_its_thread() {
    for channel in ["slack", "discord", "telegram"] {
        let mut conversation = vec![heard(0, "app", "main", "m1"), heard(4, channel, "D1", "m2")];
        pass(&mut conversation, "trips");
        conversation.push(heard(5, "topic", "reply:trips", "a1"));

        let told = told(None, &conversation);

        assert!(
            told[0].starts_with(&format!(
                "The owner asked for this on thread 4, in {channel}, where it is not shown. \
                 Tell them on that thread"
            )),
            "{told:?}"
        );
    }
}

#[test]
fn a_job_passed_on_after_a_sub_session_was_asked_where_the_sub_session_was() {
    let spec = SubSessionSpec {
        id: String::from("j1"),
        ..SubSessionSpec::default()
    };
    let mut conversation = vec![
        heard(4, "discord", "D1", "m1"),
        Entry::Acted {
            actions: vec![Action::Delegate(spec.clone())],
            answered: 1,
            trace: None,
            more: false,
        },
        heard(0, "app", "main", "m2"),
        Entry::Acted {
            actions: Vec::new(),
            answered: 3,
            trace: None,
            more: false,
        },
        Entry::SubSessionReturned {
            spec,
            outcome: SubSessionOutcome::Finished(String::from("found")),
            session: None,
            files: ResultFiles::default(),
            ran: None,
        },
    ];
    pass(&mut conversation, "trips");
    conversation.push(heard(5, "topic", "reply:trips", "a1"));

    let told = told(None, &conversation);

    assert!(told[0].contains("on thread 4, in discord"), "{told:?}");
}

#[test]
fn every_answer_to_one_job_goes_to_where_it_was_asked() {
    let mut conversation = vec![heard(4, "slack", "D1", "m1")];
    pass(&mut conversation, "trips");
    conversation.push(heard(5, "topic", "reply:trips", "a1"));
    conversation.push(heard(0, "app", "main", "m2"));
    conversation.push(heard(5, "topic", "reply:trips", "a2"));

    let told = told(None, &conversation);

    assert_eq!(told.len(), 2);
    assert!(told[1].contains("thread 4, in slack"), "{told:?}");
}

#[test]
fn an_answer_that_may_be_for_either_of_two_open_jobs_names_the_messenger_too() {
    let mut conversation = vec![heard(4, "slack", "D1", "m1")];
    pass(&mut conversation, "trips");
    conversation.push(heard(0, "app", "main", "m2"));
    pass(&mut conversation, "trips");
    conversation.push(heard(5, "topic", "reply:trips", "a1"));

    let told = told(None, &conversation);

    assert!(told[0].starts_with(READ), "{told:?}");
    assert!(told[0].contains("on thread 4, in slack"), "{told:?}");
}

#[test]
fn a_job_answered_before_does_not_change_where_the_next_answer_goes() {
    let mut conversation = vec![heard(4, "slack", "D1", "m1")];
    pass(&mut conversation, "trips");
    conversation.push(heard(5, "topic", "reply:trips", "a1"));
    conversation.push(heard(0, "app", "main", "m2"));
    pass(&mut conversation, "trips");
    conversation.push(heard(5, "topic", "reply:trips", "a2"));

    assert_eq!(told(None, &conversation)[1], READ);
}

#[test]
fn a_job_passed_on_because_of_an_answer_was_asked_where_the_first_one_was() {
    let mut conversation = vec![heard(4, "slack", "D1", "m1")];
    pass(&mut conversation, "trips");
    conversation.push(heard(5, "topic", "reply:trips", "a1"));
    pass(&mut conversation, "budget");
    conversation.push(heard(6, "topic", "reply:budget", "a2"));

    assert!(told(None, &conversation)[1].contains("thread 4, in slack"));
}

#[test]
fn an_answer_whose_job_is_not_in_the_conversation_still_tells_of_other_apps() {
    let conversation = [heard(5, "topic", "reply:trips", "a1")];

    assert_eq!(
        told(None, &conversation),
        [format!("{READ} {FROM_ANOTHER_APP}")]
    );
}

#[test]
fn an_answer_that_came_back_to_a_topic_is_not_read_yet() {
    let mut conversation = vec![heard(0, "app", "main", "m1")];
    pass(&mut conversation, "default");
    conversation.push(heard(1, "topic", "reply:default", "a1"));

    assert_eq!(told(Some("budget"), &conversation), [NOT_READ]);
}

#[test]
fn a_job_another_topic_passed_here_says_how_to_run_it() {
    for (topic, place) in [
        (Some("trips"), "req:default:trips:1"),
        (None, "req:trips:default:1"),
    ] {
        let mut conversation = vec![
            heard(0, "app", "main", "m1"),
            heard(1, "topic", place, "r1"),
        ];
        assert_eq!(told(topic, &conversation), [RUN_IT]);
        conversation.push(heard(0, "app", "main", "m2"));
        assert_eq!(told(topic, &conversation), [RUN_IT]);
    }
}
