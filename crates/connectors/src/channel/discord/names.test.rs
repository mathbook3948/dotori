use serde_json::json;

use super::*;

fn shared(group: &str, name: &str, thread: Option<&str>) -> Named {
    Named::Room(Room::Shared {
        group: Some(group.to_owned()),
        name: name.to_owned(),
        thread: thread.map(str::to_owned),
    })
}

#[test]
fn a_channel_is_named_after_its_channel_then_its_server_are_looked_up() {
    let mut names = Names::new();
    assert_eq!(names.named("30"), Named::Channel(String::from("30")));

    names.channel(&json!({ "id": "30", "type": 0, "name": "general", "guild_id": "1" }));
    assert_eq!(names.named("30"), Named::Server(String::from("1")));

    names.server(&json!({ "id": "1", "name": "Home" }));
    assert_eq!(names.named("30"), shared("Home", "#general", None));
}

#[test]
fn a_thread_is_named_inside_the_channel_it_hangs_off() {
    let mut names = Names::new();
    names.server(&json!({ "id": "1", "name": "Home" }));
    names.channel(&json!({ "id": "40", "type": 11, "name": "Trip plans", "guild_id": "1", "parent_id": "30" }));
    assert_eq!(names.named("40"), Named::Channel(String::from("30")));

    names.channel(&json!({ "id": "30", "type": 15, "name": "ideas", "guild_id": "1" }));
    assert_eq!(
        names.named("40"),
        shared("Home", "#ideas", Some("Trip plans"))
    );
}

#[test]
fn a_voice_channel_keeps_its_name_without_a_hash() {
    let mut names = Names::new();
    names.server(&json!({ "id": "1", "name": "Home" }));
    names.channel(&json!({ "id": "50", "type": 2, "name": "Lounge", "guild_id": "1" }));
    assert_eq!(names.named("50"), shared("Home", "Lounge", None));
}

#[test]
fn a_rename_the_gateway_tells_replaces_the_kept_name_at_once() {
    let mut names = Names::new();
    names.heard("GUILD_CREATE", &json!({ "id": "1", "name": "Home" }));
    names.heard(
        "CHANNEL_CREATE",
        &json!({ "id": "30", "type": 0, "name": "general", "guild_id": "1" }),
    );
    assert_eq!(names.named("30"), shared("Home", "#general", None));

    names.heard(
        "CHANNEL_UPDATE",
        &json!({ "id": "30", "type": 0, "name": "lobby", "guild_id": "1" }),
    );
    names.heard("GUILD_UPDATE", &json!({ "id": "1", "name": "Family" }));
    names.heard(
        "MESSAGE_CREATE",
        &json!({ "id": "30", "name": "not a channel" }),
    );

    assert_eq!(names.named("30"), shared("Family", "#lobby", None));
}
