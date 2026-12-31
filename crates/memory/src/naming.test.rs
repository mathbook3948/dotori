use super::super::EntityName;
use super::super::EntityTidying;
use super::super::FactSource;
use super::super::Member;
use super::super::NewFact;
use super::super::tests::config;
use super::super::tests::joined;
use super::super::tests::memory;
use super::super::tests::record;
use super::super::tests::rows;
use super::*;

fn called(name: &str) -> Called {
    Called {
        kind: None,
        name: name.to_owned(),
    }
}

async fn fact(memory: &Arc<Memory>, text: &str, kind: &str, name: &str) {
    memory
        .add_fact(NewFact {
            text: text.to_owned(),
            valid_from_ms: 1_000,
            source: FactSource::Extracted,
            about: vec![EntityName {
                kind: kind.to_owned(),
                name: name.to_owned(),
            }],
            mentions: Vec::new(),
            evidence: vec![String::from("r0001")],
            style: 0,
        })
        .await
        .expect("added");
}

async fn work() -> Arc<Memory> {
    let config = config();
    record(&config, &[("heard", Some("owner"), Some("해솔전자"))]);
    let memory = memory(config);
    fact(&memory, "회사는 역에서 가깝다", "place", "회사").await;
    fact(&memory, "해솔전자에 다닌다", "organization", "해솔전자").await;
    fact(
        &memory,
        "플랫폼 2팀 회의는 월요일이다",
        "organization",
        "플랫폼 2팀",
    )
    .await;
    tie(&memory, "플랫폼 2팀", "회사").await;
    memory
}

async fn tie(memory: &Arc<Memory>, part: &str, of: &str) {
    memory
        .belong(Member::Called(called(part)), called(of), true)
        .await
        .expect("written")
        .expect("tied");
}

async fn known(memory: &Arc<Memory>, name: &str) -> Known {
    memory
        .known(called(name))
        .await
        .expect("read")
        .expect("known")
}

async fn join(memory: &Arc<Memory>, thing: &str, into: &str) -> Result<Named, NoBelonging> {
    memory
        .join(called(thing), called(into))
        .await
        .expect("written")
}

fn names(things: &[Thing]) -> Vec<&str> {
    things.iter().map(Thing::name).collect()
}

fn alias(memory: &Memory) -> String {
    rows(memory, "MATCH (a:Alias) RETURN a.id")
        .first()
        .and_then(|row| text(&row[0]))
        .expect("an alias")
}

#[tokio::test]
async fn two_names_of_one_thing_become_one_with_all_that_hung_on_either() {
    let memory = work().await;

    let done = join(&memory, "회사", "해솔전자").await.expect("joined");

    assert!(done.changed);
    let company = known(&memory, "해솔전자").await;
    assert_eq!(company.thing, done.now);
    assert_eq!(company.names, ["회사"]);
    assert_eq!(names(&company.parts), ["플랫폼 2팀"]);
    assert_eq!(company.facts.len(), 2);
    assert_eq!(names(&known(&memory, "플랫폼 2팀").await.of), ["해솔전자"]);
    assert!(
        !join(&memory, "회사", "해솔전자")
            .await
            .expect("one")
            .changed
    );

    fact(&memory, "회사는 9시에 연다", "place", "회사").await;
    assert_eq!(
        known(&memory, "해솔전자").await.facts.len(),
        3,
        "a later fact by the other name and kind joins it too"
    );
}

#[tokio::test]
async fn a_join_the_owner_asked_for_splits_back_to_the_two_it_was() {
    let memory = work().await;
    let before = (
        known(&memory, "회사").await,
        known(&memory, "해솔전자").await,
    );
    join(&memory, "회사", "해솔전자").await.expect("joined");

    assert!(memory.split_alias(&alias(&memory)).expect("split"));

    let after = (
        known(&memory, "회사").await,
        known(&memory, "해솔전자").await,
    );
    assert_eq!(after, before);
}

#[tokio::test]
async fn the_owners_word_ends_keeping_two_names_apart() {
    let memory = work().await;
    fact(&memory, "해솔은 5층이다", "organization", "해솔").await;
    let (short, company) = (
        known(&memory, "해솔").await.thing.id().to_owned(),
        known(&memory, "해솔전자").await.thing.id().to_owned(),
    );
    memory
        .tidy_entities(1, Vec::new(), joined(vec![(company, vec![short])]))
        .await
        .expect("joined");
    assert!(memory.split_alias(&alias(&memory)).expect("split"));
    assert_eq!(rows(&memory, "MATCH (p:Apart) RETURN p.a").len(), 1);

    join(&memory, "해솔", "해솔전자").await.expect("joined");

    assert!(rows(&memory, "MATCH (p:Apart) RETURN p.a").is_empty());
    assert_eq!(known(&memory, "해솔").await.thing.name(), "해솔전자");
}

#[tokio::test]
async fn a_new_name_keeps_everything_and_the_old_name_still_finds_it() {
    let memory = work().await;
    tie(&memory, "회사", "해솔전자").await;

    let renamed = memory
        .rename(called("회사"), String::from(" 춘천 사무실 "))
        .await
        .expect("written")
        .expect("renamed");

    assert_eq!(renamed.now.name(), "춘천 사무실");
    let office = known(&memory, "회사").await;
    assert_eq!(office.thing, renamed.now);
    assert_eq!(office.names, ["회사"]);
    assert_eq!(names(&office.of), ["해솔전자"]);
    assert_eq!(names(&office.parts), ["플랫폼 2팀"]);
    assert_eq!(office.facts.len(), 1);

    let taken = memory
        .rename(called("플랫폼 2팀"), String::from("회사"))
        .await
        .expect("read");
    assert_eq!(taken, Err(NoBelonging::Taken(renamed.now)));
}

#[tokio::test]
async fn groups_join_and_change_names_like_things_do_and_never_join_a_thing() {
    let memory = work().await;
    for (name, group) in [("회사", "직장"), ("플랫폼 2팀", "일터")] {
        let entity = known(&memory, name).await.thing.id().to_owned();
        memory
            .tidy_entities(
                1,
                Vec::new(),
                EntityTidying {
                    joins: Vec::new(),
                    groups: vec![(entity, group.to_owned())],
                },
            )
            .await
            .expect("grouped");
    }
    assert!(matches!(
        join(&memory, "직장", "해솔전자").await,
        Err(NoBelonging::GroupAndThing(_))
    ));

    join(&memory, "직장", "일터").await.expect("joined");
    memory
        .rename(called("일터"), String::from("일하는 곳"))
        .await
        .expect("written")
        .expect("renamed");

    let group = known(&memory, "직장").await;
    assert_eq!(group.thing.name(), "일하는 곳");
    assert_eq!(group.names, ["일터", "직장"]);
    assert_eq!(names(&group.parts), ["회사", "플랫폼 2팀"]);
}

#[tokio::test]
async fn a_join_that_would_close_a_circle_changes_nothing() {
    let memory = work().await;
    tie(&memory, "회사", "해솔전자").await;

    assert!(matches!(
        join(&memory, "플랫폼 2팀", "해솔전자").await,
        Err(NoBelonging::Circle(_))
    ));

    assert_eq!(known(&memory, "플랫폼 2팀").await.facts.len(), 1);
    assert!(rows(&memory, "MATCH (a:Alias) RETURN a.id").is_empty());
}
