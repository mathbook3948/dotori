use super::*;

fn owner(text: &str, at: i64) -> ToWindow {
    ToWindow::Owner {
        text: String::from(text),
        files: Vec::new(),
        quote: None,
        at,
    }
}

fn reply(text: &str, at: i64) -> ToWindow {
    ToWindow::Reply {
        text: String::from(text),
        files: Vec::new(),
        at,
        before_card: false,
    }
}

fn traffic(channel: &str, who: &str, text: &str) -> ToWindow {
    ToWindow::Traffic {
        channel: String::from(channel),
        place: String::from("C1"),
        who: String::from(who),
        text: String::from(text),
        at: 7,
        files: Vec::new(),
        came: None,
        before_card: false,
    }
}

#[test]
fn anything_said_is_answered_wherever_it_was_said() {
    assert_eq!(
        quote_of(&owner("내일 몇 시야?", 5)),
        Some(QuoteForm::new(SpeakerForm::Owner, "내일 몇 시야?", 5))
    );
    assert_eq!(
        quote_of(&reply("9시예요", 6)),
        Some(QuoteForm::new(SpeakerForm::Dotori, "9시예요", 6))
    );
    assert_eq!(
        quote_of(&traffic("slack", "소라", "hi")),
        Some(QuoteForm::new(SpeakerForm::Owner, "hi", 7).from_place("slack", "C1"))
    );
    assert_eq!(
        quote_of(&traffic("discord", "dotori", "hi")),
        Some(QuoteForm::new(SpeakerForm::Dotori, "hi", 7).from_place("discord", "C1"))
    );
    assert_eq!(
        quote_of(&traffic(
            "routine",
            "dotori",
            "<routine_delivery>chat</routine_delivery>\n맑아요"
        )),
        Some(QuoteForm::new(SpeakerForm::Dotori, "맑아요", 7).from_place("routine", "C1"))
    );
    assert_eq!(quote_of(&traffic("routine", "routine", "날씨 확인")), None);
    assert_eq!(quote_of(&traffic("decision", "owner", "ok")), None);
}

#[test]
fn what_another_topic_passed_here_is_quoted_as_dotoris_not_the_owners() {
    assert_eq!(
        quote_of(&traffic("topic", "topic:개발", "배포해 줘")).map(|quote| quote.by),
        Some(SpeakerForm::Dotori)
    );
}

#[test]
fn a_line_shown_here_of_another_topic_is_quoted_with_that_topic() {
    let from = |line: ToWindow| ToWindow::From {
        topic: String::from("t1"),
        name: String::from("개발"),
        line: Box::new(line),
    };
    let quote = |text: &str, at: i64| {
        Some(QuoteForm::new(SpeakerForm::Dotori, text, at).from_place("topic", "reply:t1"))
    };
    assert_eq!(quote_of(&from(reply("고쳤어요", 6))), quote("고쳤어요", 6));
    assert_eq!(
        quote_of(&from(traffic("topic", "dotori", "다 됐어요"))),
        quote("다 됐어요", 7)
    );
    assert_eq!(quote_of(&from(ToWindow::Retried)), None);
    let long = "긴 답 ".repeat(2_000);
    assert_eq!(
        quote_of(&from(reply(&long, 6))).map(|quote| quote.text),
        Some(long.trim().to_owned())
    );
}

#[test]
fn a_quote_kept_before_it_said_where_still_finds_its_line() {
    let lines = vec![traffic("slack", "dotori", "hi")];
    let kept = QuoteForm::new(SpeakerForm::Dotori, "hi", 7);
    assert_eq!(quoted_line(&lines, &kept), Some(0));
}

#[test]
fn files_sent_alone_are_quoted_by_their_names() {
    let sent = ToWindow::Owner {
        text: String::new(),
        files: vec![
            String::from("/home/me/report.pdf"),
            String::from(r"C:\Users\me\photo.png"),
        ],
        quote: None,
        at: 1,
    };
    assert_eq!(
        quote_of(&sent).map(|quote| quote.text),
        Some(String::from("report.pdf, photo.png"))
    );
}

#[test]
fn a_quote_finds_the_line_it_came_from() {
    let lines = vec![owner("같은 말", 1), reply("답", 2), owner("같은 말", 3)];
    let first = quote_of(&lines[0]).expect("quoted");
    let last = quote_of(&lines[2]).expect("quoted");
    assert_eq!(quoted_line(&lines, &first), Some(0));
    assert_eq!(quoted_line(&lines, &last), Some(2));
    let gone = QuoteForm::new(SpeakerForm::Dotori, "지난 말", 9);
    assert_eq!(quoted_line(&lines, &gone), None);
}
