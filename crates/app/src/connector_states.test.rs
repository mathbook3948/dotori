use super::*;

#[test]
fn both_files_are_read_back_as_written() {
    let root = std::env::temp_dir().join(format!("dotori-states-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("made");
    let home = Home { root: root.clone() };
    write(
        &home.connector_states(false),
        &[
            (String::from("docs"), State::Connected { tools: 2 }),
            (String::from("notion"), State::NeedsLogin),
        ],
    );
    write(
        &home.connector_states(true),
        &[(
            String::from("github"),
            State::Failed(String::from("no answer")),
        )],
    );

    let read = read(&home);

    assert_eq!(read["docs"], State::Connected { tools: 2 });
    assert_eq!(read["notion"], State::NeedsLogin);
    assert_eq!(read["github"], State::Failed(String::from("no answer")));
    std::fs::remove_dir_all(&root).expect("removed");
}

#[tokio::test]
async fn the_file_is_rewritten_when_the_states_change_without_a_write_by_the_caller() {
    let root = std::env::temp_dir().join(format!("dotori-states-follow-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("made");
    let home = Home { root: root.clone() };
    let mut set = dotori_mcp::relay::RelaySet::default();
    let _follower = follow(home.connector_states(false), set.watch());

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
        read_back = read(&home);
        if !read_back.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(matches!(read_back.get("ghost"), Some(State::Failed(_))));
    std::fs::remove_dir_all(&root).expect("removed");
}
