use std::path::PathBuf;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use dotori_core::conversation::Action;
use dotori_core::message::Attachment;
use dotori_core::message::Content;
use dotori_core::record::RecordStore;

use super::*;
use crate::record::sqlite::SqliteStore;

const JAN_1_2026: u64 = 1_767_225_600;

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("dotori-stretch-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn said(second: u64, text: &str) -> Record {
    Record {
        at: UNIX_EPOCH + Duration::from_secs(second),
        entry: Entry::Acted {
            actions: vec![Action::Say {
                thread: ThreadRef::new(0),
                content: Content::parse(text.to_owned()).expect("words"),
                privately: false,
            }],
            answered: 0,
            trace: None,
            more: false,
        },
        topic: None,
    }
}

fn texts(past: &Past, before: Option<&str>) -> Vec<(String, String)> {
    let mut found = Vec::new();
    past.texts(before, |id, text| {
        found.push((id.to_owned(), text.to_owned()));
        ControlFlow::Continue(())
    })
    .expect("read");
    found
}

fn words(stretch: &Stretch) -> Vec<String> {
    stretch
        .records
        .iter()
        .map(|kept| match &kept.record.entry {
            Entry::Acted { actions, .. } => match &actions[0] {
                Action::Say { content, .. } => content.as_str().to_owned(),
                other => format!("{other:?}"),
            },
            other => format!("{other:?}"),
        })
        .collect()
}

#[tokio::test]
async fn reading_goes_on_over_the_turn_of_a_year_both_ways() {
    let folder = scratch("years");
    SqliteStore::new(folder.clone(), "pc-1")
        .append(
            (0..6)
                .map(|n| said(JAN_1_2026 - 3 + n, &n.to_string()))
                .collect(),
        )
        .await
        .expect("kept");
    let past = Past::open(&folder).expect("opened");

    let all = texts(&past, None);
    let order: Vec<&str> = all.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(order, ["5", "4", "3", "2", "1", "0"]);
    let (first_of_the_year, last_of_the_other) = (&all[2].0, &all[3].0);
    assert_eq!(texts(&past, Some(first_of_the_year)).len(), 3);

    let before = past.before(&all[1].0, 3).expect("read");
    assert_eq!(words(&before), ["1", "2", "3"]);
    assert_eq!(before.more.as_ref(), Some(&all[4].0));
    let after = past.after(last_of_the_other, 50).expect("read");
    assert_eq!(words(&after), ["3", "4", "5"]);
    assert_eq!(after.more, None);
}

#[tokio::test]
async fn topic_recent_returns_only_records_of_that_topic() {
    let folder = scratch("topic-recent");
    let store = SqliteStore::new(folder.clone(), "here");
    let mut t1 = said(JAN_1_2026 + 2, "in topic one");
    t1.topic = Some(String::from("topic-1"));
    let mut t2 = said(JAN_1_2026 + 3, "in topic two");
    t2.topic = Some(String::from("topic-2"));
    let mut t1_later = said(JAN_1_2026 + 4, "later in topic one");
    t1_later.topic = Some(String::from("topic-1"));
    store
        .append(vec![said(JAN_1_2026 + 1, "in default"), t1, t2, t1_later])
        .await
        .expect("appended");

    let past = Past::open(&folder).expect("opened");
    let default_rows = past.topic_recent(None, None, 10).expect("default");
    assert_eq!(default_rows.records.len(), 1);
    assert_eq!(default_rows.records[0].record.topic, None);

    let topic1_rows = past
        .topic_recent(Some("topic-1"), None, 10)
        .expect("topic 1");
    assert_eq!(topic1_rows.records.len(), 2);
    assert_eq!(
        topic1_rows.records[0].record.topic.as_deref(),
        Some("topic-1")
    );
    assert_eq!(
        topic1_rows.records[1].record.topic.as_deref(),
        Some("topic-1")
    );

    let older = past
        .topic_recent(Some("topic-1"), Some(&topic1_rows.records[1].id), 10)
        .expect("older");
    assert_eq!(older.records.len(), 1);
    assert_eq!(older.records[0].id, topic1_rows.records[0].id);
}

#[tokio::test]
async fn only_a_file_sent_from_this_pc_counts_as_sent_from_it() {
    let folder = scratch("sent-from");
    let with = |path: &str, pc: Option<&str>| {
        let mut record = said(JAN_1_2026, "here");
        if let Entry::Acted { actions, .. } = &mut record.entry
            && let Action::Say { content, .. } = &mut actions[0]
        {
            *content = Content::with_attachments(
                format!("see {path}"),
                vec![Attachment {
                    path: path.to_owned(),
                    size: 1,
                    modified_ms: 1,
                    image: None,
                    pc: pc.map(str::to_owned),
                }],
            )
            .expect("content");
        }
        record
    };
    let mut only_named = said(JAN_1_2026, "/a/named.txt");
    only_named.topic = None;
    SqliteStore::new(folder.clone(), "pc-1")
        .append(vec![
            with("/a/그림 1.png", None),
            with("/a/theirs.png", Some("Laptop")),
            only_named,
        ])
        .await
        .expect("kept");
    let past = Past::open(&folder).expect("opened");
    let sent = |device: &str, name: &str, path: &str| {
        past.sent_from(device, name, path, (1, 1)).expect("read")
    };

    assert!(sent("pc-1", "Desk", "/a/그림 1.png"));
    assert!(
        !sent("pc-2", "Laptop", "/a/그림 1.png"),
        "another PC sent it"
    );
    assert!(sent("pc-2", "Laptop", "/a/theirs.png"));
    assert!(!sent("pc-1", "Desk", "/a/theirs.png"));
    assert!(
        !past
            .sent_from("pc-3", "Laptop", "/a/theirs.png", (2, 1))
            .expect("read"),
        "another PC of the same name has another file there"
    );
    assert!(!sent("pc-1", "Desk", "/a/named.txt"), "words are no file");
}
