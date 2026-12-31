use std::collections::HashMap;
use std::collections::HashSet;
use std::path::PathBuf;

use serde::Deserialize;
use serde_json::json;

use super::embedding::Near;
use super::local::Local;
use super::local::LocalModel;
use super::tests::*;
use super::*;

const WIDTH: usize = 384;
const ATTACHED: u64 = 5;

#[derive(Deserialize)]
struct Told {
    id: String,
    text: String,
    #[serde(default)]
    cues: Vec<String>,
    replaced_by: Option<String>,
}

#[derive(Deserialize)]
struct Case {
    id: String,
    query: String,
    said: String,
    expect: HashSet<String>,
    allowed: HashSet<String>,
    conversation: Option<String>,
}

#[derive(Deserialize)]
struct Set {
    facts: Vec<Told>,
    ended: Vec<Told>,
    cases: Vec<Case>,
}

impl Set {
    fn texts(&self) -> Vec<(&str, Use)> {
        self.facts
            .iter()
            .chain(&self.ended)
            .map(|fact| (fact.text.as_str(), Use::Record))
            .chain(self.cases.iter().flat_map(|case| {
                [
                    (case.query.as_str(), Use::Query),
                    (case.said.as_str(), Use::Query),
                ]
            }))
            .chain(
                self.facts
                    .iter()
                    .flat_map(|fact| &fact.cues)
                    .map(|cue| (cue.as_str(), Use::Cue)),
            )
            .collect()
    }
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/attach")
        .join(name)
}

fn set(language: &str) -> Set {
    let text = std::fs::read_to_string(fixture(&format!("{language}.json"))).expect("read");
    serde_json::from_str(&text).expect("a set")
}

fn vectors(language: &str, set: &Set) -> HashMap<String, Vec<f32>> {
    let bytes = std::fs::read(fixture(&format!("{language}.vectors"))).expect("read");
    let texts = set.texts();
    assert_eq!(bytes.len(), texts.len() * WIDTH, "one vector for each text");
    texts
        .iter()
        .zip(bytes.chunks(WIDTH))
        .map(|((text, _), chunk)| {
            let vector = chunk
                .iter()
                .map(|byte| f32::from(i8::from_le_bytes([*byte])) / 127.0)
                .collect();
            ((*text).to_owned(), vector)
        })
        .collect()
}

async fn api(vectors: HashMap<String, Vec<f32>>) -> String {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bound");
    let address = listener.local_addr().expect("an address");
    let vectors = Arc::new(vectors);
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let vectors = Arc::clone(&vectors);
            tokio::spawn(async move {
                use tokio::io::AsyncReadExt;
                use tokio::io::AsyncWriteExt;
                let mut read = Vec::new();
                let mut buffer = [0u8; 4096];
                let body = loop {
                    let got = stream.read(&mut buffer).await.expect("read");
                    read.extend_from_slice(&buffer[..got]);
                    let Some(end) = read.windows(4).position(|window| window == b"\r\n\r\n") else {
                        continue;
                    };
                    let length: usize = String::from_utf8_lossy(&read[..end])
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|value| value.trim().parse().expect("a length"))
                        })
                        .unwrap_or(0);
                    if read.len() - end - 4 >= length {
                        break read.split_off(end + 4);
                    }
                };
                let asked: serde_json::Value = serde_json::from_slice(&body).expect("json");
                let other = {
                    let mut other = vec![0.0_f32; WIDTH];
                    other[0] = 1.0;
                    other
                };
                let data: Vec<serde_json::Value> = asked["input"]
                    .as_array()
                    .expect("inputs")
                    .iter()
                    .enumerate()
                    .map(|(index, text)| {
                        let vector = vectors.get(text.as_str().expect("text")).unwrap_or(&other);
                        json!({ "index": index, "embedding": vector })
                    })
                    .collect();
                let answer = json!({ "data": data }).to_string();
                let response = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                    answer.len()
                );
                stream.write_all(response.as_bytes()).await.expect("wrote");
            });
        }
    });
    format!("http://{address}/v1")
}

#[derive(Debug)]
struct Score {
    found: f64,
    unrelated: f64,
    unasked: f64,
}

async fn score(language: &str, near: Option<Near>, cued: bool) -> Score {
    let set = set(language);
    let config = config();
    let said: Vec<_> = set
        .cases
        .iter()
        .map(|case| ("heard", Some("주인"), Some(case.said.as_str())))
        .collect();
    record(&config, &said);
    let memory = embedded(config, api(vectors(language, &set)).await);
    while memory.fill_once().await.expect("filled") {}
    let told = |fact: &Told| NewFact {
        text: fact.text.clone(),
        valid_from_ms: 1,
        source: FactSource::Told,
        about: Vec::new(),
        mentions: Vec::new(),
        evidence: vec![String::from("r0001")],
        style: 0,
    };
    let mut named = HashMap::new();
    let mut replaced = HashMap::new();
    for fact in &set.ended {
        let id = memory.add_fact(told(fact)).await.expect("added");
        replaced.insert(fact.replaced_by.clone().expect("what replaced it"), id);
    }
    for fact in &set.facts {
        let id = match replaced.get(&fact.id) {
            Some(old) => memory.supersede_fact(old.clone(), told(fact)).await,
            None => memory.add_fact(told(fact)).await,
        }
        .expect("added");
        named.insert(id, fact.id.clone());
    }

    if cued {
        cue(&memory, &set, &named, &vectors(language, &set)).await;
    }

    let (mut found, mut asked, mut unrelated, mut unasked, mut quiet) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mut shown: HashMap<&str, HashSet<String>> = HashMap::new();
    for case in &set.cases {
        let led = memory.meaning_of(&case.query).await.expect("an embedding");
        let alone = memory.meaning_of(&case.said).await.expect("an embedding");
        let meanings = facts::Meanings {
            model: led.model,
            led: led.wanted.expect("a vector"),
            alone: alone.wanted.expect("a vector"),
        };
        let before = case
            .conversation
            .as_deref()
            .and_then(|conversation| shown.get(conversation))
            .cloned()
            .unwrap_or_default();
        let attached: Vec<String> = memory
            .near_facts(
                &mut memory.lock(),
                &facts::Message {
                    said: &case.said,
                    heard_ms: i64::MAX,
                    talk: &[],
                },
                &meanings,
                ATTACHED,
                near,
            )
            .expect("searched")
            .into_iter()
            .map(|fact| {
                named
                    .get(&fact.id)
                    .unwrap_or_else(|| panic!("{}: an ended fact is attached", case.id))
                    .clone()
            })
            .filter(|id| !before.contains(id))
            .collect();
        if let Some(conversation) = case.conversation.as_deref() {
            shown
                .entry(conversation)
                .or_default()
                .extend(attached.iter().cloned());
        }
        unrelated += attached
            .iter()
            .filter(|id| !case.expect.contains(*id) && !case.allowed.contains(*id))
            .count() as f64;
        if case.expect.is_empty() {
            quiet += 1.0;
            unasked += attached.len() as f64;
        } else {
            asked += 1.0;
            let got = attached
                .iter()
                .chain(&before)
                .filter(|id| case.expect.contains(*id))
                .count();
            found += got as f64 / case.expect.len() as f64;
        }
    }
    Score {
        found: found / asked,
        unrelated: unrelated / set.cases.len() as f64,
        unasked: unasked / quiet,
    }
}

async fn cue(
    memory: &Arc<Memory>,
    set: &Set,
    named: &HashMap<String, String>,
    vectors: &HashMap<String, Vec<f32>>,
) {
    let ids: Vec<String> = named.keys().cloned().collect();
    let cues = memory
        .facts(&ids)
        .expect("read")
        .into_iter()
        .map(|fact| {
            let told = set.facts.iter().find(|told| told.id == named[&fact.id]);
            Foreseen {
                fact,
                cues: told.expect("a fact").cues.clone(),
                home: false,
            }
        })
        .collect();
    memory.keep_cues(cues).await.expect("kept");
    let model = memory.embedder().expect("a model").name();
    let state = memory.lock();
    let graph = state.graph.as_ref().expect("a graph");
    for cued in graph
        .cues_waiting_for_vectors(&model, i64::MAX)
        .expect("read")
    {
        let made: Vec<Vec<f32>> = std::iter::once(&cued.text)
            .chain(&cued.cues)
            .map(|text| vectors[text].clone())
            .collect();
        graph
            .store_cue_vectors(&model, &cued, &made, &[])
            .expect("stored");
    }
}

fn near(model: LocalModel) -> Option<Near> {
    Some(Local::new(model, Path::new("m")).near())
}

#[tokio::test]
async fn a_fact_far_from_a_korean_message_is_left_out_and_few_that_matter_are_lost() {
    let every = score("ko", None, false).await;
    let near = score("ko", near(LocalModel::Korean), false).await;

    assert!(every.unasked > 4.5, "{every:?}");
    assert!(near.unasked < 0.6, "{near:?}");
    assert!(near.unrelated < every.unrelated / 3.0, "{near:?} {every:?}");
    assert!(near.found > every.found - 0.05, "{near:?} {every:?}");
    assert!(near.found > 0.75, "{near:?}");
}

#[tokio::test]
async fn short_follow_ups_in_a_small_korean_memory_get_few_facts_and_lose_none_that_matter() {
    let every = score("tone", None, false).await;
    let near = score("tone", near(LocalModel::Korean), false).await;

    assert!(near.unasked < 0.6, "{near:?}");
    assert!(near.unrelated < every.unrelated / 3.0, "{near:?} {every:?}");
    assert!(near.found >= every.found, "{near:?} {every:?}");
}

#[tokio::test]
async fn a_fact_far_from_an_english_message_is_left_out_and_few_that_matter_are_lost() {
    let every = score("en", None, false).await;
    let near = score("en", near(LocalModel::English), false).await;

    assert!(every.unasked > 4.5, "{every:?}");
    assert!(near.unasked < 0.6, "{near:?}");
    assert!(near.unrelated < every.unrelated / 3.0, "{near:?} {every:?}");
    assert!(near.found > every.found - 0.05, "{near:?} {every:?}");
    assert!(near.found > 0.75, "{near:?}");
}

#[tokio::test]
async fn cues_find_more_of_the_facts_a_korean_message_shares_no_words_with() {
    let near = near(LocalModel::Korean);
    let without = score("life", near, false).await;
    let cued = score("life", near, true).await;

    assert!(cued.found > without.found + 0.08, "{cued:?} {without:?}");
    assert!(
        cued.unrelated < without.unrelated + 0.05,
        "{cued:?} {without:?}"
    );
}

#[tokio::test]
async fn cues_lose_nothing_for_short_follow_ups_in_a_small_korean_memory() {
    let near = near(LocalModel::Korean);
    let without = score("tone", near, false).await;
    let cued = score("tone", near, true).await;

    assert!(cued.found >= without.found, "{cued:?} {without:?}");
    assert!(
        cued.unrelated < without.unrelated + 0.05,
        "{cued:?} {without:?}"
    );
}

#[tokio::test]
async fn cues_keep_far_facts_out_of_an_english_message_too() {
    let every = score("en", None, false).await;
    let cued = score("en", near(LocalModel::English), true).await;

    assert!(cued.found > 0.75, "{cued:?}");
    assert!(cued.unrelated < every.unrelated / 2.5, "{cued:?} {every:?}");
}

#[tokio::test]
#[ignore = "downloads both embedding models, about 76 MB, from Hugging Face, and writes the fixtures"]
async fn the_models_on_this_pc_make_the_vectors_again() {
    let models = std::env::temp_dir().join("dotori-models-test");
    for (language, model) in [
        ("ko", LocalModel::Korean),
        ("tone", LocalModel::Korean),
        ("life", LocalModel::Korean),
        ("en", LocalModel::English),
    ] {
        let set = set(language);
        let local = Local::new(model, &models);
        local.prepare().await.expect("downloaded");
        let mut bytes = Vec::new();
        for (text, wanted) in set.texts() {
            let made = local
                .embed(&[text.to_owned()], wanted)
                .await
                .expect("a vector");
            bytes.extend(made[0].iter().flat_map(|value| {
                ((value * 127.0).round().clamp(-127.0, 127.0) as i8).to_le_bytes()
            }));
        }
        std::fs::write(fixture(&format!("{language}.vectors")), bytes).expect("written");
    }
}
