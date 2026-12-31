use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::sub_session::ResultFiles;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;

use super::*;

const REQUEST: &str = "req:default:t1:1";

fn heard(thread: u32, channel: &str, place: &str) -> Entry {
    Entry::Heard {
        thread: ThreadRef::new(thread),
        message: Message {
            id: ExternalMessageId::new("m"),
            address: Address {
                channel: ChannelId::parse(channel).expect("valid"),
                place: Place::new(place),
            },
            sender: Sender {
                id: ExternalUserId::new("u"),
                name: String::from("me"),
                role: Role::Owner,
            },
            content: Content::parse("look into it").expect("words"),
            audience: None,
            at: None,
            host: None,
            pc: None,
        },
    }
}

fn says(thread: u32) -> Action {
    Action::Say {
        thread: ThreadRef::new(thread),
        content: Content::parse("found it").expect("words"),
        privately: false,
    }
}

fn job() -> SubSessionSpec {
    SubSessionSpec {
        id: String::from("j1"),
        title: String::from("Research"),
        brief: String::from("look"),
        folder: None,
        provider: None,
        pc: None,
        job: None,
        session: None,
        topic: Some(String::from("t1")),
        files: Vec::new(),
    }
}

fn acted(actions: Vec<Action>) -> Entry {
    Entry::Acted {
        actions,
        answered: 1,
        trace: None,
        more: false,
    }
}

fn returned() -> Entry {
    Entry::SubSessionReturned {
        spec: job(),
        outcome: SubSessionOutcome::Finished(String::from("result")),
        session: None,
        files: ResultFiles::default(),
        ran: None,
    }
}

fn settled(conversation: &[Entry], mut actions: Vec<Action>) -> Vec<u32> {
    settle(conversation, &mut actions);
    actions
        .iter()
        .filter_map(|action| match action {
            Action::Say { thread, .. } => Some(thread.get()),
            _ => None,
        })
        .collect()
}

#[test]
fn an_answer_after_a_sub_session_goes_to_the_request_and_not_the_channels_own_window() {
    let conversation = [
        heard(0, TOPIC, REQUEST),
        heard(1, APP, "t1"),
        acted(vec![says(1)]),
        heard(0, TOPIC, REQUEST),
        acted(vec![Action::Delegate(job())]),
        returned(),
    ];

    assert_eq!(settled(&conversation, vec![says(1), says(1)]), [0, 0]);
    assert_eq!(settled(&conversation, vec![says(0)]), [0]);
}

#[test]
fn an_answer_to_a_thread_the_channel_never_heard_from_goes_to_the_request() {
    let conversation = [heard(0, TOPIC, "req:t2:t1:2")];

    assert_eq!(settled(&conversation, vec![says(1)]), [0]);
}

#[test]
fn words_beside_a_call_stay_in_the_channel() {
    let look = Action::UseTool(ToolCall {
        id: ToolCallId::new("a"),
        name: String::from("read_page"),
        input: String::from("{}"),
    });
    for beside in [look, Action::Delegate(job())] {
        let conversation = [heard(1, APP, "t1"), heard(0, TOPIC, "req:t2:t1:2")];

        assert_eq!(settled(&conversation, vec![says(1), beside]), [1]);
    }
}

#[test]
fn an_open_request_gets_the_words_that_end_it_when_the_owner_spoke_last() {
    let conversation = [heard(0, TOPIC, REQUEST), heard(1, APP, "t1")];

    assert_eq!(settled(&conversation, vec![says(1)]), [0]);
}

#[test]
fn words_after_a_card_or_another_channels_answer_still_go_to_the_request() {
    for (channel, place) in [(DECISION, "run_shell"), (TOPIC, "reply:t2")] {
        let conversation = [heard(0, TOPIC, REQUEST), heard(1, channel, place)];

        assert_eq!(settled(&conversation, vec![says(1)]), [0], "{channel}");
    }
}

#[test]
fn a_request_is_never_answered_in_a_private_room_that_reaches_no_one() {
    let mut actions = vec![Action::Say {
        thread: ThreadRef::new(0),
        content: Content::parse("found it").expect("words"),
        privately: true,
    }];

    settle(&[heard(0, TOPIC, REQUEST)], &mut actions);

    assert_eq!(actions, [says(0)]);
}

#[test]
fn the_owner_is_answered_where_they_spoke() {
    let asked_here = [heard(0, TOPIC, REQUEST), acted(vec![says(0)])]
        .into_iter()
        .chain([heard(1, APP, "t1")])
        .collect::<Vec<_>>();
    assert_eq!(settled(&asked_here, vec![says(1)]), [1]);

    let while_a_job_runs = [
        heard(0, TOPIC, REQUEST),
        acted(vec![Action::Delegate(job())]),
        heard(1, APP, "t1"),
    ];
    assert_eq!(settled(&while_a_job_runs, vec![says(1)]), [1]);

    let messenger = [heard(1, "slack", "D1"), heard(0, TOPIC, REQUEST)];
    assert_eq!(settled(&messenger, vec![says(1)]), [1]);
}

#[test]
fn words_that_would_end_a_request_unanswered_answer_it_even_after_the_owner_spoke() {
    let conversation = [
        heard(0, TOPIC, REQUEST),
        heard(1, APP, "t1"),
        acted(vec![says(0), Action::Delegate(job())]),
        returned(),
    ];

    assert_eq!(settled(&conversation, vec![says(1)]), [0]);
    assert_eq!(settled(&conversation, vec![says(0), says(1)]), [0, 1]);
}

#[test]
fn the_rest_of_an_answer_goes_where_its_first_part_went() {
    let goes_on = |thread| Entry::Acted {
        actions: vec![says(thread)],
        answered: 1,
        trace: None,
        more: true,
    };
    let mut conversation = vec![heard(0, TOPIC, REQUEST), heard(1, APP, "t1")];
    assert_eq!(settled(&conversation, vec![says(1)]), [0]);

    conversation.push(goes_on(0));
    assert_eq!(settled(&conversation, vec![says(1)]), [0]);
    conversation.push(goes_on(0));
    assert_eq!(settled(&conversation, vec![says(1)]), [0]);
}
