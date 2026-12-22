use super::*;
use crate::model::States;
use crate::model::Window;

fn node(role: Role, name: &str, children: Vec<Node>) -> Node {
    Node {
        role,
        name: name.to_owned(),
        value: None,
        states: States::default(),
        children,
    }
}

fn tree(root: Node, cut: Vec<Limit>) -> Tree {
    Tree {
        window: Window {
            id: String::from("1"),
            app: String::from("App"),
            program: String::from("/usr/bin/app"),
            pid: 1,
            title: String::from("Title"),
            focused: true,
        },
        root,
        cut,
    }
}

fn shown(root: Node) -> Summary {
    summarize(&tree(root, Vec::new()), 40_000)
}

#[test]
fn controls_are_numbered_in_reading_order_and_each_number_finds_its_element() {
    let root = node(
        Role::Group,
        "",
        vec![
            node(Role::Text, "Sign in to continue", Vec::new()),
            node(
                Role::Group,
                "",
                vec![
                    node(Role::TextField, "Email", Vec::new()),
                    node(Role::Button, "Next", Vec::new()),
                ],
            ),
            node(Role::Link, "Help", Vec::new()),
        ],
    );

    let summary = shown(root.clone());

    assert_eq!(
        summary.text,
        "Sign in to continue\n[1] text field: Email\n[2] button: Next\n[3] link: Help"
    );
    let found: Vec<&str> = summary
        .refs
        .iter()
        .map(|target| {
            target
                .path
                .iter()
                .fold(&root, |node, index| &node.children[*index as usize])
                .name
                .as_str()
        })
        .collect();
    assert_eq!(found, ["Email", "Next", "Help"]);
}

#[test]
fn each_control_shows_its_states() {
    let mut on = node(Role::CheckBox, "Remember me", Vec::new());
    on.states.checked = Some(true);
    let mut off = node(Role::CheckBox, "Stay signed in", Vec::new());
    off.states.checked = Some(false);
    let mut open = node(Role::TreeItem, "src", Vec::new());
    open.states.expanded = Some(true);
    open.states.selected = true;
    let mut shut = node(Role::ComboBox, "Font", Vec::new());
    shut.states.expanded = Some(false);
    shut.states.focused = true;
    let mut off_limits = node(Role::Button, "Send", Vec::new());
    off_limits.states.disabled = true;

    let summary = shown(node(Role::Group, "", vec![on, off, open, shut, off_limits]));

    assert_eq!(
        summary.text,
        "[1] check box: Remember me [checked]\n\
         [2] check box: Stay signed in [ ]\n\
         [3] tree item: src [expanded] [selected]\n\
         [4] combo box: Font [collapsed] [focused]\n\
         [5] button: Send [disabled]"
    );
}

#[test]
fn a_control_without_a_name_is_labeled_by_its_text_which_is_not_repeated() {
    let root = node(
        Role::Group,
        "",
        vec![node(
            Role::Button,
            "",
            vec![
                node(Role::Image, "", Vec::new()),
                node(Role::Text, "Save", Vec::new()),
                node(Role::Text, "all", Vec::new()),
            ],
        )],
    );

    assert_eq!(shown(root).text, "[1] button: Save all");
}

#[test]
fn controls_inside_a_control_keep_their_own_numbers() {
    let root = node(
        Role::ListItem,
        "",
        vec![
            node(Role::Text, "Report.pdf", Vec::new()),
            node(Role::Button, "Delete", Vec::new()),
        ],
    );

    let summary = shown(root);

    assert_eq!(
        summary.text,
        "[1] list item: Report.pdf\n[2] button: Delete"
    );
    let paths: Vec<&[u32]> = summary
        .refs
        .iter()
        .map(|target| target.path.as_slice())
        .collect();
    assert_eq!(paths, [&[][..], &[1][..]]);
    assert_eq!(summary.refs[0].role, Role::ListItem);
    assert_eq!(summary.refs[0].name, "");
    assert_eq!(summary.refs[0].label, "Report.pdf");
    assert_eq!(summary.refs[1].name, "Delete");
}

#[test]
fn containers_with_nothing_to_show_leave_no_line() {
    let root = node(
        Role::Group,
        "Main",
        vec![
            node(Role::Group, "", vec![node(Role::Group, "", Vec::new())]),
            node(Role::Other, "", Vec::new()),
            node(Role::Image, "", Vec::new()),
            node(
                Role::Group,
                "Toolbar",
                vec![node(Role::Heading, "Inbox", Vec::new())],
            ),
            node(Role::Group, "Status: online", Vec::new()),
        ],
    );

    assert_eq!(shown(root).text, "# Inbox\nStatus: online");
}

#[test]
fn a_password_field_never_shows_its_value() {
    let mut password = node(Role::TextField, "Password", Vec::new());
    password.value = Some(String::from("hunter2"));
    password.states.secret = true;

    let text = shown(node(Role::Group, "", vec![password])).text;

    assert_eq!(text, "[1] text field: Password (password, not shown)");
}

#[test]
fn a_value_shows_after_its_control_and_long_text_on_lines_of_its_own() {
    let mut query = node(Role::TextField, "Search", Vec::new());
    query.value = Some(String::from("rust"));
    let mut terminal = node(Role::TextField, "Terminal", Vec::new());
    terminal.value = Some(String::from("$ cargo test\ntest result: ok"));

    let text = shown(node(Role::Group, "", vec![query, terminal])).text;

    assert_eq!(
        text,
        "[1] text field: Search = rust\n[2] text field: Terminal\n  $ cargo test\n  test result: ok"
    );
}

#[test]
fn a_summary_longer_than_its_room_stops_at_a_whole_line_and_says_so() {
    let buttons = (0..100)
        .map(|index| node(Role::Button, &format!("Button {index}"), Vec::new()))
        .collect();

    let summary = summarize(&tree(node(Role::Group, "", buttons), Vec::new()), 100);

    let lines: Vec<&str> = summary.text.lines().collect();
    assert_eq!(
        lines.last(),
        Some(&"[cut: the rest of the window is longer than one reading shows]")
    );
    let numbered = lines
        .iter()
        .filter(|line| line.starts_with('[') && !line.starts_with("[cut"))
        .count();
    assert!(numbered > 0 && numbered < 100);
    assert_eq!(
        summary.refs.len(),
        numbered,
        "every number shown finds its element"
    );
    assert!(summary.text.chars().count() < 100 + 80);
}

#[test]
fn a_reading_cut_by_its_budget_says_which_limits_cut_it() {
    let text = summarize(
        &tree(
            node(Role::Text, "Hello", Vec::new()),
            vec![Limit::Nodes, Limit::Time],
        ),
        40_000,
    )
    .text;

    assert_eq!(
        text,
        "Hello\n[cut: the window has more elements than one reading takes]\n\
         [cut: reading the window took all the time it may]"
    );
}

#[test]
fn a_control_whose_label_a_cut_reading_may_have_read_short_gets_no_number() {
    let window = || {
        node(
            Role::Group,
            "",
            vec![
                node(Role::Button, "", vec![node(Role::Text, "Open", Vec::new())]),
                node(Role::Button, "", vec![node(Role::Text, "Sav", Vec::new())]),
            ],
        )
    };

    let whole = shown(window());
    let cut = summarize(&tree(window(), vec![Limit::Nodes]), 40_000);

    assert_eq!(whole.text, "[1] button: Open\n[2] button: Sav");
    assert_eq!(
        cut.text,
        "[1] button: Open\nbutton: Sav\n\
         [cut: the window has more elements than one reading takes]"
    );
    assert_eq!(cut.refs.len(), 1);
    assert_eq!(cut.refs[0].near, None);
    assert!(whole.refs[0].near.is_some());
}

#[test]
fn an_empty_window_says_it_shows_nothing() {
    assert_eq!(
        shown(node(Role::Group, "", Vec::new())).text,
        "(the window shows no text or controls)"
    );
}

#[test]
fn an_empty_element_that_keeps_a_place_leaves_no_line_and_moves_no_number() {
    let root = node(
        Role::Group,
        "",
        vec![
            node(Role::Button, "Back", Vec::new()),
            node(Role::Other, "", Vec::new()),
            node(Role::Button, "Next", Vec::new()),
        ],
    );

    let summary = shown(root);

    assert_eq!(summary.text, "[1] button: Back\n[2] button: Next");
    assert_eq!(summary.refs[1].path, [2]);
}
