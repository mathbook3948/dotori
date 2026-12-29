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
        before_card: false,
    }
}

#[test]
fn what_is_said_here_is_answered_and_other_channels_are_not() {
    assert_eq!(
        quote_of(&owner("내일 몇 시야?", 5)),
        Some(QuoteForm::new(SpeakerForm::Owner, "내일 몇 시야?", 5))
    );
    assert_eq!(
        quote_of(&reply("9시예요", 6)),
        Some(QuoteForm::new(SpeakerForm::Dotori, "9시예요", 6))
    );
    assert_eq!(quote_of(&traffic("slack", "민아", "hi")), None);
    assert_eq!(quote_of(&traffic("slack", "dotori", "hi")), None);
    assert_eq!(
        quote_of(&traffic(
            "routine",
            "dotori",
            "<routine_delivery>chat</routine_delivery>\n맑아요"
        )),
        Some(QuoteForm::new(SpeakerForm::Dotori, "맑아요", 7))
    );
    assert_eq!(quote_of(&traffic("routine", "routine", "날씨 확인")), None);
    assert_eq!(quote_of(&traffic("decision", "owner", "ok")), None);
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
