use super::super::FactSource;
use super::super::NewFact;
use super::super::Reworded;
use super::super::embedding::Embedding;
use super::super::local::LocalModel;
use super::super::tests::*;
use super::super::*;
use super::*;

const NEAR: embedding::Near = embedding::Near {
    alone: 0.9,
    worded: 0.8,
    led: 0.9,
    cued: 0.4,
};

fn fact(text: &str) -> NewFact {
    NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_000,
        source: FactSource::Extracted,
        about: Vec::new(),
        mentions: Vec::new(),
        evidence: vec![String::from("r0001")],
        style: 0,
    }
}

fn never_downloaded() -> Arc<Memory> {
    let config = config();
    record(
        &config,
        &[("heard", Some("owner"), Some("춘천 살고 우유 못 마셔"))],
    );
    let no_folder = config.record.join("no-folder");
    std::fs::write(&no_folder, "").expect("written");
    let embedding = Embedding::Local {
        model: LocalModel::Korean,
        models: no_folder.join("models"),
    };
    Memory::make(config, Some(embedding))
}

fn cues(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| (*text).to_owned()).collect()
}

fn meanings(model: &str, vector: &[f32]) -> Meanings {
    Meanings {
        model: model.to_owned(),
        led: vector.to_vec(),
        alone: vector.to_vec(),
    }
}

fn model(memory: &Memory) -> String {
    memory.embedder().expect("a model").name()
}

fn attached(memory: &Memory, said: &str, vector: &[f32]) -> Vec<String> {
    memory
        .near_facts(
            &mut memory.lock(),
            said,
            i64::MAX,
            &meanings(&model(memory), vector),
            5,
            Some(NEAR),
        )
        .expect("searched")
        .into_iter()
        .map(|fact| fact.text)
        .collect()
}

fn give_vectors(memory: &Memory, id: &str, fact: &[f32], cues: &[(&str, &[f32])]) {
    let state = memory.lock();
    let graph = state.graph.as_ref().expect("a graph");
    let model = model(memory);
    graph.name_first_model(&model).expect("named");
    graph
        .store_fact_vectors(&model, &[(id.to_owned(), fact.to_vec())], &[id.to_owned()])
        .expect("stored");
    let cued = Cued {
        id: id.to_owned(),
        text: String::new(),
        cues: cues.iter().map(|(text, _)| (*text).to_owned()).collect(),
    };
    let mut vectors = vec![fact.to_vec()];
    vectors.extend(cues.iter().map(|(_, vector)| vector.to_vec()));
    graph
        .store_cue_vectors(&model, &cued, &vectors)
        .expect("stored");
}

#[tokio::test]
async fn a_fact_waits_for_cues_until_it_is_given_some_or_none_and_again_once_reworded() {
    let memory = never_downloaded();
    let home = memory.add_fact(fact("춘천에 산다")).await.expect("added");
    let milk = memory
        .add_fact(fact("우유를 못 마신다"))
        .await
        .expect("added");
    let waiting = memory.facts_without_cues(10).await.expect("read");
    assert_eq!(waiting.len(), 2);

    let given = waiting
        .into_iter()
        .map(|fact| {
            let given = if fact.id == home {
                cues(&["우산 챙겨?", "오늘 추워?", "근처 맛집"])
            } else {
                Vec::new()
            };
            (fact, given)
        })
        .collect();
    memory.keep_cues(given).await.expect("kept");
    assert!(
        memory
            .facts_without_cues(10)
            .await
            .expect("read")
            .is_empty()
    );

    memory
        .reword_facts(
            1,
            vec![home.clone(), milk],
            vec![Reworded {
                id: home.clone(),
                was: String::from("춘천에 산다"),
                text: String::from("강원도 춘천에 산다"),
                unlinked: Vec::new(),
            }],
        )
        .await
        .expect("reworded");
    let waiting = memory.facts_without_cues(10).await.expect("read");
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].id, home);
}

#[tokio::test]
async fn cues_written_for_an_older_text_are_dropped() {
    let memory = never_downloaded();
    memory.add_fact(fact("춘천에 산다")).await.expect("added");
    let mut waiting = memory.facts_without_cues(10).await.expect("read");
    let mut old = waiting.pop().expect("a fact");
    old.text = String::from("원주에 산다");

    memory
        .keep_cues(vec![(old, cues(&["우산 챙겨?"]))])
        .await
        .expect("kept");

    assert_eq!(memory.facts_without_cues(10).await.expect("read").len(), 1);
}

#[tokio::test]
async fn without_an_embedding_that_tells_how_near_no_fact_waits_for_cues() {
    let config = config();
    record(&config, &[("heard", Some("owner"), Some("춘천 살아"))]);
    let memory = memory(config);
    memory.add_fact(fact("춘천에 산다")).await.expect("added");

    assert!(
        memory
            .facts_without_cues(10)
            .await
            .expect("read")
            .is_empty()
    );
}

#[tokio::test]
async fn a_message_finds_a_fact_by_its_cues_where_the_fact_itself_is_far() {
    let memory = never_downloaded();
    let home = memory.add_fact(fact("춘천에 산다")).await.expect("added");
    let milk = memory
        .add_fact(fact("우유를 못 마신다"))
        .await
        .expect("added");
    let waiting = memory.facts_without_cues(10).await.expect("read");
    let texts = ["우산 챙겨?", "오늘 추워?", "근처 맛집"];
    let given = waiting
        .into_iter()
        .filter(|fact| fact.id == home)
        .map(|fact| (fact, cues(&texts)))
        .collect();
    memory.keep_cues(given).await.expect("kept");
    let near: &[f32] = &[1.0, 0.0];
    let far: &[f32] = &[0.0, 1.0];
    give_vectors(&memory, &home, far, &texts.map(|text| (text, near)));
    give_vectors(&memory, &milk, far, &[]);

    assert_eq!(attached(&memory, "비 와?", near), ["춘천에 산다"]);
    assert_eq!(
        attached(&memory, "비 와?", &[-1.0, 0.0]),
        Vec::<String>::new()
    );
    assert!(attached(&memory, "비 와?", far).contains(&String::from("우유를 못 마신다")));
}

#[tokio::test]
async fn a_word_a_cue_shares_with_a_message_brings_its_fact_nearer() {
    let memory = never_downloaded();
    let home = memory.add_fact(fact("춘천에 산다")).await.expect("added");
    let texts = ["우산 챙겨?", "오늘 추워?", "근처 맛집"];
    let waiting = memory.facts_without_cues(10).await.expect("read");
    memory
        .keep_cues(
            waiting
                .into_iter()
                .map(|fact| (fact, cues(&texts)))
                .collect(),
        )
        .await
        .expect("kept");
    let near: &[f32] = &[1.0, 0.0];
    give_vectors(&memory, &home, near, &texts.map(|text| (text, near)));
    let state = memory.lock();
    let graph = state.graph.as_ref().expect("a graph");
    let score = |terms: &[&str]| {
        graph
            .cued_facts(&meanings(&model(&memory), near), &cues(terms), i64::MAX)
            .expect("scored")[&home]
    };

    assert!((score(&["버스"]) - 1.0).abs() < 1e-6);
    assert!((score(&["우산"]) - 1.0 - WORDED).abs() < 1e-6);
}

#[tokio::test]
async fn a_word_shared_in_another_case_brings_a_fact_as_near() {
    let memory = never_downloaded();
    let home = memory.add_fact(fact("서버에 산다")).await.expect("added");
    let waiting = memory.facts_without_cues(10).await.expect("read");
    memory
        .keep_cues(
            waiting
                .into_iter()
                .map(|fact| (fact, cues(&["Docker 켜 줘"])))
                .collect(),
        )
        .await
        .expect("kept");
    let near: &[f32] = &[1.0, 0.0];
    give_vectors(&memory, &home, near, &[("Docker 켜 줘", near)]);
    let state = memory.lock();
    let score = state
        .graph
        .as_ref()
        .expect("a graph")
        .cued_facts(
            &meanings(&model(&memory), near),
            &state.analyzer.terms("DOCKER"),
            i64::MAX,
        )
        .expect("scored")[&home];

    assert!((score - 1.0 - WORDED).abs() < 1e-6, "{score}");
}

#[tokio::test]
async fn a_word_heard_all_the_time_brings_a_fact_less_near_than_a_rare_one() {
    let memory = never_downloaded();
    let home = memory.add_fact(fact("춘천에 산다")).await.expect("added");
    let texts = ["우산 먼저 챙겨?", "오늘 추워?", "근처 맛집"];
    let waiting = memory.facts_without_cues(10).await.expect("read");
    memory
        .keep_cues(
            waiting
                .into_iter()
                .map(|fact| (fact, cues(&texts)))
                .collect(),
        )
        .await
        .expect("kept");
    let near: &[f32] = &[1.0, 0.0];
    give_vectors(&memory, &home, near, &texts.map(|text| (text, near)));
    let state = memory.lock();
    let graph = state.graph.as_ref().expect("a graph");
    for seq in 0..20 {
        graph
            .execute(
                "CREATE (:Record {id: $id, seq: $seq, at_ms: $seq, kind: 'heard', \
                 words: '이거 먼저 하'})",
                &Parameters::from([
                    ("id", Value::from(format!("said{seq}"))),
                    ("seq", Value::from(1000 + seq)),
                ]),
            )
            .expect("heard");
    }
    let gain_at = |terms: &[&str], heard_ms: i64| {
        graph
            .cued_facts(&meanings(&model(&memory), near), &cues(terms), heard_ms)
            .expect("scored")[&home]
            - 1.0
    };
    let gain = |terms: &[&str]| gain_at(terms, 2000);

    assert!((gain_at(&["먼저"], 1000) - WORDED).abs() < 1e-6);
    assert!(gain_at(&["먼저"], 1001) < WORDED / 2.0);
    assert!(gain(&["먼저"]) < WORDED / 10.0, "{}", gain(&["먼저"]));
    assert!(gain(&["우산"]) > WORDED * 0.9, "{}", gain(&["우산"]));
    assert!(gain(&["우산", "먼저"]) >= gain(&["우산"]));
}

#[tokio::test]
async fn cues_go_unused_once_another_version_changes_the_text_and_leaves_them() {
    let memory = never_downloaded();
    let home = memory.add_fact(fact("춘천에 산다")).await.expect("added");
    let texts = ["우산 챙겨?", "오늘 추워?", "근처 맛집"];
    let waiting = memory.facts_without_cues(10).await.expect("read");
    memory
        .keep_cues(
            waiting
                .into_iter()
                .map(|fact| (fact, cues(&texts)))
                .collect(),
        )
        .await
        .expect("kept");
    let near: &[f32] = &[1.0, 0.0];
    let far: &[f32] = &[0.0, 1.0];
    give_vectors(&memory, &home, far, &texts.map(|text| (text, near)));
    assert_eq!(attached(&memory, "비 와?", near), ["춘천에 산다"]);

    memory
        .lock()
        .graph
        .as_ref()
        .expect("a graph")
        .execute(
            "MATCH (f:Fact {id: $id}) SET f.text = '원주에 산다'",
            &Parameters::from([("id", Value::from(home.as_str()))]),
        )
        .expect("changed");

    assert_eq!(attached(&memory, "비 와?", near), Vec::<String>::new());
    let waiting = memory.facts_without_cues(10).await.expect("read");
    assert_eq!(waiting.len(), 1);
}
