use super::*;

fn whys(text: &str) -> Vec<&'static str> {
    real_looking_in(text)
        .into_iter()
        .map(|found| found.why)
        .collect()
}

#[test]
fn made_up_values_pass() {
    for text in [
        "me@example.com",
        "me@mail.example.com",
        "me@corp.example",
        "owner@shop.test",
        "name@users.noreply.github.com",
        "https://example-team.slack.com",
        "https://api.slack.com/apps",
        "https://files.slack.com/a.pdf",
        "desktop-example",
        "desktop-outline",
        "uses: actions/checkout@v7.0.1",
        "git@github.com:owner/repo.git",
        "icon@2x.png",
        "example-macbook-pro",
        "MacBook Pro",
        "https://example.slack.com",
        "@media (width > 1px)",
        "\"@types/node\": \"1.2.3\"",
    ] {
        assert!(whys(text).is_empty(), "{text}");
    }
}

#[test]
fn an_email_address_someone_could_own_is_reported() {
    let at = '@';
    for domain in ["corp.io", "notexample.com", "example.com.kr", "CORP.IO"] {
        assert_eq!(
            whys(&format!("me{at}{domain}")),
            ["an email address outside the reserved example domains"],
            "{domain}"
        );
    }
}

#[test]
fn a_slack_workspace_someone_could_own_is_reported() {
    let slack = SLACK;

    for workspace in ["corp", "examples-corp"] {
        assert_eq!(
            whys(&format!("https://{workspace}{slack}#c3")),
            ["a Slack workspace whose name does not start with example-"],
            "{workspace}"
        );
    }
}

#[test]
fn a_pc_name_windows_gave_out_is_reported() {
    let tail = "0ab1c2d";

    assert_eq!(
        whys(&format!("pc=\"DESKTOP-{tail}\"")),
        ["a PC name in the form Windows gives out"]
    );
}

#[test]
fn a_mac_name_with_an_owner_is_reported() {
    let mac = MAC_NAME;

    for owner in ["Mina", "민아의", "minas"] {
        assert_eq!(
            whys(&format!("pc=\"{owner}{mac}-Pro\"")),
            ["a Mac name that does not start with example"],
            "{owner}"
        );
    }
}

#[test]
fn a_report_names_the_line() {
    let at = '@';

    assert_eq!(real_looking_in(&format!("a\nme{at}corp.io\n"))[0].line, 2);
}
