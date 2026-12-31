use super::super::EntityName;
use super::super::FactSource;
use super::super::NewFact;
use super::super::graph::text;
use super::super::tests::config;
use super::super::tests::memory;
use super::super::tests::record;
use super::super::tests::rows;
use super::*;

fn fact(text: &str, style: i64, about: &[&str]) -> NewFact {
    with_mentions(text, style, about, &[])
}

fn with_mentions(text: &str, style: i64, about: &[&str], mentions: &[&str]) -> NewFact {
    let person = |name: &&str| EntityName {
        kind: String::from("person"),
        name: (*name).to_owned(),
    };
    NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_000,
        source: FactSource::Told,
        about: about.iter().map(person).collect(),
        mentions: mentions.iter().map(person).collect(),
        evidence: vec![String::from("r0001")],
        style,
    }
}

fn entity_names(memory: &Memory) -> Vec<String> {
    let mut names: Vec<String> = rows(memory, "MATCH (e:Entity) RETURN e.name")
        .iter()
        .filter_map(|row| text(&row[0]))
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn only_facts_written_in_an_older_way_are_found_with_the_owners_words() {
    let config = config();
    record(
        &config,
        &[("heard", Some("소라"), Some("내 강아지 이름은 보리야"))],
    );
    let memory = memory(config);
    let old = memory
        .add_fact(fact("주인의 강아지는 보리다", 0, &["주인", "보리"]))
        .await
        .expect("added");
    memory
        .add_fact(fact("커피는 아이스로 마신다", 1, &[]))
        .await
        .expect("added");

    let found = memory.facts_written_before(1, 10).await.expect("found");

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].fact.id, old);
    assert_eq!(found[0].said, ["내 강아지 이름은 보리야"]);
}

#[tokio::test]
async fn a_reworded_fact_keeps_its_number_and_drops_the_names_it_no_longer_links() {
    let config = config();
    record(
        &config,
        &[("heard", Some("소라"), Some("내 강아지 이름은 보리야"))],
    );
    let memory = memory(config);
    let reworded = memory
        .add_fact(fact("주인의 강아지는 보리다", 0, &["주인", "보리"]))
        .await
        .expect("added");
    let kept = memory
        .add_fact(fact("보리는 산책을 좋아한다", 0, &["보리"]))
        .await
        .expect("added");

    memory
        .reword_facts(
            1,
            vec![reworded.clone(), kept.clone()],
            vec![Reworded {
                id: reworded.clone(),
                was: String::from("주인의 강아지는 보리다"),
                text: String::from("강아지는 보리다"),
                unlinked: vec![String::from("주인")],
            }],
        )
        .await
        .expect("reworded");

    let facts = memory.facts(&[reworded.clone(), kept]).expect("read");
    assert_eq!(facts[0].text, "강아지는 보리다");
    assert_eq!(facts[0].about, ["보리"]);
    assert_eq!(facts[0].evidence, ["r0001"]);
    assert_eq!(facts[1].text, "보리는 산책을 좋아한다");
    assert_eq!(entity_names(&memory), ["보리"]);
    assert!(
        memory
            .facts_written_before(1, 10)
            .await
            .expect("found")
            .is_empty()
    );
    let found = memory
        .search_facts(String::from("강아지"), 10)
        .await
        .expect("searched");
    assert_eq!(found.facts[0].id, reworded);
}

#[tokio::test]
async fn a_reworded_fact_drops_the_owner_from_what_it_mentions_too() {
    let config = config();
    record(
        &config,
        &[("heard", Some("소라"), Some("민지는 내 여동생이야"))],
    );
    let memory = memory(config);
    let id = memory
        .add_fact(with_mentions(
            "민지는 주인의 여동생이다",
            0,
            &["민지"],
            &["주인"],
        ))
        .await
        .expect("added");
    let old = memory.facts_written_before(1, 10).await.expect("found");
    assert_eq!(old[0].mentions, ["주인"]);

    memory
        .reword_facts(
            1,
            vec![id.clone()],
            vec![Reworded {
                id: id.clone(),
                was: String::from("민지는 주인의 여동생이다"),
                text: String::from("민지는 여동생이다"),
                unlinked: vec![String::from("주인")],
            }],
        )
        .await
        .expect("reworded");

    assert_eq!(entity_names(&memory), ["민지"]);
    assert_eq!(memory.facts(&[id]).expect("read")[0].about, ["민지"]);
}

#[tokio::test]
async fn a_fact_that_no_longer_reads_as_it_did_is_not_reworded() {
    let config = config();
    record(
        &config,
        &[("heard", Some("소라"), Some("내 강아지 이름은 보리야"))],
    );
    let memory = memory(config);
    let id = memory
        .add_fact(fact("강아지는 보리다", 0, &["보리"]))
        .await
        .expect("added");

    memory
        .reword_facts(
            1,
            vec![id.clone()],
            vec![Reworded {
                id: id.clone(),
                was: String::from("주인의 강아지는 보리다"),
                text: String::from("보리는 강아지다"),
                unlinked: vec![String::from("보리")],
            }],
        )
        .await
        .expect("reworded");

    let facts = memory.facts(&[id]).expect("read");
    assert_eq!(facts[0].text, "강아지는 보리다");
    assert_eq!(facts[0].about, ["보리"]);
}
