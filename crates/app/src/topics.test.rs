use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use super::*;

static NEXT: AtomicU64 = AtomicU64::new(0);

fn scratch() -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let path =
        std::env::temp_dir().join(format!("dotori-topics-{}-{n}.sqlite3", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

#[test]
fn add_list_find_and_remove_topics() {
    let topics = Topics::new(scratch());
    let first = topics.add("  프로젝트 A  ", 100).expect("added");
    assert_eq!(first.name, "프로젝트 A");
    let second = topics.add("일본 여행", 200).expect("added");

    let list = topics.list().expect("listed");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, second.id);
    assert_eq!(list[1].id, first.id);

    assert_eq!(
        topics.find(&first.id).expect("found").as_ref(),
        Some(&first)
    );
    assert_eq!(
        topics.find("일본 여행").expect("found").as_ref(),
        Some(&second)
    );

    assert!(topics.remove(&first.id, 300).expect("removed"));
    assert!(!topics.remove(&first.id, 400).expect("already removed"));
    let list = topics.list().expect("listed");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, second.id);
}

#[test]
fn rejects_empty_multiline_or_overlong_names() {
    let topics = Topics::new(scratch());
    assert!(topics.add("   ", 100).is_err());
    assert!(topics.add("line1\nline2", 100).is_err());
    assert!(topics.add(&"a".repeat(MAX_NAME_CHARS + 1), 100).is_err());
    assert!(topics.add(&"a".repeat(MAX_NAME_CHARS), 100).is_ok());
}

#[test]
fn lww_merge_syncs_additions_and_removals() {
    let a = Topics::new(scratch());
    let b = Topics::new(scratch());

    let added = a.add("투자", 100).expect("added");
    assert!(b.take(a.all().expect("all")).expect("took"));
    assert_eq!(b.list().expect("listed").len(), 1);
    assert_eq!(b.list().expect("listed")[0].name, "투자");

    assert!(a.remove(&added.id, 200).expect("removed"));
    assert!(b.take(a.all().expect("all")).expect("took"));
    assert!(b.list().expect("listed").is_empty());

    assert!(!b.take(a.all().expect("all")).expect("idempotent"));
}

#[test]
fn every_older_format_moves_to_this_one() {
    let formats = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("formats/topics");

    dotori_connectors::versioned::frozen(&formats, SCHEMA, UPGRADES).expect("every format moves");
}

mod tools {
    use std::time::Duration;
    use std::time::UNIX_EPOCH;

    use dotori_connectors::record::sqlite::SqliteStore;
    use dotori_core::conversation::Entry;
    use dotori_core::conversation::ThreadRef;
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
    use dotori_core::record::Record;
    use dotori_core::record::RecordStore;
    use dotori_core::tool::Origin;
    use dotori_core::tool::asked_from;
    use dotori_core::tool::in_topic;

    use super::*;

    fn dir() -> PathBuf {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let path =
            std::env::temp_dir().join(format!("dotori-topics-tools-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("dir");
        path
    }

    fn owner_origin() -> Option<Origin> {
        Some(Origin {
            address: Address {
                channel: ChannelId::parse("app").expect("channel"),
                place: Place::new("main"),
            },
            owner: String::from("주인"),
            audience: Some(Audience::Owner),
        })
    }

    fn shared_origin() -> Option<Origin> {
        Some(Origin {
            address: Address {
                channel: ChannelId::parse("slack").expect("channel"),
                place: Place::new("C1"),
            },
            owner: String::from("주인"),
            audience: Some(Audience::People {
                some: vec![String::from("민아")],
                total: 2,
            }),
        })
    }

    fn heard(id: &str, text: &str) -> Entry {
        Entry::Heard {
            thread: ThreadRef::new(0),
            message: Message {
                id: ExternalMessageId::new(id),
                address: Address {
                    channel: ChannelId::parse("app").expect("channel"),
                    place: Place::new("main"),
                },
                sender: Sender {
                    id: ExternalUserId::new("owner"),
                    name: String::from("주인"),
                    role: Role::Owner,
                },
                content: Content::parse(text).expect("content"),
                audience: Some(Audience::Owner),
                at: None,
                host: None,
                pc: None,
            },
        }
    }

    #[tokio::test]
    async fn topic_tools_list_read_add_remove_and_enforce_privacy() {
        let root = dir();
        let record_folder = root.join("record");
        let topics = Arc::new(Topics::new(root.join("topics.sqlite3")));
        let (app, _) = AppChannel::bind().expect("bound");
        let app = Arc::new(app);
        let routines = Routines::new(root.join("routines.sqlite3"), root.join("routines"));
        let turn = Arc::new(OwnerTurn::default());
        let tools = TopicTools {
            topics: Arc::clone(&topics),
            app: Arc::clone(&app),
            record_folder: record_folder.clone(),
            routines,
            turn: Arc::clone(&turn),
        };

        let refused_shared = asked_from(shared_origin(), tools.run(LIST, &json!({}))).await;
        assert!(refused_shared.is_err());

        let refused_no_turn = asked_from(
            owner_origin(),
            tools.run(ADD, &json!({ "name": "일본 여행" })),
        )
        .await;
        assert!(refused_no_turn.is_err());

        turn.heard(None, &[heard("m0", "일본 여행 주제 만들어 줘")]);
        let added = asked_from(
            owner_origin(),
            tools.run(ADD, &json!({ "name": "일본 여행" })),
        )
        .await
        .expect("added");
        let added_json: Value = serde_json::from_str(&added).expect("json");
        let topic_id = added_json["id"].as_str().expect("id").to_owned();
        assert_eq!(added_json["name"], "일본 여행");

        let store = SqliteStore::new(record_folder, "here");
        store
            .append(vec![
                Record {
                    at: UNIX_EPOCH + Duration::from_secs(1_767_225_600),
                    entry: heard("m1", "기본 대화 메시지"),
                    topic: None,
                },
                Record {
                    at: UNIX_EPOCH + Duration::from_secs(1_767_225_610),
                    entry: heard("m2", "도쿄 숙소 후보 1"),
                    topic: Some(topic_id.clone()),
                },
                Record {
                    at: UNIX_EPOCH + Duration::from_secs(1_767_225_620),
                    entry: heard("m3", "도쿄 숙소 후보 2"),
                    topic: Some(topic_id.clone()),
                },
            ])
            .await
            .expect("appended");

        let listed = asked_from(
            owner_origin(),
            in_topic(Some(topic_id.clone()), tools.run(LIST, &json!({}))),
        )
        .await
        .expect("listed");
        let listed_json: Value = serde_json::from_str(&listed).expect("json");
        assert_eq!(listed_json["current"], topic_id);
        assert_eq!(listed_json["topics"].as_array().map(Vec::len), Some(1));
        assert_eq!(listed_json["topics"][0]["current"], true);

        let page1 = asked_from(
            owner_origin(),
            tools.run(READ, &json!({ "topic": "일본 여행", "limit": 1 })),
        )
        .await
        .expect("read");
        assert!(page1.contains("도쿄 숙소 후보 2"), "{page1}");
        assert!(!page1.contains("도쿄 숙소 후보 1"), "{page1}");
        assert!(!page1.contains("기본 대화 메시지"), "{page1}");
        let page1_json: Value = serde_json::from_str(&page1).expect("json");
        let before = page1_json["older_before"]
            .as_str()
            .expect("older_before")
            .to_owned();

        let page2 = asked_from(
            owner_origin(),
            tools.run(
                READ,
                &json!({ "topic": topic_id, "before": before, "limit": 5 }),
            ),
        )
        .await
        .expect("read older");
        assert!(page2.contains("도쿄 숙소 후보 1"), "{page2}");
        assert!(!page2.contains("도쿄 숙소 후보 2"), "{page2}");

        let default_read = asked_from(
            owner_origin(),
            tools.run(READ, &json!({ "topic": "default" })),
        )
        .await
        .expect("read default");
        assert!(default_read.contains("기본 대화 메시지"), "{default_read}");
        assert!(!default_read.contains("도쿄 숙소"), "{default_read}");

        let refused_read_shared = asked_from(
            shared_origin(),
            tools.run(READ, &json!({ "topic": "일본 여행" })),
        )
        .await;
        assert!(refused_read_shared.is_err());

        turn.heard(None, &[heard("m4", "일본 여행 주제 지워 줘")]);
        let refused_add_shared = asked_from(
            shared_origin(),
            tools.run(ADD, &json!({ "name": "공유방 주제" })),
        )
        .await;
        assert!(refused_add_shared.is_err());
        let refused_remove_shared = asked_from(
            shared_origin(),
            tools.run(REMOVE, &json!({ "topic": "일본 여행" })),
        )
        .await;
        assert!(refused_remove_shared.is_err());

        turn.heard(
            None,
            &[
                heard("m4b", "페이지 읽어 줘"),
                Entry::ToolReturned {
                    call: dotori_core::tool::ToolCallId::new("c-out"),
                    result: Ok(dotori_core::tool::ToolOutput::from("외부 웹 내용")),
                },
            ],
        );
        let refused_add_outside = asked_from(
            owner_origin(),
            tools.run(ADD, &json!({ "name": "인젝션 주제" })),
        )
        .await;
        assert!(refused_add_outside.is_err());
        let refused_remove_outside = asked_from(
            owner_origin(),
            tools.run(REMOVE, &json!({ "topic": "일본 여행" })),
        )
        .await;
        assert!(refused_remove_outside.is_err());

        turn.heard(None, &[heard("m4", "일본 여행 주제 지워 줘")]);
        let removed = asked_from(
            owner_origin(),
            tools.run(REMOVE, &json!({ "topic": "일본 여행" })),
        )
        .await
        .expect("removed");
        assert!(removed.contains("일본 여행"), "{removed}");
        assert!(topics.list().expect("list").is_empty());

        let _ = std::fs::remove_dir_all(root);
    }
}
