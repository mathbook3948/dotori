use std::sync::atomic::AtomicBool;

use super::*;
use crate::language::Language;
use crate::past::tests::heard;
use crate::past::tests::keep;
use crate::past::tests::said;
use crate::past::tests::scratch;
use crate::words::speak;

fn owner(text: &str) -> ToWindow {
    ToWindow::Owner {
        text: text.to_owned(),
        files: Vec::new(),
        quote: None,
        at: 1,
    }
}

#[test]
fn a_word_far_into_a_message_is_brought_near_the_start_of_its_row() {
    let text = format!("{} 치과 이야기", "아주 긴 말 ".repeat(20));

    let (shown, places) = snippet(&owner(&text), &Query::of("치과"));

    assert!(shown.starts_with('…'), "{shown}");
    assert_eq!(&shown[places[0].clone()], "치과");
    assert!(shown[..places[0].start].graphemes(true).count() <= LEAD + 1);
}

#[test]
fn a_word_near_the_start_leaves_the_message_as_it_is() {
    let (shown, places) = snippet(&owner("내일\n치과 가기"), &Query::of("치과"));

    assert_eq!(shown, "내일 치과 가기");
    assert_eq!(&shown[places[0].clone()], "치과");
}

#[test]
fn a_phone_hears_what_a_search_found_with_its_marks_counted_as_it_counts() {
    speak(Language::Korean);
    let record = scratch();
    keep(
        &record,
        vec![
            heard(0, "app", "🌱 화분에 물 주기"),
            said(1, "app", &["화분에 물을 줬어요"]),
            heard(2, "app", "치과 예약"),
        ],
    );
    let wanted = AtomicBool::new(true);
    let no_topics = std::collections::HashMap::new();

    let found = found(&record, &TimeZone::UTC, "화분", None, &wanted, &no_topics);

    assert_eq!(found.failed, None);
    assert_eq!(found.none, words().chat.find_none);
    let texts: Vec<&str> = found.hits.iter().map(|hit| hit.text.as_str()).collect();
    assert_eq!(texts, ["화분에 물을 줬어요", "🌱 화분에 물 주기"]);
    assert_eq!(found.hits[0].who, crate::identity::name());
    assert_eq!(found.hits[1].who, words().chat.me);
    assert_eq!(found.hits[0].marks, [Mark { from: 0, to: 2 }]);
    assert_eq!(found.hits[1].marks, [Mark { from: 3, to: 5 }]);
    assert!(found.hits.iter().all(|hit| hit.day.is_some()));
}

#[test]
fn a_line_from_a_chat_app_is_found_with_the_app_it_came_from() {
    speak(Language::Korean);
    let record = scratch();
    keep(
        &record,
        vec![heard(0, "app", "치과 가기"), heard(1, "slack", "치과 예약")],
    );
    let wanted = AtomicBool::new(true);
    let no_topics = std::collections::HashMap::new();

    let found = found(&record, &TimeZone::UTC, "치과", None, &wanted, &no_topics);

    let channels: Vec<Option<&str>> = found
        .hits
        .iter()
        .map(|hit| hit.channel.as_deref())
        .collect();
    assert_eq!(channels, [Some("slack"), None]);
}

#[test]
fn nothing_typed_or_a_search_no_longer_wanted_finds_nothing() {
    speak(Language::Korean);
    let record = scratch();
    keep(&record, vec![heard(0, "app", "화분에 물 주기")]);
    let no_topics = std::collections::HashMap::new();

    let blank = found(
        &record,
        &TimeZone::UTC,
        "  ",
        None,
        &AtomicBool::new(true),
        &no_topics,
    );
    let dropped = found(
        &record,
        &TimeZone::UTC,
        "화분",
        None,
        &AtomicBool::new(false),
        &no_topics,
    );

    assert!(blank.hits.is_empty() && blank.failed.is_none());
    assert!(dropped.hits.is_empty() && dropped.failed.is_none());
}

#[test]
fn a_phone_reads_the_conversation_around_a_found_line() {
    speak(Language::Korean);
    let record = scratch();
    keep(
        &record,
        vec![
            heard(0, "app", "첫 말"),
            said(1, "app", &["첫 답"]),
            heard(2, "app", "치과 예약"),
            said(3, "app", &["예약했어요"]),
        ],
    );
    let no_topics = std::collections::HashMap::new();
    let hit = found(
        &record,
        &TimeZone::UTC,
        "치과",
        None,
        &AtomicBool::new(true),
        &no_topics,
    )
    .hits
    .remove(0);

    let run = shown(&record, &hit.id, Toward::Around);

    assert_eq!(run.failed, None);
    assert_eq!((run.older.as_deref(), run.newer.as_deref()), (None, None));
    let texts: Vec<&str> = run
        .lines
        .iter()
        .filter_map(|said| past::text_of(&said.line))
        .collect();
    assert_eq!(texts, ["첫 말", "첫 답", "치과 예약", "예약했어요"]);
    assert!(
        run.lines
            .iter()
            .any(|said| said.id == hit.id && said.nth == hit.nth)
    );
    let before = shown(&record, &hit.id, Toward::Before);
    assert_eq!(before.lines.len(), 2);
}

#[test]
fn search_labels_topic_hits_and_keeps_around_scoped_to_the_hits_topic() {
    speak(Language::Korean);
    let record = scratch();
    let mut work_before = heard(0, "app", "업무 시작");
    work_before.topic = Some(String::from("work"));
    let default_middle = heard(1, "app", "기본 대화 잡담");
    let mut work_hit = heard(2, "app", "분기 보고서 제출");
    work_hit.topic = Some(String::from("work"));
    let mut work_after = said(3, "app", &["업무 보고서 확인했어요"]);
    work_after.topic = Some(String::from("work"));
    keep(
        &record,
        vec![work_before, default_middle, work_hit, work_after],
    );

    let topics = std::collections::HashMap::from([(String::from("work"), String::from("업무"))]);
    let found = found(
        &record,
        &TimeZone::UTC,
        "보고서",
        None,
        &AtomicBool::new(true),
        &topics,
    );
    assert_eq!(found.hits.len(), 2);
    assert!(
        found
            .hits
            .iter()
            .all(|hit| hit.topic.as_deref() == Some("업무"))
    );

    let run = shown(&record, &found.hits[1].id, Toward::Around);
    let texts: Vec<&str> = run
        .lines
        .iter()
        .filter_map(|said| past::text_of(&said.line))
        .collect();
    assert_eq!(
        texts,
        ["업무 시작", "분기 보고서 제출", "업무 보고서 확인했어요"]
    );
}
