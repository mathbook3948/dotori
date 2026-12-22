use std::path::PathBuf;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use dotori_core::conversation::Action;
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
        },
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
