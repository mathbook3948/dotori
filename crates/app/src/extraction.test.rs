use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::UNIX_EPOCH;

use dotori_connectors::record::sqlite::SqliteStore;
use dotori_core::conversation::Action;
use dotori_core::conversation::MessageRef;
use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionSpec;
use dotori_memory::Area;
use dotori_memory::Embedding;
use dotori_memory::LocalModel;
use dotori_memory::MemoryConfig;

use super::*;
use crate::tidy;

const AT_MS: u64 = 1_767_225_600_000;

type Answer = Box<dyn Fn(&TaskRequest) -> Result<String, ModelError> + Send + Sync>;

struct Scripted {
    answer: Answer,
    asked: Mutex<Vec<TaskRequest>>,
    before_answer: Mutex<Option<BoxFuture<'static, ()>>>,
}

impl Scripted {
    fn new(
        answer: impl Fn(&TaskRequest) -> Result<String, ModelError> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            answer: Box::new(answer),
            asked: Mutex::default(),
            before_answer: Mutex::default(),
        })
    }

    fn answering(facts: Value) -> Arc<Self> {
        Self::new(move |_| Ok(json!({ "facts": facts }).to_string()))
    }

    fn asked(&self) -> Vec<TaskRequest> {
        self.asked.lock().expect("unpoisoned").clone()
    }
}

impl Model for Scripted {
    fn complete(&self, _: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        Box::pin(async { panic!("extraction never talks in the conversation") })
    }

    fn task(&self, request: TaskRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        let before = self.before_answer.lock().expect("unpoisoned").take();
        Box::pin(async move {
            if let Some(before) = before {
                before.await;
            }
            let answer = (self.answer)(&request).map(|answer| {
                if request.tool.name.as_str() == TOOL {
                    entered(&answer, request.input.matches("<owner id=").count())
                } else {
                    answer
                }
            });
            self.asked.lock().expect("unpoisoned").push(request);
            answer
        })
    }
}

pub(super) fn found(id: &str, text: &str, about: &[&str]) -> FoundFact {
    FoundFact {
        id: id.to_owned(),
        text: text.to_owned(),
        valid_from_ms: 0,
        valid_to_ms: None,
        source: FactSource::Extracted,
        created_ms: 0,
        about: about.iter().map(|name| (*name).to_owned()).collect(),
        evidence: Vec::new(),
    }
}

fn entered(answer: &str, messages: usize) -> String {
    let Ok(Value::Object(mut answer)) = serde_json::from_str(answer) else {
        return answer.to_owned();
    };
    let Some(Value::Array(facts)) = answer.remove("facts") else {
        return Value::Object(answer).to_string();
    };
    let mut entries: Vec<(String, Vec<Value>)> = (1..=messages)
        .map(|n| (format!("m{n}"), Vec::new()))
        .collect();
    for mut fact in facts {
        let first = fact["evidence"][0].as_str().unwrap_or_default().to_owned();
        if fact.get("said").is_none() {
            fact["said"] = json!("stated");
        }
        match entries.iter_mut().find(|(id, _)| *id == first) {
            Some((_, facts)) => facts.push(fact),
            None => entries.push((first, vec![fact])),
        }
    }
    answer.insert(
        String::from("messages"),
        entries
            .into_iter()
            .map(|(id, facts)| json!({ "id": id, "facts": facts }))
            .collect(),
    );
    Value::Object(answer).to_string()
}

fn decide(
    answer: &str,
    batch: &Batch,
    known: &[FoundFact],
    entities: &[EntityCard],
    zone: &TimeZone,
) -> Result<Vec<Extracted>, String> {
    let shown = Shown {
        batch,
        known,
        entities,
        zone,
        input: "",
    };
    Found::read(&entered(answer, batch.owners.len()), &shown).map(|found| found.settle(known.len()))
}

fn nothing(request: &TaskRequest) -> Value {
    let facts: Vec<Value> = if request.tool.name.as_str() == sorting::TOOL {
        (1..=request.input.matches("<fact ").count())
            .map(|n| json!({ "fact": format!("f{n}"), "area": "life" }))
            .collect()
    } else {
        Vec::new()
    };
    json!({ "facts": facts, "merges": [] })
}

struct Setup {
    folder: PathBuf,
    store: SqliteStore,
    memory: Arc<Memory>,
    routines: Arc<Routines>,
    said: usize,
    topic: Option<String>,
}

impl Setup {
    fn new() -> Self {
        let folder = dotori_testing::folder("extraction");
        let routines = Routines::new(folder.join("routines.sqlite3"), folder.join("routines"));
        routines.set_zone(Some("UTC"), 0).expect("a zone");
        Self {
            store: SqliteStore::new(folder.join("record"), "here"),
            memory: Memory::new(MemoryConfig {
                record: folder.join("record"),
                graph: folder.join("graph.rhizodb"),
                dictionaries: folder.join("dictionaries"),
                embedding: None,
                follows: false,
                read_only: false,
            }),
            routines,
            folder,
            said: 0,
            topic: None,
        }
    }

    fn extraction(&self, model: &Arc<Scripted>) -> Extraction {
        Extraction::new(
            Arc::clone(&self.memory),
            Arc::clone(model) as Arc<dyn Model>,
            Arc::clone(&self.routines),
        )
    }

    async fn keep(&mut self, entry: Entry) {
        self.said += 1;
        self.store
            .append(vec![Record {
                at: UNIX_EPOCH + Duration::from_millis(AT_MS + self.said as u64 * 60_000),
                entry,
                topic: self.topic.clone(),
            }])
            .await
            .expect("recorded");
    }

    async fn owner(&mut self, text: &str) -> String {
        self.heard("app", text).await
    }

    async fn heard(&mut self, channel: &str, text: &str) -> String {
        self.typed(channel, text, None).await
    }

    async fn typed(&mut self, channel: &str, text: &str, pc: Option<&str>) -> String {
        let id = format!("msg{}", self.said);
        let entry = Entry::Heard {
            thread: ThreadRef::new(0),
            message: Message {
                id: ExternalMessageId::new(id.as_str()),
                address: Address {
                    channel: ChannelId::parse(channel).expect("valid"),
                    place: Place::new("main"),
                },
                sender: Sender {
                    id: ExternalUserId::new("u"),
                    name: String::from("소라"),
                    role: Role::Owner,
                },
                content: Content::parse(text).expect("non-empty"),
                audience: None,
                at: None,
                host: None,
                pc: pc.map(str::to_owned),
            },
        };
        self.keep(entry).await;
        self.store
            .heard(channel, &id)
            .await
            .expect("read")
            .expect("kept")
    }

    async fn dotori(&mut self, text: &str) {
        self.keep(Entry::Acted {
            actions: vec![Action::Say {
                thread: ThreadRef::new(0),
                content: Content::parse(String::from(text)).expect("words"),
                privately: false,
            }],
            answered: 0,
            trace: None,
            more: false,
        })
        .await;
    }

    async fn result(&mut self, text: &str) {
        self.keep(Entry::SubSessionReturned {
            spec: SubSessionSpec {
                title: String::from("검색"),
                brief: String::from("찾아 줘"),
                ..SubSessionSpec::default()
            },
            outcome: SubSessionOutcome::Finished(String::from(text)),
            session: None,
            files: dotori_core::sub_session::ResultFiles::default(),
            ran: None,
        })
        .await;
    }

    async fn unread(&self) -> usize {
        self.memory.unextracted(100).await.expect("read").len()
    }

    async fn facts(&self, query: &str) -> Vec<FoundFact> {
        self.memory
            .search_facts(String::from(query), 10)
            .await
            .expect("searched")
            .facts
    }
}

#[tokio::test]
async fn a_fact_the_owner_stated_is_kept_resting_on_their_message() {
    let mut setup = Setup::new();
    let said = setup.owner("우리 엄마 생일은 5월 3일이야").await;
    setup.dotori("5월 3일로 기억해 둘게요").await;
    let model = Scripted::new(|_| {
        Ok(json!({
            "entities": [
                { "id": "n1", "kind": "person", "name": "엄마" },
                { "id": "n2", "kind": "planet", "name": "화성" }
            ],
            "facts": [{
                "text": "엄마 생일은 5월 3일이다",
                "scope": "life",
                "evidence": ["m1"],
                "about": ["n1", "n2", "n9"]
            }]
        })
        .to_string())
    });
    let recorded = setup.store.load().await.expect("loaded").len();

    assert!(setup.extraction(&model).batch().await.expect("read"));

    let facts = setup.facts("엄마 생일").await;
    assert_eq!(facts.len(), 1);
    assert_eq!(facts[0].text, "엄마 생일은 5월 3일이다");
    assert_eq!(facts[0].evidence, [said]);
    assert_eq!(facts[0].source, FactSource::Extracted);
    assert_eq!(facts[0].about, ["엄마"]);
    assert_eq!(facts[0].valid_from_ms, (AT_MS + 60_000) as i64);
    assert_eq!(setup.unread().await, 0);
    assert_eq!(
        setup.store.load().await.expect("loaded").len(),
        recorded,
        "the raw record keeps nothing of extraction"
    );
    let asked = &model.asked()[0];
    assert_eq!(asked.tool.name, TOOL);
    assert!(asked.instructions.contains("Never record what only dotori"));
    assert!(
        asked.input.contains(
            "<owner id=\"m1\" time=\"2026-01-01 Thu 00:01\">\n우리 엄마 생일은 5월 3일이야\n</owner>"
        ),
        "{}",
        asked.input
    );
    assert!(asked.input.contains("<dotori time="));
    assert!(
        !setup.extraction(&model).batch().await.expect("read"),
        "nothing left"
    );
}

#[tokio::test]
async fn the_owners_words_name_the_pc_they_were_typed_on() {
    let mut setup = Setup::new();
    setup
        .typed("app", "이 PC는 회사 PC야", Some("desktop-example"))
        .await;
    let model = Scripted::answering(json!([]));

    assert!(setup.extraction(&model).batch().await.expect("read"));

    let asked = &model.asked()[0];
    assert!(
        asked.input.contains(
            "<owner id=\"m1\" time=\"2026-01-01 Thu 00:01\" pc=\"desktop-example\">\n이 PC는 회사 PC야\n</owner>"
        ),
        "{}",
        asked.input
    );
    assert!(
        asked
            .instructions
            .contains("name the PC an <owner> line was typed on")
    );
}

#[tokio::test]
async fn what_only_dotori_or_a_result_said_is_never_kept() {
    let mut setup = Setup::new();
    setup.owner("엄마한테 뭐 선물하지").await;
    setup.dotori("엄마는 커피를 좋아하세요").await;
    setup.result("어머니 선물 순위: 1위 커피").await;
    let model = Scripted::answering(json!([
        { "text": "엄마는 커피를 좋아한다", "scope": "life", "evidence": ["m2"] },
        { "text": "엄마 선물 1위는 커피다", "scope": "life", "evidence": [] },
        { "text": "엄마는 차를 좋아한다", "scope": "life", "evidence": ["r1"] }
    ]));

    assert!(setup.extraction(&model).batch().await.expect("read"));

    assert!(setup.facts("엄마 커피 차 선물").await.is_empty());
    assert_eq!(setup.unread().await, 0);
    let input = &model.asked()[0].input;
    assert!(input.contains("<result time="), "{input}");
    assert_eq!(input.matches("<owner ").count(), 1);
}

#[tokio::test]
async fn a_changed_fact_replaces_the_known_one() {
    let mut setup = Setup::new();
    setup.owner("엄마는 서울에 사셔").await;
    let model = Scripted::new(|request| {
        let facts = if request.input.contains("<fact id=\"f1\"") {
            json!([{ "text": "엄마는 부산에 산다", "scope": "life", "evidence": ["m1"], "replaces": "f1", "valid_from": "2026-01-02" }])
        } else {
            json!([{ "text": "엄마는 서울에 산다", "scope": "life", "evidence": ["m1"] }])
        };
        Ok(json!({ "facts": facts }).to_string())
    });
    setup.extraction(&model).batch().await.expect("read");
    setup.owner("엄마 부산으로 이사 가셨어").await;

    setup.extraction(&model).batch().await.expect("read");

    let input = &model.asked()[1].input;
    assert!(input.contains("엄마는 서울에 산다</fact>"), "{input}");
    let facts = setup.facts("엄마 서울 부산").await;
    let seoul = facts
        .iter()
        .find(|fact| fact.text.contains("서울"))
        .expect("seoul");
    let busan = facts
        .iter()
        .find(|fact| fact.text.contains("부산"))
        .expect("busan");
    assert_eq!(busan.valid_to_ms, None);
    assert_eq!(seoul.valid_to_ms, Some(busan.valid_from_ms));
    assert_eq!(busan.valid_from_ms, 1_767_312_000_000);
}

#[tokio::test]
async fn a_correction_dotori_noted_down_itself_still_ends_the_fact_it_corrects() {
    let mut setup = Setup::new();
    setup.owner("도자기 공방은 3월 18일에 시작했어").await;
    let wrong = Scripted::answering(json!([
        { "text": "도자기 공방을 3월 18일에 시작했다", "scope": "life", "evidence": ["m1"] }
    ]));
    setup.extraction(&wrong).batch().await.expect("read");
    let message = setup.owner("아 공방 시작한 날은 3월 17일이야").await;
    assert_ne!(setup.unread().await, 0);
    setup
        .memory
        .add_fact(NewFact {
            text: String::from("공방 수업 시작일은 3월 17일이다"),
            valid_from_ms: 1_767_400_000_000,
            source: FactSource::Told,
            about: vec![named("organization", "Pottery House")],
            mentions: Vec::new(),
            evidence: vec![message],
            style: fact_style::STYLE,
        })
        .await
        .expect("told");
    let model = Scripted::new(|request| {
        let id = |text: &str| {
            let line = request
                .input
                .lines()
                .find(|line| line.starts_with("<fact id=") && line.contains(text))
                .expect("shown");
            line.split('"').nth(1).expect("id").to_owned()
        };
        Ok(json!({ "facts": [{
            "text": "도자기 공방을 3월 17일에 시작했다",
            "scope": "life",
            "evidence": ["m1"],
            "replaces": id("3월 18일"),
            "known": id("3월 17일")
        }] })
        .to_string())
    });

    setup.extraction(&model).batch().await.expect("read");

    let facts = setup.facts("도자기 공방 시작").await;
    assert_eq!(facts.len(), 2, "{facts:?}");
    for fact in facts {
        assert_eq!(fact.valid_to_ms.is_some(), fact.text.contains("18일"));
    }
}

#[tokio::test]
async fn a_message_that_leaves_out_what_changed_shows_the_fact_the_line_before_it_names() {
    let mut setup = Setup::new();
    setup.owner("도자기 공방 수업은 화요일이야").await;
    let model = Scripted::new(|request| {
        let facts = if request.input.contains("<fact id=\"f1\"") {
            json!([{ "text": "도자기 공방 수업은 금요일이다", "scope": "life", "evidence": ["m1"], "replaces": "f1" }])
        } else {
            json!([{ "text": "도자기 공방 수업은 화요일이다", "scope": "life", "evidence": ["m1"] }])
        };
        Ok(json!({ "facts": facts }).to_string())
    });
    setup.extraction(&model).batch().await.expect("read");
    setup.dotori("내일 도자기 공방 가시는 날이에요").await;
    setup.owner("금요일로 바뀌었어").await;

    setup.extraction(&model).batch().await.expect("read");

    let facts = setup.facts("도자기 공방 수업").await;
    let tuesday = facts
        .iter()
        .find(|fact| fact.text.contains("화요일"))
        .expect("tuesday");
    assert!(tuesday.valid_to_ms.is_some());
}

#[tokio::test]
async fn a_message_that_opens_a_batch_is_read_after_the_lines_before_it() {
    let mut setup = Setup::new();
    setup.owner("도자기 공방 수업은 화요일이야").await;
    setup.dotori("도자기 공방 수업을 적어 둘게요").await;
    let first = Scripted::answering(json!([
        { "text": "도자기 공방 수업은 화요일이다", "scope": "life", "evidence": ["m1"] }
    ]));
    setup.extraction(&first).batch().await.expect("read");
    setup.owner("금요일로 바뀌었어").await;
    let model = Scripted::answering(json!([
        { "text": "도자기 공방 수업은 금요일이다", "scope": "life", "evidence": ["m1"], "replaces": "f1" }
    ]));

    setup.extraction(&model).batch().await.expect("read");

    assert!(!first.asked()[0].input.contains("<earlier>"));
    let asked = model.asked();
    let input = &asked[0].input;
    let (earlier, part) = input.split_once("</earlier>").expect("earlier lines");
    assert!(earlier.contains("도자기 공방 수업은 화요일이야"));
    assert!(earlier.contains("도자기 공방 수업을 적어 둘게요"));
    assert!(!earlier.contains("<owner id="));
    assert!(part.contains("<owner id=\"m1\"") && part.contains("금요일로 바뀌었어"));
    let facts = setup.facts("도자기 공방 수업").await;
    let tuesday = facts
        .iter()
        .find(|fact| fact.text.contains("화요일"))
        .expect("tuesday");
    assert!(tuesday.valid_to_ms.is_some());
}

#[tokio::test]
async fn each_channel_is_read_as_a_conversation_of_its_own() {
    let mut setup = Setup::new();
    for (topic, text) in [
        (None, "점심은 김밥으로 할게"),
        (Some("baseball"), "야구 표는 3월 6일이야"),
    ] {
        setup.topic = topic.map(str::to_owned);
        setup.owner(text).await;
    }
    setup
        .extraction(&Scripted::answering(json!([])))
        .batch()
        .await
        .expect("read");
    for (topic, text) in [
        (Some("work"), "발표 자료는 31일까지야"),
        (Some("baseball"), "그거 20일로 바뀌었어"),
        (Some("work"), "발표는 내가 해"),
    ] {
        setup.topic = topic.map(str::to_owned);
        setup.owner(text).await;
    }
    let model = Scripted::answering(json!([]));

    setup.extraction(&model).batch().await.expect("read");

    let asked = model.asked();
    let parts: Vec<&str> = asked[0].input.split("<conversation>").skip(1).collect();
    assert_eq!(parts.len(), 2);
    assert!(parts[0].contains("발표 자료는 31일까지야"));
    assert!(parts[0].contains("id=\"m2\"") && parts[0].contains("발표는 내가 해"));
    assert!(!parts[0].contains("<earlier>"));
    let (earlier, part) = parts[1].split_once("</earlier>").expect("earlier lines");
    assert!(earlier.contains("야구 표는 3월 6일이야") && !earlier.contains("김밥"));
    assert!(part.contains("id=\"m3\"") && part.contains("그거 20일로 바뀌었어"));
}

#[tokio::test]
async fn a_fact_already_known_rests_on_the_new_message_too() {
    let mut setup = Setup::new();
    let first = setup.owner("나 커피는 아이스로 마셔").await;
    let model = Scripted::answering(
        json!([{ "text": "커피는 아이스로 마신다", "scope": "life", "evidence": ["m1"] }]),
    );
    setup.extraction(&model).batch().await.expect("read");
    let second = setup.owner("커피는 늘 아이스야").await;

    setup.extraction(&model).batch().await.expect("read");

    let facts = setup.facts("커피 아이스").await;
    assert_eq!(facts.len(), 1);
    let mut evidence = vec![first, second];
    evidence.sort();
    assert_eq!(facts[0].evidence, evidence);
}

#[tokio::test]
async fn a_batch_without_the_owners_words_is_read_without_the_model() {
    let mut setup = Setup::new();
    setup.dotori("좋은 아침이에요").await;
    setup.heard(ROUTINE, "매일 아침 날씨 알려 주기").await;
    setup.heard(GREETING, "인사해 줘").await;
    let model = Scripted::answering(json!([]));

    assert!(setup.extraction(&model).batch().await.expect("read"));

    assert!(model.asked().is_empty());
    assert_eq!(setup.unread().await, 0);
}

#[tokio::test]
async fn a_batch_that_fails_stays_unread() {
    let mut setup = Setup::new();
    setup.owner("엄마 생일은 5월 3일이야").await;
    let refused = Scripted::new(|_| Err(ModelError::other("overloaded")));
    let garbled = Scripted::new(|_| Ok(String::from("not json")));

    assert!(setup.extraction(&refused).batch().await.is_err());
    assert!(setup.extraction(&garbled).batch().await.is_err());

    assert_eq!(setup.unread().await, 1);
}

#[tokio::test]
async fn evidence_erased_while_the_model_thinks_is_not_kept() {
    let mut setup = Setup::new();
    let erased = setup.owner("엄마 생일은 5월 3일이야").await;
    let kept = setup.owner("아빠 생일은 9월 9일이야").await;
    let model = Scripted::answering(json!([
        { "text": "엄마 생일은 5월 3일이다", "scope": "life", "evidence": ["m1"] },
        { "text": "아빠 생일은 9월 9일이다", "scope": "life", "evidence": ["m2", "m1"] }
    ]));
    let store = setup.store.clone();
    *model.before_answer.lock().expect("unpoisoned") = Some(Box::pin(async move {
        store
            .forget(vec![erased], Vec::new())
            .await
            .expect("forgot");
    }));

    setup.extraction(&model).batch().await.expect("read");

    let facts = setup.facts("엄마 아빠 생일").await;
    assert_eq!(facts.len(), 1);
    assert_eq!(facts[0].text, "아빠 생일은 9월 9일이다");
    assert_eq!(facts[0].evidence, [kept]);
}

fn known(n: usize) -> Vec<FoundFact> {
    (1..=n)
        .map(|n| FoundFact {
            id: format!("fact-{n}"),
            text: format!("사실 {n}"),
            valid_from_ms: 0,
            valid_to_ms: None,
            source: FactSource::Told,
            created_ms: 0,
            about: Vec::new(),
            evidence: Vec::new(),
        })
        .collect()
}

fn batch_of_one() -> Batch {
    Batch {
        read: vec![String::from("r1")],
        owners: vec![(String::from("r1"), 1_000)],
        parts: Vec::new(),
    }
}

#[test]
fn every_message_of_a_long_part_shows_its_nearest_fact() {
    let facts = known(200);
    let mut each: Vec<Vec<FoundFact>> = facts[..125].chunks(5).map(<[_]>::to_vec).collect();
    each.push(vec![facts[0].clone(), facts[150].clone()]);

    let shown = nearest_of_each(each);

    assert_eq!(shown.len(), RELATED);
    let ids: Vec<&str> = shown.iter().map(|fact| fact.id.as_str()).collect();
    for nearest in (1..=125).step_by(5) {
        assert!(ids.contains(&format!("fact-{nearest}").as_str()));
    }
    assert_eq!(ids.iter().filter(|id| **id == "fact-1").count(), 1);
}

#[test]
fn a_short_part_shows_as_many_known_facts_as_a_long_one() {
    assert_eq!(most_each(1), 30);
    assert_eq!(most_each(2), 15);
    assert_eq!(most_each(6), 5);
    assert_eq!(most_each(100), 5);
}

#[test]
fn ending_more_than_three_or_over_half_of_the_shown_facts_is_too_many() {
    assert!(!ends_too_many(1, 1), "one change always goes through");
    assert!(!ends_too_many(2, 4));
    assert!(ends_too_many(2, 3));
    assert!(!ends_too_many(3, 6));
    assert!(ends_too_many(3, 5));
    assert!(ends_too_many(4, 30));
}

#[test]
fn an_answer_that_ends_too_many_facts_replaces_none_and_keeps_what_lasts() {
    let known = known(10);
    let answer = json!({ "facts": [
        { "text": "새 사실 1", "scope": "life", "evidence": ["m1"], "replaces": "f1" },
        { "text": "새 사실 2", "scope": "life", "evidence": ["m1"], "replaces": "f2" },
        { "text": "새 사실 3", "scope": "life", "evidence": ["m1"], "replaces": "f3" },
        { "text": "새 사실 4", "scope": "life", "evidence": ["m1"], "replaces": "f4" },
        { "text": "하던 일의 새 개수", "scope": "task", "evidence": ["m1"], "replaces": "f5" },
        { "text": "따로 된 사실", "scope": "life", "evidence": ["m1"] }
    ]})
    .to_string();

    let found = decide(&answer, &batch_of_one(), &known, &[], &TimeZone::UTC).expect("read");

    let texts: Vec<&str> = found.iter().map(|found| found.fact.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "새 사실 1",
            "새 사실 2",
            "새 사실 3",
            "새 사실 4",
            "따로 된 사실"
        ]
    );
    assert!(found.iter().all(|found| found.replaces.is_none()));
    let three = json!({ "facts": [
        { "text": "새 사실 1", "scope": "life", "evidence": ["m1"], "replaces": "f1" },
        { "text": "새 사실 2", "scope": "life", "evidence": ["m1"], "replaces": "f2" },
        { "text": "새 사실 2", "scope": "life", "evidence": ["m1"], "replaces": "f2" },
        { "text": "새 사실 3", "scope": "life", "evidence": ["m1"], "replaces": "f3" }
    ]})
    .to_string();
    let replaced: Vec<Option<String>> =
        decide(&three, &batch_of_one(), &known, &[], &TimeZone::UTC)
            .expect("read")
            .into_iter()
            .map(|found| found.replaces)
            .collect();
    assert_eq!(
        replaced,
        ["fact-1", "fact-2", "fact-2", "fact-3"].map(|id| Some(String::from(id)))
    );
}

#[test]
fn a_replacement_of_a_fact_never_shown_is_dropped_and_the_fact_kept() {
    let answer = json!({ "facts": [
        { "text": "새 사실", "scope": "life", "evidence": ["m1"], "replaces": "f3" },
        { "text": "다른 사실", "scope": "life", "evidence": ["m1"], "replaces": "fact-1" }
    ]})
    .to_string();

    let found = decide(&answer, &batch_of_one(), &known(2), &[], &TimeZone::UTC).expect("read");

    assert_eq!(
        found
            .iter()
            .map(|found| (found.fact.text.as_str(), found.replaces.clone()))
            .collect::<Vec<_>>(),
        [("새 사실", None), ("다른 사실", None)]
    );
}

#[test]
fn a_failure_waits_twice_as_long_each_time_up_to_the_longest() {
    let timing = Timing::DEFAULT;
    assert_eq!(timing.after(1), Duration::from_secs(15 * 60));
    assert_eq!(timing.after(2), Duration::from_secs(30 * 60));
    assert_eq!(timing.after(40), Duration::from_secs(8 * 60 * 60));
}

#[tokio::test]
async fn a_message_the_answer_leaves_out_is_asked_about_again() {
    let mut setup = Setup::new();
    let first = setup.owner("나 누리상사 다녀").await;
    let second = setup
        .owner("다음 주에 여권 신청해야 하는데 날씨 어때?")
        .await;
    let model = Scripted::new(|request| {
        let messages = if request.input.contains("<again>") {
            json!([
                { "id": "m1", "facts": [{ "text": "다시 적은 사실", "said": "stated", "scope": "life" }] },
                { "id": "m2", "facts": [{ "text": "여권을 신청할 계획이다", "said": "stated", "scope": "life" }] }
            ])
        } else {
            json!([{ "id": "m1", "facts": [{ "text": "누리상사에서 일한다", "said": "stated", "scope": "life" }] }])
        };
        Ok(json!({ "messages": messages }).to_string())
    });

    assert!(setup.extraction(&model).batch().await.expect("read"));

    let asked = model.asked();
    assert_eq!(asked.len(), 2);
    assert!(
        asked[1].input.ends_with(&format!(
            "<found>\n<fact>누리상사에서 일한다</fact>\n</found>\n<again>\n<message id=\"m2\">{LEFT_OUT}</message>\n</again>"
        )),
        "{}",
        asked[1].input
    );
    assert_eq!(setup.facts("누리상사").await[0].evidence, [first]);
    assert_eq!(setup.facts("여권").await[0].evidence, [second]);
    assert!(
        setup
            .facts("다시 적은 사실")
            .await
            .iter()
            .all(|fact| fact.text != "다시 적은 사실"),
        "a message that was answered is not read anew"
    );
    assert_eq!(setup.unread().await, 0);
}

#[tokio::test]
async fn a_message_left_out_twice_or_a_second_answer_that_fails_keeps_the_first() {
    for garbled in [false, true] {
        let mut setup = Setup::new();
        setup.owner("나 누리상사 다녀").await;
        setup.owner("고마워").await;
        let model = Scripted::new(move |request| {
            if garbled && request.input.contains("<again>") {
                return Ok(String::from("not json"));
            }
            Ok(json!({ "messages": [
                { "id": "m1", "facts": [{ "text": "누리상사에서 일한다", "said": "stated", "scope": "life" }] }
            ]})
            .to_string())
        });

        assert!(setup.extraction(&model).batch().await.expect("read"));

        assert_eq!(model.asked().len(), 2);
        assert_eq!(setup.facts("누리상사").await.len(), 1);
        assert_eq!(setup.unread().await, 0);
    }
}

#[tokio::test]
async fn a_fact_with_letters_nothing_shown_has_or_too_long_is_written_again() {
    let long = "가".repeat(MAX_LENGTH + 1);
    for (wrong, why) in [("회의실은 三층에 있다", STRAY_LETTERS), (&long, TOO_LONG)] {
        let mut setup = Setup::new();
        setup.owner("회의실은 삼층이야").await;
        let wrong = String::from(wrong);
        let model = Scripted::new(move |request| {
            let text = if request.input.contains("<again>") {
                "회의실은 삼층에 있다"
            } else {
                &wrong
            };
            Ok(
                json!({ "facts": [{ "text": text, "scope": "life", "evidence": ["m1"] }] })
                    .to_string(),
            )
        });

        assert!(setup.extraction(&model).batch().await.expect("read"));

        assert!(model.asked()[1].input.contains(why));
        let facts = setup.facts("회의실").await;
        assert_eq!(
            facts
                .iter()
                .map(|fact| fact.text.as_str())
                .collect::<Vec<_>>(),
            ["회의실은 삼층에 있다"]
        );
    }
}

#[test]
fn letters_are_stray_only_when_nothing_shown_has_them() {
    assert!(!has_stray_letters("Café 예약은 7시다 😀", ""));
    assert!(has_stray_letters("東京에 간다", "도쿄 갈 거야"));
    assert!(!has_stray_letters("東京에 간다", "東京 갈 거야"));
}

#[tokio::test]
async fn facts_that_share_one_of_their_things_meet_there_once_put_in_parts() {
    let mut setup = Setup::new();
    setup.owner("커피는 아이스, 빵은 호밀빵").await;
    setup.owner("빵은 호밀빵, 차는 보리차").await;
    let facts = [
        "커피는 아이스로 마시고 빵은 호밀빵을 먹는다",
        "빵은 호밀빵을 먹고 차는 보리차를 마신다",
    ];
    let model = Scripted::new(move |request| {
        if request.tool.name.as_str() == TOOL {
            return Ok(json!({ "facts": [
                { "text": facts[0], "scope": "life", "evidence": ["m1"] },
                { "text": facts[1], "scope": "life", "evidence": ["m2"] }
            ]})
            .to_string());
        }
        let shown: Vec<&str> = request
            .input
            .split("<fact id=")
            .skip(1)
            .filter_map(|fact| fact.lines().nth(1))
            .collect();
        let parts = if shown[0] == facts[0] {
            json!(["커피는 아이스로 마신다", "빵은 호밀빵을 먹는다"])
        } else if shown[0] == facts[1] {
            json!(["빵은 호밀빵으로 먹는다", "차는 보리차를 마신다"])
        } else {
            json!([])
        };
        let same = shown
            .iter()
            .skip(1)
            .position(|other| shown[0].starts_with("빵은") && other.starts_with("빵은 호밀빵으로"));
        let merges = match same {
            Some(n) if parts == json!([]) => {
                json!([{ "keep": "f1", "same": [format!("f{}", n + 2)] }])
            }
            _ => json!([]),
        };
        Ok(json!({ "parts": parts, "merges": merges, "scope": "life" }).to_string())
    });
    let extraction = setup.extraction(&model);
    extraction.batch().await.expect("read");

    while extraction.tidy().await.expect("tidied") {}

    let mut live: Vec<String> = setup
        .memory
        .latest_facts(10)
        .expect("listed")
        .into_iter()
        .map(|fact| fact.text)
        .collect();
    live.sort();
    assert_eq!(live.len(), 3, "{live:?}");
    assert!(live[0].starts_with("빵은 호밀빵"));
    assert_eq!(
        live[1..],
        ["차는 보리차를 마신다", "커피는 아이스로 마신다"]
    );
}

#[test]
fn a_flood_of_facts_from_one_batch_is_cut() {
    let facts: Vec<Value> = (0..MOST_KEPT + 5)
        .map(|n| json!({ "text": format!("사실 {n}"), "scope": "life", "evidence": ["m1"] }))
        .collect();
    let answer = json!({ "facts": facts }).to_string();

    let found = decide(&answer, &batch_of_one(), &[], &[], &TimeZone::UTC).expect("read");

    assert_eq!(found.len(), MOST_KEPT);
}

#[tokio::test]
async fn a_provider_that_goes_away_before_the_second_answer_leaves_the_batch_unread() {
    let mut setup = Setup::new();
    setup.owner("나 누리상사 다녀").await;
    setup.owner("다음 주에 여권 신청할 거야").await;
    let model = Scripted::new(|request| {
        if request.input.contains("<again>") {
            return Err(ModelError {
                failure: Failure::Unreachable,
                ..ModelError::other("gone")
            });
        }
        Ok(json!({ "messages": [{ "id": "m1", "facts": [] }] }).to_string())
    });

    assert!(setup.extraction(&model).batch().await.is_err());

    assert_eq!(
        setup.unread().await,
        2,
        "no message is counted as read unheard"
    );
}

#[test]
fn a_fact_of_one_piece_of_work_is_kept_only_when_it_changes_a_known_one() {
    let answer = json!({ "facts": [
        { "text": "표 머리글은 회색이다", "scope": "task", "evidence": ["m1"] },
        { "text": "표 열은 네 개다", "scope": "task", "evidence": ["m1"], "replaces": "f9" },
        { "text": "답은 짧게 한다", "scope": "dotori", "evidence": ["m1"], "replaces": "f1" },
        { "text": "시안 마감은 2026-01-15이다", "scope": "task", "evidence": ["m1"], "replaces": "f1" }
    ]})
    .to_string();

    let found = decide(&answer, &batch_of_one(), &known(1), &[], &TimeZone::UTC).expect("read");

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].fact.text, "시안 마감은 2026-01-15이다");
    assert!(found[0].replaces.is_some());
}

#[test]
fn only_what_the_owner_stated_is_kept() {
    let answer = json!({ "facts": [
        { "text": "고양이를 키운다", "scope": "life", "evidence": ["m1"] },
        { "text": "모임 사람은 넷이 전부다", "said": "asked", "scope": "life", "evidence": ["m1"] },
        { "text": "이사를 갈 것 같다", "said": "unsure", "scope": "life", "evidence": ["m1"] },
        { "text": "말한 방식이 없는 사실", "said": "", "scope": "life", "evidence": ["m1"] }
    ]})
    .to_string();

    let found = decide(&answer, &batch_of_one(), &[], &[], &TimeZone::UTC).expect("read");

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].fact.text, "고양이를 키운다");
}

const LONG: Duration = Duration::from_secs(3600);

async fn asked_within(model: &Scripted, count: usize, wait: Duration) -> bool {
    let until = Instant::now() + wait;
    while Instant::now() < until {
        if model.asked().len() >= count {
            return true;
        }
        time::sleep(Duration::from_millis(20)).await;
    }
    model.asked().len() >= count
}

#[tokio::test]
async fn extraction_runs_once_the_main_session_is_quiet() {
    let mut setup = Setup::new();
    setup.owner("엄마 생일은 5월 3일이야").await;
    let model = Scripted::answering(json!([]));
    let activity = Activity::new();
    let timing = Timing {
        quiet: Duration::from_millis(400),
        ..Timing::DEFAULT
    };
    let follow = tokio::spawn(follow(
        setup.extraction(&model),
        Arc::clone(&activity),
        || true,
        || async {},
        timing,
    ));

    for _ in 0..6 {
        activity.moved();
        time::sleep(Duration::from_millis(150)).await;
    }
    assert!(model.asked().is_empty(), "talking keeps it waiting");
    assert!(asked_within(&model, 1, Duration::from_secs(5)).await);
    assert_eq!(setup.unread().await, 0);
    follow.abort();
}

#[tokio::test]
async fn extraction_runs_when_the_main_session_writes_a_summary() {
    let mut setup = Setup::new();
    setup.owner("엄마 생일은 5월 3일이야").await;
    let model = Scripted::answering(json!([]));
    let activity = Activity::new();
    let timing = Timing {
        quiet: LONG,
        ..Timing::DEFAULT
    };
    let follow = tokio::spawn(follow(
        setup.extraction(&model),
        Arc::clone(&activity),
        || true,
        || async {},
        timing,
    ));
    activity.moved();
    time::sleep(Duration::from_millis(200)).await;
    assert!(model.asked().is_empty());

    activity.summarized();

    assert!(asked_within(&model, 1, Duration::from_secs(5)).await);
    follow.abort();
}

#[tokio::test]
async fn a_summary_written_before_this_pc_may_extract_is_made_up_for_once_it_may() {
    let mut setup = Setup::new();
    setup.owner("엄마 생일은 5월 3일이야").await;
    let model = Scripted::answering(json!([]));
    let activity = Activity::new();
    let main = watch::Sender::new(false);
    let timing = Timing {
        quiet: LONG,
        ..Timing::DEFAULT
    };
    let follow = {
        let (runs, gains) = (main.subscribe(), main.subscribe());
        tokio::spawn(follow(
            setup.extraction(&model),
            Arc::clone(&activity),
            move || *runs.borrow(),
            move || {
                let mut gains = gains.clone();
                async move {
                    let _ = gains.wait_for(|main| *main).await;
                }
            },
            timing,
        ))
    };

    activity.summarized();
    assert!(!asked_within(&model, 1, Duration::from_millis(500)).await);
    assert_eq!(setup.unread().await, 1);
    main.send_replace(true);

    assert!(asked_within(&model, 1, Duration::from_secs(5)).await);
    follow.abort();
}

#[tokio::test]
async fn after_a_failure_extraction_waits_and_then_tries_again_on_its_own() {
    let mut setup = Setup::new();
    setup.owner("엄마 생일은 5월 3일이야").await;
    let failing = Arc::new(AtomicBool::new(true));
    let model = {
        let failing = Arc::clone(&failing);
        Scripted::new(move |_| {
            if failing.load(Ordering::SeqCst) {
                Err(ModelError::other("overloaded"))
            } else {
                Ok(String::from(r#"{"facts":[]}"#))
            }
        })
    };
    let activity = Activity::new();
    let timing = Timing {
        quiet: Duration::from_millis(300),
        first_wait: Duration::from_millis(1500),
        last_wait: LONG,
    };
    let follow = tokio::spawn(follow(
        setup.extraction(&model),
        Arc::clone(&activity),
        || true,
        || async {},
        timing,
    ));

    assert!(asked_within(&model, 1, Duration::from_secs(5)).await);
    failing.store(false, Ordering::SeqCst);
    activity.summarized();
    assert!(
        !asked_within(&model, 2, Duration::from_millis(900)).await,
        "neither a summary nor a quiet time right after a failure tries again"
    );
    assert_eq!(setup.unread().await, 1);

    assert!(asked_within(&model, 2, Duration::from_secs(5)).await);
    let until = Instant::now() + Duration::from_secs(5);
    while setup.unread().await > 0 && Instant::now() < until {
        time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(setup.unread().await, 0);
    follow.abort();
}

fn unread(n: usize, role: &str, length: usize) -> RecordLine {
    RecordLine {
        id: format!("r{n}"),
        at_ms: n as i64,
        kind: String::from(if role == "assistant" {
            "acted"
        } else {
            "heard"
        }),
        channel: (role == "owner").then(|| String::from("app")),
        role: Some(String::from(role)),
        text: Some("가".repeat(length)),
        pc: None,
        topic: None,
    }
}

#[test]
fn a_narrowed_batch_holds_no_more_records_than_it_may() {
    let records: Vec<RecordLine> = (1..=8).map(|n| unread(n, "owner", 10)).collect();
    assert_eq!(Batch::of(&records, 3).read, ["r1", "r2", "r3"]);
}

#[tokio::test]
async fn a_batch_that_keeps_failing_narrows_until_its_first_record_is_read_alone() {
    let mut setup = Setup::new();
    let first = setup.owner("늘 거절되는 말").await;
    for n in 0..3 {
        setup.owner(&format!("엄마 생일은 5월 {n}일이야")).await;
    }
    let model = Scripted::new(|request: &TaskRequest| {
        if request.input.contains("늘 거절되는 말") {
            Err(ModelError::other("refused"))
        } else {
            Ok(json!({ "facts": [] }).to_string())
        }
    });
    let extraction = setup.extraction(&model);

    let mut sizes = Vec::new();
    while extraction.batch().await.is_err() {
        let asked = model.asked();
        sizes.push(
            asked
                .last()
                .expect("asked")
                .input
                .matches("<owner ")
                .count(),
        );
        assert!(sizes.len() < 10, "the batch narrows to its first record");
    }

    assert_eq!(sizes, [4, 2, 1, 1]);
    assert_eq!(
        setup.unread().await,
        3,
        "only {first} is read without its facts"
    );
    assert!(extraction.batch().await.expect("read"));
    assert_eq!(setup.unread().await, 0);

    setup.owner("아빠 생일은 6월 1일이야").await;
    let restarted = setup.extraction(&model);
    assert!(restarted.batch().await.is_err());
    assert!(
        restarted
            .batch()
            .await
            .expect("read without the lines before")
    );
    assert_eq!(setup.unread().await, 0);
}

#[tokio::test]
async fn a_provider_without_the_model_leaves_every_record_unread() {
    let mut setup = Setup::new();
    for n in 0..4 {
        setup.owner(&format!("엄마 생일은 5월 {n}일이야")).await;
    }
    let model = Scripted::new(|_| {
        Err(ModelError {
            failure: Failure::Missing,
            detail: String::from("no such model"),
        })
    });
    let extraction = setup.extraction(&model);

    for _ in 0..TRIES_ALONE * 3 {
        assert!(extraction.batch().await.is_err());
    }

    let shown: Vec<usize> = model
        .asked()
        .iter()
        .map(|asked| asked.input.matches("<owner ").count())
        .collect();
    assert_eq!(shown, vec![4; (TRIES_ALONE * 3) as usize]);
    assert_eq!(setup.unread().await, 4);
}

#[tokio::test]
async fn a_run_reads_no_more_than_its_most_batches() {
    let mut setup = Setup::new();
    for n in 0..=MOST_BATCHES {
        setup
            .owner(&format!("{n}{}", "가".repeat(BATCH_CHARS - 1)))
            .await;
    }
    let model = Scripted::answering(json!([]));
    let (_still, moved) = watch::channel(0);

    setup
        .extraction(&model)
        .run(&moved, &|| true)
        .await
        .expect("ran");

    assert_eq!(model.asked().len(), MOST_BATCHES);
    assert_eq!(setup.unread().await, 1);
}

#[test]
fn a_batch_holds_as_many_records_as_fit_in_its_characters() {
    let records: Vec<RecordLine> = (1..=8).map(|n| unread(n, "owner", 2_000)).collect();
    let batch = Batch::of(&records, usize::MAX);
    assert_eq!(batch.read.len(), 6);
    assert_eq!(batch.owners.len(), 6);

    let long = [unread(1, "owner", 50_000), unread(2, "owner", 10)];
    let batch = Batch::of(&long, usize::MAX);
    assert_eq!(batch.read, ["r1"], "a long message is cut to a whole batch");
    assert_eq!(
        batch.parts[0].lines[0].text.chars().count(),
        OWNER_LENGTH + 1
    );

    let replies: Vec<RecordLine> = (1..=30).map(|n| unread(n, "assistant", 500)).collect();
    let batch = Batch::of(&replies, usize::MAX);
    assert_eq!(batch.read.len(), 24);
    assert!(batch.owners.is_empty());
}

#[tokio::test]
async fn a_run_gives_way_when_the_main_session_moves() {
    let mut setup = Setup::new();
    for n in 0..8 {
        setup.owner(&format!("{n}{}", "가".repeat(1_999))).await;
    }
    let model = Scripted::answering(json!([]));
    let activity = Activity::new();
    {
        let activity = Arc::clone(&activity);
        *model.before_answer.lock().expect("unpoisoned") =
            Some(Box::pin(async move { activity.moved() }));
    }
    let timing = Timing {
        quiet: LONG,
        ..Timing::DEFAULT
    };
    let follow = tokio::spawn(follow(
        setup.extraction(&model),
        Arc::clone(&activity),
        || true,
        || async {},
        timing,
    ));

    activity.summarized();
    assert!(asked_within(&model, 1, Duration::from_secs(5)).await);
    assert!(!asked_within(&model, 2, Duration::from_millis(500)).await);
    assert_eq!(setup.unread().await, 2);
    activity.summarized();

    assert!(asked_within(&model, 2, Duration::from_secs(5)).await);
    follow.abort();
}

#[tokio::test]
async fn a_summary_reads_records_even_when_the_owner_speaks_just_as_the_run_starts() {
    let mut setup = Setup::new();
    setup.owner("엄마 생일은 5월 3일이야").await;
    let model = Scripted::answering(json!([]));
    let activity = Activity::new();
    let timing = Timing {
        quiet: LONG,
        ..Timing::DEFAULT
    };
    let speaking = Arc::clone(&activity);
    let follow = tokio::spawn(follow(
        setup.extraction(&model),
        Arc::clone(&activity),
        move || {
            speaking.moved();
            true
        },
        || async {},
        timing,
    ));

    activity.summarized();

    assert!(asked_within(&model, 1, Duration::from_secs(5)).await);
    follow.abort();
}

struct Gated {
    store: SqliteStore,
    opens: Notify,
}

impl RecordStore for Gated {
    fn load(&self) -> BoxFuture<'_, Result<Vec<Record>, RecordError>> {
        self.store.load()
    }

    fn append(&self, records: Vec<Record>) -> BoxFuture<'_, Result<(), RecordError>> {
        Box::pin(async move {
            self.opens.notified().await;
            self.store.append(records).await
        })
    }
}

#[tokio::test]
async fn a_summary_is_followed_only_once_it_is_stored() {
    let mut setup = Setup::new();
    setup.owner("엄마 생일은 5월 3일이야").await;
    let model = Scripted::answering(json!([]));
    let activity = Activity::new();
    let gated = Arc::new(Gated {
        store: setup.store.clone(),
        opens: Notify::new(),
    });
    let watched = Watched {
        store: Arc::clone(&gated) as Arc<dyn RecordStore>,
        activity: Arc::clone(&activity),
    };
    let (tried, mut tries) = watch::channel(0);
    let follow = tokio::spawn(follow(
        setup.extraction(&model),
        activity,
        move || {
            tried.send_modify(|count| *count += 1);
            true
        },
        || async {},
        Timing {
            quiet: LONG,
            ..Timing::DEFAULT
        },
    ));
    let summary = Entry::Summarized {
        kept: MessageRef {
            channel: ChannelId::parse("app").expect("valid"),
            id: ExternalMessageId::new("m"),
        },
        text: String::from("엄마 생일 이야기"),
    };
    let writing = tokio::spawn(async move {
        watched
            .append(vec![Record {
                at: UNIX_EPOCH + Duration::from_millis(AT_MS + 120_000),
                entry: summary,
                topic: None,
            }])
            .await
    });

    assert!(
        time::timeout(Duration::from_millis(200), tries.changed())
            .await
            .is_err()
    );
    gated.opens.notify_one();
    writing.await.expect("not cancelled").expect("stored");

    assert!(asked_within(&model, 1, Duration::from_secs(5)).await);
    follow.abort();
}

#[tokio::test]
async fn a_run_writes_older_facts_again_before_it_reads_records() {
    let mut setup = Setup::new();
    let said = setup.owner("내 강아지 이름은 보리야").await;
    let person = |name: &str| EntityName {
        kind: String::from("person"),
        name: name.to_owned(),
    };
    let old = setup
        .memory
        .add_fact(NewFact {
            text: String::from("주인의 강아지는 보리다"),
            valid_from_ms: 0,
            source: FactSource::Told,
            about: vec![person("주인"), person("보리")],
            mentions: Vec::new(),
            evidence: vec![said],
            style: 0,
        })
        .await
        .expect("added");
    let model = Scripted::new(|request| {
        Ok(if [TOOL, sorting::TOOL].contains(&request.tool.name.as_str()) {
            nothing(request)
        } else {
            json!({ "facts": [{ "id": "f1", "text": "강아지는 보리다", "unlinked": ["주인"] }] })
        }
        .to_string())
    });
    let (_still, moved) = watch::channel(0);

    setup
        .extraction(&model)
        .run(&moved, &|| true)
        .await
        .expect("ran");

    let asked = model.asked();
    assert_eq!(
        asked.len(),
        6,
        "rewording, the records, sorting the fact, linking it, tidying it, then its one entity alone"
    );
    assert_eq!(asked[2].tool.name.as_str(), sorting::TOOL);
    assert_eq!(asked[3].tool.name.as_str(), relinking::TOOL);
    assert_eq!(asked[4].tool.name.as_str(), tidy::TOOL);
    assert_eq!(asked[5].tool.name.as_str(), tidy::ENTITY_TOOL);
    assert_ne!(asked[0].tool.name, TOOL);
    assert!(
        asked[0]
            .input
            .contains("주인의 강아지는 보리다\n<owner>내 강아지 이름은 보리야</owner>"),
        "{}",
        asked[0].input
    );
    assert_eq!(asked[1].tool.name, TOOL);
    assert!(asked[1].input.contains("강아지는 보리다"));
    let facts = setup.memory.facts(&[old]).expect("read");
    assert_eq!(facts[0].text, "강아지는 보리다");
    assert_eq!(facts[0].about, ["보리"]);
    assert_eq!(setup.unread().await, 0);
}

#[test]
fn facts_are_written_in_the_language_dotori_speaks() {
    assert!(instructions(Language::Korean).contains("- Write every fact in Korean.\n"));
    assert!(instructions(Language::English).contains("- Write every fact in English.\n"));
    assert!(!INSTRUCTIONS.contains("the language the owner wrote in"));
}

#[test]
fn every_prompt_that_writes_facts_leaves_the_owner_unnamed() {
    assert!(INSTRUCTIONS.contains(owner_unnamed!()));
    assert!(!INSTRUCTIONS.contains("word for owner"));
}

#[tokio::test]
async fn rewording_that_keeps_failing_narrows_until_only_its_first_fact_is_left_as_it_was() {
    let mut setup = Setup::new();
    let said = setup.owner("내 강아지 이름은 보리야").await;
    let mut ids = Vec::new();
    for name in ["보리", "콩이", "두부", "호두"] {
        ids.push(
            setup
                .memory
                .add_fact(NewFact {
                    text: format!("주인의 강아지 {name}"),
                    valid_from_ms: 0,
                    source: FactSource::Told,
                    about: Vec::new(),
                    mentions: Vec::new(),
                    evidence: vec![said.clone()],
                    style: 0,
                })
                .await
                .expect("added"),
        );
    }
    ids.sort();
    let model = Scripted::new(|request| {
        Ok(if request.input.contains("주인의 강아지 보리") {
            String::from("not json")
        } else {
            let shown = request.input.matches("<fact id=").count();
            let facts: Vec<Value> = (1..=shown)
                .map(|n| json!({ "id": format!("f{n}"), "text": "강아지" }))
                .collect();
            json!({ "facts": facts }).to_string()
        })
    });
    let extraction = setup.extraction(&model);
    let first = setup.memory.facts(&ids[..1]).expect("read")[0].text.clone();
    assert_eq!(first, "주인의 강아지 보리");

    for _ in 0..4 {
        assert!(extraction.reword().await.is_err());
    }
    assert!(extraction.reword().await.expect("left alone"));

    let shown: Vec<usize> = model
        .asked()
        .iter()
        .map(|asked| asked.input.matches("<fact id=").count())
        .collect();
    assert_eq!(shown, [4, 2, 1, 1, 1]);
    assert_eq!(setup.memory.facts(&ids[..1]).expect("read")[0].text, first);
    while extraction.reword().await.expect("reworded") {}
    let texts: Vec<String> = setup
        .memory
        .facts(&ids)
        .expect("read")
        .into_iter()
        .map(|fact| fact.text)
        .collect();
    assert_eq!(texts, ["주인의 강아지 보리", "강아지", "강아지", "강아지"]);
    assert!(!extraction.reword().await.expect("done"));
}

#[tokio::test]
async fn a_provider_that_stays_busy_leaves_every_fact_as_it_was() {
    let mut setup = Setup::new();
    let said = setup.owner("내 강아지 이름은 보리야").await;
    let id = setup
        .memory
        .add_fact(NewFact {
            text: String::from("주인의 강아지"),
            valid_from_ms: 0,
            source: FactSource::Told,
            about: Vec::new(),
            mentions: Vec::new(),
            evidence: vec![said],
            style: 0,
        })
        .await
        .expect("added");
    let model = Scripted::new(|_| {
        Err(ModelError {
            failure: Failure::Busy,
            detail: String::from("overloaded"),
        })
    });
    let extraction = setup.extraction(&model);

    for _ in 0..TRIES_ALONE * 3 {
        assert!(extraction.reword().await.is_err());
    }

    assert_eq!(model.asked().len(), (TRIES_ALONE * 3) as usize);
    let fact = &setup.memory.facts(&[id]).expect("read")[0];
    assert_eq!(fact.text, "주인의 강아지");
    assert!(
        !setup
            .memory
            .facts_written_before(fact_style::STYLE, 1)
            .await
            .expect("read")
            .is_empty()
    );
}

#[tokio::test]
async fn tidying_takes_facts_that_say_the_same_into_one_once_every_record_is_read() {
    let mut setup = Setup::new();
    let first = setup.owner("아아 좋아해").await;
    let second = setup.owner("커피는 아이스 아메리카노로 마셔").await;
    let fact = |text: &str, said: &str| NewFact {
        text: text.to_owned(),
        valid_from_ms: 0,
        source: FactSource::Extracted,
        about: Vec::new(),
        mentions: Vec::new(),
        evidence: vec![said.to_owned()],
        style: fact_style::STYLE,
    };
    let old = setup
        .memory
        .add_fact(fact("아이스 아메리카노를 좋아한다", &first))
        .await
        .expect("added");
    let kept = setup
        .memory
        .add_fact(fact("커피는 아이스 아메리카노로 마신다", &second))
        .await
        .expect("added");
    let model = Scripted::new(|request| {
        Ok(if request.tool.name.as_str() == tidy::TOOL {
            let keep = if request.input.find("커피는") < request.input.find("좋아한다") {
                ("f1", "f2")
            } else {
                ("f2", "f1")
            };
            json!({ "merges": [{ "keep": keep.0, "same": [keep.1] }] }).to_string()
        } else {
            nothing(request).to_string()
        })
    });
    let extraction = setup.extraction(&model);

    while extraction.step().await.expect("stepped") {}

    let asked = model.asked();
    let tidied: Vec<&TaskRequest> = asked
        .iter()
        .filter(|request| request.tool.name.as_str() == tidy::TOOL)
        .collect();
    assert!(!tidied.is_empty());
    assert!(
        asked
            .iter()
            .position(|request| request.tool.name.as_str() == tidy::TOOL)
            > asked
                .iter()
                .position(|request| request.tool.name.as_str() == TOOL),
        "records are read before facts are tidied"
    );
    assert!(
        tidied[0]
            .input
            .contains("<owner time=\"2026-01-01 Thu 00:01\">아아 좋아해</owner>")
    );
    let detail = setup
        .memory
        .fact_detail(&kept)
        .expect("read")
        .expect("there");
    assert_eq!(detail.absorbed.len(), 1);
    assert_eq!(detail.absorbed[0].id, old);
    assert_eq!(
        setup.memory.untidied_fact(tidy::ROUND).await.expect("read"),
        None
    );
}

#[tokio::test]
async fn tidying_ends_a_fact_the_owner_later_changed() {
    let mut setup = Setup::new();
    let first = setup.owner("나 서울 살아").await;
    let second = setup.owner("부산으로 이사했어").await;
    let fact = |text: &str, said: &str, from: i64| NewFact {
        text: text.to_owned(),
        valid_from_ms: from,
        source: FactSource::Told,
        about: Vec::new(),
        mentions: Vec::new(),
        evidence: vec![said.to_owned()],
        style: fact_style::STYLE,
    };
    let old = setup
        .memory
        .add_fact(fact("서울에 산다", &first, 1_000))
        .await
        .expect("added");
    let new = setup
        .memory
        .add_fact(fact("부산에 산다", &second, 2_000))
        .await
        .expect("added");
    let model = Scripted::new(|request| {
        Ok(if request.tool.name.as_str() == tidy::TOOL {
            let (older, newer) = if request.input.find("서울") < request.input.find("부산") {
                ("f1", "f2")
            } else {
                ("f2", "f1")
            };
            json!({ "merges": [], "changes": [{ "older": older, "newer": newer }] }).to_string()
        } else {
            nothing(request).to_string()
        })
    });
    let extraction = setup.extraction(&model);

    while extraction.step().await.expect("stepped") {}

    let ended = setup
        .memory
        .fact_detail(&old)
        .expect("read")
        .expect("there");
    assert_eq!(ended.fact.valid_to_ms, Some(2_000));
    let next = ended.next.expect("replaced");
    assert_eq!(next.fact.id, new);
    assert!(next.by_tidying);
}

fn named(kind: &str, name: &str) -> dotori_memory::EntityName {
    dotori_memory::EntityName {
        kind: kind.to_owned(),
        name: name.to_owned(),
    }
}

fn told(text: &str, said: &str, from: i64, about: &str) -> NewFact {
    NewFact {
        text: text.to_owned(),
        valid_from_ms: from,
        source: FactSource::Extracted,
        about: vec![named("thing", about)],
        mentions: Vec::new(),
        evidence: vec![said.to_owned()],
        style: fact_style::STYLE,
    }
}

fn changes_by_time(request: &TaskRequest) -> String {
    let facts: Vec<(&str, &str)> = request
        .input
        .split("<fact id=\"")
        .skip(1)
        .filter_map(|fact| {
            let (id, rest) = fact.split_once('"')?;
            let (from, _) = rest.strip_prefix(" from=\"")?.split_once('"')?;
            Some((id, from))
        })
        .collect();
    let changes = match facts.as_slice() {
        [(a, first), (b, second)] if first < second => json!([{ "older": a, "newer": b }]),
        [(a, first), (b, second)] if first > second => json!([{ "older": b, "newer": a }]),
        _ => json!([]),
    };
    json!({ "merges": [], "changes": changes, "passes": [] }).to_string()
}

#[tokio::test]
async fn a_count_that_changed_within_a_day_ends_even_when_compared_in_an_earlier_round() {
    let mut setup = Setup::new();
    let first = setup.owner("독서 모임 회원 명단에 7명 있어").await;
    let second = setup.owner("한 명 늘어서 이제 8명이야").await;
    let at = i64::try_from(AT_MS).expect("small");
    let mut ids = Vec::new();
    for (mentioned, fact) in ["회원 명단", "독서 모임"].into_iter().zip([
        told(
            "독서 모임 회원 명단에 7명이 있다",
            &first,
            at + 60_000,
            "독서 모임",
        ),
        told(
            "독서 모임 회원 명단에 8명이 있다",
            &second,
            at + 120_000,
            "회원 명단",
        ),
    ]) {
        let fact = NewFact {
            mentions: vec![named("thing", mentioned)],
            ..fact
        };
        ids.push(setup.memory.add_fact(fact).await.expect("added"));
    }
    setup
        .memory
        .tidy_facts(3, ids.clone(), dotori_memory::Tidying::default())
        .await
        .expect("compared in the round before");
    let model = Scripted::new(|request| {
        Ok(if request.tool.name.as_str() == tidy::TOOL {
            changes_by_time(request)
        } else {
            nothing(request).to_string()
        })
    });
    let extraction = setup.extraction(&model);

    while extraction.step().await.expect("stepped") {}

    let ended = setup
        .memory
        .fact_detail(&ids[0])
        .expect("read")
        .expect("there");
    assert_eq!(ended.fact.valid_to_ms, Some(at + 120_000));
    let next = ended.next.expect("replaced");
    assert_eq!(next.fact.id, ids[1]);
    assert!(next.by_tidying);
    assert_eq!(next.fact.valid_to_ms, None);
}

#[tokio::test]
async fn facts_about_two_people_who_name_each_other_are_never_merged_or_ended() {
    let mut setup = Setup::new();
    let said = setup
        .owner("민수는 지수 형이고 지수는 민수랑 같은 학교야")
        .await;
    let mut ids = Vec::new();
    for (from, text, about, mentioned) in [
        (1_000, "민수는 지수의 형이다", "민수", "지수"),
        (2_000, "지수는 민수와 같은 학교에 다닌다", "지수", "민수"),
    ] {
        let fact = NewFact {
            about: vec![named("person", about)],
            mentions: vec![named("person", mentioned)],
            ..told(text, &said, from, about)
        };
        ids.push(setup.memory.add_fact(fact).await.expect("added"));
    }
    let model = Scripted::new(|request| {
        Ok(if request.tool.name.as_str() != tidy::TOOL {
            nothing(request).to_string()
        } else if request
            .input
            .starts_with("<facts>\n<fact id=\"f1\" from=\"1970-01-01 00:00\" about=\"민수\"")
        {
            json!({ "merges": [{ "keep": "f1", "same": ["f2"] }] }).to_string()
        } else {
            json!({ "changes": [{ "older": "f2", "newer": "f1" }] }).to_string()
        })
    });
    let extraction = setup.extraction(&model);

    while extraction.step().await.expect("stepped") {}

    let compared = model
        .asked()
        .iter()
        .filter(|request| request.tool.name.as_str() == tidy::TOOL)
        .filter(|request| request.input.contains("id=\"f2\""))
        .count();
    assert_eq!(compared, 2, "each is compared with the other");
    for fact in setup.memory.facts(&ids).expect("read") {
        assert_eq!(fact.valid_to_ms, None, "{}", fact.text);
    }
}

#[tokio::test]
async fn facts_that_ended_never_crowd_out_the_one_still_holding() {
    let mut setup = Setup::new();
    let said = setup.owner("독서 모임 회원 수를 새로 셌어").await;
    let mut last = setup
        .memory
        .add_fact(told("독서 모임 회원은 10명이다", &said, 0, "독서 모임"))
        .await
        .expect("added");
    for count in 11..=20 {
        last = setup
            .memory
            .supersede_fact(
                last,
                told(
                    &format!("독서 모임 회원은 {count}명이다"),
                    &said,
                    count,
                    "독서 모임",
                ),
            )
            .await
            .expect("added");
    }
    setup
        .memory
        .tidy_facts(tidy::ROUND, vec![last], dotori_memory::Tidying::default())
        .await
        .expect("compared");
    setup
        .memory
        .add_fact(told("독서 모임 회원은 21명이다", &said, 21, "독서 모임"))
        .await
        .expect("added");
    setup.owner("독서 모임 회원은 몇 명이지").await;
    let model = Scripted::new(|request| Ok(nothing(request).to_string()));
    let extraction = setup.extraction(&model);

    while extraction.step().await.expect("stepped") {}

    let asked = model.asked();
    for tool in [TOOL, tidy::TOOL] {
        let request = asked
            .iter()
            .find(|request| request.tool.name.as_str() == tool)
            .expect("asked");
        assert!(
            request.input.contains("회원은 20명이다"),
            "{tool} sees the fact still holding: {}",
            request.input
        );
        assert!(!request.input.contains("회원은 19명이다"));
    }
}

#[tokio::test]
async fn a_plan_tidying_dated_ends_once_its_day_passed() {
    let mut setup = Setup::new();
    let said = setup.owner("새해 첫날에 해돋이 보러 가").await;
    let plan = setup
        .memory
        .add_fact(NewFact {
            text: String::from("2000년 1월 1일에 해돋이를 보러 간다"),
            valid_from_ms: 1_000,
            source: FactSource::Told,
            about: Vec::new(),
            mentions: Vec::new(),
            evidence: vec![said],
            style: fact_style::STYLE,
        })
        .await
        .expect("added");
    let model = Scripted::new(|request| {
        Ok(if request.tool.name.as_str() == tidy::TOOL {
            json!({ "passes": [{ "fact": "f1", "last_day": "2000-01-01" }] }).to_string()
        } else {
            nothing(request).to_string()
        })
    });
    let extraction = setup.extraction(&model);

    while extraction.step().await.expect("stepped") {}

    let passed = setup
        .memory
        .fact_detail(&plan)
        .expect("read")
        .expect("there");
    assert!(passed.passed);
    assert!(passed.fact.valid_to_ms.is_some());
}

#[tokio::test]
async fn tidying_ends_a_fact_kept_before_that_is_only_about_one_piece_of_work() {
    let mut setup = Setup::new();
    let said = setup.owner("로고 후보 세 개는 접고 다시 찾자").await;
    let done = setup
        .memory
        .add_fact(NewFact {
            text: String::from("로고 후보 세 개는 접었다"),
            valid_from_ms: 1_000,
            source: FactSource::Extracted,
            about: Vec::new(),
            mentions: Vec::new(),
            evidence: vec![said],
            style: fact_style::STYLE,
        })
        .await
        .expect("added");
    let model = Scripted::new(|request| {
        Ok(if request.tool.name.as_str() == tidy::TOOL {
            json!({ "merges": [], "changes": [], "passes": [], "scope": "task" }).to_string()
        } else {
            nothing(request).to_string()
        })
    });
    let extraction = setup.extraction(&model);

    while extraction.step().await.expect("stepped") {}

    let ended = setup
        .memory
        .fact_detail(&done)
        .expect("read")
        .expect("there");
    assert!(ended.passed && ended.fact.valid_to_ms.is_some());
}

#[tokio::test]
async fn tidying_joins_one_person_known_under_two_names_and_puts_it_in_a_group() {
    let mut setup = Setup::new();
    let said = setup
        .owner("엄마 생신은 5월 14일이야. 어머니는 부산 사셔")
        .await;
    let about = |name: &str| NewFact {
        text: format!("{name} 이야기"),
        valid_from_ms: 0,
        source: FactSource::Extracted,
        about: vec![EntityName {
            kind: String::from("person"),
            name: name.to_owned(),
        }],
        mentions: Vec::new(),
        evidence: vec![said.clone()],
        style: fact_style::STYLE,
    };
    setup.memory.add_fact(about("엄마")).await.expect("added");
    setup.memory.add_fact(about("어머니")).await.expect("added");
    let model = Scripted::new(|request| {
        Ok(if request.tool.name.as_str() == tidy::ENTITY_TOOL {
            let first_is_mom = request.input.find("\"엄마\"") < request.input.find("\"어머니\"");
            let (keep, same) = if first_is_mom {
                ("e2", "e1")
            } else {
                ("e1", "e2")
            };
            json!({
                "same": [{ "keep": keep, "same": [same] }],
                "groups": [{ "entity": "e1", "group": "가족" }]
            })
            .to_string()
        } else {
            nothing(request).to_string()
        })
    });
    let extraction = setup.extraction(&model);

    while extraction.step().await.expect("stepped") {}

    let map = setup.memory.whole_map().expect("mapped");
    let names: Vec<&str> = map
        .entities
        .iter()
        .map(|entity| entity.name.as_str())
        .collect();
    assert_eq!(names, ["어머니"]);
    assert_eq!(map.entities[0].aliases[0].1, "엄마");
    assert_eq!(map.entities[0].groups, ["가족"]);
    assert_eq!(
        setup
            .memory
            .untidied_entity(tidy::ENTITY_ROUND)
            .await
            .expect("read"),
        None
    );
}

#[tokio::test]
async fn tidying_joins_a_group_known_under_two_names() {
    let mut setup = Setup::new();
    let said = setup.owner("엄마는 부산 사셔. 아빠는 낚시 가").await;
    let about = |name: &str| NewFact {
        text: format!("{name} 이야기"),
        valid_from_ms: 0,
        source: FactSource::Extracted,
        about: vec![EntityName {
            kind: String::from("person"),
            name: name.to_owned(),
        }],
        mentions: Vec::new(),
        evidence: vec![said.clone()],
        style: fact_style::STYLE,
    };
    setup.memory.add_fact(about("엄마")).await.expect("added");
    setup.memory.add_fact(about("아빠")).await.expect("added");
    let model = Scripted::new(|request| {
        Ok(match request.tool.name.as_str() {
            tidy::ENTITY_TOOL => {
                let group = if request
                    .input
                    .contains("<entity id=\"e1\" kind=\"person\" names=\"엄마\"")
                {
                    "가족"
                } else {
                    "우리 가족"
                };
                json!({ "same": [], "groups": [{ "entity": "e1", "group": group }] })
            }
            tidy::GROUP_TOOL => {
                let first_is_ours =
                    request.input.find("\"우리 가족\"") < request.input.find("\"가족\"");
                let (keep, same) = if first_is_ours {
                    ("g2", "g1")
                } else {
                    ("g1", "g2")
                };
                json!({ "same": [{ "keep": keep, "same": [same] }] })
            }
            _ => nothing(request),
        }
        .to_string())
    });
    let extraction = setup.extraction(&model);

    while extraction.step().await.expect("stepped") {}

    let map = setup.memory.whole_map().expect("mapped");
    for entity in &map.entities {
        assert_eq!(entity.groups, ["가족"], "{}", entity.name);
    }
    assert_eq!(map.groups.len(), 1);
    assert_eq!(map.groups[0].names[0].1, "우리 가족");
    assert_eq!(
        setup
            .memory
            .untidied_group(tidy::GROUP_ROUND)
            .await
            .expect("read"),
        None
    );
    let asked = model.asked();
    assert_eq!(
        asked
            .iter()
            .filter(|request| request.tool.name.as_str() == tidy::GROUP_TOOL)
            .count(),
        1,
        "the group kept is alone once the other joined it"
    );
}

fn hand_written(setup: &Setup, name: &str) -> String {
    let meta = crate::routines::Meta::parse(&json!({
        "name": name,
        "schedule": { "at": "08:00" },
        "task": "캘린더의 오늘 일정과 날씨를 tools.read_calendar로 읽고 요약해",
    }))
    .expect("a routine");
    let folder = setup.folder.join("routines");
    std::fs::create_dir_all(&folder).expect("a folder");
    let stem = crate::routines::file::key_for(name);
    std::fs::write(
        folder.join(format!("{stem}.js")),
        crate::routines::file::write(&meta, None),
    )
    .expect("written");
    stem
}

#[tokio::test]
async fn a_routine_without_a_description_gets_one_and_keeps_its_runs() {
    let setup = Setup::new();
    let stem = hand_written(&setup, "아침 브리핑");
    let since = setup.routines.list().expect("listed").routines[0]
        .run
        .since_ms;
    let model = Scripted::new(|_| {
        Ok(json!({ "description": "오늘 일정과 날씨를 정리해 알려 줘요" }).to_string())
    });
    let extraction = setup.extraction(&model);

    assert!(extraction.describe_routine().await.expect("described"));

    let routine = setup.routines.find(&stem).expect("found");
    assert_eq!(
        routine.meta.description,
        "오늘 일정과 날씨를 정리해 알려 줘요"
    );
    assert_eq!(
        routine.run.since_ms, since,
        "a description skips no run that was due"
    );
    let asked = &model.asked()[0];
    assert_eq!(asked.tool.name, crate::routines::describing::TOOL);
    assert!(
        asked.input.contains("<name>아침 브리핑</name>"),
        "{}",
        asked.input
    );
    assert!(
        !extraction.describe_routine().await.expect("none left"),
        "a routine with a description is not asked about again"
    );
    assert_eq!(model.asked().len(), 1);
}

#[tokio::test]
async fn a_routine_the_model_cannot_describe_is_left_until_the_next_start() {
    let setup = Setup::new();
    hand_written(&setup, "아침 브리핑");
    let model = Scripted::new(|_| Ok(String::from("not json")));
    let extraction = setup.extraction(&model);

    assert!(extraction.describe_routine().await.expect("passed over"));
    assert!(!extraction.describe_routine().await.expect("nothing else"));
    assert_eq!(model.asked().len(), 1);
    assert!(
        setup.routines.list().expect("listed").routines[0]
            .meta
            .description
            .is_empty()
    );
}

#[tokio::test]
async fn a_fact_names_an_entity_memory_knows_by_its_id_even_under_another_name() {
    let mut setup = Setup::new();
    setup.owner("나 누리상사 다녀").await;
    let first = Scripted::new(|_| {
        Ok(json!({
            "entities": [{ "id": "n1", "kind": "organization", "name": "누리상사" }],
            "facts": [{
                "text": "누리상사에서 일한다",
                "scope": "life",
                "evidence": ["m1"],
                "about": ["n1"]
            }]
        })
        .to_string())
    });
    setup.extraction(&first).batch().await.expect("read");
    setup.owner("회사 프린터는 3층에 있어").await;
    let second = Scripted::new(|request| {
        let known = request
            .input
            .contains("<entity id=\"e1\" kind=\"organization\">누리상사</entity>");
        let about = if known { "e1" } else { "n1" };
        Ok(json!({
            "entities": [{ "id": "n1", "kind": "thing", "name": "회사" }],
            "facts": [{
                "text": "회사 프린터는 3층에 있다",
                "scope": "life",
                "evidence": ["m1"],
                "about": [about]
            }]
        })
        .to_string())
    });

    setup.extraction(&second).batch().await.expect("read");

    let input = &second.asked()[0].input;
    assert!(
        input.contains("<known_entities>\n<entity id=\"e1\""),
        "{input}"
    );
    let facts = setup.facts("3층").await;
    assert_eq!(facts[0].about, ["누리상사"]);
    let map = setup.memory.whole_map().expect("mapped");
    assert_eq!(
        map.entities
            .iter()
            .map(|entity| (entity.kind.as_str(), entity.name.as_str()))
            .collect::<Vec<_>>(),
        [("organization", "누리상사")]
    );
}

#[test]
fn only_facts_of_the_owners_life_are_kept() {
    let answer = json!({ "facts": [
        { "text": "고양이를 키운다", "scope": "life", "evidence": ["m1"] },
        { "text": "이 사진들은 지워도 된다", "scope": "task", "evidence": ["m1"] },
        { "text": "밤 10시에 일기 쓸 때를 알려 준다", "scope": "dotori", "evidence": ["m1"] },
        { "text": "범위를 말하지 않은 사실", "evidence": ["m1"] }
    ]})
    .to_string();

    let found = decide(&answer, &batch_of_one(), &[], &[], &TimeZone::UTC).expect("read");

    assert_eq!(
        found
            .iter()
            .map(|found| found.fact.text.as_str())
            .collect::<Vec<_>>(),
        ["고양이를 키운다"]
    );
}

#[test]
fn a_start_on_the_day_of_the_message_keeps_the_moment_of_the_message() {
    let said_ms = 1_767_268_800_000;
    let batch = Batch {
        read: vec![String::from("r1")],
        owners: vec![(String::from("r1"), said_ms)],
        parts: Vec::new(),
    };
    let answer = json!({ "facts": [
        { "text": "오늘부터 수영을 다닌다", "scope": "life", "evidence": ["m1"], "valid_from": "2026-01-01" },
        { "text": "다음 달부터 수영을 다닌다", "scope": "life", "evidence": ["m1"], "valid_from": "2026-02-01" },
        { "text": "수영을 좋아한다", "scope": "life", "evidence": ["m1"] }
    ]})
    .to_string();

    let found = decide(&answer, &batch, &[], &[], &TimeZone::UTC).expect("read");

    assert_eq!(
        found
            .iter()
            .map(|found| found.fact.valid_from_ms)
            .collect::<Vec<_>>(),
        [said_ms, 1_769_904_000_000, said_ms]
    );
}

#[test]
fn an_entity_is_named_once_and_an_unknown_id_names_none() {
    let shown = [EntityCard {
        id: String::from("entity-1"),
        kind: String::from("place"),
        name: String::from("오사카"),
        aliases: Vec::new(),
        groups: Vec::new(),
        facts: Vec::new(),
    }];
    let answer = json!({
        "entities": [{ "id": "n1", "kind": "thing", "name": "여행 카드" }],
        "facts": [{
            "text": "여행 카드로 환전해 쓴다",
            "scope": "life",
            "evidence": ["m1"],
            "about": ["n1", "e1", "e1", "e7"],
            "mentions": ["e1", "n2"]
        }]
    })
    .to_string();

    let found = decide(&answer, &batch_of_one(), &[], &shown, &TimeZone::UTC).expect("read");

    let named = |entities: &[EntityName]| {
        entities
            .iter()
            .map(|entity| (entity.kind.clone(), entity.name.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        named(&found[0].fact.about),
        [
            (String::from("thing"), String::from("여행 카드")),
            (String::from("place"), String::from("오사카"))
        ]
    );
    assert!(found[0].fact.mentions.is_empty());
}

#[tokio::test]
async fn facts_kept_before_are_linked_once_to_what_they_lack() {
    let mut setup = Setup::new();
    setup
        .owner("누리상사 다니고, 회사 프린터는 3층에 있어")
        .await;
    let extracted = Scripted::new(|_| {
        Ok(json!({
            "entities": [{ "id": "n1", "kind": "organization", "name": "누리상사" }],
            "facts": [
                { "text": "누리상사에서 일한다", "scope": "life", "evidence": ["m1"], "about": ["n1"] },
                { "text": "회사 프린터는 3층에 있다", "scope": "life", "evidence": ["m1"] }
            ]
        })
        .to_string())
    });
    setup.extraction(&extracted).batch().await.expect("read");
    let linking = Scripted::new(|request| {
        let mail = request
            .input
            .lines()
            .find(|line| line.starts_with("<fact ") && line.contains("about=\"\""))
            .is_some();
        let facts = if mail {
            json!([{ "fact": "f2", "about": ["e1"] }])
        } else {
            json!([])
        };
        Ok(json!({ "facts": facts }).to_string())
    });
    let extraction = setup.extraction(&linking);

    assert!(extraction.relink().await.expect("linked"));
    assert!(!extraction.relink().await.expect("none left"));

    assert_eq!(linking.asked().len(), 1);
    assert_eq!(linking.asked()[0].tool.name, relinking::TOOL);
    let mail = setup.facts("3층").await;
    assert_eq!(mail[0].about, ["누리상사"]);
}

#[tokio::test]
async fn a_fact_left_out_of_the_answer_is_sorted_with_the_next_ones() {
    let mut setup = Setup::new();
    setup.owner("누리상사 다니고 등산 좋아해").await;
    let extracted = Scripted::answering(json!([
        { "text": "누리상사에서 일한다", "scope": "life", "evidence": ["m1"] },
        { "text": "등산을 좋아한다", "scope": "life", "evidence": ["m1"] }
    ]));
    setup.extraction(&extracted).batch().await.expect("read");
    let sorting = Scripted::new(|request| {
        let work = request
            .input
            .lines()
            .position(|line| line.contains("누리상사"));
        let (fact, area) = work.map_or((1, "life"), |work| (work, "work"));
        Ok(json!({ "facts": [{ "fact": format!("f{fact}"), "area": area }] }).to_string())
    });
    let extraction = setup.extraction(&sorting);

    assert!(extraction.sort().await.expect("sorted the job"));
    assert!(extraction.sort().await.expect("sorted the hobby"));
    assert!(!extraction.sort().await.expect("none left"));

    assert_eq!(sorting.asked().len(), 2);
    let map = setup.memory.whole_map().expect("mapped");
    for fact in map.facts {
        let work = fact.text.contains("누리상사");
        assert_eq!(fact.area, Some(if work { Area::Work } else { Area::Life }));
    }
}

#[tokio::test]
async fn sorting_that_keeps_failing_narrows_until_its_first_fact_goes_under_the_others() {
    let mut setup = Setup::new();
    setup.owner("누리상사 다니고 등산 좋아해").await;
    let extracted = Scripted::answering(json!([
        { "text": "누리상사에서 일한다", "scope": "life", "evidence": ["m1"] },
        { "text": "등산을 좋아한다", "scope": "life", "evidence": ["m1"] }
    ]));
    setup.extraction(&extracted).batch().await.expect("read");
    let broken = Scripted::new(|_| Ok(String::from("no answer")));
    let extraction = setup.extraction(&broken);

    for _ in 0..TRIES_ALONE {
        assert!(extraction.sort().await.is_err());
    }
    assert!(extraction.sort().await.expect("gave up on the first"));

    let sorted: Vec<Area> = setup
        .memory
        .whole_map()
        .expect("mapped")
        .facts
        .into_iter()
        .filter_map(|fact| fact.area)
        .collect();
    assert_eq!(sorted, [Area::Other]);
}

impl Setup {
    async fn with_two_facts_and_a_local_model() -> Self {
        let mut setup = Self::new();
        setup.owner("춘천 살고 우유 못 마셔").await;
        let extracted = Scripted::answering(json!([
            { "text": "춘천에 산다", "scope": "life", "evidence": ["m1"] },
            { "text": "우유를 못 마신다", "scope": "life", "evidence": ["m1"] }
        ]));
        setup.extraction(&extracted).batch().await.expect("read");
        let no_folder = setup.folder.join("no-folder");
        std::fs::write(&no_folder, "").expect("written");
        setup.memory.use_embedding(Some(Embedding::Local {
            model: LocalModel::Korean,
            models: no_folder.join("models"),
        }));
        setup
    }
}

#[tokio::test]
async fn each_fact_gets_its_messages_once_and_one_left_out_gets_them_next() {
    let setup = Setup::with_two_facts_and_a_local_model().await;
    let model = Scripted::new(|_| {
        Ok(
            json!({ "facts": [{ "fact": "f1", "messages": ["하나", "둘", "셋", "넷", "다섯"] }] })
                .to_string(),
        )
    });
    let extraction = setup.extraction(&model);

    assert!(extraction.foresee().await.expect("the first"));
    assert!(extraction.foresee().await.expect("the other"));
    assert!(!extraction.foresee().await.expect("none left"));

    let asked = model.asked();
    assert_eq!(asked.len(), 2);
    assert!(asked[0].input.contains("춘천") && asked[0].input.contains("우유"));
    assert!(!asked[1].input.contains("f2"));
}

#[tokio::test]
async fn foreseeing_that_keeps_failing_narrows_until_its_first_fact_goes_without() {
    let setup = Setup::with_two_facts_and_a_local_model().await;
    let broken = Scripted::new(|_| Ok(String::from("no answer")));
    let extraction = setup.extraction(&broken);

    for _ in 0..TRIES_ALONE {
        assert!(extraction.foresee().await.is_err());
    }
    assert!(extraction.foresee().await.expect("gave up on the first"));

    let left = setup.memory.facts_without_cues(10).await.expect("read");
    assert_eq!(left.len(), 1);
}
