use super::super::EntityName;
use super::super::FactSource;
use super::super::NewFact;
use super::super::tests::config;
use super::super::tests::joined;
use super::super::tests::memory;
use super::super::tests::record;
use super::*;

fn person(name: &str) -> EntityName {
    EntityName {
        kind: String::from("person"),
        name: name.to_owned(),
    }
}

fn fact(text: &str, about: EntityName, mentions: Vec<EntityName>) -> NewFact {
    NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_000,
        source: FactSource::Extracted,
        about: vec![about],
        mentions,
        evidence: vec![String::from("r0001")],
        style: 0,
    }
}

async fn mother_twice() -> (Arc<Memory>, String, String) {
    let config = config();
    record(
        &config,
        &[("heard", Some("owner"), Some("엄마 생신은 5월 14일이야"))],
    );
    let memory = memory(config);
    memory
        .add_fact(fact(
            "어머니 생신은 5월 14일이다",
            person("어머니"),
            Vec::new(),
        ))
        .await
        .expect("added");
    memory
        .add_fact(fact("엄마는 부산에 산다", person("엄마"), Vec::new()))
        .await
        .expect("added");
    memory
        .add_fact(fact(
            "민지는 엄마와 통화했다",
            person("민지"),
            vec![person("엄마")],
        ))
        .await
        .expect("added");
    let map = memory.whole_map().expect("mapped");
    let id = |name: &str| {
        map.entities
            .iter()
            .find(|entity| entity.name == name)
            .map(|entity| entity.id.clone())
            .expect(name)
    };
    (memory.clone(), id("어머니"), id("엄마"))
}

fn named_by(map: &super::super::MemoryMap, name: &str) -> Vec<String> {
    let Some(entity) = map.entities.iter().find(|entity| entity.name == name) else {
        return Vec::new();
    };
    let mut texts: Vec<String> = map
        .links
        .iter()
        .filter(|link| link.entity == entity.id)
        .filter_map(|link| map.facts.iter().find(|fact| fact.id == link.fact))
        .map(|fact| fact.text.clone())
        .collect();
    texts.sort();
    texts
}

#[tokio::test]
async fn a_joined_entity_becomes_an_alias_that_later_facts_join_too() {
    let (memory, mother, mom) = mother_twice().await;
    let first = memory.untidied_entity(1).await.expect("read").expect("one");
    assert_eq!(first.name, "어머니");
    assert_eq!(first.facts, ["어머니 생신은 5월 14일이다"]);

    memory
        .tidy_entities(
            1,
            vec![mother.clone()],
            joined(vec![(mother.clone(), vec![mom])]),
        )
        .await
        .expect("joined");

    let map = memory.whole_map().expect("mapped");
    assert!(!map.entities.iter().any(|entity| entity.name == "엄마"));
    let kept = map
        .entities
        .iter()
        .find(|entity| entity.name == "어머니")
        .expect("kept");
    assert_eq!(
        kept.aliases
            .iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>(),
        ["엄마"]
    );
    assert_eq!(
        named_by(&map, "어머니"),
        [
            "민지는 엄마와 통화했다",
            "어머니 생신은 5월 14일이다",
            "엄마는 부산에 산다"
        ]
    );

    memory
        .add_fact(fact("엄마는 커피를 안 마신다", person("엄마"), Vec::new()))
        .await
        .expect("added");
    let map = memory.whole_map().expect("mapped");
    assert_eq!(named_by(&map, "어머니").len(), 4);
    assert_eq!(map.entities.len(), 2, "어머니 and 민지");
}

#[tokio::test]
async fn facts_about_an_entity_joined_into_another_are_compared_again() {
    let (memory, mother, mom) = mother_twice().await;
    while let Some(fact) = memory.untidied_fact(1).await.expect("read") {
        memory
            .tidy_facts(1, vec![fact.id], super::super::Tidying::default())
            .await
            .expect("compared");
    }

    memory
        .tidy_entities(1, Vec::new(), joined(vec![(mother, vec![mom])]))
        .await
        .expect("joined");

    let again = memory.untidied_fact(1).await.expect("read").expect("one");
    assert_eq!(again.text, "엄마는 부산에 산다");
    memory
        .tidy_facts(1, vec![again.id], super::super::Tidying::default())
        .await
        .expect("compared");
    assert!(memory.untidied_fact(1).await.expect("read").is_none());
}

#[tokio::test]
async fn facts_about_a_thing_are_found_by_any_of_its_names_and_those_told_come_first() {
    let config = config();
    record(&config, &[("heard", Some("owner"), Some("노트북 얘기"))]);
    let memory = memory(config);
    let thing = |name: &str| EntityName {
        kind: String::from("thing"),
        name: name.to_owned(),
    };
    for (text, about, source) in [
        ("노트북은 은색이다", "노트북", FactSource::Extracted),
        ("휴대폰은 검은색이다", "휴대폰", FactSource::Extracted),
        (
            "회사 일은 노트북에서 한다",
            "laptop.local",
            FactSource::Told,
        ),
    ] {
        memory
            .add_fact(NewFact {
                source,
                ..fact(text, thing(about), Vec::new())
            })
            .await
            .expect("added");
    }
    let map = memory.whole_map().expect("mapped");
    let id = |name: &str| {
        map.entities
            .iter()
            .find(|entity| entity.name == name)
            .map(|entity| entity.id.clone())
            .expect(name)
    };
    memory
        .tidy_entities(
            1,
            Vec::new(),
            joined(vec![(id("노트북"), vec![id("laptop.local")])]),
        )
        .await
        .expect("joined");

    let about = async |names: &[&str], most| -> Vec<String> {
        memory
            .facts_about(names.iter().map(|name| (*name).to_owned()).collect(), most)
            .await
            .expect("read")
            .into_iter()
            .map(|fact| fact.text)
            .collect()
    };
    let both = ["회사 일은 노트북에서 한다", "노트북은 은색이다"];
    assert_eq!(about(&["laptop.local"], 10).await, both);
    assert_eq!(about(&["노트북", "laptop.local"], 10).await, both);
    assert_eq!(about(&["노트북"], 1).await, both[..1]);
    assert!(about(&["노트"], 10).await.is_empty());
}

#[tokio::test]
async fn splitting_an_alias_brings_back_the_entity_and_keeps_the_two_apart() {
    let (memory, mother, mom) = mother_twice().await;
    memory
        .tidy_entities(
            1,
            Vec::new(),
            joined(vec![(mother.clone(), vec![mom.clone()])]),
        )
        .await
        .expect("joined");
    let alias = memory
        .whole_map()
        .expect("mapped")
        .entities
        .into_iter()
        .find(|entity| entity.name == "어머니")
        .expect("kept")
        .aliases[0]
        .0
        .clone();

    assert!(memory.split_alias(&alias).expect("split"));
    assert!(!memory.split_alias(&alias).expect("split already"));

    let map = memory.whole_map().expect("mapped");
    assert_eq!(named_by(&map, "어머니"), ["어머니 생신은 5월 14일이다"]);
    assert_eq!(
        named_by(&map, "엄마"),
        ["민지는 엄마와 통화했다", "엄마는 부산에 산다"]
    );
    assert!(
        map.links
            .iter()
            .any(|link| link.entity == mom && link.naming == super::super::Naming::Mentions)
    );
    assert_eq!(
        memory
            .entities_kept_apart(vec![mother.clone(), mom.clone()])
            .await
            .expect("read"),
        [(mother, mom)]
    );
}

#[tokio::test]
async fn only_entities_of_one_kind_are_joined() {
    let (memory, mother, _) = mother_twice().await;
    memory
        .add_fact(fact(
            "부산은 바다가 가깝다",
            EntityName {
                kind: String::from("place"),
                name: String::from("부산"),
            },
            Vec::new(),
        ))
        .await
        .expect("added");
    let busan = memory
        .whole_map()
        .expect("mapped")
        .entities
        .into_iter()
        .find(|entity| entity.name == "부산")
        .expect("부산")
        .id;
    assert!(
        memory
            .tidy_entities(1, Vec::new(), joined(vec![(mother, vec![busan])]))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn names_split_apart_stay_apart_after_the_one_kept_is_joined_into_another() {
    let (memory, mother, mom) = mother_twice().await;
    memory
        .add_fact(fact("어머님은 꽃을 좋아한다", person("어머님"), Vec::new()))
        .await
        .expect("added");
    let map = memory.whole_map().expect("mapped");
    let other = map
        .entities
        .iter()
        .find(|entity| entity.name == "어머님")
        .map(|entity| entity.id.clone())
        .expect("어머님");
    memory
        .tidy_entities(
            1,
            Vec::new(),
            joined(vec![(mother.clone(), vec![mom.clone()])]),
        )
        .await
        .expect("joined");
    let alias = memory
        .whole_map()
        .expect("mapped")
        .entities
        .iter()
        .find(|entity| entity.id == mother)
        .expect("kept")
        .aliases[0]
        .0
        .clone();
    assert!(memory.split_alias(&alias).expect("split"));
    memory
        .tidy_entities(
            1,
            Vec::new(),
            joined(vec![(other.clone(), vec![mother.clone()])]),
        )
        .await
        .expect("joined");

    let mut pair = [other, mom];
    pair.sort();
    let [first, second] = pair;
    assert_eq!(
        memory
            .entities_kept_apart(vec![first.clone(), second.clone()])
            .await
            .expect("read"),
        [(first, second)]
    );
}

async fn joined_twice() -> (Arc<Memory>, [String; 3]) {
    let (memory, mother, mom) = mother_twice().await;
    memory
        .add_fact(fact("어머님은 꽃을 좋아한다", person("어머님"), Vec::new()))
        .await
        .expect("added");
    let map = memory.whole_map().expect("mapped");
    let other = map
        .entities
        .iter()
        .find(|entity| entity.name == "어머님")
        .map(|entity| entity.id.clone())
        .expect("어머님");
    memory
        .tidy_entities(
            1,
            Vec::new(),
            joined(vec![(mother.clone(), vec![mom.clone()])]),
        )
        .await
        .expect("joined");
    memory
        .tidy_entities(
            1,
            Vec::new(),
            joined(vec![(other.clone(), vec![mother.clone()])]),
        )
        .await
        .expect("joined");
    (memory, [other, mother, mom])
}

fn alias_named(memory: &Memory, name: &str) -> String {
    memory
        .whole_map()
        .expect("mapped")
        .entities
        .iter()
        .flat_map(|entity| entity.aliases.clone())
        .find(|(_, alias)| alias == name)
        .map(|(id, _)| id)
        .expect(name)
}

const MOM: [&str; 2] = ["민지는 엄마와 통화했다", "엄마는 부산에 산다"];

#[tokio::test]
async fn a_name_joined_twice_splits_back_exactly_inner_first() {
    let (memory, _) = joined_twice().await;
    let map = memory.whole_map().expect("mapped");
    assert_eq!(
        named_by(&map, "어머님"),
        [
            "민지는 엄마와 통화했다",
            "어머니 생신은 5월 14일이다",
            "어머님은 꽃을 좋아한다",
            "엄마는 부산에 산다"
        ]
    );

    assert!(
        memory
            .split_alias(&alias_named(&memory, "엄마"))
            .expect("split")
    );
    let map = memory.whole_map().expect("mapped");
    assert_eq!(named_by(&map, "엄마"), MOM);
    assert_eq!(
        named_by(&map, "어머님"),
        ["어머니 생신은 5월 14일이다", "어머님은 꽃을 좋아한다"]
    );

    assert!(
        memory
            .split_alias(&alias_named(&memory, "어머니"))
            .expect("split")
    );
    let map = memory.whole_map().expect("mapped");
    assert_eq!(named_by(&map, "어머니"), ["어머니 생신은 5월 14일이다"]);
    assert_eq!(named_by(&map, "어머님"), ["어머님은 꽃을 좋아한다"]);
    assert_eq!(named_by(&map, "엄마"), MOM);
}

#[tokio::test]
async fn a_name_joined_twice_splits_back_exactly_outer_first() {
    let (memory, _) = joined_twice().await;

    assert!(
        memory
            .split_alias(&alias_named(&memory, "어머니"))
            .expect("split")
    );
    let map = memory.whole_map().expect("mapped");
    assert_eq!(named_by(&map, "어머님"), ["어머님은 꽃을 좋아한다"]);
    assert_eq!(
        named_by(&map, "어머니"),
        [
            "민지는 엄마와 통화했다",
            "어머니 생신은 5월 14일이다",
            "엄마는 부산에 산다"
        ]
    );
    let mother = map
        .entities
        .iter()
        .find(|entity| entity.name == "어머니")
        .expect("어머니");
    assert_eq!(
        mother
            .aliases
            .iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>(),
        ["엄마"],
        "the name it had taken in goes back with it"
    );

    assert!(
        memory
            .split_alias(&alias_named(&memory, "엄마"))
            .expect("split")
    );
    let map = memory.whole_map().expect("mapped");
    assert_eq!(named_by(&map, "어머니"), ["어머니 생신은 5월 14일이다"]);
    assert_eq!(named_by(&map, "엄마"), MOM);
}

#[tokio::test]
async fn a_fact_that_names_a_joined_name_goes_with_it_when_split() {
    let (memory, mother, mom) = mother_twice().await;
    memory
        .tidy_entities(1, Vec::new(), joined(vec![(mother.clone(), vec![mom])]))
        .await
        .expect("joined");
    memory
        .add_fact(fact("엄마는 김치를 담근다", person("엄마"), Vec::new()))
        .await
        .expect("added");
    let map = memory.whole_map().expect("mapped");
    assert!(named_by(&map, "어머니").contains(&String::from("엄마는 김치를 담근다")));

    assert!(
        memory
            .split_alias(&alias_named(&memory, "엄마"))
            .expect("split")
    );
    let map = memory.whole_map().expect("mapped");
    assert_eq!(
        named_by(&map, "엄마"),
        [
            "민지는 엄마와 통화했다",
            "엄마는 김치를 담근다",
            "엄마는 부산에 산다"
        ]
    );
    assert_eq!(named_by(&map, "어머니"), ["어머니 생신은 5월 14일이다"]);
}

#[tokio::test]
async fn a_fact_both_names_shared_goes_back_with_the_inner_name() {
    let (memory, mother, mom) = mother_twice().await;
    memory
        .add_fact(fact("어머님은 꽃을 좋아한다", person("어머님"), Vec::new()))
        .await
        .expect("added");
    let mut both = fact("엄마와 어머님은 같이 산다", person("엄마"), Vec::new());
    both.about.push(person("어머님"));
    memory.add_fact(both).await.expect("added");
    let map = memory.whole_map().expect("mapped");
    let other = map
        .entities
        .iter()
        .find(|entity| entity.name == "어머님")
        .map(|entity| entity.id.clone())
        .expect("어머님");
    memory
        .tidy_entities(1, Vec::new(), joined(vec![(mother.clone(), vec![mom])]))
        .await
        .expect("joined");
    memory
        .tidy_entities(1, Vec::new(), joined(vec![(other, vec![mother])]))
        .await
        .expect("joined");

    assert!(
        memory
            .split_alias(&alias_named(&memory, "엄마"))
            .expect("split")
    );
    let map = memory.whole_map().expect("mapped");
    assert_eq!(
        named_by(&map, "엄마"),
        [
            "민지는 엄마와 통화했다",
            "엄마는 부산에 산다",
            "엄마와 어머님은 같이 산다"
        ]
    );

    assert!(
        memory
            .split_alias(&alias_named(&memory, "어머니"))
            .expect("split")
    );
    let map = memory.whole_map().expect("mapped");
    assert_eq!(named_by(&map, "어머니"), ["어머니 생신은 5월 14일이다"]);
    assert_eq!(
        named_by(&map, "어머님"),
        ["어머님은 꽃을 좋아한다", "엄마와 어머님은 같이 산다"]
    );
}
