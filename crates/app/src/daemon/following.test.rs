use std::fs;
use std::time::Duration;

use serde_json::Value;
use serde_json::json;

use crate::settings::kept_at;

use super::super::Following;
use super::*;

fn home_with_settings(name: &str, settings: Value) -> Home {
    let root = std::env::temp_dir().join(format!("dotori-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("a home");
    let home = Home { root };
    kept_at(&home.settings(), settings);
    home
}

#[tokio::test]
async fn a_pc_listens_while_the_others_may_reach_it_and_stops_when_turned_away() {
    let home = home_with_settings("rebind", json!({"peers": {"off": true}}));
    let settings = Settings::load(&home.settings()).expect("settings");
    let (hub, _rest) = peers::start(&home, &settings).await.expect("started");
    assert_eq!(hub.listening(), None);
    let local = |port: u16| Some(SocketAddr::from(([127, 0, 0, 1], port)));

    listen_at(&hub, local(0)).await.expect("listening");
    let bound = hub.listening().expect("bound");
    listen_at(&hub, local(0)).await.expect("still listening");
    assert_eq!(
        hub.listening(),
        Some(bound),
        "a PC already listening stays where it is"
    );

    listen_when_asked(&hub, Settings::load(&home.settings())).await;
    assert_eq!(hub.listening(), None);

    listen_at(&hub, local(bound.port()))
        .await
        .expect("listening again");
    assert_eq!(hub.listening(), Some(bound));
    let _ = fs::remove_dir_all(&home.root);
}

#[tokio::test]
async fn the_address_given_to_the_others_is_found_again_without_a_change_in_the_settings() {
    let home = home_with_settings("address", json!({"peers": {"off": true}}));
    let settings = Settings::load(&home.settings()).expect("settings");
    let (hub, _rest) = peers::start(&home, &settings).await.expect("started");
    hub.set_address(Some(String::from("192.168.0.9:5000")));

    let following = Following(tokio::spawn(follow_settings(
        home.clone(),
        crate::settings::changes(&home.settings()),
        Some(Arc::clone(&hub)),
    )));
    for _ in 0..200 {
        if hub.address().is_none() {
            break;
        }
        time::sleep(Duration::from_millis(50)).await;
    }

    assert_eq!(
        hub.address(),
        None,
        "a PC the others may not reach gives no address"
    );
    drop(following);
    let _ = fs::remove_dir_all(&home.root);
}
