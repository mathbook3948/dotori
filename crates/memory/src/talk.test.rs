use std::sync::Arc;

use super::super::EntityName;
use super::super::FactSource;
use super::super::NewFact;
use super::super::tests::*;
use super::*;

const NOW: i64 = i64::MAX;

fn fact(text: &str, about: &[&str]) -> NewFact {
    NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_000,
        source: FactSource::Extracted,
        about: about
            .iter()
            .map(|name| EntityName {
                kind: String::from("project"),
                name: (*name).to_owned(),
            })
            .collect(),
        mentions: Vec::new(),
        evidence: vec![String::from("r0001")],
        style: 0,
    }
}

fn line(said: &str) -> Line {
    Line {
        said: said.to_owned(),
        facts: Vec::new(),
    }
}

fn about(memory: &Arc<crate::Memory>, talk: &[Line]) -> HashMap<String, f64> {
    let mut state = memory.lock();
    let (graph, analyzer) = memory.writer(&mut state).expect("a graph");
    graph.talked_about(analyzer, talk, NOW).expect("read").facts
}

#[tokio::test]
async fn a_name_said_before_a_message_speaks_for_its_facts_and_fades_with_each_line() {
    let config = config();
    record(&config, &[("heard", Some("owner"), Some("안녕"))]);
    let memory = memory(config);
    let sail = memory
        .add_fact(fact("돛배는 스쿼시로 머지한다", &["돛배"]))
        .await
        .expect("added");
    let oar = memory
        .add_fact(fact("노젓기는 머지 커밋을 남긴다", &["노젓기"]))
        .await
        .expect("added");
    memory
        .add_fact(fact("우유를 못 마신다", &[]))
        .await
        .expect("added");

    let only = about(
        &memory,
        &[line("돛배 손볼 게 있어"), line("평소대로 머지해")],
    );
    assert!(only[&sail] > 0.9, "{only:?}");
    assert_eq!(only.len(), 1);

    let both = about(
        &memory,
        &[line("돛배 손볼 게 있어"), line("노젓기도"), line("머지해")],
    );
    assert!(both[&oar] > both[&sail], "{both:?}");
    assert!((both[&oar] + both[&sail] - 1.0).abs() < 1e-9, "{both:?}");

    assert!(about(&memory, &[line("머지해")]).is_empty());
}

#[tokio::test]
async fn a_fact_attached_to_a_line_speaks_for_the_others_about_the_same() {
    let config = config();
    record(&config, &[("heard", Some("owner"), Some("안녕"))]);
    let memory = memory(config);
    let one = memory
        .add_fact(fact("돛배는 스쿼시로 머지한다", &["돛배"]))
        .await
        .expect("added");
    let other = memory
        .add_fact(fact("돛배는 금요일에 배포한다", &["돛배"]))
        .await
        .expect("added");
    let got = Line {
        facts: vec![one.clone()],
        ..line("스쿼시 맞지?")
    };

    let about = about(&memory, &[got, line("언제 나가?")]);

    assert!((about[&other] - FADES).abs() < 1e-9, "{about:?}");
    assert_eq!(about[&one], about[&other]);
}

#[tokio::test]
async fn a_name_heard_all_the_time_says_less() {
    let config = config();
    let often: Vec<_> = (0..20)
        .map(|_| ("heard", Some("owner"), Some("회사 일이야")))
        .collect();
    record(&config, &often);
    let memory = memory(config);
    let work = memory
        .add_fact(fact("회사는 열 시에 시작한다", &["회사"]))
        .await
        .expect("added");
    let sail = memory
        .add_fact(fact("돛배는 스쿼시로 머지한다", &["돛배"]))
        .await
        .expect("added");

    let about = about(&memory, &[line("회사에서 돛배 보는 중")]);

    assert!(about[&sail] > 5.0 * about[&work], "{about:?}");
}

#[test]
fn a_name_is_said_where_a_word_starts_and_may_have_a_particle_behind_it() {
    let text = "merge the api of tide-kit, 바람지도에도 올려. café는 김민수가, api를 이 민수가";

    for said in ["tide-kit", "api", "바람지도", "café", "김민수", "민수"] {
        assert!(says(text, said), "{said}");
    }
    for other in ["id", "ap", "tide-ki", "caf", "이민", "지도", "돛배"] {
        assert!(!says(text, other), "{other}");
    }
}

#[tokio::test]
async fn an_alias_said_speaks_for_the_entity() {
    let config = config();
    record(&config, &[("heard", Some("owner"), Some("안녕"))]);
    let memory = memory(config);
    let sail = memory
        .add_fact(fact("돛배는 스쿼시로 머지한다", &["돛배"]))
        .await
        .expect("added");
    memory
        .lock()
        .graph
        .as_ref()
        .expect("a graph")
        .execute(
            "MATCH (e:Entity {name: '돛배'}) \
             INSERT (:Alias {id: 'a1', name: 'Sailboat', kind: 'project', entity: 'x'})-[:ALIAS_OF]->(e)",
            &Parameters::new(),
        )
        .expect("aliased");

    assert!(about(&memory, &[line("sailboat 머지해")])[&sail] > 0.9);
}

#[tokio::test]
#[ignore = "prints how long a lookup takes"]
async fn how_long_it_takes_in_a_large_memory() {
    let config = config();
    let said = "돛배 프로젝트 얘기를 하다가 다른 얘기로 넘어가는 보통 길이의 메시지예요 ".repeat(3);
    let heard: Vec<_> = (0..500)
        .map(|_| ("heard", Some("owner"), Some(said.as_str())))
        .collect();
    record(&config, &heard);
    let memory = memory(config);
    let names: Vec<String> = (0..600).map(|n| format!("프로젝트{n}")).collect();
    for n in 0..3000 {
        let name = names[n % names.len()].as_str();
        memory
            .add_fact(fact(&format!("{name}의 규칙 {n}"), &[name]))
            .await
            .expect("added");
    }
    let talk = vec![line(&format!("{said} 프로젝트7")); 24];
    about(&memory, &talk);
    for _ in 0..5 {
        let from = std::time::Instant::now();
        let found = about(&memory, &talk).len();
        let all = from.elapsed();
        let state = memory.lock();
        let graph = state.graph.as_ref().expect("a graph");
        let from = std::time::Instant::now();
        graph.words_heard_before(NOW).expect("read");
        let heard = from.elapsed();
        let from = std::time::Instant::now();
        graph.entities_of_live_facts().expect("read");
        eprintln!(
            "{found} facts, all {all:?}, heard {heard:?}, entities {:?}",
            from.elapsed()
        );
    }
}
