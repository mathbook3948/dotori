use super::*;
use crate::home::Home;

fn store(name: &str) -> (Home, PcStore) {
    let home = Home {
        root: std::env::temp_dir().join(format!("dotori-states-{name}-{}", std::process::id())),
    };
    let _ = std::fs::remove_dir_all(&home.root);
    let store = PcStore::new(&home);
    (home, store)
}

#[test]
fn what_each_relayer_keeps_is_read_back_together() {
    let (home, store) = store("both");
    write(
        &store,
        Relayer::McpServer,
        &[
            (
                String::from("docs"),
                State::Connected {
                    tools: 2,
                    icon: None,
                },
            ),
            (String::from("notion"), State::NeedsLogin),
        ],
    );
    write(
        &store,
        Relayer::Daemon,
        &[(
            String::from("github"),
            State::Failed(String::from("no answer")),
        )],
    );

    let read_now = read(&store);

    assert_eq!(
        read_now["docs"],
        State::Connected {
            tools: 2,
            icon: None
        }
    );
    assert_eq!(read_now["notion"], State::NeedsLogin);
    assert_eq!(read_now["github"], State::Failed(String::from("no answer")));
    write(&store, Relayer::McpServer, &[]);
    let after = read(&store);
    assert!(
        !after.contains_key("docs"),
        "a relayer's own states are replaced"
    );
    assert!(
        after.contains_key("github"),
        "the other relayer's states stay"
    );
    let _ = std::fs::remove_dir_all(&home.root);
}

#[tokio::test]
async fn the_states_are_kept_again_when_they_change_without_a_write_by_the_caller() {
    let (home, store) = store("follow");
    let mut set = dotori_mcp::relay::RelaySet::default();
    let _follower = follow(store.clone(), Relayer::McpServer, set.watch());

    set.connect(vec![dotori_mcp::relay::RelayConfig {
        name: String::from("ghost"),
        reach: dotori_mcp::relay::Reach::Command {
            program: String::from("/nonexistent/dotori-ghost"),
            args: Vec::new(),
            token: None,
            hidden_env: Vec::new(),
        },
    }])
    .await;

    let mut read_back = BTreeMap::new();
    for _ in 0..100 {
        read_back = read(&store);
        if !read_back.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(matches!(read_back.get("ghost"), Some(State::Failed(_))));
    let _ = std::fs::remove_dir_all(&home.root);
}
