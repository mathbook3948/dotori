use super::super::EntityName;
use super::super::FactSource;
use super::super::NewFact;
use super::super::Replaced;
use super::super::tests::config;
use super::super::tests::forget_in_record;
use super::super::tests::memory;
use super::super::tests::record;
use super::*;

fn fact(text: &str, evidence: &str) -> NewFact {
    NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_000,
        source: FactSource::Extracted,
        about: vec![EntityName {
            kind: String::from("thing"),
            name: String::from("커피"),
        }],
        mentions: Vec::new(),
        evidence: vec![evidence.to_owned()],
        style: 0,
    }
}

fn texts(facts: &[FoundFact]) -> Vec<&str> {
    facts.iter().map(|fact| fact.text.as_str()).collect()
}

async fn two_said(name: &str) -> (Arc<Memory>, super::super::MemoryConfig, String, String) {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("owner"), Some("아아 좋아해")),
            (
                "heard",
                Some("owner"),
                Some("커피는 아이스 아메리카노로 마셔"),
            ),
        ],
    );
    let memory = memory(config.clone());
    let old = memory
        .add_fact(fact("아이스 아메리카노를 좋아한다", "r0001"))
        .await
        .expect(name);
    std::thread::sleep(std::time::Duration::from_millis(2));
    let kept = memory
        .add_fact(fact("커피는 아이스 아메리카노로 마신다", "r0002"))
        .await
        .expect(name);
    (memory, config, kept, old)
}

#[tokio::test]
async fn an_absorbed_fact_leaves_the_list_and_search_and_shows_under_the_one_kept() {
    let (memory, _, kept, old) = two_said("added").await;
    assert_eq!(
        memory.untidied_fact(1).await.expect("read").map(|f| f.id),
        Some(old.clone()),
        "the fact learned first is compared first"
    );

    memory
        .tidy_facts(
            1,
            vec![kept.clone(), old.clone()],
            Tidying {
                merges: vec![(kept.clone(), vec![old.clone()])],
                ..Tidying::default()
            },
        )
        .await
        .expect("absorbed");

    assert_eq!(
        texts(&memory.latest_facts(10).expect("listed")),
        ["커피는 아이스 아메리카노로 마신다"]
    );
    let found = memory
        .search_facts_by_words("아메리카노", 10)
        .expect("found");
    assert_eq!(texts(&found.facts), ["커피는 아이스 아메리카노로 마신다"]);
    let detail = memory.fact_detail(&kept).expect("read").expect("there");
    assert_eq!(texts(&detail.absorbed), ["아이스 아메리카노를 좋아한다"]);
    assert_eq!(
        detail.fact.evidence,
        ["r0001", "r0002"],
        "the fact kept rests on what the absorbed one rested on"
    );
    assert!(detail.absorbed[0].valid_to_ms.is_some());
    assert_eq!(memory.untidied_fact(1).await.expect("read"), None);
    assert_eq!(memory.overview().expect("read").facts, 1);
}

#[tokio::test]
async fn splitting_undoes_the_merge_and_keeps_the_two_apart() {
    let (memory, _, kept, old) = two_said("added").await;
    memory
        .tidy_facts(
            1,
            Vec::new(),
            Tidying {
                merges: vec![(kept.clone(), vec![old.clone()])],
                ..Tidying::default()
            },
        )
        .await
        .expect("absorbed");

    assert!(memory.split_fact(&old).expect("split"));
    assert!(!memory.split_fact(&old).expect("split already"));

    let detail = memory.fact_detail(&kept).expect("read").expect("there");
    assert!(detail.absorbed.is_empty());
    assert_eq!(detail.fact.evidence, ["r0002"]);
    let back = memory.fact_detail(&old).expect("read").expect("there");
    assert_eq!(back.fact.valid_to_ms, None);
    assert_eq!(texts(&memory.latest_facts(10).expect("listed")).len(), 2);
    assert_eq!(
        memory
            .kept_apart(vec![old.clone(), kept.clone()])
            .await
            .expect("read"),
        [(old, kept)],
        "each pair once, the older number first"
    );
}

#[tokio::test]
async fn erasing_the_fact_kept_erases_what_it_absorbed_and_its_records_keep_it() {
    let (memory, config, kept, old) = two_said("added").await;
    memory
        .tidy_facts(
            1,
            Vec::new(),
            Tidying {
                merges: vec![(kept.clone(), vec![old.clone()])],
                ..Tidying::default()
            },
        )
        .await
        .expect("absorbed");

    forget_in_record(&config, "r0002");
    memory.drop_forgotten().expect("dropped");
    let detail = memory
        .fact_detail(&kept)
        .expect("read")
        .expect("still there");
    assert_eq!(
        detail.fact.evidence,
        ["r0001"],
        "the owner said it in another record too"
    );

    assert!(memory.erase_fact(&kept).expect("erased"));
    assert_eq!(memory.facts(&[old]).expect("read"), []);
}

#[tokio::test]
async fn only_facts_that_still_hold_are_absorbed() {
    let (memory, _, kept, old) = two_said("added").await;
    memory
        .tidy_facts(
            1,
            Vec::new(),
            Tidying {
                merges: vec![(kept.clone(), vec![old.clone()])],
                ..Tidying::default()
            },
        )
        .await
        .expect("absorbed");
    assert!(
        memory
            .tidy_facts(
                1,
                Vec::new(),
                Tidying {
                    merges: vec![(old.clone(), vec![kept.clone()])],
                    ..Tidying::default()
                }
            )
            .await
            .is_err()
    );
    assert!(
        memory
            .tidy_facts(
                1,
                Vec::new(),
                Tidying {
                    merges: vec![(kept.clone(), vec![kept])],
                    ..Tidying::default()
                }
            )
            .await
            .is_err()
    );
}

#[tokio::test]
async fn splitting_one_of_two_on_the_same_record_keeps_the_record() {
    let (memory, _, kept, old) = two_said("added").await;
    let twin = memory
        .add_fact(fact("아아를 좋아한다", "r0001"))
        .await
        .expect("added");
    memory
        .tidy_facts(
            1,
            Vec::new(),
            Tidying {
                merges: vec![(kept.clone(), vec![old, twin.clone()])],
                ..Tidying::default()
            },
        )
        .await
        .expect("absorbed");

    assert!(memory.split_fact(&twin).expect("split"));
    let detail = memory.fact_detail(&kept).expect("read").expect("there");
    assert_eq!(detail.fact.evidence, ["r0001", "r0002"]);
}

#[tokio::test]
async fn a_split_deep_in_merges_is_exact_and_kept_apart_from_the_top() {
    let (memory, config, kept, old) = two_said("added").await;
    drop(config);
    memory
        .tidy_facts(
            1,
            Vec::new(),
            Tidying {
                merges: vec![(kept.clone(), vec![old.clone()])],
                ..Tidying::default()
            },
        )
        .await
        .expect("absorbed");
    let top = memory
        .add_fact(NewFact {
            evidence: vec![String::from("r0002")],
            ..fact("커피는 늘 아이스 아메리카노다", "r0002")
        })
        .await
        .expect("added");
    memory
        .tidy_facts(
            1,
            Vec::new(),
            Tidying {
                merges: vec![(top.clone(), vec![kept.clone()])],
                ..Tidying::default()
            },
        )
        .await
        .expect("absorbed");

    assert!(memory.split_fact(&old).expect("split"));

    let top_detail = memory.fact_detail(&top).expect("read").expect("there");
    assert_eq!(top_detail.fact.evidence, ["r0002"]);
    assert_eq!(
        texts(&top_detail.absorbed),
        ["커피는 아이스 아메리카노로 마신다"]
    );
    assert_eq!(
        memory
            .kept_apart(vec![old.clone(), top.clone()])
            .await
            .expect("read")
            .len(),
        1,
        "what the top absorbed was split apart from it"
    );
}

async fn moved(name: &str) -> (Arc<Memory>, String, String) {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("owner"), Some("나 서울 살아")),
            ("heard", Some("owner"), Some("부산으로 이사했어")),
        ],
    );
    let memory = memory(config);
    let old = memory
        .add_fact(NewFact {
            valid_from_ms: 1_000,
            ..fact("서울에 산다", "r0001")
        })
        .await
        .expect(name);
    let new = memory
        .add_fact(NewFact {
            valid_from_ms: 5_000,
            ..fact("부산에 산다", "r0002")
        })
        .await
        .expect(name);
    (memory, new, old)
}

#[tokio::test]
async fn a_fact_a_newer_one_changed_ends_when_the_newer_one_became_true() {
    let (memory, new, old) = moved("added").await;

    memory
        .tidy_facts(
            1,
            vec![new.clone()],
            Tidying {
                changes: vec![(new.clone(), old.clone())],
                ..Tidying::default()
            },
        )
        .await
        .expect("ended");

    let ended = memory.fact_detail(&old).expect("read").expect("there");
    assert_eq!(ended.fact.valid_to_ms, Some(5_000));
    assert_eq!(
        ended.next,
        Some(Replaced {
            fact: memory
                .facts(std::slice::from_ref(&new))
                .expect("read")
                .remove(0),
            by_tidying: true,
        })
    );
    let newer = memory.fact_detail(&new).expect("read").expect("there");
    assert_eq!(newer.previous.len(), 1);
    assert_eq!(newer.previous[0].fact.id, old);
    assert!(newer.previous[0].by_tidying);
    assert_eq!(newer.next, None);
    assert_eq!(
        texts(&memory.latest_facts(10).expect("listed")),
        ["부산에 산다", "서울에 산다"],
        "a fact that ended stays in the list, as one the owner's words replaced"
    );
}

#[tokio::test]
async fn splitting_a_fact_tidying_ended_brings_it_back_and_keeps_the_two_apart() {
    let (memory, new, old) = moved("added").await;
    memory
        .tidy_facts(
            1,
            Vec::new(),
            Tidying {
                changes: vec![(new.clone(), old.clone())],
                ..Tidying::default()
            },
        )
        .await
        .expect("ended");

    assert!(memory.split_fact(&old).expect("split"));
    assert!(!memory.split_fact(&old).expect("split already"));

    let back = memory.fact_detail(&old).expect("read").expect("there");
    assert_eq!(back.fact.valid_to_ms, None);
    assert_eq!(back.next, None);
    assert_eq!(
        memory
            .fact_detail(&new)
            .expect("read")
            .expect("there")
            .previous,
        []
    );
    assert_eq!(
        memory
            .kept_apart(vec![old.clone(), new.clone()])
            .await
            .expect("read")
            .len(),
        1
    );
}

#[tokio::test]
async fn a_fact_the_owner_replaced_is_not_split_off() {
    let (memory, new, old) = moved("added").await;
    let newest = memory
        .supersede_fact(
            new.clone(),
            NewFact {
                valid_from_ms: 9_000,
                ..fact("대구에 산다", "r0002")
            },
        )
        .await
        .expect("replaced");
    drop(old);

    assert!(!memory.split_fact(&new).expect("asked"));
    let detail = memory.fact_detail(&newest).expect("read").expect("there");
    assert_eq!(detail.previous.len(), 1);
    assert!(!detail.previous[0].by_tidying);
}

#[tokio::test]
async fn tidying_ends_no_fact_for_an_older_one_and_a_fact_may_end_several() {
    let (memory, new, old) = moved("added").await;
    assert!(
        memory
            .tidy_facts(
                1,
                Vec::new(),
                Tidying {
                    changes: vec![(old.clone(), new.clone())],
                    ..Tidying::default()
                }
            )
            .await
            .is_err(),
        "a fact that became true earlier does not end a later one"
    );
    assert!(
        memory
            .tidy_facts(
                1,
                Vec::new(),
                Tidying {
                    changes: vec![(new.clone(), new.clone())],
                    ..Tidying::default()
                }
            )
            .await
            .is_err()
    );

    let replaced = memory
        .supersede_fact(
            old.clone(),
            NewFact {
                valid_from_ms: 3_000,
                ..fact("대구에 산다", "r0002")
            },
        )
        .await
        .expect("replaced");
    let third = memory
        .add_fact(NewFact {
            valid_from_ms: 500,
            ..fact("인천에 산다", "r0001")
        })
        .await
        .expect("added");
    memory
        .tidy_facts(
            1,
            Vec::new(),
            Tidying {
                changes: vec![
                    (replaced.clone(), third.clone()),
                    (new.clone(), replaced.clone()),
                ],
                ..Tidying::default()
            },
        )
        .await
        .expect("ended");

    let detail = memory.fact_detail(&replaced).expect("read").expect("there");
    let mut previous: Vec<(&str, bool)> = detail
        .previous
        .iter()
        .map(|previous| (previous.fact.id.as_str(), previous.by_tidying))
        .collect();
    previous.sort_unstable();
    let mut wanted = vec![(old.as_str(), false), (third.as_str(), true)];
    wanted.sort_unstable();
    assert_eq!(
        previous, wanted,
        "a fact the owner's words made replace one still ends another that tidying finds"
    );
    assert_eq!(detail.fact.valid_to_ms, Some(5_000));
}

#[tokio::test]
async fn every_fact_is_compared_again_in_a_new_round() {
    let (memory, new, old) = moved("added").await;
    memory
        .tidy_facts(
            1,
            vec![old.clone(), new.clone()],
            Tidying {
                ..Tidying::default()
            },
        )
        .await
        .expect("compared");
    assert_eq!(memory.untidied_fact(1).await.expect("read"), None);

    assert_eq!(
        memory.untidied_fact(2).await.expect("read").map(|f| f.id),
        Some(old.clone())
    );
    memory
        .tidy_facts(
            2,
            vec![old],
            Tidying {
                ..Tidying::default()
            },
        )
        .await
        .expect("compared");
    assert_eq!(
        memory.untidied_fact(2).await.expect("read").map(|f| f.id),
        Some(new)
    );
}

async fn planned(name: &str) -> (Arc<Memory>, String) {
    let config = config();
    record(&config, &[("heard", Some("owner"), Some("20일에 치과 가"))]);
    let memory = memory(config);
    let plan = memory
        .add_fact(NewFact {
            valid_from_ms: 1_000,
            ..fact("12월 20일에 치과에 간다", "r0001")
        })
        .await
        .expect(name);
    (memory, plan)
}

fn passing(id: &str, until: i64) -> Tidying {
    Tidying {
        passes: vec![(id.to_owned(), until)],
        ..Tidying::default()
    }
}

#[tokio::test]
async fn a_fact_ends_once_its_time_passes_and_not_before() {
    let (memory, plan) = planned("added").await;
    let until = now_ms() + 86_400_000;
    memory
        .tidy_facts(1, vec![plan.clone()], passing(&plan, until))
        .await
        .expect("tidied");

    assert!(!memory.end_passed_facts(until - 1).await.expect("swept"));
    let before = memory.fact_detail(&plan).expect("read").expect("there");
    assert_eq!(before.fact.valid_to_ms, None);
    assert!(!before.passed);

    assert!(memory.end_passed_facts(until).await.expect("swept"));
    assert!(!memory.end_passed_facts(until + 1).await.expect("swept"));
    let after = memory.fact_detail(&plan).expect("read").expect("there");
    assert_eq!(after.fact.valid_to_ms, Some(until));
    assert!(after.passed);
    assert_eq!(
        texts(&memory.latest_facts(10).expect("listed")),
        ["12월 20일에 치과에 간다"],
        "a fact that passed stays in the list"
    );
}

#[tokio::test]
async fn a_fact_whose_time_passed_reads_as_ended_before_it_is_swept() {
    let (memory, plan) = planned("added").await;
    memory
        .tidy_facts(1, vec![plan.clone()], passing(&plan, 9_000))
        .await
        .expect("tidied");

    let detail = memory.fact_detail(&plan).expect("read").expect("there");
    assert_eq!(detail.fact.valid_to_ms, Some(9_000));
    assert!(detail.passed, "it can be kept already");
    assert!(memory.whole_map().expect("mapped").facts.is_empty());
    assert_eq!(memory.overview().expect("counted").live_facts, 0);

    assert!(memory.split_fact(&plan).expect("kept"));
    let kept = memory.fact_detail(&plan).expect("read").expect("there");
    assert_eq!(kept.fact.valid_to_ms, None);
    assert_eq!(memory.overview().expect("counted").live_facts, 1);
}

#[tokio::test]
async fn keeping_a_fact_that_passed_brings_it_back_for_good() {
    let (memory, plan) = planned("added").await;
    memory
        .tidy_facts(1, Vec::new(), passing(&plan, 9_000))
        .await
        .expect("tidied");
    memory.end_passed_facts(9_000).await.expect("swept");

    assert!(memory.split_fact(&plan).expect("kept"));
    assert!(!memory.split_fact(&plan).expect("kept already"));
    let kept = memory.fact_detail(&plan).expect("read").expect("there");
    assert_eq!(kept.fact.valid_to_ms, None);
    assert!(!kept.passed);

    memory
        .tidy_facts(1, Vec::new(), passing(&plan, 9_000))
        .await
        .expect("tidied");
    assert!(!memory.end_passed_facts(20_000).await.expect("swept"));
    assert_eq!(
        memory
            .fact_detail(&plan)
            .expect("read")
            .expect("there")
            .fact
            .valid_to_ms,
        None,
        "a fact the owner kept never gets an end again"
    );
}

#[tokio::test]
async fn a_fact_gets_no_end_before_it_became_true_or_once_it_ended() {
    let (memory, plan) = planned("added").await;
    memory
        .tidy_facts(1, Vec::new(), passing(&plan, 1_000))
        .await
        .expect("tidied");
    assert!(!memory.end_passed_facts(20_000).await.expect("swept"));
}

#[tokio::test]
async fn a_fact_said_again_after_its_day_passed_is_kept_as_a_new_one() {
    let (memory, plan) = planned("added").await;
    memory
        .tidy_facts(1, vec![plan.clone()], passing(&plan, 9_000))
        .await
        .expect("tidied");

    let again = memory
        .add_fact(NewFact {
            valid_from_ms: 10_000,
            ..fact("12월 20일에 치과에 간다", "r0001")
        })
        .await
        .expect("added");
    assert_ne!(again, plan, "the passed fact does not stand in for it");
    memory.end_passed_facts(now_ms()).await.expect("swept");
    assert_eq!(memory.overview().expect("counted").live_facts, 1);
}

#[tokio::test]
async fn a_fact_not_worth_keeping_ends_until_the_owner_brings_it_back() {
    let config = config();
    record(
        &config,
        &[("heard", Some("owner"), Some("파일 이름은 바꿨어"))],
    );
    let memory = memory(config);
    let done = memory
        .add_fact(fact("파일 이름을 바꿨다", "r0001"))
        .await
        .expect("added");
    let lapsing = Tidying {
        lapses: vec![done.clone()],
        ..Tidying::default()
    };
    memory
        .tidy_facts(1, vec![done.clone()], lapsing.clone())
        .await
        .expect("tidied");
    let ended = memory.fact_detail(&done).expect("read").expect("there");
    assert!(ended.passed && ended.fact.valid_to_ms.is_some());

    assert!(memory.split_fact(&done).expect("brought back"));
    memory
        .tidy_facts(2, vec![done.clone()], lapsing)
        .await
        .expect("tidied");
    let kept = memory.fact_detail(&done).expect("read").expect("there");
    assert_eq!(kept.fact.valid_to_ms, None, "the owner kept it");
}

#[tokio::test]
async fn a_fact_the_owner_asked_to_remember_never_lapses() {
    let config = config();
    record(
        &config,
        &[("heard", Some("owner"), Some("공구는 창고에 있어"))],
    );
    let memory = memory(config);
    let told = memory
        .add_fact(NewFact {
            source: FactSource::Told,
            ..fact("공구는 창고에 있다", "r0001")
        })
        .await
        .expect("added");
    let found = memory
        .add_fact(fact("공구는 집 뒤 창고에 있다", "r0001"))
        .await
        .expect("added");
    memory
        .tidy_facts(
            1,
            vec![told.clone()],
            Tidying {
                lapses: vec![told.clone()],
                ..Tidying::default()
            },
        )
        .await
        .expect("tidied");
    let kept = memory.fact_detail(&told).expect("read").expect("there");
    assert_eq!(kept.fact.valid_to_ms, None);

    memory
        .tidy_facts(
            1,
            vec![found.clone()],
            Tidying {
                merges: vec![(found.clone(), vec![told])],
                lapses: vec![found.clone()],
                ..Tidying::default()
            },
        )
        .await
        .expect("tidied");
    let kept = memory.fact_detail(&found).expect("read").expect("there");
    assert_eq!(kept.fact.valid_to_ms, None, "it holds what the owner told");
}

#[tokio::test]
async fn a_fact_that_took_the_place_of_another_never_lapses_but_still_passes() {
    let config = config();
    record(
        &config,
        &[("heard", Some("owner"), Some("시안 마감 15일로 밀렸어"))],
    );
    let memory = memory(config);
    let old = memory
        .add_fact(fact("시안 마감은 10일이다", "r0001"))
        .await
        .expect("added");
    let new = memory
        .supersede_fact(
            old,
            NewFact {
                valid_from_ms: 20_000,
                ..fact("시안 마감은 15일이다", "r0001")
            },
        )
        .await
        .expect("changed");
    let same = memory
        .add_fact(fact("시안은 15일까지 낸다", "r0001"))
        .await
        .expect("added");
    let tidy = |tidying: Tidying| memory.tidy_facts(1, Vec::new(), tidying);
    let ended = |id: &str| {
        let detail = memory.fact_detail(id).expect("read").expect("there");
        detail.fact.valid_to_ms
    };

    tidy(Tidying {
        lapses: vec![new.clone()],
        ..Tidying::default()
    })
    .await
    .expect("tidied");
    assert_eq!(ended(&new), None);

    tidy(Tidying {
        merges: vec![(same.clone(), vec![new])],
        ..Tidying::default()
    })
    .await
    .expect("tidied");
    tidy(Tidying {
        lapses: vec![same.clone()],
        ..Tidying::default()
    })
    .await
    .expect("tidied");
    assert_eq!(ended(&same), None, "it holds what took the place");

    tidy(Tidying {
        passes: vec![(same.clone(), 30_000)],
        ..Tidying::default()
    })
    .await
    .expect("tidied");
    memory.end_passed_facts(now_ms()).await.expect("swept");
    assert_eq!(ended(&same), Some(30_000));
}

#[tokio::test]
async fn a_fact_that_tidying_put_in_the_place_of_another_still_lapses() {
    let config = config();
    record(
        &config,
        &[("heard", Some("owner"), Some("이제 12개 남았어"))],
    );
    let memory = memory(config);
    let old = memory
        .add_fact(fact("옮길 파일이 30개 남았다", "r0001"))
        .await
        .expect("added");
    let new = memory
        .add_fact(NewFact {
            valid_from_ms: 20_000,
            ..fact("옮길 파일이 12개 남았다", "r0001")
        })
        .await
        .expect("added");

    memory
        .tidy_facts(
            1,
            Vec::new(),
            Tidying {
                changes: vec![(new.clone(), old)],
                ..Tidying::default()
            },
        )
        .await
        .expect("tidied");
    memory
        .tidy_facts(
            1,
            Vec::new(),
            Tidying {
                lapses: vec![new.clone()],
                ..Tidying::default()
            },
        )
        .await
        .expect("tidied");

    let detail = memory.fact_detail(&new).expect("read").expect("there");
    assert!(detail.fact.valid_to_ms.is_some());
}

#[tokio::test]
async fn a_round_that_finds_most_facts_not_worth_keeping_ends_only_a_few() {
    let config = config();
    record(
        &config,
        &[("heard", Some("owner"), Some("이것저것 말했어"))],
    );
    let memory = memory(config);
    let mut ids = Vec::new();
    for n in 0..12 {
        ids.push(
            memory
                .add_fact(fact(&format!("{n}번째 화분은 창가에 둔다"), "r0001"))
                .await
                .expect("added"),
        );
    }
    let holding = || {
        ids.iter()
            .filter(|id| {
                let detail = memory.fact_detail(id).expect("read").expect("there");
                detail.fact.valid_to_ms.is_none()
            })
            .count()
    };
    for id in &ids {
        memory
            .tidy_facts(
                1,
                vec![id.clone()],
                Tidying {
                    lapses: vec![id.clone()],
                    ..Tidying::default()
                },
            )
            .await
            .expect("tidied");
    }
    assert_eq!(holding(), 8, "a third of the twelve ended");
}

async fn parted(name: &str) -> (Arc<Memory>, String, Vec<FoundFact>) {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("owner"), Some("커피는 아이스, 차는 2잔만")),
            ("heard", Some("owner"), Some("차는 보리차가 좋아")),
        ],
    );
    let memory = memory(config);
    let mut both = fact("커피는 아이스로 마시고 차는 하루 2잔만 마신다", "r0001");
    both.source = FactSource::Told;
    both.mentions = vec![EntityName {
        kind: String::from("thing"),
        name: String::from("차"),
    }];
    let whole = memory.add_fact(both).await.expect(name);
    memory
        .tidy_facts(1, vec![whole.clone()], parting(&whole))
        .await
        .expect("parted");
    let mut parts = memory.latest_facts(10).expect("listed");
    parts.sort_by(|a, b| b.text.cmp(&a.text));
    (memory, whole, parts)
}

fn parting(whole: &str) -> Tidying {
    Tidying {
        partings: vec![Parting {
            id: whole.to_owned(),
            was: String::from("커피는 아이스로 마시고 차는 하루 2잔만 마신다"),
            parts: vec![
                String::from("커피는 아이스로 마신다"),
                String::from("차는 하루 2잔만 마신다"),
            ],
        }],
        ..Tidying::default()
    }
}

#[tokio::test]
async fn a_fact_put_in_parts_ends_for_facts_that_rest_on_the_same_words() {
    let (memory, whole, parts) = parted("added").await;

    assert_eq!(
        texts(&parts),
        ["커피는 아이스로 마신다", "차는 하루 2잔만 마신다"]
    );
    for part in &parts {
        assert_eq!(part.evidence, ["r0001"]);
        assert_eq!(part.source, FactSource::Told);
        assert_eq!(part.valid_from_ms, 1_000);
        assert_eq!(part.valid_to_ms, None);
    }
    assert_eq!(parts[0].about, ["커피"]);
    assert_eq!(parts[1].about, ["커피"], "none named, so about the same");
    let old = memory.facts(std::slice::from_ref(&whole)).expect("read");
    assert!(old[0].valid_to_ms.is_some());
    assert_eq!(
        memory.untidied_fact(1).await.expect("read").map(|f| f.text),
        memory
            .untidied_fact(1)
            .await
            .expect("read")
            .filter(|f| parts.contains(f))
            .map(|f| f.text),
        "its parts are compared next"
    );
    assert!(memory.untidied_fact(1).await.expect("read").is_some());
    let detail = memory
        .fact_detail(&parts[0].id)
        .expect("read")
        .expect("there");
    assert!(detail.absorbed.is_empty());
    assert_eq!(detail.previous.len(), 1);
    assert_eq!(detail.previous[0].fact.id, whole);
    assert!(detail.previous[0].by_tidying);
    let found = memory.search_facts_by_words("아이스", 10).expect("found");
    assert_eq!(texts(&found.facts), ["커피는 아이스로 마신다"]);
}

#[tokio::test]
async fn a_part_is_not_parted_and_a_fact_whose_text_changed_stays_whole() {
    let (memory, _, parts) = parted("added").await;
    let part = Parting {
        id: parts[0].id.clone(),
        was: parts[0].text.clone(),
        parts: vec![
            String::from("커피를 마신다"),
            String::from("아이스를 마신다"),
        ],
    };
    let changed = Parting {
        was: String::from("다른 글"),
        ..part.clone()
    };
    memory
        .tidy_facts(
            1,
            Vec::new(),
            Tidying {
                partings: vec![part, changed],
                ..Tidying::default()
            },
        )
        .await
        .expect("tidied");
    assert_eq!(memory.latest_facts(10).expect("listed").len(), 2);
}

#[tokio::test]
async fn a_fact_put_back_together_takes_the_place_of_its_parts_and_stays_whole() {
    let (memory, whole, parts) = parted("added").await;
    let barley = memory
        .add_fact(fact("차는 하루 2잔까지 마신다", "r0002"))
        .await
        .expect("added");
    memory
        .tidy_facts(
            1,
            Vec::new(),
            Tidying {
                merges: vec![(parts[1].id.clone(), vec![barley.clone()])],
                ..Tidying::default()
            },
        )
        .await
        .expect("absorbed");

    assert!(memory.split_fact(&whole).expect("split"));

    assert_eq!(
        texts(&memory.latest_facts(10).expect("listed")),
        ["커피는 아이스로 마시고 차는 하루 2잔만 마신다"]
    );
    let detail = memory.fact_detail(&whole).expect("read").expect("there");
    assert_eq!(detail.fact.valid_to_ms, None);
    assert_eq!(texts(&detail.absorbed), ["차는 하루 2잔까지 마신다"]);
    assert_eq!(detail.next, None);
    memory
        .tidy_facts(2, Vec::new(), parting(&whole))
        .await
        .expect("tidied");
    assert_eq!(
        memory.latest_facts(10).expect("listed").len(),
        1,
        "the owner put it back, so it is not parted again"
    );
    assert!(memory.split_fact(&barley).expect("split"));
    assert_eq!(memory.latest_facts(10).expect("listed").len(), 2);
}

#[tokio::test]
async fn erasing_a_part_erases_the_whole_text_and_leaves_the_other_part() {
    let (memory, whole, parts) = parted("added").await;

    assert!(memory.erase_fact(&parts[0].id).expect("erased"));

    assert_eq!(memory.facts(&[whole]).expect("read"), []);
    let left = memory.latest_facts(10).expect("listed");
    assert_eq!(texts(&left), ["차는 하루 2잔만 마신다"]);
    assert_eq!(left[0].evidence, ["r0001"]);
}

#[tokio::test]
async fn a_fact_put_back_together_keeps_what_its_parts_came_to_rest_on() {
    let (memory, whole, parts) = parted("added").await;
    let mut again = fact("차는 하루 2잔만 마신다", "r0002");
    again.about = vec![EntityName {
        kind: String::from("thing"),
        name: String::from("보리차"),
    }];
    assert_eq!(memory.add_fact(again).await.expect("added"), parts[1].id);

    assert!(memory.split_fact(&whole).expect("split"));

    let back = memory.facts(&[whole]).expect("read");
    assert_eq!(back[0].evidence, ["r0001", "r0002"]);
    assert_eq!(back[0].about, ["보리차", "커피"]);
}

#[tokio::test]
async fn a_fact_put_back_together_is_compared_again_when_another_fact_ended_a_part() {
    for ended in [false, true] {
        let (memory, whole, parts) = parted("added").await;
        let mut newer = fact("차는 이제 하루 5잔 마신다", "r0002");
        newer.valid_from_ms = 2_000;
        let newer = memory.add_fact(newer).await.expect("added");
        let changes = if ended {
            vec![(newer.clone(), parts[1].id.clone())]
        } else {
            Vec::new()
        };
        memory
            .tidy_facts(
                1,
                vec![parts[0].id.clone(), parts[1].id.clone(), newer.clone()],
                Tidying {
                    changes,
                    ..Tidying::default()
                },
            )
            .await
            .expect("tidied");

        assert!(memory.split_fact(&whole).expect("split"));

        assert_eq!(
            memory.untidied_fact(1).await.expect("read").map(|f| f.id),
            ended.then_some(whole)
        );
    }
}

#[tokio::test]
async fn a_fact_whose_parts_lack_one_of_its_words_stays_whole() {
    let config = config();
    record(&config, &[("heard", Some("owner"), Some("커피랑 차"))]);
    let memory = memory(config);
    let text = "커피는 우유 없이 마시고 차는 하루 2잔만 마신다";
    let whole = memory.add_fact(fact(text, "r0001")).await.expect("added");
    memory
        .tidy_facts(
            1,
            Vec::new(),
            Tidying {
                partings: vec![Parting {
                    id: whole,
                    was: String::from(text),
                    parts: vec![
                        String::from("커피를 마신다"),
                        String::from("차는 하루 2잔만 마신다"),
                    ],
                }],
                ..Tidying::default()
            },
        )
        .await
        .expect("tidied");
    assert_eq!(texts(&memory.latest_facts(10).expect("listed")), [text]);
}
