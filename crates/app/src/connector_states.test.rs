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
