use super::super::EntityName;
use super::super::EntityTidying;
use super::super::FactSource;
use super::super::NewFact;
use super::super::tests::config;
use super::super::tests::joined;
use super::super::tests::memory;
use super::super::tests::record;
use super::super::tests::rows;
use super::*;

fn named(kind: &str, name: &str) -> EntityName {
    EntityName {
        kind: kind.to_owned(),
        name: name.to_owned(),
    }
}

fn about(text: &str, about: &[EntityName]) -> NewFact {
    NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_000,
        source: FactSource::Extracted,
        about: about.to_vec(),
        mentions: Vec::new(),
        evidence: vec![String::from("r0001")],
        style: 0,
    }
}

fn called(name: &str) -> Called {
    Called {
        kind: None,
        name: name.to_owned(),
    }
}

fn part(name: &str) -> Member {
    Member::Called(called(name))
}

async fn work() -> (Arc<Memory>, String) {
    let config = config();
    record(
        &config,
        &[("heard", Some("owner"), Some("해솔전자 플랫폼 2팀"))],
    );
    let memory = memory(config);
    for (text, kind, name) in [
        ("해솔전자에 다닌다", "organization", "해솔전자"),
        ("플랫폼 2팀 회의는 월요일이다", "organization", "플랫폼 2팀"),
        ("플랫폼팀은 3층에 있다", "organization", "플랫폼팀"),
        ("서하는 팀장이다", "person", "서하"),
    ] {
        memory
            .add_fact(about(text, &[named(kind, name)]))
            .await
            .expect("added");
    }
    let card = memory
        .add_fact(about("법인 카드는 월말에 정산한다", &[]))
        .await
        .expect("added");
    (memory, card)
}

fn id_of(memory: &Memory, name: &str) -> String {
    memory
        .latest_map(20)
        .expect("mapped")
        .entities
        .into_iter()
        .find(|entity| entity.name == name)
        .map(|entity| entity.id)
        .expect(name)
}

fn wholes_of(memory: &Memory, name: &str) -> Vec<String> {
    let map = memory.latest_map(20).expect("mapped");
    let Some(entity) = map.entities.iter().find(|entity| entity.name == name) else {
        return Vec::new();
    };
    entity
        .part_of
        .iter()
        .filter_map(|id| map.entities.iter().find(|whole| whole.id == *id))
        .map(|whole| whole.name.clone())
        .collect()
}

async fn tied(memory: &Arc<Memory>, member: Member, of: &str, belongs: bool) -> Belonging {
    memory
        .belong(member, called(of), belongs)
        .await
        .expect("written")
        .expect("tied")
}

async fn refused(memory: &Arc<Memory>, member: Member, of: &str) -> NoBelonging {
    memory
        .belong(member, called(of), true)
        .await
        .expect("read")
        .expect_err("refused")
}

#[tokio::test]
async fn a_team_becomes_part_of_a_company_once_and_stops_when_untied() {
    let (memory, _) = work().await;
    assert!(wholes_of(&memory, "플랫폼 2팀").is_empty());

    let first = tied(&memory, part("플랫폼 2팀"), "해솔전자", true).await;
    assert!(first.changed);
    assert_eq!(first.of.name(), "해솔전자");
    assert_eq!(wholes_of(&memory, "플랫폼 2팀"), ["해솔전자"]);
    assert!(
        !tied(&memory, part("플랫폼 2팀"), "해솔전자", true)
            .await
            .changed
    );
    assert_eq!(rows(&memory, "MATCH (p:Part) RETURN p.part").len(), 1);

    assert!(
        tied(&memory, part("플랫폼 2팀"), "해솔전자", false)
            .await
            .changed
    );
    assert!(wholes_of(&memory, "플랫폼 2팀").is_empty());
    assert!(
        !tied(&memory, part("플랫폼 2팀"), "해솔전자", false)
            .await
            .changed
    );
}

#[tokio::test]
async fn a_name_spaced_or_cased_another_way_is_the_one_memory_holds() {
    let (memory, _) = work().await;

    let tie = tied(&memory, part("플랫폼2팀"), " 해솔 전자 ", true).await;

    assert_eq!(
        tie.part,
        Held::Thing(Thing::Entity {
            id: id_of(&memory, "플랫폼 2팀"),
            kind: String::from("organization"),
            name: String::from("플랫폼 2팀"),
        })
    );
    assert_eq!(
        rows(&memory, "MATCH (e:Entity) RETURN e.id").len(),
        4,
        "no entity is made for a name"
    );
}

#[tokio::test]
async fn a_name_memory_lacks_comes_back_with_the_names_near_it() {
    let (memory, _) = work().await;

    let NoBelonging::Unknown { name, near } = refused(&memory, part("플랫폼"), "해솔전자").await
    else {
        panic!("the name is unknown");
    };
    assert_eq!(name, "플랫폼");
    let mut names: Vec<&str> = near.iter().map(Thing::name).collect();
    names.sort_unstable();
    assert_eq!(names, ["플랫폼 2팀", "플랫폼팀"]);

    assert_eq!(
        refused(&memory, part("서하"), "한빛은행").await,
        NoBelonging::Unknown {
            name: String::from("한빛은행"),
            near: Vec::new()
        }
    );
    assert!(rows(&memory, "MATCH (p:Part) RETURN p.part").is_empty());
}

#[tokio::test]
async fn a_name_two_things_share_needs_its_kind() {
    let (memory, _) = work().await;
    memory
        .tidy_entities(
            1,
            Vec::new(),
            EntityTidying {
                joins: Vec::new(),
                groups: vec![(id_of(&memory, "서하"), String::from("플랫폼팀"))],
            },
        )
        .await
        .expect("grouped");

    let NoBelonging::Several { found, .. } = refused(&memory, part("플랫폼팀"), "해솔전자").await
    else {
        panic!("the name is two things'");
    };
    assert_eq!(found.len(), 2);

    let group = memory
        .belong(
            Member::Called(Called {
                kind: Some(String::from(GROUP)),
                name: String::from("플랫폼팀"),
            }),
            called("해솔전자"),
            true,
        )
        .await
        .expect("written")
        .expect("tied");
    assert!(matches!(group.part, Held::Thing(Thing::Group { .. })));
    let map = memory.latest_map(20).expect("mapped");
    assert_eq!(map.groups[0].part_of, [id_of(&memory, "해솔전자")]);
}

#[tokio::test]
async fn nothing_is_part_of_itself_or_of_its_own_part() {
    let (memory, _) = work().await;
    tied(&memory, part("플랫폼 2팀"), "플랫폼팀", true).await;
    tied(&memory, part("플랫폼팀"), "해솔전자", true).await;

    assert!(matches!(
        refused(&memory, part("해솔전자"), "해솔전자").await,
        NoBelonging::Itself(_)
    ));
    assert!(matches!(
        refused(&memory, part("해솔전자"), "플랫폼 2팀").await,
        NoBelonging::Circle(_)
    ));

    let (team, company) = (id_of(&memory, "플랫폼 2팀"), id_of(&memory, "해솔전자"));
    assert_eq!(
        memory
            .entities_kept_apart(vec![team.clone(), company.clone()])
            .await
            .expect("read"),
        [(team.clone().min(company.clone()), team.max(company))],
        "tidying never joins a part with the whole of its whole, which would close a circle"
    );
}

#[tokio::test]
async fn a_tie_follows_an_entity_into_the_one_that_takes_it_in_and_back_out() {
    let (memory, _) = work().await;
    let (team, other, company) = (
        id_of(&memory, "플랫폼 2팀"),
        id_of(&memory, "플랫폼팀"),
        id_of(&memory, "해솔전자"),
    );
    tied(&memory, part("플랫폼 2팀"), "해솔전자", true).await;

    assert_eq!(
        memory
            .entities_kept_apart(vec![team.clone(), company.clone(), other.clone()])
            .await
            .expect("read"),
        [(team.clone().min(company.clone()), team.clone().max(company))],
        "tidying never joins a part with its whole"
    );

    memory
        .tidy_entities(1, Vec::new(), joined(vec![(other, vec![team])]))
        .await
        .expect("joined");
    assert_eq!(wholes_of(&memory, "플랫폼팀"), ["해솔전자"]);
    assert!(
        !tied(&memory, part("플랫폼 2팀"), "해솔전자", true)
            .await
            .changed,
        "the other name is tied already"
    );

    let alias = rows(&memory, "MATCH (a:Alias) RETURN a.id")
        .first()
        .and_then(|row| text(&row[0]))
        .expect("an alias");
    assert!(memory.split_alias(&alias).expect("split"));
    assert_eq!(wholes_of(&memory, "플랫폼 2팀"), ["해솔전자"]);
    assert!(wholes_of(&memory, "플랫폼팀").is_empty());
}

#[tokio::test]
async fn a_whole_with_no_fact_shown_is_on_the_map_with_its_part() {
    let (memory, _) = work().await;
    tied(&memory, part("플랫폼 2팀"), "해솔전자", true).await;

    std::thread::sleep(std::time::Duration::from_millis(2));
    memory
        .add_fact(about(
            "플랫폼 2팀 자리는 창가다",
            &[named("organization", "플랫폼 2팀")],
        ))
        .await
        .expect("added");

    let map = memory.latest_map(1).expect("mapped");

    assert_eq!(map.facts.len(), 1);
    let mut names: Vec<&str> = map
        .entities
        .iter()
        .map(|entity| entity.name.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["플랫폼 2팀", "해솔전자"]);
}

#[tokio::test]
async fn a_tie_goes_when_its_whole_leaves_memory() {
    let (memory, _) = work().await;
    tied(&memory, part("플랫폼 2팀"), "해솔전자", true).await;
    let fact = memory
        .search_facts_by_words("해솔전자", 5)
        .expect("searched")
        .facts
        .remove(0);

    assert!(memory.erase_fact(&fact.id).expect("erased"));

    assert!(rows(&memory, "MATCH (p:Part) RETURN p.part").is_empty());
    assert!(wholes_of(&memory, "플랫폼 2팀").is_empty());
}

#[tokio::test]
async fn a_fact_becomes_about_an_entity_by_its_number_or_its_words() {
    let (memory, card) = work().await;
    let company = id_of(&memory, "해솔전자");
    let named_by = |memory: &Memory| {
        memory
            .latest_map(20)
            .expect("mapped")
            .links
            .into_iter()
            .filter(|link| link.fact == card)
            .map(|link| link.entity)
            .collect::<Vec<_>>()
    };

    let tie = tied(&memory, Member::Fact(card.clone()), "해솔전자", true).await;
    assert!(tie.changed);
    assert_eq!(named_by(&memory), std::slice::from_ref(&company));

    let by_words = Member::Fact(String::from("법인 카드는 월말에 정산한다"));
    assert!(
        !tied(&memory, by_words.clone(), "해솔전자", true)
            .await
            .changed
    );
    assert!(tied(&memory, by_words, "해솔전자", false).await.changed);
    assert!(named_by(&memory).is_empty());
    assert_eq!(id_of(&memory, "해솔전자"), company, "its own fact keeps it");

    assert_eq!(
        refused(&memory, Member::Fact(String::from("없는 사실")), "해솔전자").await,
        NoBelonging::NoFact {
            fact: String::from("없는 사실"),
            near: Vec::new(),
        }
    );
}

#[tokio::test]
async fn words_from_a_fact_find_it_when_no_other_fact_has_them() {
    let (memory, card) = work().await;

    let tie = tied(
        &memory,
        Member::Fact(String::from("법인 카드")),
        "해솔전자",
        true,
    )
    .await;
    assert_eq!(
        tie.part,
        Held::Fact {
            id: card,
            text: String::from("법인 카드는 월말에 정산한다"),
        }
    );
    assert_eq!(
        refused(&memory, Member::Fact(String::from("플랫폼")), "해솔전자").await,
        NoBelonging::NoFact {
            fact: String::from("플랫폼"),
            near: vec![
                String::from("플랫폼 2팀 회의는 월요일이다"),
                String::from("플랫폼팀은 3층에 있다"),
            ],
        }
    );
}

#[tokio::test]
async fn a_tie_follows_a_group_into_the_one_that_takes_it_in_and_back_out() {
    let (memory, _) = work().await;
    let (seoha, team, company) = (
        id_of(&memory, "서하"),
        id_of(&memory, "플랫폼 2팀"),
        id_of(&memory, "해솔전자"),
    );
    for (entity, name) in [(team, "회사 사람들"), (seoha, "직장 사람들")] {
        memory
            .tidy_entities(
                1,
                Vec::new(),
                EntityTidying {
                    joins: Vec::new(),
                    groups: vec![(entity, name.to_owned())],
                },
            )
            .await
            .expect("grouped");
    }
    let wholes = |memory: &Memory, name: &str| {
        memory
            .latest_map(20)
            .expect("mapped")
            .groups
            .into_iter()
            .find(|group| group.name == name)
            .map(|group| group.part_of)
    };
    let id = |memory: &Memory, name: &str| {
        memory
            .latest_map(20)
            .expect("mapped")
            .groups
            .into_iter()
            .find(|group| group.name == name)
            .map(|group| group.id)
            .expect("the group")
    };
    tied(&memory, part("직장 사람들"), "해솔전자", true).await;
    assert_eq!(wholes(&memory, "직장 사람들"), Some(vec![company.clone()]));
    assert_eq!(wholes(&memory, "회사 사람들"), Some(Vec::new()));

    let (kept, taken) = (id(&memory, "회사 사람들"), id(&memory, "직장 사람들"));
    memory
        .join_groups(1, Vec::new(), vec![(kept, vec![taken])])
        .await
        .expect("joined");
    assert_eq!(wholes(&memory, "회사 사람들"), Some(vec![company.clone()]));
    assert!(
        !tied(&memory, part("회사 사람들"), "해솔전자", true)
            .await
            .changed,
        "the group that took it in is tied already"
    );

    let name = rows(&memory, "MATCH (n:GroupName) RETURN n.id")
        .first()
        .and_then(|row| text(&row[0]))
        .expect("a name");
    assert!(memory.split_group_name(&name).expect("split"));
    assert_eq!(wholes(&memory, "직장 사람들"), Some(vec![company]));
    assert_eq!(wholes(&memory, "회사 사람들"), Some(Vec::new()));
}

#[tokio::test]
async fn an_entity_goes_in_and_out_of_a_group_on_the_owners_word() {
    let (memory, card) = work().await;
    let (seoha, team) = (id_of(&memory, "서하"), id_of(&memory, "플랫폼 2팀"));
    memory
        .tidy_entities(
            1,
            Vec::new(),
            EntityTidying {
                joins: Vec::new(),
                groups: vec![(team, String::from("회사 사람들"))],
            },
        )
        .await
        .expect("grouped");
    let groups = |memory: &Memory| {
        memory
            .latest_map(20)
            .expect("mapped")
            .entities
            .into_iter()
            .find(|entity| entity.id == seoha)
            .map(|entity| entity.groups)
            .expect("서하")
    };

    assert!(
        tied(&memory, part("서하"), "회사 사람들", true)
            .await
            .changed
    );
    assert_eq!(groups(&memory), ["회사 사람들"]);
    assert!(
        tied(&memory, part("서하"), "회사 사람들", false)
            .await
            .changed
    );
    assert!(groups(&memory).is_empty());
    assert!(
        tied(&memory, part("서하"), "회사 사람들", true)
            .await
            .changed,
        "the owner's word ends keeping it out"
    );
    assert_eq!(groups(&memory), ["회사 사람들"]);

    assert_eq!(
        refused(&memory, Member::Fact(card), "회사 사람들").await,
        NoBelonging::FactInGroup
    );
}
