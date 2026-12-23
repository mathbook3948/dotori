use super::*;

fn card() -> Card {
    Card {
        tag: String::from("00112233445566778899aabb"),
        title: String::from("이 작업을 실행할까요?"),
        rows: vec![
            (String::from("도구"), String::from("명령 실행")),
            (String::from("명령"), String::from("ls\n-la")),
        ],
        notes: vec![
            String::from("전체 내용은 PC의 대화창에서 확인해 보세요"),
            String::from("승인하면 바로 실행해요"),
        ],
        buttons: vec![
            Button {
                label: String::from("거절"),
                primary: false,
            },
            Button {
                label: String::from("승인"),
                primary: true,
            },
        ],
    }
}

#[test]
fn a_card_reads_as_its_title_rows_and_notes() {
    assert_eq!(
        card().text(None, 2000),
        "이 작업을 실행할까요?\n\n도구: 명령 실행\n\n명령\nls\n-la\n\n전체 내용은 PC의 대화창에서 확인해 보세요\n\n승인하면 바로 실행해요"
    );
}

#[test]
fn a_settled_card_keeps_what_it_said_within_the_limit() {
    let mut long = card();
    long.rows[1].1 = "가".repeat(3000);

    let text = long.text(Some("김민지 님이 승인했어요"), 2000);

    assert_eq!(text.chars().count(), 2000);
    assert!(text.ends_with("…\n\n김민지 님이 승인했어요"));
}

#[test]
fn a_button_carries_only_the_tag_and_its_number() {
    let card = card();

    assert_eq!(card.value(1), "00112233445566778899aabb:1");
    assert_eq!(pressed(&card.value(1)), Some((card.tag.clone(), 1)));
    assert_eq!(pressed("00112233445566778899aabb"), None);
    assert_eq!(pressed("not-a-token:1"), None);
    assert_eq!(pressed("00112233445566778899aabb:yes"), None);
}

#[test]
fn tags_differ_and_fit_a_telegram_button() {
    let one = tag().expect("random");
    let other = tag().expect("random");

    assert_ne!(one, other);
    assert!(format!("{one}:99").len() <= 64);
    assert!(pressed(&format!("{one}:0")).is_some());
}

#[test]
fn a_long_label_is_cut() {
    let mut card = card();
    card.buttons[0].label = format!("{}로 로그인", "a".repeat(100));

    let labels: Vec<String> = card
        .labels(25)
        .into_iter()
        .map(|(_, _, label)| label)
        .collect();

    assert_eq!(labels[0].chars().count(), LABEL);
    assert!(labels[0].ends_with('…'));
    assert_eq!(labels[1], "승인");
}

#[test]
fn too_many_buttons_keep_the_last_one_that_declines() {
    let mut card = card();
    card.buttons = (0..30)
        .map(|n| Button {
            label: format!("{n}"),
            primary: true,
        })
        .collect();

    let kept: Vec<usize> = card.labels(25).into_iter().map(|(n, _, _)| n).collect();

    assert_eq!(kept.len(), 25);
    assert_eq!(kept[23], 23);
    assert_eq!(kept[24], 29);
    assert_eq!(card.labels(30).len(), 30);
}

#[test]
fn someone_else_is_told_once_per_card() {
    let refusals = Refusals::default();

    assert!(refusals.first("20.1", "U2"));
    assert!(!refusals.first("20.1", "U2"));
    assert!(refusals.first("20.1", "U3"));
    assert!(refusals.first("20.2", "U2"));
}

#[test]
fn a_card_settled_with_nothing_to_say_adds_no_line() {
    assert_eq!(card().text(Some(""), 2000), card().text(None, 2000));
}
