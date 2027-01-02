use std::time::Duration;

use dotori_core::conversation::AskedCard;
use dotori_core::conversation::CardStep;
use dotori_core::conversation::MessageRef;
use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::llm::Failure;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::OwnerSaid;
use dotori_core::message::Place;
use dotori_core::message::Sender;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolOutput;

use super::*;
use crate::record::samples::every_entry;
use crate::record::samples::record;
use crate::record::samples::shown;

fn scratch() -> PathBuf {
    let dir = dotori_testing::place("sqlite");
    dir.join("nested").join("record")
}

fn failed_at(ms: u64, detail: &str) -> Record {
    Record {
        at: UNIX_EPOCH + Duration::from_millis(ms),
        entry: Entry::ModelFailed {
            failure: Failure::Other,
            detail: detail.to_owned(),
        },
        topic: None,
    }
}

fn details(records: &[Record]) -> Vec<String> {
    records
        .iter()
        .map(|record| match &record.entry {
            Entry::ModelFailed { detail, .. } => detail.clone(),
            other => format!("{other:?}"),
        })
        .collect()
}

fn ids(folder: &Path, year: i64) -> Vec<Uuid> {
    let connection = Connection::open(folder.join(format!("{year}.sqlite3"))).expect("opened");
    let mut query = connection
        .prepare("SELECT id FROM records ORDER BY id")
        .expect("prepared");
    query
        .query_map([], |row| row.get::<_, String>(0))
        .expect("queried")
        .map(|id| Uuid::parse_str(&id.expect("read")).expect("uuid"))
        .collect()
}

const DEC_31_2025: u64 = 1_767_225_599_000;
const JAN_1_2026: u64 = 1_767_225_600_000;

#[tokio::test]
async fn every_entry_survives_a_round_trip_and_a_reopen() {
    let folder = scratch();
    let store = SqliteStore::new(folder.clone(), "pc-1");
    let records: Vec<Record> = every_entry().into_iter().map(record).collect();

    store.append(records[..3].to_vec()).await.expect("appended");
    store.append(records[3..].to_vec()).await.expect("appended");
    store.append(Vec::new()).await.expect("nothing appended");

    assert_eq!(shown(&store.load().await.expect("loaded")), shown(&records));
    let reopened = SqliteStore::new(folder, "pc-1");
    assert_eq!(
        shown(&reopened.load().await.expect("loaded")),
        shown(&records)
    );
}

#[tokio::test]
async fn a_missing_folder_is_an_empty_record() {
    let store = SqliteStore::new(scratch(), "pc-1");

    assert!(store.is_empty().await.expect("checked"));
    assert!(store.load().await.expect("loaded").is_empty());
}

#[tokio::test]
async fn a_record_keeps_its_number_its_pc_and_columns_for_search() {
    let folder = scratch();
    let store = SqliteStore::new(folder.clone(), "pc-1");
    let heard = Entry::Heard {
        thread: ThreadRef::new(1),
        message: Message {
            id: ExternalMessageId::new("m"),
            address: Address {
                channel: ChannelId::parse("slack").expect("valid"),
                place: Place::new("C1"),
            },
            sender: Sender {
                id: ExternalUserId::new("U2"),
                name: String::from("민지"),
                role: Role::Other,
            },
            content: Content::parse("내일 회의는 3시").expect("non-empty"),
            audience: None,
            at: None,
            host: None,
            pc: Some(String::from("회사 PC")),
        },
    };
    store.append(vec![record(heard)]).await.expect("appended");

    let connection = Connection::open(folder.join("2023.sqlite3")).expect("opened");
    let row: (
        String,
        String,
        i64,
        String,
        String,
        String,
        String,
        String,
        String,
    ) = connection
        .query_row(
            "SELECT id, device, at_ms, kind, channel, place, sender_name, role, text FROM records",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                ))
            },
        )
        .expect("one row");
    let id = Uuid::parse_str(&row.0).expect("uuid");
    assert_eq!(id.get_version_num(), 7);
    let (secs, nanos) = id.get_timestamp().expect("timed").to_unix();
    assert_eq!(
        secs * 1000 + u64::from(nanos) / 1_000_000,
        1_700_000_000_123
    );
    assert_eq!(
        (row.1, row.2, row.3, row.4, row.5, row.6, row.7, row.8),
        (
            String::from("pc-1"),
            1_700_000_000_123,
            String::from("heard"),
            String::from("slack"),
            String::from("C1"),
            String::from("민지"),
            String::from("other"),
            String::from("내일 회의는 3시"),
        )
    );
    let pc: String = connection
        .query_row(
            "SELECT json_extract(line, '$.entry.message.pc') FROM records",
            [],
            |row| row.get(0),
        )
        .expect("the PC, where memory reads it");
    assert_eq!(pc, "회사 PC");
}

#[tokio::test]
async fn records_go_to_the_file_of_their_year_and_a_batch_stays_whole() {
    let folder = scratch();
    let store = SqliteStore::new(folder.clone(), "pc-1");

    store
        .append(vec![
            failed_at(DEC_31_2025, "last of 2025"),
            failed_at(JAN_1_2026, "straddling"),
        ])
        .await
        .expect("appended");
    store
        .append(vec![failed_at(JAN_1_2026 + 1, "first of 2026")])
        .await
        .expect("appended");

    assert_eq!(ids(&folder, 2025).len(), 2);
    assert_eq!(ids(&folder, 2026).len(), 1);
    let loaded = SqliteStore::new(folder, "pc-1")
        .load()
        .await
        .expect("loaded");
    assert_eq!(
        details(&loaded),
        vec!["last of 2025", "straddling", "first of 2026"]
    );
}

#[tokio::test]
async fn numbers_keep_growing_when_the_clock_goes_back_and_after_a_reopen() {
    let folder = scratch();
    let store = SqliteStore::new(folder.clone(), "pc-1");
    store
        .append(vec![failed_at(JAN_1_2026 + 5000, "later")])
        .await
        .expect("appended");
    store
        .append(vec![failed_at(JAN_1_2026, "clock went back")])
        .await
        .expect("appended");
    SqliteStore::new(folder.clone(), "pc-1")
        .append(vec![failed_at(JAN_1_2026, "after a restart")])
        .await
        .expect("appended");

    let loaded = SqliteStore::new(folder.clone(), "pc-1")
        .load()
        .await
        .expect("loaded");
    assert_eq!(
        details(&loaded),
        vec!["later", "clock went back", "after a restart"]
    );
    assert_eq!(ids(&folder, 2026).len(), 3);
}

#[tokio::test]
async fn the_record_refuses_edits_and_removals() {
    let folder = scratch();
    let store = SqliteStore::new(folder.clone(), "pc-1");
    store
        .append(vec![failed_at(JAN_1_2026, "one")])
        .await
        .expect("appended");

    let connection = Connection::open(folder.join("2026.sqlite3")).expect("opened");
    assert!(
        connection
            .execute("UPDATE records SET text = 'x'", [])
            .is_err()
    );
    assert!(connection.execute("DELETE FROM records", []).is_err());
    assert_eq!(store.load().await.expect("loaded").len(), 1);
}

#[tokio::test]
async fn a_file_a_newer_dotori_wrote_is_refused() {
    let folder = scratch();
    let store = SqliteStore::new(folder.clone(), "pc-1");
    store
        .append(vec![failed_at(JAN_1_2026, "one")])
        .await
        .expect("appended");
    assert!(!store.is_empty().await.expect("checked"));
    Connection::open(folder.join("2026.sqlite3"))
        .expect("opened")
        .pragma_update(None, "user_version", 99)
        .expect("set");

    let error = SqliteStore::new(folder, "pc-1")
        .load()
        .await
        .expect_err("another format");
    assert!(error.detail.contains("format 99"), "{}", error.detail);
}

#[test]
fn the_year_of_a_moment_is_its_utc_year() {
    let at = |ms: u64| UNIX_EPOCH + Duration::from_millis(ms);
    assert_eq!(year_of(at(0)), 1970);
    assert_eq!(year_of(at(DEC_31_2025)), 2025);
    assert_eq!(year_of(at(JAN_1_2026)), 2026);
    assert_eq!(year_of(at(951_782_400_000)), 2000);
    assert_eq!(year_of(UNIX_EPOCH - Duration::from_secs(1)), 1969);
}

#[tokio::test]
async fn a_year_file_without_records_still_counts_as_empty() {
    let folder = scratch();
    std::fs::create_dir_all(&folder).expect("made");
    Connection::open(folder.join("2026.sqlite3"))
        .expect("made")
        .execute_batch(&format!(
            "{SCHEMA} PRAGMA user_version = {};",
            1 + UPGRADES.len()
        ))
        .expect("schema");
    let store = SqliteStore::new(folder, "pc-1");

    assert!(store.is_empty().await.expect("checked"));
    store
        .append(vec![failed_at(JAN_1_2026, "one")])
        .await
        .expect("appended");
    assert!(!store.is_empty().await.expect("checked"));
}

#[tokio::test]
async fn records_copied_from_another_pc_keep_their_numbers_and_count_once() {
    let here_folder = scratch();
    let there_folder = scratch();
    let here = SqliteStore::new(here_folder.clone(), "here");
    let there = SqliteStore::new(there_folder, "there");
    there
        .append(vec![
            failed_at(DEC_31_2025, "a"),
            failed_at(DEC_31_2025 + 1, "b"),
        ])
        .await
        .expect("appended there");
    here.append(vec![failed_at(DEC_31_2025 + 5, "c")])
        .await
        .expect("appended here");

    let marks = there.marks().await.expect("marks");
    let sent = there.after("there", "", 100, 1 << 20).await.expect("after");
    assert_eq!(sent.len(), 2);
    assert_eq!(here.copy_in(sent.clone()).await.expect("copied"), 2);
    assert_eq!(here.copy_in(sent.clone()).await.expect("copied again"), 0);

    let loaded = here.load().await.expect("loaded");
    assert_eq!(details(&loaded), ["a", "b", "c"]);
    let here_marks = here.marks().await.expect("marks");
    assert_eq!(here_marks["there"], marks["there"]);
    assert!(here_marks.contains_key("here"));
    assert!(
        there
            .after("there", &marks["there"], 100, 1 << 20)
            .await
            .expect("after")
            .is_empty()
    );
    let one = there.after("there", "", 100, 1).await.expect("after");
    assert_eq!(
        one.len(),
        1,
        "the first record goes even when it is longer than asked"
    );
    let arrived: Vec<String> = {
        let connection = Connection::open(here_folder.join("2025.sqlite3")).expect("opened");
        let mut query = connection
            .prepare("SELECT id FROM arrived ORDER BY seq")
            .expect("prepared");
        query
            .query_map([], |row| row.get(0))
            .expect("queried")
            .map(|id| id.expect("read"))
            .collect()
    };
    assert_eq!(arrived.len(), 3);
    assert_eq!(arrived[1..], [sent[0].id.clone(), sent[1].id.clone()]);
}

#[tokio::test]
async fn a_copy_with_a_wrong_number_is_refused_whole() {
    let store = SqliteStore::new(scratch(), "here");
    let odd = Copied {
        id: String::from("not-a-number"),
        device: String::from("there"),
        line: String::from("{}"),
    };
    assert!(store.copy_in(vec![odd]).await.is_err());
    assert!(store.is_empty().await.expect("checked"));
}

#[tokio::test]
async fn a_line_a_newer_dotori_wrote_is_kept_and_passed_on_but_left_unread() {
    let here_folder = scratch();
    let here = SqliteStore::new(here_folder.clone(), "here");
    let there = SqliteStore::new(scratch(), "there");
    there
        .append(vec![failed_at(DEC_31_2025, "a")])
        .await
        .expect("appended there");
    let mut sent = there.after("there", "", 100, 1 << 20).await.expect("after");
    let newer = Copied {
        id: Uuid::now_v7().to_string(),
        device: String::from("there"),
        line: format!(
            r#"{{"at_ms":{},"entry":{{"kind":"from_a_later_dotori","detail":"b"}}}}"#,
            DEC_31_2025 + 1
        ),
    };
    sent.push(newer.clone());

    assert_eq!(here.copy_in(sent).await.expect("copied"), 2);

    assert_eq!(details(&here.load().await.expect("loaded")), ["a"]);
    let passed: Vec<String> = here
        .after("there", "", 100, 1 << 20)
        .await
        .expect("after")
        .into_iter()
        .map(|copied| copied.line)
        .collect();
    assert_eq!(passed.last(), Some(&newer.line));
    let year = here_folder.join(format!("{}.sqlite3", year_of(SystemTime::now())));
    let columns = |id: &str| -> (String, Option<String>) {
        Connection::open(&year)
            .expect("opened")
            .query_row(
                "SELECT kind, text FROM records WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("kept")
    };
    assert_eq!(columns(&newer.id), (String::from("unread"), None));
}

#[tokio::test]
async fn a_line_kept_unread_gets_its_columns_once_a_dotori_reads_it() {
    let folder = scratch();
    let store = SqliteStore::new(folder.clone(), "here");
    store
        .append(vec![failed_at(DEC_31_2025, "a")])
        .await
        .expect("appended");
    let id = Uuid::now_v7().to_string();
    let read = serde_json::to_string(&Line::of(&Record {
        at: UNIX_EPOCH + Duration::from_millis(DEC_31_2025 + 1),
        entry: Entry::Unsent {
            text: String::from("b"),
        },
        topic: None,
    }))
    .expect("written");
    let year = Connection::open(folder.join("2025.sqlite3")).expect("opened");
    year.execute(
        "INSERT INTO records (id, device, at_ms, kind, line) VALUES (?1, 'there', 0, 'unread', ?2)",
        params![id, read],
    )
    .expect("kept unread by an older dotori");

    assert_eq!(store.load().await.expect("loaded").len(), 2);

    let (kind, at_ms): (String, i64) = year
        .query_row(
            "SELECT kind, at_ms FROM records WHERE id = ?1",
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("kept");
    assert_eq!(kind, "unsent");
    assert_eq!(at_ms, i64::try_from(DEC_31_2025 + 1).expect("fits"));
    assert!(
        year.execute("UPDATE records SET kind = 'unread' WHERE id = ?1", [&id])
            .is_err(),
        "a row that was read never changes again"
    );
}

#[tokio::test]
async fn a_line_without_even_a_time_is_kept_and_does_not_stop_the_copy() {
    let store = SqliteStore::new(scratch(), "here");
    let odd = Copied {
        id: Uuid::now_v7().to_string(),
        device: String::from("there"),
        line: String::from("{}"),
    };

    assert_eq!(store.copy_in(vec![odd]).await.expect("copied"), 1);

    assert!(store.load().await.expect("loaded").is_empty());
}

#[tokio::test]
async fn a_forgotten_record_leaves_only_its_number_and_never_comes_back() {
    let here_folder = scratch();
    let there_folder = scratch();
    let here = SqliteStore::new(here_folder.clone(), "here");
    let there = SqliteStore::new(there_folder, "there");
    there
        .append(vec![
            failed_at(JAN_1_2026, "keep"),
            failed_at(JAN_1_2026 + 1, "card number 1234"),
        ])
        .await
        .expect("appended there");
    let sent = there.after("there", "", 100, 1 << 20).await.expect("after");
    here.copy_in(sent.clone()).await.expect("copied");
    let secret = sent[1].id.clone();

    let forgotten = here
        .forget(vec![secret.clone()], Vec::new())
        .await
        .expect("forgot")
        .list;
    assert_eq!(
        forgotten,
        [Forgotten {
            id: secret.clone(),
            device: String::from("there")
        }]
    );
    assert_eq!(details(&here.load().await.expect("loaded")), ["keep"]);
    assert_eq!(here.copy_in(sent.clone()).await.expect("copied again"), 0);
    assert_eq!(details(&here.load().await.expect("loaded")), ["keep"]);
    assert_eq!(
        here.marks().await.expect("marks")["there"],
        secret,
        "a forgotten number still counts as had, so it is not sent again"
    );
    let connection = Connection::open(here_folder.join("2026.sqlite3")).expect("opened");
    assert!(
        connection.execute("DELETE FROM records", []).is_err(),
        "what was not forgotten still cannot be removed"
    );
    assert!(connection.execute("DELETE FROM forgotten", []).is_err());
    let lines: String = connection
        .query_row("SELECT group_concat(line) FROM records", [], |row| {
            row.get(0)
        })
        .expect("read");
    assert!(!lines.contains("1234"));

    assert!(
        here.forget(vec![String::from("not-a-record")], Vec::new())
            .await
            .is_err()
    );
    assert_eq!(
        here.forget(vec![secret.clone()], Vec::new())
            .await
            .map(|f| f.list.len())
            .ok(),
        None
    );
}

#[tokio::test]
async fn forgetting_returns_the_entries_it_removed() {
    let store = SqliteStore::new(scratch(), "here");
    store
        .append(vec![
            failed_at(JAN_1_2026, "keep"),
            failed_at(JAN_1_2026 + 1, "card number 1234"),
        ])
        .await
        .expect("appended");
    let sent = store.after("here", "", 100, 1 << 20).await.expect("after");

    let forgot = store
        .forget(vec![sent[1].id.clone()], Vec::new())
        .await
        .expect("forgot");

    assert_eq!(
        forgot.entries,
        [Entry::ModelFailed {
            failure: Failure::Other,
            detail: String::from("card number 1234")
        }]
    );
}

fn summarized_at(ms: u64, text: &str) -> Record {
    Record {
        at: UNIX_EPOCH + Duration::from_millis(ms),
        entry: Entry::Summarized {
            kept: MessageRef {
                channel: ChannelId::parse("app").expect("valid"),
                id: ExternalMessageId::new("m1"),
            },
            text: text.to_owned(),
        },
        topic: None,
    }
}

#[tokio::test]
async fn forgetting_a_record_forgets_every_summary_made_after_it_even_in_a_later_year() {
    let there = SqliteStore::new(scratch(), "there");
    let here = SqliteStore::new(scratch(), "here");
    there
        .append(vec![
            summarized_at(DEC_31_2025 - 2_000, "before the secret"),
            failed_at(DEC_31_2025 - 1_000, "card number 1234"),
            summarized_at(DEC_31_2025, "mentions card number 1234"),
            summarized_at(JAN_1_2026, "still mentions card number 1234"),
            failed_at(JAN_1_2026 + 1, "later"),
        ])
        .await
        .expect("appended");
    let sent = there.after("there", "", 100, 1 << 20).await.expect("after");
    here.copy_in(sent.clone()).await.expect("copied");

    let forgot = here
        .forget(vec![sent[1].id.clone()], Vec::new())
        .await
        .expect("forgot");

    let ids: Vec<&str> = forgot.list.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            sent[1].id.as_str(),
            sent[2].id.as_str(),
            sent[3].id.as_str()
        ]
    );
    assert_eq!(
        forgot.entries,
        [
            Entry::ModelFailed {
                failure: Failure::Other,
                detail: String::from("card number 1234")
            },
            summarized_at(0, "mentions card number 1234").entry,
            summarized_at(0, "still mentions card number 1234").entry,
        ]
    );
    let left: Vec<Entry> = here
        .load()
        .await
        .expect("loaded")
        .into_iter()
        .map(|record| record.entry)
        .collect();
    assert_eq!(
        left,
        [
            summarized_at(0, "before the secret").entry,
            Entry::ModelFailed {
                failure: Failure::Other,
                detail: String::from("later")
            },
        ]
    );
}

#[tokio::test]
async fn a_summary_forgotten_here_is_forgotten_on_another_pc_from_the_list() {
    let there = SqliteStore::new(scratch(), "there");
    let here = SqliteStore::new(scratch(), "here");
    there
        .append(vec![
            failed_at(JAN_1_2026, "secret"),
            summarized_at(JAN_1_2026 + 1, "mentions the secret"),
        ])
        .await
        .expect("appended");
    let sent = there.after("there", "", 100, 1 << 20).await.expect("after");
    here.copy_in(sent.clone()).await.expect("copied");
    let list = there
        .forget(vec![sent[0].id.clone()], Vec::new())
        .await
        .expect("forgot")
        .list;

    assert_eq!(here.take_forgotten(list).await.expect("taken").taken, 2);
    assert!(here.load().await.expect("loaded").is_empty());
}

#[tokio::test]
async fn a_summary_the_forgetting_pc_never_had_is_forgotten_where_it_was_made() {
    let there = SqliteStore::new(scratch(), "there");
    let here = SqliteStore::new(scratch(), "here");
    here.append(vec![summarized_at(
        JAN_1_2026 - 1,
        "made before the secret",
    )])
    .await
    .expect("appended");
    there
        .append(vec![failed_at(JAN_1_2026, "secret")])
        .await
        .expect("appended");
    let sent = there.after("there", "", 100, 1 << 20).await.expect("after");
    here.copy_in(sent.clone()).await.expect("copied");
    here.append(vec![summarized_at(JAN_1_2026 + 1, "mentions the secret")])
        .await
        .expect("appended");
    let list = there
        .forget(vec![sent[0].id.clone()], Vec::new())
        .await
        .expect("forgot")
        .list;

    let taken = here.take_forgotten(list.clone()).await.expect("taken");

    assert_eq!(taken.taken, 2);
    assert_eq!(taken.summaries.len(), 1);
    let left = here.load().await.expect("loaded");
    assert!(matches!(
        left.as_slice(),
        [Record { entry: Entry::Summarized { text, .. }, .. }] if text == "made before the secret"
    ));
    assert_eq!(
        here.take_forgotten(list).await.expect("again"),
        Taken {
            taken: 0,
            summaries: Vec::new(),
        }
    );
}

#[tokio::test]
async fn a_summary_is_kept_with_no_text_for_search() {
    let folder = scratch();
    let store = SqliteStore::new(folder.clone(), "here");
    store
        .append(vec![summarized_at(JAN_1_2026, "what was said")])
        .await
        .expect("appended");

    let connection = Connection::open(folder.join("2026.sqlite3")).expect("opened");
    let (kind, text): (String, Option<String>) = connection
        .query_row("SELECT kind, text FROM records", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .expect("read");

    assert_eq!(kind, "summarized");
    assert_eq!(text, None);
}

#[tokio::test]
async fn what_another_pc_forgot_is_taken_whether_or_not_the_record_came_yet() {
    let there_folder = scratch();
    let early = SqliteStore::new(scratch(), "early");
    let late = SqliteStore::new(scratch(), "late");
    let there = SqliteStore::new(there_folder, "there");
    there
        .append(vec![failed_at(JAN_1_2026, "secret")])
        .await
        .expect("appended");
    let sent = there.after("there", "", 100, 1 << 20).await.expect("after");
    early.copy_in(sent.clone()).await.expect("copied");
    let forgotten = there
        .forget(vec![sent[0].id.clone()], Vec::new())
        .await
        .expect("forgot")
        .list;

    assert_eq!(
        early
            .take_forgotten(forgotten.clone())
            .await
            .expect("taken")
            .taken,
        1
    );
    assert_eq!(
        early
            .take_forgotten(forgotten.clone())
            .await
            .expect("again")
            .taken,
        0
    );
    assert!(early.load().await.expect("loaded").is_empty());

    assert_eq!(
        late.take_forgotten(forgotten.clone())
            .await
            .expect("taken")
            .taken,
        1
    );
    assert_eq!(late.copy_in(sent).await.expect("copied"), 0);
    assert!(late.load().await.expect("loaded").is_empty());
    assert_eq!(late.forgotten().await.expect("listed"), forgotten);
}

#[tokio::test]
async fn a_forget_for_a_record_not_here_yet_never_moves_how_far_this_pc_holds() {
    let there = SqliteStore::new(scratch(), "there");
    let late = SqliteStore::new(scratch(), "late");
    there
        .append(vec![
            failed_at(JAN_1_2026, "first"),
            failed_at(JAN_1_2026 + 1, "second"),
        ])
        .await
        .expect("appended");
    let sent = there.after("there", "", 100, 1 << 20).await.expect("after");
    let forgotten = there
        .forget(vec![sent[1].id.clone()], Vec::new())
        .await
        .expect("forgot")
        .list;

    late.take_forgotten(forgotten).await.expect("taken");
    assert!(
        !late.marks().await.expect("marks").contains_key("there"),
        "a record never held does not count as held"
    );
    late.copy_in(sent.clone()).await.expect("copied");

    assert_eq!(details(&late.load().await.expect("loaded")), ["first"]);
    assert_eq!(
        late.marks().await.expect("marks")["there"],
        sent[1].id,
        "once its copy was refused it counts"
    );
}

#[tokio::test]
async fn a_copy_is_refused_wherever_its_forget_was_filed() {
    let there = SqliteStore::new(scratch(), "there");
    let late = SqliteStore::new(scratch(), "late");
    there
        .append(vec![failed_at(DEC_31_2025, "end of year")])
        .await
        .expect("appended");
    let mut sent = there.after("there", "", 100, 1 << 20).await.expect("after");
    let next_year = Uuid::new_v7(uuid::Timestamp::from_unix(
        uuid::NoContext,
        JAN_1_2026 / 1000 + 5,
        0,
    ))
    .to_string();
    sent[0].id.clone_from(&next_year);

    late.take_forgotten(vec![Forgotten {
        id: next_year,
        device: String::from("there"),
    }])
    .await
    .expect("taken");

    assert_eq!(late.copy_in(sent).await.expect("copied"), 0);
    assert!(late.load().await.expect("loaded").is_empty());
}

#[tokio::test]
async fn what_carries_a_forgotten_number_goes_with_it_and_a_wrong_maker_is_refused() {
    let folder = scratch();
    let store = SqliteStore::new(folder.clone(), "here");
    store
        .append(vec![failed_at(JAN_1_2026, "card 1234")])
        .await
        .expect("appended");
    let id = store.after("here", "", 10, 1 << 20).await.expect("after")[0]
        .id
        .clone();
    store
        .append(vec![
            Record {
                at: UNIX_EPOCH + Duration::from_millis(JAN_1_2026 + 1),
                entry: Entry::ToolReturned {
                    call: dotori_core::tool::ToolCallId::new("search"),
                    result: Ok(ToolOutput::from(format!("[record {id}] card 1234"))),
                },
                topic: None,
            },
            failed_at(JAN_1_2026 + 2, &format!("I said {id} once")),
        ])
        .await
        .expect("appended");

    let carrying = store.carrying(vec![id.clone()]).await.expect("found");
    assert_eq!(
        carrying.len(),
        1,
        "only results carry a number, not what was said"
    );
    let forgotten = store
        .forget(vec![id.clone()], vec![carrying[0].id.clone()])
        .await
        .expect("forgot");

    assert_eq!(forgotten.list.len(), 2);
    assert_eq!(
        details(&store.load().await.expect("loaded")),
        [format!("I said {id} once")]
    );

    let other = SqliteStore::new(scratch(), "other");
    other
        .append(vec![failed_at(JAN_1_2026, "mine")])
        .await
        .expect("appended");
    let mine = other.after("other", "", 10, 1 << 20).await.expect("after")[0]
        .id
        .clone();
    let forged = other
        .take_forgotten(vec![Forgotten {
            id: mine,
            device: String::from("someone else"),
        }])
        .await
        .expect("taken")
        .taken;
    assert_eq!(forged, 0);
    assert_eq!(details(&other.load().await.expect("loaded")), ["mine"]);
}

#[tokio::test]
async fn loaded_records_say_which_this_pc_made() {
    let here = SqliteStore::new(scratch(), "here");
    let there = SqliteStore::new(scratch(), "there");
    there
        .append(vec![failed_at(JAN_1_2026, "theirs")])
        .await
        .expect("appended");
    here.copy_in(there.after("there", "", 10, 1 << 20).await.expect("after"))
        .await
        .expect("copied");
    here.append(vec![failed_at(JAN_1_2026 + 1, "mine")])
        .await
        .expect("appended");

    let marked: Vec<bool> = here
        .load_marked()
        .await
        .expect("loaded")
        .into_iter()
        .map(|marked| marked.here)
        .collect();

    assert_eq!(marked, [false, true]);
}

fn said_on(channel: &str, id: &str) -> Record {
    record(Entry::Heard {
        thread: ThreadRef::new(1),
        message: Message {
            id: ExternalMessageId::new(id),
            address: Address {
                channel: ChannelId::parse(channel).expect("valid"),
                place: Place::new("main"),
            },
            sender: Sender {
                id: ExternalUserId::new("owner"),
                name: String::from("소라"),
                role: Role::Owner,
            },
            content: Content::parse("커피는 아이스").expect("non-empty"),
            audience: None,
            at: None,
            host: None,
            pc: None,
        },
    })
}

#[tokio::test]
async fn a_heard_message_is_found_by_its_channel_and_id() {
    let store = SqliteStore::new(scratch(), "pc-1");
    assert_eq!(store.heard("app", "m2").await.expect("looked"), None);
    store
        .append(vec![
            said_on("app", "m1"),
            said_on("slack", "m2"),
            said_on("app", "m2"),
        ])
        .await
        .expect("appended");

    let ids: Vec<String> = store
        .after("pc-1", "", 10, 1 << 20)
        .await
        .expect("listed")
        .into_iter()
        .map(|copied| copied.id)
        .collect();

    assert_eq!(
        store.heard("app", "m2").await.expect("looked"),
        Some(ids[2].clone())
    );
    assert_eq!(
        store.heard("slack", "m2").await.expect("looked"),
        Some(ids[1].clone())
    );
    assert_eq!(store.heard("app", "m3").await.expect("looked"), None);
}

#[tokio::test]
async fn a_message_not_kept_yet_is_waited_for_until_it_is_made_here_or_copied_in() {
    let store = SqliteStore::new(scratch(), "pc-1");
    let waiting = |id: &'static str| {
        let store = store.clone();
        tokio::spawn(async move { store.once_heard("app", id).await })
    };
    let (made, copied) = (waiting("m1"), waiting("m2"));
    tokio::task::yield_now().await;

    store
        .append(vec![said_on("app", "m1")])
        .await
        .expect("appended");
    assert_eq!(
        Some(made.await.expect("joined").expect("kept")),
        store.heard("app", "m1").await.expect("looked")
    );
    assert!(!copied.is_finished(), "another message does not end it");

    let other = SqliteStore::new(scratch(), "pc-2");
    other
        .append(vec![said_on("app", "m2")])
        .await
        .expect("appended");
    let copies = other.after("pc-2", "", 10, 1 << 20).await.expect("listed");
    store.copy_in(copies).await.expect("copied");
    assert_eq!(
        Some(copied.await.expect("joined").expect("kept")),
        store.heard("app", "m2").await.expect("looked")
    );
}

#[test]
fn a_failure_from_before_it_had_a_cause_is_read_as_another_error() {
    let old = r#"{"at_ms":1,"entry":{"kind":"model_failed","detail":"overloaded"}}"#;

    let record = serde_json::from_str::<Line>(old)
        .expect("parsed")
        .into_record()
        .expect("record");

    assert_eq!(
        record.entry,
        Entry::ModelFailed {
            failure: Failure::Other,
            detail: String::from("overloaded"),
        }
    );
}

fn heard_in(channel: &str, place: &str, text: &str) -> Record {
    let mut heard = said_on(channel, text);
    if let Entry::Heard { message, .. } = &mut heard.entry {
        message.address.place = Place::new(place);
        message.content = Content::parse(text).expect("non-empty");
    }
    heard
}

#[tokio::test]
async fn the_last_message_heard_in_a_place_is_found() {
    let store = SqliteStore::new(scratch(), "pc-1");
    assert_eq!(
        store.last_heard("routine", "가격").await.expect("looked"),
        None
    );
    store
        .append(vec![
            heard_in("routine", "가격", "first"),
            heard_in("routine", "아침", "other"),
            heard_in("app", "가격", "elsewhere"),
            heard_in("routine", "가격", "second"),
        ])
        .await
        .expect("appended");

    assert_eq!(
        store.last_heard("routine", "가격").await.expect("looked"),
        Some(String::from("second"))
    );
    assert_eq!(
        store.last_heard("routine", "저녁").await.expect("looked"),
        None
    );
}

#[tokio::test]
async fn a_message_heard_in_a_place_is_known_by_its_id() {
    let store = SqliteStore::new(scratch(), "pc-1");
    let mut run = heard_in("routine", "가격", "first");
    if let Entry::Heard { message, .. } = &mut run.entry {
        message.id = ExternalMessageId::new("routine-가격-1");
    }
    store.append(vec![run]).await.expect("appended");

    for (place, id, heard) in [
        ("가격", "routine-가격-1", true),
        ("가격", "routine-가격-2", false),
        ("아침", "routine-가격-1", false),
    ] {
        assert_eq!(
            store.was_heard("routine", place, id).await.expect("looked"),
            heard
        );
    }
}

#[tokio::test]
async fn what_was_heard_on_a_channel_is_told_by_place_with_what_was_erased() {
    let store = SqliteStore::new(scratch(), "pc-1");
    let now = SystemTime::now();
    let said = |place: &str, id: &str| {
        let mut heard = heard_in("slack", place, "말");
        heard.at = now;
        if let Entry::Heard { message, .. } = &mut heard.entry {
            message.id = ExternalMessageId::new(id);
        }
        heard
    };
    let empty = store.earlier("slack", now).await.expect("looked");
    assert!(empty.places.is_empty() && empty.erased.is_none());
    let mut old = said("D1", "D1/0");
    old.at = now - Duration::from_secs(30 * 24 * 60 * 60);
    store.append(vec![old]).await.expect("appended");
    store
        .append(vec![
            said("D1", "D1/1"),
            said("C1/2", "C1/2"),
            said("D1", "D1/3"),
        ])
        .await
        .expect("appended");

    let earlier = store.earlier("slack", now).await.expect("looked");

    let pair = |place: &str, id: &str| (place.to_owned(), id.to_owned());
    assert_eq!(earlier.places, [pair("D1", "D1/3"), pair("C1/2", "C1/2")]);
    let mut heard: Vec<String> = earlier.heard.into_iter().collect();
    heard.sort_unstable();
    assert_eq!(heard, ["C1/2", "D1/1", "D1/3"]);
    assert_eq!(earlier.erased, None);
    let other = store.earlier("discord", now).await.expect("looked");
    assert!(other.places.is_empty());

    let sent = store.after("pc-1", "", 100, 1 << 20).await.expect("after");
    let newest = sent.last().expect("kept").id.clone();
    store
        .forget(vec![newest], Vec::new())
        .await
        .expect("forgotten");
    let earlier = store.earlier("slack", now).await.expect("looked");
    assert_eq!(earlier.places[1], pair("D1", "D1/1"));
    assert!(
        earlier
            .erased
            .is_some_and(|at| at + Duration::from_secs(1) > now)
    );
}

#[test]
fn every_older_format_moves_to_this_one() {
    let formats = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("formats/record/sqlite");

    crate::versioned::frozen(&formats, SCHEMA, UPGRADES).expect("every format moves");
}

#[test]
fn a_file_moved_from_format_1_lets_only_unread_rows_get_columns() {
    let folder = scratch();
    std::fs::create_dir_all(&folder).expect("made");
    let path = folder.join("2025.sqlite3");
    let old = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("formats/record/sqlite/1.sql"),
    )
    .expect("format 1");
    let made = Connection::open(&path).expect("made");
    made.execute_batch(&old).expect("schema");
    made.execute_batch(
        "INSERT INTO records (id, device, at_ms, kind, line) VALUES ('a', 'there', 0, 'unread', '{}');
         INSERT INTO records (id, device, at_ms, kind, line) VALUES ('b', 'there', 0, 'unsent', '{}');",
    )
    .expect("kept");
    made.pragma_update(None, "user_version", 1).expect("marked");
    drop(made);

    let moved = open(&path).expect("moved");

    assert!(
        moved
            .execute("UPDATE records SET line = '[]' WHERE id = 'a'", [])
            .is_err()
    );
    assert!(
        moved
            .execute("UPDATE records SET kind = 'unsent' WHERE id = 'a'", [])
            .is_ok()
    );
    assert!(
        moved
            .execute("UPDATE records SET kind = 'heard' WHERE id = 'b'", [])
            .is_err()
    );
}

#[tokio::test]
async fn a_message_that_carries_what_the_owner_said_is_forgotten_with_it() {
    let store = SqliteStore::new(scratch(), "here");
    let mut original = heard_in("app", "main", "card 1234");
    if let Entry::Heard { message, .. } = &mut original.entry {
        message.id = ExternalMessageId::new("app-1");
    }
    let passed_on = |id: &str, from: &str, message: &str| {
        let mut passed = heard_in(crate::channel::TOPIC, "req:default:dev:1", "use the card");
        if let Entry::Heard { message: held, .. } = &mut passed.entry {
            held.id = ExternalMessageId::new(id);
            held.content = held.content.clone().passing_on(vec![OwnerSaid {
                channel: ChannelId::parse(from).expect("valid"),
                message: ExternalMessageId::new(message),
                text: String::from("card 1234"),
                at: None,
            }]);
        }
        passed
    };
    store
        .append(vec![
            original,
            passed_on("topic-1", "app", "app-1"),
            passed_on("topic-2", "slack", "app-1"),
            passed_on("topic-3", "app", "app-2"),
        ])
        .await
        .expect("appended");
    let ids: Vec<String> = store
        .after("here", "", 10, 1 << 20)
        .await
        .expect("after")
        .iter()
        .map(|line| line.id.clone())
        .collect();

    let carrying = store.carrying(vec![ids[0].clone()]).await.expect("found");
    let found: Vec<&str> = carrying.iter().map(|record| record.id.as_str()).collect();
    assert_eq!(found, [ids[1].as_str()]);
}

fn card_step(step: CardStep) -> Record {
    Record {
        at: UNIX_EPOCH + Duration::from_millis(JAN_1_2026 + 5),
        entry: Entry::Card(step),
        topic: None,
    }
}

fn asked_card(card: u64, call: &str, input: &str) -> Record {
    card_step(CardStep::Asked(AskedCard {
        card,
        call: ToolCall {
            id: ToolCallId::new(call),
            name: String::from("mail__send"),
            input: input.to_owned(),
        },
        by: String::from("tools"),
        with: None,
        to: None,
        origin: None,
        pc: None,
        runs_on: None,
    }))
}

#[tokio::test]
async fn forgetting_a_call_forgets_every_step_of_its_card_and_no_other() {
    let store = SqliteStore::new(scratch(), "here");
    let acted = Record {
        at: UNIX_EPOCH + Duration::from_millis(JAN_1_2026),
        entry: Entry::Acted {
            actions: vec![Action::UseTool(ToolCall {
                id: ToolCallId::new("toolu_1"),
                name: String::from("mail__send"),
                input: String::from("the secret plan"),
            })],
            answered: 0,
            trace: None,
            more: false,
        },
        topic: None,
    };
    store
        .append(vec![
            acted,
            asked_card(1, "toolu_1", "the secret plan"),
            card_step(CardStep::Done {
                card: 1,
                text: String::from("sent the secret plan"),
            }),
            asked_card(2, "toolu_2", "lunch"),
        ])
        .await
        .expect("appended");
    let made = store.after("here", "", 100, 1 << 20).await.expect("after");

    let forgot = store
        .forget(vec![made[0].id.clone()], Vec::new())
        .await
        .expect("forgot");

    assert_eq!(forgot.list.len(), 3);
    let left: Vec<Entry> = store
        .load()
        .await
        .expect("loaded")
        .into_iter()
        .map(|record| record.entry)
        .collect();
    assert_eq!(left, [asked_card(2, "toolu_2", "lunch").entry]);
    assert_eq!(store.cards().await.expect("cards").len(), 1);
}

#[tokio::test]
async fn forgetting_a_message_forgets_which_memory_it_got_and_no_other() {
    let store = SqliteStore::new(scratch(), "here");
    let said = said_on("app", "m1");
    let Entry::Heard { message, .. } = &said.entry else {
        panic!("a heard message");
    };
    let got = |message: MessageRef| Record {
        at: UNIX_EPOCH + Duration::from_millis(JAN_1_2026),
        entry: Entry::Recalled {
            message,
            facts: vec![String::from("f1")],
        },
        topic: None,
    };
    let other = got(MessageRef {
        channel: message.address.channel.clone(),
        id: ExternalMessageId::new("another"),
    });
    let own = got(MessageRef::of(message));
    store
        .append(vec![said, own, other.clone()])
        .await
        .expect("appended");
    let made = store.after("here", "", 100, 1 << 20).await.expect("after");

    let forgot = store
        .forget(vec![made[0].id.clone()], Vec::new())
        .await
        .expect("forgot");

    assert_eq!(forgot.list.len(), 2);
    let left: Vec<Entry> = store
        .load()
        .await
        .expect("loaded")
        .into_iter()
        .map(|record| record.entry)
        .collect();
    assert_eq!(left, [other.entry]);
}

#[tokio::test]
async fn forgetting_a_record_forgets_the_card_that_asked_to_erase_it() {
    let store = SqliteStore::new(scratch(), "here");
    store
        .append(vec![failed_at(JAN_1_2026, "secret")])
        .await
        .expect("appended");
    let id = store.after("here", "", 100, 1 << 20).await.expect("after")[0]
        .id
        .clone();
    let input = format!(r#"{{"records":["{id}"]}}"#);
    store
        .append(vec![asked_card(1, "toolu_1", &input)])
        .await
        .expect("appended");

    store.forget(vec![id], Vec::new()).await.expect("forgot");

    assert!(store.load().await.expect("loaded").is_empty());
}

#[tokio::test]
async fn an_erased_fact_takes_the_summaries_made_after_a_message_got_it_and_no_other() {
    let store = SqliteStore::new(scratch(), "here");
    let at = |entry: Entry, topic: Option<&str>| Record {
        at: UNIX_EPOCH + Duration::from_millis(JAN_1_2026),
        entry,
        topic: topic.map(str::to_owned),
    };
    let Entry::Heard { message, .. } = said_on("app", "m1").entry else {
        panic!("a heard message");
    };
    let message = MessageRef::of(&message);
    let got = |fact: &str| Entry::Recalled {
        message: message.clone(),
        facts: vec![String::from(fact)],
    };
    let summary = |text: &str| Entry::Summarized {
        kept: message.clone(),
        text: text.to_owned(),
    };
    store
        .append(vec![
            at(summary("before"), None),
            at(got("f1"), None),
            at(summary("after"), None),
            at(got("f10"), Some("work")),
            at(summary("elsewhere"), Some("work")),
        ])
        .await
        .expect("appended");

    let told = store
        .forget_told(vec![String::from("f1")])
        .await
        .expect("forgot");

    assert_eq!(told.messages, std::slice::from_ref(&message));
    assert_eq!(told.list.len(), 1);
    assert_eq!(store.forgotten().await.expect("forgotten"), told.list);
    let left: Vec<String> = store
        .load()
        .await
        .expect("loaded")
        .into_iter()
        .filter_map(|record| match record.entry {
            Entry::Summarized { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(left, ["before", "elsewhere"]);
}
