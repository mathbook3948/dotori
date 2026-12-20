use dotori_link::form::Lent;

use super::*;
use crate::asked::form_lends as lends;
use crate::language::Language;
use crate::words::speak;

fn grant(secrets: &[&str], tools: &[&str]) -> Form {
    Form::Grant {
        routine: String::from("주가 알림"),
        secrets: secrets
            .iter()
            .map(|name| Lent {
                name: (*name).to_owned(),
                hosts: vec![String::from("api.example.com")],
            })
            .collect(),
        tools: tools.iter().map(|name| (*name).to_owned()).collect(),
    }
}

#[test]
fn a_grant_card_names_what_the_routine_would_use() {
    speak(Language::Korean);
    let vault = grant(&["todoist"], &[]);
    let tools = grant(&[], &["read_desktop", "screenshot_desktop"]);
    let both = grant(&["todoist"], &["read_desktop"]);

    assert!(title(&vault).contains("금고의 값을"));
    assert!(!title(&vault).contains("도구"));
    assert!(title(&tools).contains("도구를"));
    assert!(!title(&tools).contains("금고"));
    assert!(title(&both).contains("금고의 값과 도구를"));
    for form in [&vault, &tools, &both] {
        assert!(title(form).contains("주가 알림"));
    }

    speak(Language::English);
    assert_eq!(title(&vault), "Let the 주가 알림 routine use the vault?");
    assert_eq!(title(&tools), "Let the 주가 알림 routine use tools?");
    assert_eq!(
        title(&both),
        "Let the 주가 알림 routine use the vault and tools?"
    );
}

#[test]
fn a_grant_card_lists_each_secret_and_one_line_for_the_tools() {
    speak(Language::Korean);
    assert_eq!(
        lines_under_the_title(&grant(&["todoist", "shop"], &[])).len(),
        2
    );
    let lines = lines_under_the_title(&grant(&[], &["read_desktop", "screenshot_desktop"]));
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("read_desktop, screenshot_desktop"));
    let both = lines_under_the_title(&grant(&["todoist"], &["read_desktop"]));
    assert_eq!(both.len(), 2);
    assert!(both[0].contains("api.example.com"));
    assert!(both[1].contains("read_desktop"));
}

#[test]
fn a_grant_that_was_answered_says_what_was_allowed_or_kept_back() {
    speak(Language::Korean);
    let both = grant(&["todoist"], &["read_desktop"]);
    let kept = (words().chat.grant_kept)("주가 알림", &lends(&both));
    let declined =
        (words().chat.grant_declined)("주가 알림", &lends(&grant(&[], &["read_desktop"])));
    assert!(kept.contains("금고의 값과 도구를"), "{kept}");
    assert!(declined.contains("도구를"), "{declined}");
    assert!(!declined.contains("금고"), "{declined}");
}
