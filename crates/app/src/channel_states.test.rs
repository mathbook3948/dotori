use std::time::Duration;

use dotori_connectors::channel::link::Block;

use super::*;
use crate::home::Home;

fn store(name: &str) -> (Home, PcStore) {
    let home = Home {
        root: std::env::temp_dir().join(format!(
            "dotori-channel-states-{name}-{}",
            std::process::id()
        )),
    };
    let _ = std::fs::remove_dir_all(&home.root);
    let store = PcStore::new(&home);
    (home, store)
}

#[tokio::test]
async fn each_change_of_a_link_is_kept_and_read_back() {
    let (home, store) = store("follow");
    let (discord, link) = watch::channel(Link::Starting);
    follow(
        &store,
        vec![(ChannelId::parse("discord").expect("an id"), link)],
    );

    for now in [
        Link::Retrying,
        Link::Blocked(Block::ContentIntent),
        Link::Up,
    ] {
        discord.send_replace(now);
        let mut kept = None;
        for _ in 0..100 {
            kept = read(&store).get("discord").copied();
            if kept == Some(now) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(kept, Some(now));
    }
    let _ = std::fs::remove_dir_all(&home.root);
}

#[test]
fn every_link_is_read_back_as_kept() {
    let (home, store) = store("all");
    let links = [
        Link::Starting,
        Link::Up,
        Link::Retrying,
        Link::Blocked(Block::Token),
        Link::Blocked(Block::Permission),
        Link::Blocked(Block::ContentIntent),
        Link::Blocked(Block::Elsewhere),
        Link::Blocked(Block::Refused),
    ];
    for link in links {
        store.keep_channel_state("slack", link).expect("kept");
        assert_eq!(read(&store).get("slack"), Some(&link));
    }
    let _ = std::fs::remove_dir_all(&home.root);
}
