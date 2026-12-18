use dotori_link::room::Thread;

use super::*;

#[test]
fn a_place_is_said_in_the_names_its_app_shows() {
    let shared = |group: Option<&str>, name: &str, thread: Option<&str>| RoomName::Shared {
        group: group.map(str::to_owned),
        name: name.to_owned(),
        thread: thread.map(|title| Thread::Titled {
            title: title.to_owned(),
        }),
    };

    assert_eq!(said_at("discord", None), "Discord");
    assert_eq!(said_at("discord", Some(&RoomName::Direct)), "Discord DM");
    assert_eq!(
        said_at("discord", Some(&shared(Some("Home"), "#general", None))),
        "Discord Home #general"
    );
    assert_eq!(
        said_at(
            "discord",
            Some(&shared(Some("Home"), "#ideas", Some("Trip plans")))
        ),
        "Discord Home #ideas › Trip plans"
    );
    assert_eq!(
        said_at("telegram", Some(&shared(None, "Family", None))),
        "Telegram Family"
    );
    assert_eq!(
        said_at(
            "slack",
            Some(&RoomName::Shared {
                group: None,
                name: String::from("#general"),
                thread: Some(Thread::Untitled),
            })
        ),
        (words().chat.thread)("Slack #general")
    );
}
