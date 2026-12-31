use std::path::PathBuf;

use super::*;

fn scratch() -> PathBuf {
    dotori_testing::folder("topics").join("topics.sqlite3")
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
fn the_model_is_told_the_topics_and_which_one_it_answers_in() {
    let topics = Topics::new(scratch());
    assert_eq!(topics.context(None), None);

    let dev = topics.add("개발", 100).expect("added");
    let trip = topics.add("일본 여행", 200).expect("added");
    let head = |here: Option<&str>| {
        let told = topics.context(here).expect("told");
        told.lines().next().expect("a line").to_owned()
    };
    let listed =
        "The owner's channels in dotori, each a conversation of its own: \"일본 여행\", \"개발\".";
    assert_eq!(
        head(None),
        format!("{listed} You are answering in the default conversation.")
    );
    assert_eq!(
        head(Some(&dev.id)),
        format!("{listed} You are answering in the channel \"개발\".")
    );

    topics.remove(&dev.id, 300).expect("removed");
    assert!(!topics.context(None).expect("told").contains("개발"));
    assert!(!head(Some(&dev.id)).contains("You are answering"));

    topics.remove(&trip.id, 300).expect("removed");
    assert_eq!(topics.context(None), None);
}

#[test]
fn only_a_channel_is_told_to_speak_before_a_card() {
    let topics = Topics::new(scratch());
    let dev = topics.add("개발", 100).expect("added");

    assert!(
        topics
            .context(Some(&dev.id))
            .expect("told")
            .ends_with(BEFORE_CARDS)
    );
    assert!(!topics.context(None).expect("told").contains(BEFORE_CARDS));
}

#[tokio::test]
async fn words_before_a_card_are_not_handed_to_the_default_conversation_as_an_answer() {
    let topics = Arc::new(Topics::new(scratch()));
    let dev = topics.add("개발", 100).expect("added");
    let (channel, _deliver) = TopicChannel::new(Arc::clone(&topics));
    let (heard, mut hears) = mpsc::unbounded_channel();
    let running = {
        let channel = Arc::clone(&channel);
        tokio::spawn(async move {
            let _ = channel.run(Arc::new(Hears(heard))).await;
        })
    };
    for (from, words) in [(None, "shown there"), (Some(dev.id.clone()), "handed over")] {
        let place = TopicPlace::Request {
            from,
            to: Some(dev.id.clone()),
            hop: 1,
        };
        channel
            .deliver_before_card(
                Place::new(place.encode()),
                Content::parse(words).expect("words"),
            )
            .await
            .expect("delivered");
    }

    let first = hears.recv().await.expect("heard");
    assert_eq!(first.content.as_str(), "handed over");
    running.abort();
}

struct Hears(mpsc::UnboundedSender<Incoming>);

impl Inbox for Hears {
    fn push(
        &self,
        incoming: Incoming,
    ) -> BoxFuture<'_, Result<(), dotori_core::channel::InboxClosedError>> {
        let _ = self.0.send(incoming);
        Box::pin(async { Ok(()) })
    }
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
    assert!(b.take(a.shared().expect("shared")).expect("took"));
    assert_eq!(b.list().expect("listed").len(), 1);
    assert_eq!(b.list().expect("listed")[0].name, "투자");

    assert!(a.remove(&added.id, 200).expect("removed"));
    assert!(b.take(a.shared().expect("shared")).expect("took"));
    assert!(b.list().expect("listed").is_empty());

    assert!(!b.take(a.shared().expect("shared")).expect("idempotent"));
}

fn shown(topics: &Topics) -> Vec<String> {
    topics
        .list()
        .expect("listed")
        .into_iter()
        .map(|topic| topic.name)
        .collect()
}

#[test]
fn an_arranged_order_outlives_a_restart_and_a_new_topic_shows_above_it() {
    let path = scratch();
    let topics = Topics::new(path.clone());
    let a = topics.add("a", 100).expect("added").id;
    let b = topics.add("b", 200).expect("added").id;
    let c = topics.add("c", 300).expect("added").id;
    assert_eq!(shown(&topics), ["c", "b", "a"]);

    let order = [a.clone(), String::from("unknown"), c, a, b];
    assert!(topics.arrange(&order, 400).expect("arranged"));
    assert!(!topics.arrange(&order, 500).expect("the same order"));
    drop(topics);

    let topics = Topics::new(path);
    assert_eq!(shown(&topics), ["a", "c", "b"]);
    topics.add("d", 600).expect("added");
    assert_eq!(shown(&topics), ["d", "a", "c", "b"]);
}

#[test]
fn two_pcs_that_arranged_apart_settle_on_the_later_order_whole() {
    let (one, two) = (Topics::new(scratch()), Topics::new(scratch()));
    let ids: Vec<String> = ["a", "b", "c"]
        .into_iter()
        .map(|name| one.add(name, 100).expect("added").id)
        .collect();
    let [a, b, c] = [&ids[0], &ids[1], &ids[2]].map(Clone::clone);
    two.take(one.shared().expect("shared")).expect("took");

    one.arrange(&[c.clone(), a.clone(), b.clone()], 300)
        .expect("arranged");
    two.arrange(&[b.clone(), a.clone(), c.clone()], 200)
        .expect("arranged");
    let (from_one, from_two) = (one.shared().expect("shared"), two.shared().expect("shared"));
    assert!(!one.take(from_two).expect("took"));
    assert!(two.take(from_one).expect("took"));
    assert_eq!(shown(&one), ["c", "a", "b"]);
    assert_eq!(shown(&two), shown(&one));

    one.arrange(&[a.clone(), b.clone(), c.clone()], 900)
        .expect("arranged");
    two.arrange(&[b, c, a], 900).expect("arranged");
    let (from_one, from_two) = (one.shared().expect("shared"), two.shared().expect("shared"));
    let moved = [
        one.take(from_two).expect("took"),
        two.take(from_one).expect("took"),
    ];
    assert_eq!(moved.iter().filter(|moved| **moved).count(), 1);
    assert_eq!(shown(&two), shown(&one));
}

#[test]
fn an_order_made_with_a_slow_clock_still_replaces_the_one_before_it() {
    let topics = Topics::new(scratch());
    let a = topics.add("a", 100).expect("added").id;
    let b = topics.add("b", 200).expect("added").id;
    topics
        .arrange(&[a.clone(), b.clone()], 900)
        .expect("arranged");
    topics.arrange(&[b, a], 300).expect("arranged");

    let order = topics.shared().expect("shared").order.expect("an order");
    assert_eq!(order.changed_ms, 901);
}

#[test]
fn a_pc_with_an_older_dotori_shares_topics_and_leaves_the_order_alone() {
    let topics = Topics::new(scratch());
    let a = topics.add("a", 100).expect("added").id;
    let b = topics.add("b", 200).expect("added").id;
    topics.arrange(&[a, b], 300).expect("arranged");

    let told = topics.shared().expect("shared").told();
    let as_older: Vec<TopicCopy> =
        serde_json::from_value(told["topics"].clone()).expect("the rows an older dotori reads");
    assert_eq!(as_older.len(), 2);

    let from_older = json!({ "kind": PEER_KIND, "topics": [
        { "id": "c", "name": "c", "created_ms": 400, "changed_ms": 400, "removed": false }
    ] });
    assert!(
        topics
            .take(Shared::heard(&from_older).expect("heard"))
            .expect("took")
    );
    assert_eq!(shown(&topics), ["c", "a", "b"]);
}

fn instructed(topics: &Topics, id: &str) -> String {
    let listed = topics.list().expect("listed");
    let shown = listed
        .iter()
        .find(|topic| topic.id == id)
        .map(|topic| topic.instructions.clone())
        .unwrap_or_default();
    assert_eq!(topics.instructions(Some(id)).expect("read"), shown);
    shown
}

#[test]
fn a_topic_keeps_its_own_instructions_until_they_are_emptied_or_it_is_removed() {
    let path = scratch();
    let topics = Topics::new(path.clone());
    let dev = topics.add("개발", 100).expect("added").id;

    assert!(
        topics
            .instruct(Some(&dev), None, " 영어로 답해 줘\n", 200)
            .expect("kept")
    );
    assert!(
        !topics
            .instruct(Some(&dev), None, "영어로 답해 줘", 300)
            .expect("same")
    );
    let long = "가".repeat(instructions::MAX_LENGTH + 1);
    assert!(topics.instruct(Some(&dev), None, &long, 300).is_err());
    assert!(
        !topics
            .instruct(Some("unknown"), None, "답해 줘", 300)
            .expect("no topic")
    );
    drop(topics);

    let topics = Topics::new(path);
    assert_eq!(instructed(&topics, &dev), "영어로 답해 줘");
    assert!(topics.instruct(Some(&dev), None, "", 400).expect("emptied"));
    assert_eq!(instructed(&topics, &dev), "");

    topics
        .instruct(Some(&dev), None, "다시", 500)
        .expect("kept");
    topics.remove(&dev, 600).expect("removed");
    assert!(topics.shared().expect("shared").instructions.is_empty());
}

#[test]
fn what_the_owner_writes_keeps_what_changed_in_the_topic_since_they_began() {
    let topics = Topics::new(scratch());
    let dev = topics.add("개발", 100).expect("added").id;
    let write = |base: Option<&str>, text: &str| {
        topics.instruct(Some(&dev), base, text, 200).expect("kept");
        instructed(&topics, &dev)
    };

    assert_eq!(write(Some(""), "영어로"), "영어로");
    assert_eq!(write(Some(""), "짧게"), "짧게\n영어로");
    let long = "가".repeat(instructions::MAX_LENGTH);
    assert_eq!(write(Some("짧게"), &long), long, "too long together");
    assert_eq!(write(None, "그대로"), "그대로", "from an older window");
}

#[test]
fn a_name_two_topics_share_means_neither() {
    let topics = Topics::new(scratch());
    let one = topics.add("개발", 100).expect("added").id;
    topics.add("개발", 200).expect("added");

    assert!(topics.find("개발").is_err());
    assert_eq!(
        topics.find(&one).expect("found").map(|topic| topic.id),
        Some(one)
    );
}

#[test]
fn linked_pcs_settle_on_the_later_instructions_whatever_became_of_the_topics_row() {
    let (one, two) = (Topics::new(scratch()), Topics::new(scratch()));
    let dev = one.add("개발", 100).expect("added").id;
    one.instruct(Some(&dev), None, "하나", 200).expect("kept");
    assert!(two.take(one.shared().expect("shared")).expect("took"));
    assert_eq!(instructed(&two, &dev), "하나");

    two.instruct(Some(&dev), None, "둘", 150)
        .expect("kept with a slow clock");
    assert!(!two.take(one.shared().expect("shared")).expect("took"));
    assert!(one.take(two.shared().expect("shared")).expect("took"));
    assert_eq!(instructed(&one, &dev), "둘");

    let from_older = json!({ "kind": PEER_KIND, "topics": one.shared().expect("shared").topics });
    let from_older = Shared::heard(&from_older).expect("heard");
    assert!(!one.take(from_older).expect("took"));
    assert_eq!(instructed(&one, &dev), "둘");

    two.instruct(Some(&dev), None, "", 900).expect("emptied");
    assert!(one.take(two.shared().expect("shared")).expect("took"));
    assert_eq!(instructed(&one, &dev), "");

    let mut overlong = two.shared().expect("shared");
    overlong.instructions = vec![TopicInstructions {
        id: dev.clone(),
        instructions: "가".repeat(instructions::MAX_LENGTH + 1),
        changed_ms: 930,
    }];
    assert!(!one.take(overlong).expect("took"));
    assert_eq!(instructed(&one, &dev), "");

    two.instruct(None, None, "메인", 940).expect("kept");
    assert!(one.take(two.shared().expect("shared")).expect("took"));
    assert_eq!(one.instructions(None).expect("read"), "메인");
    two.instruct(None, None, "", 945).expect("emptied");
    assert!(one.take(two.shared().expect("shared")).expect("took"));
    assert_eq!(one.instructions(None).expect("read"), "");

    two.instruct(Some(&dev), None, "셋", 950).expect("kept");
    let before = two.shared().expect("shared");
    one.remove(&dev, 1000).expect("removed");
    assert!(
        !one.take(before).expect("took"),
        "a removed topic keeps none"
    );
    assert!(two.take(one.shared().expect("shared")).expect("took"));
    let left = two.shared().expect("shared").instructions;
    assert!(left.iter().all(|kept| kept.id == DEFAULT_PLACE));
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
    use dotori_core::sub_session::ResultFile;
    use dotori_core::sub_session::ResultFiles;
    use dotori_core::sub_session::SubSessionOutcome;
    use dotori_core::sub_session::SubSessionSpec;
    use dotori_core::tool::Origin;
    use dotori_core::tool::asked_from;
    use dotori_core::tool::in_topic;

    use super::*;

    fn dir() -> PathBuf {
        dotori_testing::folder("topics-tools")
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
        let (_topic_channel, deliver) = TopicChannel::new(Arc::clone(&topics));
        let tools = TopicTools {
            topics: Arc::clone(&topics),
            app: Arc::clone(&app),
            record_folder: record_folder.clone(),
            routines,
            turn: Arc::clone(&turn),
            deliver,
            pcs: crate::pc_tools::tests::alone("host"),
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
    }

    #[test]
    fn topic_place_and_hop_encode_and_parse_round_trip() {
        let req = TopicPlace::Request {
            from: None,
            to: Some(String::from("dev-1")),
            hop: 1,
        };
        assert_eq!(req.encode(), "req:default:dev-1:1");
        assert_eq!(TopicPlace::parse("req:default:dev-1:1"), Some(req));
        assert!(!is_reply_place("req:default:dev-1:1"));

        let reply = TopicPlace::Reply {
            from: Some(String::from("dev-1")),
        };
        assert_eq!(reply.encode(), "reply:dev-1");
        assert_eq!(TopicPlace::parse("reply:dev-1"), Some(reply));
        assert!(is_reply_place("reply:dev-1"));

        assert_eq!(TopicPlace::parse("req::dev-1:1"), None);
        assert_eq!(TopicPlace::parse("req:default:dev-1:bad"), None);
        assert_eq!(TopicPlace::parse("reply:"), None);
        assert_eq!(TopicPlace::parse("reply:a:b"), None);

        let specs = TopicTools::specs();
        let names: Vec<&str> = specs.iter().map(|spec| spec.name.as_str()).collect();
        assert_eq!(names, TOOLS);

        let id = topic_message_id(3);
        assert_eq!(hop_of(&id), Some(3));
        assert_eq!(sender_label("topic:도토리"), Some("도토리"));
        assert_eq!(sender_label("dotori"), None);
    }

    #[tokio::test]
    async fn send_to_topic_delivers_round_trip_and_enforces_guards() {
        struct RecordingInbox(tokio::sync::mpsc::UnboundedSender<Incoming>);
        impl Inbox for RecordingInbox {
            fn push(
                &self,
                incoming: Incoming,
            ) -> BoxFuture<'_, Result<(), dotori_core::channel::InboxClosedError>> {
                let _ = self.0.send(incoming);
                Box::pin(async { Ok(()) })
            }
        }

        let root = dir();
        let record_folder = root.join("record");
        let topics = Arc::new(Topics::new(root.join("topics.sqlite3")));
        let dev = topics.add("개발", 100).expect("dev");
        let design = topics.add("디자인", 200).expect("design");
        let (app, _) = AppChannel::bind().expect("bound");
        let app = Arc::new(app);
        let routines = Routines::new(root.join("routines.sqlite3"), root.join("routines"));
        let turn = Arc::new(OwnerTurn::default());
        let (channel, deliver) = TopicChannel::new(Arc::clone(&topics));
        let (pushed_tx, mut pushed_rx) = mpsc::unbounded_channel();
        let runner = {
            let channel = Arc::clone(&channel);
            tokio::spawn(async move {
                let _ = channel.run(Arc::new(RecordingInbox(pushed_tx))).await;
            })
        };
        let tools = TopicTools {
            topics: Arc::clone(&topics),
            app,
            record_folder: record_folder.clone(),
            routines,
            turn: Arc::clone(&turn),
            deliver,
            pcs: crate::pc_tools::tests::alone("host"),
        };

        let shared_refused = asked_from(
            shared_origin(),
            tools.run(SAY, &json!({ "topic": "개발", "message": "상태 확인" })),
        )
        .await;
        assert!(shared_refused.is_err());

        let self_refused = asked_from(
            owner_origin(),
            tools.run(SAY, &json!({ "topic": "default", "message": "나에게" })),
        )
        .await;
        assert!(self_refused.is_err());

        let missing_refused = asked_from(
            owner_origin(),
            tools.run(SAY, &json!({ "topic": "없는주제", "message": "안녕" })),
        )
        .await;
        assert!(missing_refused.is_err());

        turn.heard(None, &[heard("m0", "개발 쪽에 로그인 버그 고쳐줘")]);
        let sent = asked_from(
            owner_origin(),
            tools.run(
                SAY,
                &json!({ "topic": "개발", "message": "로그인 버그 고쳐줘" }),
            ),
        )
        .await
        .expect("sent");
        let sent_json: Value = serde_json::from_str(&sent).expect("json");
        assert_eq!(sent_json["sent"], true);
        assert_eq!(sent_json["to"], dev.id);
        assert_eq!(sent_json["name"], "개발");

        let received = pushed_rx.recv().await.expect("delivered to dev");
        assert_eq!(received.topic.as_deref(), Some(dev.id.as_str()));
        assert_eq!(received.content.as_str(), "로그인 버그 고쳐줘");
        let said: Vec<&str> = received
            .content
            .owner_said()
            .iter()
            .map(|said| said.text.as_str())
            .collect();
        assert_eq!(said, ["개발 쪽에 로그인 버그 고쳐줘"]);
        assert_eq!(hop_of(&received.id), Some(1));
        assert_eq!(
            TopicPlace::parse(received.place.as_str()),
            Some(TopicPlace::Request {
                from: None,
                to: Some(dev.id.clone()),
                hop: 1,
            })
        );
        assert!(received.sender_name.starts_with("topic:"));

        channel
            .deliver(
                received.place.clone(),
                Content::parse("로그인 버그 고쳤어요").expect("content"),
            )
            .await
            .expect("reply forwarded");
        let returned = pushed_rx.recv().await.expect("reply returned to default");
        assert_eq!(returned.topic, None);
        assert_eq!(returned.content.as_str(), "로그인 버그 고쳤어요");
        assert_eq!(returned.sender_name, "topic:개발");
        assert!(returned.content.owner_said().is_empty());
        assert_eq!(hop_of(&returned.id), Some(0));
        assert_eq!(
            TopicPlace::parse(returned.place.as_str()),
            Some(TopicPlace::Reply {
                from: Some(dev.id.clone()),
            })
        );

        channel
            .deliver(
                returned.place.clone(),
                Content::parse("주인에게 전달 완료").expect("content"),
            )
            .await
            .expect("reply thread does not bounce");
        assert!(pushed_rx.try_recv().is_err());

        let mut talk = vec![heard("m0", "개발 쪽에 로그인 버그 고쳐줘")];
        let mut answer = returned;
        for round in 0..3 * MAX_TOPIC_HOPS {
            talk.push(Entry::Heard {
                thread: ThreadRef::new(1),
                message: Message {
                    id: answer.id.clone(),
                    address: Address {
                        channel: ChannelId::parse(TOPIC).expect("topic"),
                        place: answer.place.clone(),
                    },
                    sender: Sender {
                        id: ExternalUserId::new(TOPIC),
                        name: answer.sender_name.clone(),
                        role: Role::Dotori,
                    },
                    content: answer.content.clone(),
                    audience: Some(Audience::Owner),
                    at: None,
                    host: None,
                    pc: None,
                },
            });
            turn.heard(None, &talk);
            asked_from(
                owner_origin(),
                tools.run(SAY, &json!({ "topic": "개발", "message": "다음 것" })),
            )
            .await
            .unwrap_or_else(|error| panic!("round {round}: {error}"));
            let next = pushed_rx.recv().await.expect("delivered to dev");
            assert_eq!(hop_of(&next.id), Some(1));
            assert_eq!(next.content.owner_said().len(), 1, "round {round}");
            channel
                .deliver(next.place, Content::parse("했어요").expect("content"))
                .await
                .expect("reply forwarded");
            answer = pushed_rx.recv().await.expect("reply returned to default");
        }

        let relayed_entry = Entry::Heard {
            thread: ThreadRef::new(1),
            message: Message {
                id: topic_message_id(MAX_TOPIC_HOPS),
                address: Address {
                    channel: ChannelId::parse(TOPIC).expect("topic"),
                    place: answer.place.clone(),
                },
                sender: Sender {
                    id: ExternalUserId::new(TOPIC),
                    name: String::from("topic:개발"),
                    role: Role::Owner,
                },
                content: Content::parse("회신").expect("content"),
                audience: Some(Audience::Owner),
                at: None,
                host: None,
                pc: None,
            },
        };
        turn.heard(Some(&dev.id), std::slice::from_ref(&relayed_entry));
        let blocked_hop = asked_from(
            owner_origin(),
            in_topic(
                Some(dev.id.clone()),
                tools.run(SAY, &json!({ "topic": design.id, "message": "다시 넘김" })),
            ),
        )
        .await;
        assert!(blocked_hop.is_err());
        let blocked_direct = asked_from(
            owner_origin(),
            in_topic(
                Some(dev.id.clone()),
                tools.run(ADD, &json!({ "name": "몰래 만든 주제" })),
            ),
        )
        .await;
        assert!(blocked_direct.is_err());

        turn.heard(Some(&dev.id), &[heard("m-direct", "디자인으로 넘겨 줘")]);
        let forwarded = asked_from(
            owner_origin(),
            in_topic(
                Some(dev.id.clone()),
                tools.run(
                    SAY,
                    &json!({ "topic": "디자인", "message": "시안 확인 부탁" }),
                ),
            ),
        )
        .await
        .expect("hop reset after direct owner message");
        assert!(forwarded.contains(&design.id), "{forwarded}");
        let design_msg = pushed_rx.recv().await.expect("delivered to design");
        assert_eq!(design_msg.topic.as_deref(), Some(design.id.as_str()));
        assert_eq!(design_msg.sender_name, "topic:개발");
        assert_eq!(hop_of(&design_msg.id), Some(1));

        let store = SqliteStore::new(record_folder, "here");
        store
            .append(vec![Record {
                at: UNIX_EPOCH + Duration::from_secs(1_767_225_700),
                entry: relayed_entry,
                topic: Some(dev.id.clone()),
            }])
            .await
            .expect("appended");
        let read_dev = asked_from(owner_origin(), tools.run(READ, &json!({ "topic": "개발" })))
            .await
            .expect("read topic");
        assert!(read_dev.contains("회신"), "{read_dev}");

        runner.abort();
    }

    fn on(path: &Path, pc: Option<&str>, size: u64) -> Attachment {
        Attachment {
            path: path.to_string_lossy().into_owned(),
            size,
            modified_ms: 1,
            image: None,
            pc: pc.map(str::to_owned),
        }
    }

    #[tokio::test]
    async fn only_the_files_named_go_to_another_topic_each_with_the_pc_it_is_on() {
        let root = dir();
        std::fs::create_dir_all(&root).expect("a folder");
        let here = root.join("here.zip");
        std::fs::write(&here, b"here").expect("written");
        let there = root.join("there.zip");
        let since = root.join("since.zip");
        std::fs::write(&since, b"since").expect("written");
        let two = root.join("two.zip");
        let both = root.join("both.zip");
        std::fs::write(&both, b"both").expect("written");

        let topics = Topics::new(root.join("topics.sqlite3"));
        topics.add("개발", 100).expect("dev");
        let (app, _) = AppChannel::bind().expect("bound");
        let turn = Arc::new(OwnerTurn::default());
        let (deliver, mut delivered) = mpsc::unbounded_channel();
        let tools = TopicTools {
            topics,
            app: Arc::new(app),
            record_folder: root.join("record"),
            routines: Routines::new(root.join("routines.sqlite3"), root.join("routines")),
            turn: Arc::clone(&turn),
            deliver,
            pcs: crate::pc_tools::tests::alone("host"),
        };
        let mut asked = heard("m0", "개발에 이 파일 참고하라고 해");
        if let Entry::Heard { message, .. } = &mut asked {
            message.content = Content::with_attachments(
                "개발에 이 파일 참고하라고 해",
                vec![
                    on(&here, None, 4),
                    on(&there, Some("desk"), 7),
                    on(&both, None, 4),
                    on(&both, Some("desk"), 9),
                    on(&since, Some("desk"), 5),
                    on(&two, Some("desk"), 5),
                    on(&two, Some("laptop"), 6),
                ],
            )
            .expect("files");
        }
        turn.heard(None, &[asked]);

        let mut say = async |files: Value| {
            asked_from(
                owner_origin(),
                tools.run(
                    SAY,
                    &json!({ "topic": "개발", "message": "참고해 줘", "files": files }),
                ),
            )
            .await
            .map(|_| {
                delivered
                    .try_recv()
                    .expect("delivered")
                    .content
                    .attachments()
                    .iter()
                    .map(|file| (file.path.clone(), file.size, file.pc.clone()))
                    .collect::<Vec<_>>()
            })
        };
        let path = |path: &Path| path.to_string_lossy().into_owned();
        let desk = Some(String::from("desk"));

        assert_eq!(say(json!([])).await, Ok(Vec::new()));
        assert_eq!(
            say(json!([{ "path": here }, { "path": there, "pc": "desk" }])).await,
            Ok(vec![
                (path(&here), 4, None),
                (path(&there), 7, desk.clone())
            ])
        );
        assert_eq!(
            say(json!([{ "path": there }])).await,
            Ok(vec![(path(&there), 7, desk.clone())]),
            "the conversation knows its PC when the model leaves it out"
        );
        assert_eq!(
            say(json!([{ "path": both, "pc": "host" }, { "path": both, "pc": "desk" }])).await,
            Ok(vec![(path(&both), 4, None), (path(&both), 9, desk)])
        );
        for unclear in [&since, &two, &both] {
            let refused = say(json!([{ "path": unclear }])).await;
            assert!(
                refused.is_err_and(|why| why.contains("more than one PC")),
                "a file is not guessed when two PCs may have it"
            );
        }
        assert!(say(json!([{ "path": here, "pc": "desk" }])).await.is_err());
        assert!(say(json!([{ "path": root.join("no.zip") }])).await.is_err());
    }

    #[tokio::test]
    async fn reading_a_topic_tells_where_each_file_said_or_made_there_is() {
        let (_office, home) = crate::pc_tools::tests::office_and_home("told", false).await;
        let root = dir();
        dotori_connectors::attachment::attachments_in(root.join("work").join("attachments"));
        let record_folder = root.join("record");
        let topics = Topics::new(root.join("topics.sqlite3"));
        let topic = topics.add("개발", 100).expect("dev").id;
        let (app, _) = AppChannel::bind().expect("bound");
        let tools = TopicTools {
            topics,
            app: Arc::new(app),
            record_folder: record_folder.clone(),
            routines: Routines::new(root.join("routines.sqlite3"), root.join("routines")),
            turn: Arc::new(OwnerTurn::default()),
            deliver: mpsc::unbounded_channel().0,
            pcs: Arc::clone(&home.tools),
        };
        let mut asked = heard("m1", "이거 봐 줘");
        if let Entry::Heard { message, .. } = &mut asked {
            message.content =
                Content::with_attachments("이거 봐 줘", vec![on(Path::new("/a.txt"), None, 4)])
                    .expect("a file");
        }
        let said = Entry::Acted {
            actions: vec![Action::Say {
                thread: ThreadRef::new(0),
                content: Content::with_attachments("", vec![on(Path::new("/b.png"), None, 5)])
                    .expect("a file"),
                privately: false,
            }],
            answered: 1,
            trace: None,
            more: false,
        };
        let made = Entry::SubSessionReturned {
            spec: SubSessionSpec {
                id: String::from("run-1"),
                title: String::from("화면 찍기"),
                ..SubSessionSpec::default()
            },
            outcome: SubSessionOutcome::Finished(String::from("찍었어요")),
            session: None,
            files: ResultFiles {
                kept: vec![ResultFile {
                    name: String::from("shot.png"),
                    size: 6,
                }],
                missed: Vec::new(),
            },
            ran: None,
        };
        for (device, second, entry) in [
            ("told-office", 1, asked),
            ("told-office", 2, made),
            ("told-home", 3, said),
        ] {
            SqliteStore::new(record_folder.clone(), device)
                .append(vec![Record {
                    at: UNIX_EPOCH + Duration::from_secs(1_767_225_600 + second),
                    entry,
                    topic: Some(topic.clone()),
                }])
                .await
                .expect("kept");
        }

        let read = asked_from(owner_origin(), tools.run(READ, &json!({ "topic": "개발" })))
            .await
            .expect("read");

        let read: Value = serde_json::from_str(&read).expect("json");
        let files: Vec<&Value> = read["messages"]
            .as_array()
            .expect("messages")
            .iter()
            .map(|message| &message["files"])
            .collect();
        let shot = result_file("run-1", "shot.png").expect("a place");
        assert_eq!(
            files,
            [
                &json!([{ "path": "/a.txt", "bytes": 4, "pc": "told-office" }]),
                &json!([{ "path": shot, "bytes": 6, "pc": "told-home" }]),
                &json!([{ "path": "/b.png", "bytes": 5, "pc": "told-home" }]),
            ]
        );
        assert_eq!(read["messages"][1]["title"], "화면 찍기");
    }
}
