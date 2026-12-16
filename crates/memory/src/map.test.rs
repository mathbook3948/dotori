use super::super::EntityName;
use super::super::FactSource;
use super::super::NewFact;
use super::super::tests::config;
use super::super::tests::memory;
use super::super::tests::record;
use super::*;

fn named(kind: &str, name: &str) -> EntityName {
    EntityName {
        kind: kind.to_owned(),
        name: name.to_owned(),
    }
}

fn fact(text: &str, about: &[EntityName], mentions: &[EntityName], evidence: &str) -> NewFact {
    NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_000,
        source: FactSource::Told,
        about: about.to_vec(),
        mentions: mentions.to_vec(),
        evidence: vec![evidence.to_owned()],
        style: 0,
    }
}

fn texts(map: &MemoryMap) -> Vec<&str> {
    map.facts.iter().map(|fact| fact.text.as_str()).collect()
}

fn names(map: &MemoryMap) -> Vec<&str> {
    let mut names: Vec<&str> = map
        .entities
        .iter()
        .map(|entity| entity.name.as_str())
        .collect();
    names.sort_unstable();
    names
}

#[tokio::test]
async fn the_map_holds_facts_that_still_hold_with_what_they_name() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("owner"), Some("커피는 아이스로 마셔")),
            ("heard", Some("owner"), Some("민지는 서울 살아")),
            ("heard", Some("owner"), Some("민지 부산으로 이사했대")),
        ],
    );
    let memory = memory(config);
    let minji = named("person", "민지");
    let coffee = memory
        .add_fact(fact("커피는 아이스로 마신다", &[], &[], "r0001"))
        .await
        .expect("added");
    std::thread::sleep(std::time::Duration::from_millis(2));
    let seoul = memory
        .add_fact(fact(
            "민지는 서울에 산다",
            std::slice::from_ref(&minji),
            &[named("place", "서울")],
            "r0002",
        ))
        .await
        .expect("added");
    std::thread::sleep(std::time::Duration::from_millis(2));
    let busan = memory
        .supersede_fact(
            seoul.clone(),
            fact(
                "민지는 부산에 산다",
                std::slice::from_ref(&minji),
                &[named("place", "부산")],
                "r0003",
            ),
        )
        .await
        .expect("replaced");

    let map = memory.latest_map(10).expect("mapped");
    assert_eq!(
        texts(&map),
        ["민지는 부산에 산다", "커피는 아이스로 마신다"]
    );
    assert_eq!(names(&map), ["민지", "부산"]);
    let minji_id = map
        .entities
        .iter()
        .find(|entity| entity.name == "민지")
        .map(|entity| entity.id.clone())
        .expect("민지");
    assert!(map.links.contains(&MapLink {
        fact: busan.clone(),
        entity: minji_id.clone(),
        naming: Naming::About,
    }));
    assert!(
        map.links
            .iter()
            .any(|link| link.fact == busan && link.naming == Naming::Mentions)
    );
    assert!(!map.links.iter().any(|link| link.fact == coffee));
    assert_eq!(
        texts(&memory.latest_map(1).expect("mapped")),
        ["민지는 부산에 산다"]
    );

    let around = memory.map_around(&minji_id, 10).expect("mapped");
    assert_eq!(texts(&around), ["민지는 부산에 산다"]);

    let of = memory
        .map_of(&[coffee.clone(), seoul, busan])
        .expect("mapped");
    assert_eq!(texts(&of), ["커피는 아이스로 마신다", "민지는 부산에 산다"]);
    assert_eq!(memory.map_of(&[]).expect("mapped"), MemoryMap::default());
}
