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
use dotori_core::tool::Running;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolOutput;

use super::*;
use crate::confirm::waiting;

const PLACE: &str = "req:default:t1:1";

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
                name: String::from("소라"),
                role: Role::Owner,
            },
            content: Content::parse("배포해 줘").expect("words"),
            audience: None,
            at: None,
            host: None,
            pc: None,
        },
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

fn says(thread: u32) -> Action {
    Action::Say {
        thread: ThreadRef::new(thread),
        content: Content::parse("했어요").expect("words"),
        privately: false,
    }
}

fn calls(id: &str, tool: &str) -> Action {
    Action::UseTool(ToolCall {
        id: ToolCallId::new(id),
        name: tool.to_owned(),
        input: String::from("{}"),
    })
}

fn returned(id: &str, output: ToolOutput) -> Entry {
    Entry::ToolReturned {
        call: ToolCallId::new(id),
        result: Ok(output),
    }
}

fn at(entries: &[Entry]) -> Vec<usize> {
    ends(&entries.iter().collect::<Vec<_>>())
        .into_iter()
        .map(|(n, _)| n)
        .collect()
}

#[test]
fn a_request_that_ends_without_a_word_is_told_once() {
    let request = heard(0, TOPIC, PLACE);
    let silent = [
        request.clone(),
        acted(vec![calls("a", "run_shell")]),
        returned("a", ToolOutput::from("done")),
        acted(vec![]),
        heard(1, "app", "main"),
        acted(vec![says(1)]),
    ];
    assert_eq!(at(&silent), [3]);
    assert_eq!(at(&[request.clone(), acted(vec![says(0)])]), [0; 0]);
    assert_eq!(at(&[request, acted(vec![says(1)])]), [1]);
    let elsewhere = [heard(0, TOPIC, "req:t2:t1:1"), acted(vec![])];
    assert_eq!(at(&elsewhere), [0; 0]);
}

#[test]
fn a_request_that_waits_for_a_card_has_not_ended() {
    let mut entries = vec![
        heard(0, TOPIC, PLACE),
        acted(vec![calls("a", "run_shell")]),
        returned("a", waiting()),
        heard(1, "app", "main"),
        acted(vec![says(1)]),
    ];
    assert_eq!(at(&entries), [0; 0]);

    entries.extend([heard(2, DECISION, "run_shell"), acted(vec![])]);
    assert_eq!(at(&entries), [6]);

    let form = [
        heard(0, TOPIC, PLACE),
        acted(vec![calls("a", ASKS_THE_OWNER[0])]),
        returned("a", ToolOutput::from("shown")),
        acted(vec![]),
    ];
    assert_eq!(at(&form), [0; 0]);
}

#[test]
fn a_request_whose_command_still_runs_ends_only_after_the_command_did() {
    let still_runs = ToolOutput {
        running: Some(Running {
            id: String::from("c1"),
            pc: None,
        }),
        ..ToolOutput::from("still runs")
    };
    let mut entries = vec![
        heard(0, TOPIC, PLACE),
        acted(vec![calls("a", "run_shell")]),
        returned("a", still_runs),
        acted(vec![]),
    ];
    assert_eq!(at(&entries), [0; 0]);

    entries.extend([returned("a", ToolOutput::from("done")), acted(vec![])]);
    assert_eq!(at(&entries), [5]);
}

#[test]
fn words_beside_a_job_handed_off_are_not_its_answer() {
    let job = SubSessionSpec {
        id: String::from("j1"),
        title: String::from("조사"),
        brief: String::from("찾아봐"),
        folder: None,
        provider: None,
        pc: None,
        job: None,
        session: None,
        topic: None,
        files: Vec::new(),
    };
    let entries = [
        heard(0, TOPIC, PLACE),
        acted(vec![says(0), Action::Delegate(job.clone())]),
        Entry::SubSessionReturned {
            spec: job,
            outcome: SubSessionOutcome::Finished(String::from("결과")),
            session: None,
            files: ResultFiles::default(),
            ran: None,
        },
        acted(vec![]),
    ];
    assert_eq!(at(&entries), [3]);
    assert_eq!(at(&entries[..2]), [0; 0]);
}

#[test]
fn a_reply_that_is_not_the_turns_last_ends_nothing() {
    let reminded = [
        heard(0, TOPIC, PLACE),
        acted(vec![]),
        Entry::Unsent {
            text: String::from("했어요"),
        },
        acted(vec![says(0)]),
    ];
    assert_eq!(at(&reminded), [0; 0]);

    let undelivered = [
        heard(0, TOPIC, PLACE),
        acted(vec![says(0), calls("a", "run_shell")]),
        Entry::DeliveryFailed {
            thread: ThreadRef::new(0),
            text: String::from("했어요"),
            detail: String::from("held back"),
        },
        acted(vec![]),
    ];
    assert_eq!(at(&undelivered), [3]);
}

#[test]
fn the_line_waits_until_the_channel_stops_working() {
    let silent = SilentEnds::default();
    let topic = Some("t1");
    let conversation = [heard(0, TOPIC, PLACE)];
    let busy = BTreeMap::from([(Some(String::from("t1")), true)]);

    silent.acted(topic, &conversation, &[]);
    assert_eq!(silent.over(&busy).len(), 0);
    let shown = silent.over(&BTreeMap::new());
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].address.place.as_str(), PLACE);
    assert_eq!(shown[0].topic.as_deref(), topic);
    assert_eq!(silent.over(&BTreeMap::new()).len(), 0);

    silent.acted(topic, &conversation, &[]);
    silent.called(topic, &[heard(0, TOPIC, PLACE), acted(vec![])]);
    assert_eq!(silent.over(&BTreeMap::new()).len(), 0);
}

#[test]
fn a_reply_with_more_to_come_ends_nothing() {
    let mut entries = vec![
        heard(0, TOPIC, PLACE),
        Entry::Acted {
            actions: vec![says(1)],
            answered: 1,
            trace: None,
            more: true,
        },
    ];
    assert!(at(&entries).is_empty());

    entries.push(acted(Vec::new()));
    assert_eq!(at(&entries), [2]);
}
