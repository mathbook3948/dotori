use std::path::PathBuf;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use dotori_connectors::record::sqlite::SqliteStore;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Audience;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::record::Record;
use dotori_core::record::RecordStore;
use dotori_core::runtime::MOVED;

use super::*;

pub(crate) const START: u64 = 1_767_300_000;

pub(crate) fn scratch() -> PathBuf {
    dotori_testing::place("past")
}

pub(crate) fn heard(minute: u64, channel: &str, text: &str) -> Record {
    Record {
        at: UNIX_EPOCH + Duration::from_secs(START + minute * 60),
        entry: Entry::Heard {
            thread: thread(channel),
            message: Message {
                id: ExternalMessageId::new(format!("{minute}")),
                address: Address {
                    channel: ChannelId::parse(channel).expect("channel"),
                    place: Place::new("main"),
                },
                sender: Sender {
                    id: ExternalUserId::new("owner"),
                    name: String::from("owner"),
                    role: Role::Owner,
                },
                content: Content::parse(text.to_owned()).expect("text"),
                audience: Some(Audience::Owner),
                at: None,
                host: None,
                pc: None,
            },
        },
        topic: None,
    }
}

fn thread(channel: &str) -> ThreadRef {
    ThreadRef::new(channel.bytes().map(u32::from).sum())
}

pub(crate) fn said(minute: u64, channel: &str, texts: &[&str]) -> Record {
    Record {
        at: UNIX_EPOCH + Duration::from_secs(START + minute * 60),
        entry: Entry::Acted {
            actions: texts
                .iter()
                .map(|text| Action::Say {
                    thread: thread(channel),
                    content: Content::parse((*text).to_owned()).expect("words"),
                    privately: false,
                })
                .collect(),
            answered: 0,
            trace: None,
            more: false,
        },
        topic: None,
    }
}

pub(crate) fn keep(folder: &Path, records: Vec<Record>) {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
        .block_on(SqliteStore::new(folder.to_owned(), "pc-1").append(records))
        .expect("kept");
}

fn texts(lines: &[Said]) -> Vec<&str> {
    lines
        .iter()
        .filter_map(|said| text_of(&said.line))
        .collect()
}

fn find(folder: &Path, typed: &str, before: Option<&str>, count: usize) -> Found {
    Past::open(folder)
        .and_then(|mut past| past.find(&Query::of(typed), before, count, &AtomicBool::new(true)))
        .expect("searched")
}

#[test]
fn the_lines_found_are_those_that_hold_every_word_newest_first() {
    let folder = scratch();
    keep(
        &folder,
        vec![
            heard(0, "app", "치과 예약 잡아 줘"),
            said(1, "app", &["예약했어요", "치과는 3시 예약이에요"]),
            heard(2, "slack", "Report 보냈어?"),
            said(3, "slack", &["치과 REPORT 예약"]),
        ],
    );

    let found = find(&folder, "예약 치과", None, 50);

    assert_eq!(
        texts(&found.lines),
        [
            "치과 REPORT 예약",
            "치과는 3시 예약이에요",
            "치과 예약 잡아 줘"
        ],
        "words split over two replies of one turn are not one line"
    );
    assert_eq!(found.next, None);
    assert_eq!(found.lines[1].nth, 1);
    assert_eq!(texts(&find(&folder, "report", None, 50).lines).len(), 2);
}

#[test]
fn a_long_search_comes_in_pages_that_neither_skip_nor_repeat() {
    let folder = scratch();
    keep(
        &folder,
        (0..25)
            .map(|n| heard(n, "app", &format!("산책 {n}")))
            .collect(),
    );

    let mut all = Vec::new();
    let mut next = None;
    loop {
        let page = find(&folder, "산책", next.as_deref(), 10);
        all.extend(texts(&page.lines).into_iter().map(str::to_owned));
        next = page.next;
        if next.is_none() {
            break;
        }
    }

    let expected: Vec<String> = (0..25).rev().map(|n| format!("산책 {n}")).collect();
    assert_eq!(all, expected);
}

#[test]
fn a_search_no_longer_wanted_gives_nothing() {
    let folder = scratch();
    keep(&folder, vec![heard(0, "app", "산책")]);

    let found = Past::open(&folder)
        .and_then(|mut past| past.find(&Query::of("산책"), None, 10, &AtomicBool::new(false)))
        .expect("searched");

    assert_eq!(found, Found::default());
}

#[test]
fn a_record_not_there_yet_holds_nothing() {
    assert_eq!(find(&scratch(), "산책", None, 10), Found::default());
}

#[test]
fn the_conversation_around_a_line_reads_on_both_ways() {
    let folder = scratch();
    keep(
        &folder,
        (0..20)
            .map(|n| heard(n, "app", &format!("말 {n}")))
            .collect(),
    );
    let id = find(&folder, "말 10", None, 1).lines.remove(0).id;
    let mut past = Past::open(&folder).expect("opened");

    let run = past.around(&id, 3).expect("read");
    assert_eq!(
        texts(&run.lines),
        ["말 7", "말 8", "말 9", "말 10", "말 11", "말 12", "말 13"]
    );

    let older = past.before(&run.older.expect("more"), 50).expect("read");
    assert_eq!(texts(&older.lines).len(), 7);
    assert_eq!(texts(&older.lines).last(), Some(&"말 6"));
    assert_eq!(older.older, None);
    let newer = past.after(&run.newer.expect("more"), 50).expect("read");
    assert_eq!(texts(&newer.lines).first(), Some(&"말 14"));
    assert_eq!(newer.newer, None);
}

#[test]
fn an_answer_a_room_never_got_is_found_and_one_that_moved_to_another_pc_is_not() {
    for (detail, found) in [
        ("offline", vec!["산책은 네 시에 가요", "산책 갈까"]),
        (MOVED, vec!["산책 갈까"]),
    ] {
        let folder = scratch();
        let lost = "산책은 네 시에 가요";
        keep(
            &folder,
            vec![
                heard(0, "slack", "산책 갈까"),
                said(1, "slack", &[lost]),
                Record {
                    at: UNIX_EPOCH + Duration::from_secs(START + 62),
                    entry: Entry::DeliveryFailed {
                        thread: thread("slack"),
                        text: lost.to_owned(),
                        detail: String::from(detail),
                    },
                    topic: None,
                },
            ],
        );

        let lines = find(&folder, "산책", None, 10).lines;
        let mut texts = texts(&lines);
        texts.sort_unstable();
        let mut found = found;
        found.sort_unstable();
        assert_eq!(texts, found, "{detail}");
    }
}
