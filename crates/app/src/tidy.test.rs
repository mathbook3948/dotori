use dotori_memory::FactSource;

use super::*;

fn shown(n: usize) -> Vec<Shown> {
    (1..=n)
        .map(|n| Shown {
            fact: FoundFact {
                id: format!("id{n}"),
                text: format!("사실 {n}"),
                valid_from_ms: 0,
                valid_to_ms: None,
                source: FactSource::Extracted,
                created_ms: 0,
                about: Vec::new(),
                evidence: Vec::new(),
            },
            said: vec![Said {
                at_ms: 1_797_379_200_000,
                text: format!("말 {n}"),
            }],
            crossed: Vec::new(),
        })
        .collect()
}

fn pair(a: &str, b: &str) -> (String, String) {
    (a.to_owned(), b.to_owned())
}

#[test]
fn a_merge_names_shown_facts_once_each() {
    let answer = r#"{"merges": [
        {"keep": "f1", "same": ["f2", "f1", "f9", "f2"]},
        {"keep": "f2", "same": ["f3"]},
        {"keep": "f3", "same": ["f1"]}
    ]}"#;
    assert_eq!(
        decide(answer, &shown(6), &[], &TimeZone::UTC)
            .expect("read")
            .merges,
        [(String::from("id1"), vec![String::from("id2")])]
    );
}

#[test]
fn a_set_holding_two_facts_split_apart_merges_nothing() {
    let answer = r#"{"merges": [{"keep": "f1", "same": ["f2", "f3"]}]}"#;
    assert_eq!(
        decide(answer, &shown(6), &[pair("id3", "id2")], &TimeZone::UTC).expect("read"),
        Tidying::default()
    );
}

#[test]
fn facts_about_different_people_are_never_merged() {
    let mut shown = shown(6);
    shown[0].fact.about = vec![String::from("민수")];
    shown[1].fact.about = vec![String::from("지수")];
    shown[2].fact.about = vec![String::from("민수"), String::from("부산")];
    let answer = r#"{"merges": [{"keep": "f1", "same": ["f2"]}, {"keep": "f3", "same": ["f1"]}]}"#;
    assert_eq!(
        decide(answer, &shown, &[], &TimeZone::UTC)
            .expect("read")
            .merges,
        [(String::from("id3"), vec![String::from("id1")])]
    );
}

#[test]
fn an_answer_that_merges_away_too_many_merges_none() {
    let four = r#"{"merges": [{"keep": "f1", "same": ["f2", "f3", "f4", "f5"]}]}"#;
    assert_eq!(
        decide(four, &shown(7), &[], &TimeZone::UTC).expect("read"),
        Tidying::default()
    );
    let most_shown = r#"{"merges": [{"keep": "f1", "same": ["f2", "f3"]}]}"#;
    assert_eq!(
        decide(most_shown, &shown(3), &[], &TimeZone::UTC).expect("read"),
        Tidying::default()
    );
    let one = r#"{"merges": [{"keep": "f1", "same": ["f2"]}]}"#;
    assert_eq!(
        decide(one, &shown(2), &[], &TimeZone::UTC)
            .expect("read")
            .merges
            .len(),
        1
    );
}

fn dated(n: usize) -> Vec<Shown> {
    let mut shown = shown(n);
    for (day, shown) in shown.iter_mut().enumerate() {
        shown.fact.valid_from_ms = i64::try_from(day).expect("small") * 1_000;
    }
    shown
}

#[test]
fn a_newer_fact_ends_the_older_one_it_changed() {
    let answer = r#"{"merges": [], "changes": [{"older": "f1", "newer": "f3"}]}"#;
    assert_eq!(
        decide(answer, &dated(6), &[], &TimeZone::UTC).expect("read"),
        Tidying {
            merges: Vec::new(),
            changes: vec![pair("id3", "id1")],
            passes: Vec::new(),
            lapses: Vec::new(),
            partings: Vec::new(),
        }
    );
}

#[test]
fn a_change_is_dropped_when_backwards_split_apart_about_others_or_named_twice() {
    let backwards = r#"{"changes": [{"older": "f3", "newer": "f1"}]}"#;
    assert_eq!(
        decide(backwards, &dated(6), &[], &TimeZone::UTC).expect("read"),
        Tidying::default()
    );
    let split = r#"{"changes": [{"older": "f1", "newer": "f3"}]}"#;
    assert_eq!(
        decide(split, &dated(6), &[pair("id3", "id1")], &TimeZone::UTC).expect("read"),
        Tidying::default()
    );
    let mut others = dated(6);
    others[0].fact.about = vec![String::from("민수")];
    others[2].fact.about = vec![String::from("지수")];
    assert_eq!(
        decide(split, &others, &[], &TimeZone::UTC).expect("read"),
        Tidying::default()
    );
    let twice = r#"{"merges": [{"keep": "f1", "same": ["f2"]}],
        "changes": [{"older": "f2", "newer": "f4"}, {"older": "f5", "newer": "f5"},
            {"older": "f3", "newer": "f6"}, {"older": "f6", "newer": "f6"}]}"#;
    assert_eq!(
        decide(twice, &dated(6), &[], &TimeZone::UTC).expect("read"),
        Tidying {
            merges: vec![(String::from("id1"), vec![String::from("id2")])],
            changes: vec![pair("id6", "id3")],
            passes: Vec::new(),
            lapses: Vec::new(),
            partings: Vec::new(),
        }
    );
}

#[test]
fn an_older_fact_that_still_says_something_else_stays() {
    let changes = |rest: &str| {
        let answer =
            format!(r#"{{"changes": [{{"older": "f1", "newer": "f3", "rest": "{rest}"}}]}}"#);
        decide(&answer, &dated(6), &[], &TimeZone::UTC)
            .expect("read")
            .changes
    };
    assert_eq!(changes("같은 팀 동료다"), []);
    assert_eq!(changes(" "), [pair("id3", "id1")]);
}

#[test]
fn facts_from_the_same_time_change_only_by_words_the_owner_said_later() {
    let answer = r#"{"changes": [{"older": "f1", "newer": "f2"}]}"#;
    let backwards = r#"{"changes": [{"older": "f2", "newer": "f1"}]}"#;
    let changes = |answer: &str, shown: &[Shown]| {
        decide(answer, shown, &[], &TimeZone::UTC)
            .expect("read")
            .changes
    };
    let mut shown = shown(4);
    assert_eq!(changes(answer, &shown), []);
    shown[1].said[0].at_ms += 60_000;
    assert_eq!(changes(answer, &shown), [pair("id2", "id1")]);
    assert_eq!(changes(backwards, &shown), []);
}

#[test]
fn crossed_facts_under_different_things_change_but_never_merge() {
    let mut shown = dated(4);
    shown[0].fact.about = vec![String::from("독서 모임")];
    shown[1].fact.about = vec![String::from("회원 명단")];
    let change = r#"{"changes": [{"older": "f1", "newer": "f2"}]}"#;
    let merge = r#"{"merges": [{"keep": "f2", "same": ["f1"]}]}"#;
    let decided =
        |answer: &str, shown: &[Shown]| decide(answer, shown, &[], &TimeZone::UTC).expect("read");
    assert_eq!(decided(change, &shown), Tidying::default());
    shown[0].crossed = vec![String::from("id2")];
    shown[1].crossed = vec![String::from("id1")];
    assert_eq!(decided(change, &shown).changes, [pair("id2", "id1")]);
    assert_eq!(decided(merge, &shown), Tidying::default());
}

#[test]
fn a_newer_fact_may_end_several_but_an_older_one_ends_once() {
    let answer = r#"{"changes": [{"older": "f1", "newer": "f5"}, {"older": "f2", "newer": "f5"},
        {"older": "f1", "newer": "f6"}, {"older": "f5", "newer": "f6"}]}"#;
    assert_eq!(
        decide(answer, &dated(8), &[], &TimeZone::UTC)
            .expect("read")
            .changes,
        [pair("id5", "id1"), pair("id5", "id2")]
    );
}

#[test]
fn merges_and_changes_count_together_against_ending_too_many() {
    let answer = r#"{"merges": [{"keep": "f1", "same": ["f2", "f3"]}],
        "changes": [{"older": "f4", "newer": "f5"}, {"older": "f6", "newer": "f7"}]}"#;
    assert_eq!(
        decide(answer, &dated(9), &[], &TimeZone::UTC).expect("read"),
        Tidying::default()
    );
}

#[test]
fn the_input_shows_each_fact_with_the_owners_words() {
    let input = input(&shown(2), &TimeZone::UTC);
    assert!(input.contains(
        "<fact id=\"f2\" from=\"1970-01-01 Thu 00:00\" about=\"\">\n사실 2\n\
             <owner time=\"2026-12-16 Wed 00:00\">말 2</owner>"
    ));
}

fn cards(n: usize) -> Vec<EntityCard> {
    (1..=n)
        .map(|n| EntityCard {
            id: format!("e-id{n}"),
            kind: String::from("person"),
            name: format!("이름 {n}"),
            aliases: vec![format!("별명 {n}")],
            groups: Vec::new(),
            facts: vec![format!("사실 {n}")],
        })
        .collect()
}

#[test]
fn entities_join_by_their_shown_ids_and_stay_apart_once_split() {
    let answer =
        r#"{"same": [{"keep": "e1", "same": ["e2", "f1"]}, {"keep": "e3", "same": ["e4", "e5"]}]}"#;
    assert_eq!(
        decide_entities(answer, &cards(10), &[pair("e-id4", "e-id5")])
            .expect("read")
            .joins,
        [(String::from("e-id1"), vec![String::from("e-id2")])]
    );
}

#[test]
fn the_entity_input_shows_every_name_its_groups_a_few_facts_and_the_groups_known() {
    let mut shown = cards(1);
    shown[0].groups = vec![String::from("가족"), String::from("동창")];
    let input = entity_input(&shown, &[String::from("가족"), String::from("<회사>")]);
    assert!(input.contains(
        "<entity id=\"e1\" kind=\"person\" names=\"이름 1, 별명 1\" groups=\"가족, 동창\">\n<fact>사실 1</fact>"
    ));
    assert!(
        input.ends_with("<groups>\n<group>가족</group>\n<group>&lt;회사&gt;</group>\n</groups>")
    );
}

#[test]
fn only_the_entity_compared_joins_a_few_named_groups_once_each() {
    let long = "가".repeat(41);
    let answer = format!(
        r#"{{"same": [], "groups": [{{"entity": "e2", "group": "가족"}},
        {{"entity": "e1", "group": " 가족 "}}, {{"entity": "e1", "group": "가족"}},
        {{"entity": "e1", "group": ""}}, {{"entity": "e1", "group": "{long}"}},
        {{"entity": "e1", "group": "동창"}}, {{"entity": "e1", "group": "회사"}},
        {{"entity": "e1", "group": "동호회"}}]}}"#
    );
    let named = |name: &str| (String::from("e-id1"), String::from(name));
    assert_eq!(
        decide_entities(&answer, &cards(3), &[]).expect("read"),
        EntityTidying {
            joins: Vec::new(),
            groups: vec![named("가족"), named("동창"), named("회사")],
        }
    );
}

#[test]
fn groups_hold_even_when_an_answer_joins_too_many() {
    let answer = r#"{"same": [{"keep": "e1", "same": ["e2", "e3"]}],
        "groups": [{"entity": "e1", "group": "가족"}]}"#;
    assert_eq!(
        decide_entities(answer, &cards(3), &[]).expect("read"),
        EntityTidying {
            joins: Vec::new(),
            groups: vec![(String::from("e-id1"), String::from("가족"))],
        }
    );
}

#[test]
fn a_fact_passes_at_the_start_of_the_day_after_its_last_day() {
    let zone = TimeZone::get("Asia/Seoul").expect("a zone");
    let answer = r#"{"passes": [{"fact": "f9", "last_day": "2026-12-19"},
        {"fact": "f1", "last_day": "someday"}, {"fact": "f1", "last_day": "2026-12-20"},
        {"fact": "f1", "last_day": "2026-12-21"}]}"#;
    let until = "2026-12-21T00:00:00+09:00[Asia/Seoul]"
        .parse::<jiff::ZonedDateTime>()
        .expect("a time")
        .timestamp()
        .as_millisecond();
    assert_eq!(
        decide(answer, &dated(6), &[], &zone).expect("read").passes,
        [(String::from("id1"), until)]
    );
}

#[test]
fn a_fact_does_not_pass_before_it_became_true_or_while_merged() {
    let mut shown = dated(6);
    shown[0].fact.valid_from_ms = 2_000_000_000_000;
    let before = r#"{"passes": [{"fact": "f1", "last_day": "2026-12-20"}]}"#;
    assert_eq!(
        decide(before, &shown, &[], &TimeZone::UTC).expect("read"),
        Tidying::default()
    );
    let merged = r#"{"merges": [{"keep": "f3", "same": ["f1"]}],
        "passes": [{"fact": "f1", "last_day": "2026-12-20"}]}"#;
    assert_eq!(
        decide(merged, &dated(6), &[], &TimeZone::UTC)
            .expect("read")
            .passes,
        []
    );
}

#[test]
fn only_the_fact_compared_passes_however_many_plans_are_shown_with_it() {
    let answer = r#"{"passes": [{"fact": "f1", "last_day": "2026-12-20"},
        {"fact": "f2", "last_day": "2026-12-20"}, {"fact": "f3", "last_day": "2026-12-20"},
        {"fact": "f4", "last_day": "2026-12-20"}, {"fact": "f5", "last_day": "2026-12-20"},
        {"fact": "f6", "last_day": "2026-12-20"}]}"#;
    let passes = decide(answer, &dated(6), &[], &TimeZone::UTC)
        .expect("read")
        .passes;
    assert_eq!(
        passes.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
        ["id1"]
    );
}

#[test]
fn only_the_fact_compared_lapses_and_only_when_its_scope_is_not_kept() {
    let lapses = |answer: &str| {
        decide(answer, &dated(6), &[], &TimeZone::UTC)
            .expect("read")
            .lapses
    };
    for scope in ["task", "dotori"] {
        assert_eq!(lapses(&format!(r#"{{"scope": "{scope}"}}"#)), ["id1"]);
    }
    for kept in [
        r#"{"scope": "life"}"#,
        r#"{"scope": "someday"}"#,
        r#"{"merges": []}"#,
        r#"{"merges": [{"keep": "f3", "same": ["f1"]}], "scope": "task"}"#,
    ] {
        assert!(lapses(kept).is_empty(), "{kept}");
    }
}

#[test]
fn a_fact_that_says_several_things_is_put_in_parts_and_nothing_else_happens() {
    let mut shown = shown(6);
    shown[0].fact.text = String::from("노트북 A는 집용, B는 가게용이고 가게 문은 9시에 연다");
    shown[0].fact.about = vec![String::from("노트북 A")];
    let decided = |parts: serde_json::Value, more: serde_json::Value| {
        let mut answer = json!({ "parts": parts, "scope": "task" });
        for (key, value) in more.as_object().expect("an object") {
            answer[key] = value.clone();
        }
        decide(&answer.to_string(), &shown, &[], &TimeZone::UTC).expect("read")
    };
    let parts = json!([
        "노트북 A는 집용이다",
        "노트북 B는 가게용이다",
        "가게 문은 9시에 연다"
    ]);

    let tidying = decided(
        parts.clone(),
        json!({ "merges": [{ "keep": "f1", "same": ["f2"] }] }),
    );
    assert_eq!(
        tidying,
        Tidying {
            partings: vec![Parting {
                id: String::from("id1"),
                was: shown[0].fact.text.clone(),
                parts: vec![
                    String::from("노트북 A는 집용이다"),
                    String::from("노트북 B는 가게용이다"),
                    String::from("가게 문은 9시에 연다"),
                ],
            }],
            ..Tidying::default()
        }
    );
    let taken = decided(
        parts,
        json!({ "merges": [{ "keep": "f2", "same": ["f1"] }] }),
    );
    assert!(taken.partings.is_empty());
    assert_eq!(taken.merges.len(), 1);
}

#[test]
fn parts_that_lose_or_add_something_leave_the_fact_whole() {
    let mut shown = shown(1);
    shown[0].fact.text = String::from("노트북 A는 집용이고 가게 문은 9시에 연다");
    shown[0].fact.about = vec![String::from("노트북 A")];
    for parts in [
        json!([]),
        json!(["노트북 A는 집용이고 가게 문은 9시에 연다"]),
        json!(["노트북 A는 집용이다", "가게 문은 아침에 연다"]),
        json!(["노트북 A는 집용이다", "가게 문은 9시 30분에 연다"]),
        json!(["그것은 집용이다", "가게 문은 9시에 연다"]),
        json!(["노트북 A, 가게 문 9시", "노트북 A, 가게 문 9시"]),
        json!(["노트북 A는 집용이다, 9시", ""]),
        json!(["노트북 A는 집용이다, 9시", "가".repeat(MAX_LENGTH + 1)]),
    ] {
        let answer = json!({ "parts": parts }).to_string();
        assert_eq!(
            decide(&answer, &shown, &[], &TimeZone::UTC).expect("read"),
            Tidying::default(),
            "{answer}"
        );
    }
}

fn group_cards(n: usize) -> Vec<GroupCard> {
    (1..=n)
        .map(|n| GroupCard {
            id: format!("g-id{n}"),
            name: format!("그룹 {n}"),
            names: vec![format!("다른 그룹 {n}")],
            members: vec![format!("사람 {n}"), String::from("<누구>")],
        })
        .collect()
}

#[test]
fn groups_join_by_their_shown_ids_and_stay_apart_once_split() {
    let answer =
        r#"{"same": [{"keep": "g1", "same": ["g2", "e3"]}, {"keep": "g3", "same": ["g4"]}]}"#;
    assert_eq!(
        decide_groups(answer, &group_cards(10), &[pair("g-id3", "g-id4")]).expect("read"),
        [(String::from("g-id1"), vec![String::from("g-id2")])]
    );
    let many = r#"{"same": [{"keep": "g1", "same": ["g2", "g3"]}]}"#;
    assert!(
        decide_groups(many, &group_cards(3), &[])
            .expect("read")
            .is_empty()
    );
}

#[test]
fn the_group_input_shows_every_name_and_a_few_members() {
    assert_eq!(
        group_input(&group_cards(1)),
        "<groups>\n<group id=\"g1\" names=\"그룹 1, 다른 그룹 1\" members=\"사람 1, &lt;누구&gt;\"/>\n</groups>"
    );
}
