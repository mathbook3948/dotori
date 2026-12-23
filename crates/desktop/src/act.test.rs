use super::*;
use crate::model::Node;
use crate::model::Role;
use crate::model::States;
use crate::model::Tree;
use crate::model::Window;
use crate::summary::summarize;
use crate::walk::Source;

fn node(role: Role, name: &str, children: Vec<Node>) -> Node {
    Node {
        role,
        name: name.to_owned(),
        value: None,
        states: States::default(),
        children,
    }
}

fn text(words: &str) -> Node {
    node(Role::Text, words, Vec::new())
}

struct Fake {
    tree: Node,
    done: Vec<(Vec<usize>, Action)>,
    busy: Option<Vec<usize>>,
}

impl Fake {
    fn of(tree: Node) -> Self {
        Self {
            tree,
            done: Vec::new(),
            busy: None,
        }
    }

    fn at(&self, path: &[usize]) -> Option<&Node> {
        path.iter()
            .try_fold(&self.tree, |node, index| node.children.get(*index))
    }
}

impl Source for Fake {
    type Element = Vec<usize>;
    type Error = Failure;

    fn node(&mut self, element: &Vec<usize>, _: Ends) -> Result<Node, Failure> {
        if self.busy.as_ref() == Some(element) {
            return Err(Failure::Busy);
        }
        let mut node = self.at(element).ok_or(Failure::Gone)?.clone();
        node.children.clear();
        Ok(node)
    }

    fn children(&mut self, element: &Vec<usize>, most: usize) -> Result<Vec<Vec<usize>>, Failure> {
        let count = self.at(element).map_or(0, |node| node.children.len());
        Ok((0..count.min(most))
            .map(|index| {
                let mut child = element.clone();
                child.push(index);
                child
            })
            .collect())
    }
}

impl Hands for Fake {
    fn act(&mut self, element: &Vec<usize>, action: &Action) -> Result<(), Failure> {
        self.done.push((element.clone(), action.clone()));
        Ok(())
    }
}

fn targets(root: &Node) -> Vec<Target> {
    let tree = Tree {
        window: Window {
            id: String::from("1"),
            app: String::from("App"),
            program: String::from("/usr/bin/app"),
            pid: 1,
            title: String::from("Title"),
            focused: true,
        },
        root: root.clone(),
        cut: Vec::new(),
    };
    summarize(&tree, 40_000).refs
}

fn rows() -> Node {
    node(
        Role::Group,
        "",
        (0..12)
            .map(|row| {
                node(
                    Role::Group,
                    "",
                    vec![
                        text(&format!("Row {row}")),
                        node(
                            Role::Button,
                            "",
                            vec![text("Open"), node(Role::Group, "", vec![text("now")])],
                        ),
                        node(Role::Button, "Remove", Vec::new()),
                    ],
                )
            })
            .collect(),
    )
}

#[test]
fn every_element_a_cut_reading_numbers_can_be_acted_on() {
    let window = rows();
    let mut cut_readings = 0;
    for (nodes, depth) in (1..80)
        .map(|nodes| (nodes, 64))
        .chain((0..5).map(|depth| (500, depth)))
    {
        let budget = crate::walk::Budget {
            nodes,
            depth,
            text: 40_000,
            millis: 60_000,
        };
        let (root, cut) = crate::walk::read(
            &mut Fake::of(window.clone()),
            &Vec::new(),
            budget,
            &mut crate::walk::Wall::start(),
        )
        .expect("read");
        cut_readings += usize::from(!cut.is_empty());
        let tree = Tree {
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
        };
        for target in summarize(&tree, 40_000).refs {
            let acted = act(
                &mut Fake::of(window.clone()),
                &Vec::new(),
                &target,
                &Action::Press,
            );
            assert_eq!(acted, Ok(()), "{nodes} elements, {depth} deep: {target:?}");
        }
    }
    assert!(cut_readings > 50);
    assert_eq!(targets(&window).len(), 24);
}

fn numbered(root: &Node, label: &str) -> Target {
    targets(root)
        .into_iter()
        .find(|target| target.label == label)
        .expect("numbered")
}

fn sign_in() -> Node {
    let mut password = node(Role::TextField, "Password", Vec::new());
    password.states.secret = true;
    let mut off = node(Role::Button, "Later", Vec::new());
    off.states.disabled = true;
    node(
        Role::Group,
        "",
        vec![
            text("Sign in"),
            node(
                Role::Group,
                "",
                vec![
                    node(Role::TextField, "Email", Vec::new()),
                    password,
                    node(Role::Button, "Next", Vec::new()),
                    off,
                ],
            ),
        ],
    )
}

fn mail(subjects: &[&str]) -> Node {
    node(
        Role::Group,
        "Inbox",
        vec![node(
            Role::Group,
            "",
            subjects
                .iter()
                .map(|subject| {
                    node(
                        Role::Group,
                        "",
                        vec![text(subject), node(Role::Button, "삭제", Vec::new())],
                    )
                })
                .collect(),
        )],
    )
}

#[test]
fn the_element_a_reading_numbered_is_found_again_and_acted_on() {
    let window = sign_in();
    let mut fake = Fake::of(window.clone());
    act(
        &mut fake,
        &Vec::new(),
        &numbered(&window, "Next"),
        &Action::Press,
    )
    .expect("pressed");
    act(
        &mut fake,
        &Vec::new(),
        &numbered(&window, "Email"),
        &Action::SetText(String::from("주인@example.com")),
    )
    .expect("set");
    assert_eq!(
        fake.done,
        [
            (vec![1, 2], Action::Press),
            (
                vec![1, 0],
                Action::SetText(String::from("주인@example.com"))
            ),
        ]
    );
}

#[test]
fn another_element_where_the_reading_saw_one_is_refused() {
    let next = numbered(&sign_in(), "Next");
    let mut renamed = sign_in();
    renamed.children[1].children[2].name = String::from("Back");
    let mut moved = sign_in();
    moved.children[1].children.remove(0);
    let mut regrouped = sign_in();
    regrouped.children[1].name = String::from("Payment");
    let mut relinked = sign_in();
    relinked.children[1].children[2].role = Role::Link;
    for changed in [renamed, moved, regrouped, relinked] {
        let mut fake = Fake::of(changed);
        assert_eq!(
            act(&mut fake, &Vec::new(), &next, &Action::Press),
            Err(Failure::Changed)
        );
        assert!(fake.done.is_empty());
    }
}

#[test]
fn an_unnamed_control_whose_words_changed_is_refused() {
    let unnamed = |words: &str| {
        node(
            Role::Group,
            "",
            vec![node(Role::Button, "", vec![text(words)])],
        )
    };
    let cancel = numbered(&unnamed("취소"), "취소");
    assert!(cancel.name.is_empty());
    let mut fake = Fake::of(unnamed("삭제"));
    assert_eq!(
        act(&mut fake, &Vec::new(), &cancel, &Action::Press),
        Err(Failure::Changed)
    );
    assert!(fake.done.is_empty());
}

#[test]
fn a_row_that_moved_under_the_same_path_is_refused_by_the_text_around_it() {
    let first = targets(&mail(&["Lunch on Friday", "Invoice 42"])).remove(0);
    let near = first.near.as_ref().expect("near");
    assert_eq!(near.text, "Lunch on Friday 삭제");

    let mut same = Fake::of(mail(&["Lunch on Friday", "Invoice 42"]));
    act(&mut same, &Vec::new(), &first, &Action::Press).expect("the same row");

    let mut shifted = Fake::of(mail(&["Invoice 42"]));
    assert_eq!(
        act(&mut shifted, &Vec::new(), &first, &Action::Press),
        Err(Failure::Changed)
    );
    assert!(shifted.done.is_empty());
}

#[test]
fn what_a_text_field_holds_is_not_part_of_the_text_around_it() {
    let row = |typed: Option<&str>| {
        let mut field = node(Role::TextField, "Reply", Vec::new());
        field.value = typed.map(str::to_owned);
        node(
            Role::Group,
            "",
            vec![node(
                Role::Group,
                "",
                vec![text("Lunch"), field, node(Role::Button, "Send", Vec::new())],
            )],
        )
    };
    let send = numbered(&row(None), "Send");
    let mut typed = Fake::of(row(Some("see you there")));
    act(&mut typed, &Vec::new(), &send, &Action::Press).expect("typing keeps the row");
}

#[test]
fn passwords_are_never_set_or_pressed_and_text_fields_never_pressed() {
    let window = sign_in();
    let password = numbered(&window, "Password");
    let mut fake = Fake::of(window.clone());
    for action in [Action::SetText(String::from("hunter2")), Action::Press] {
        assert_eq!(
            act(&mut fake, &Vec::new(), &password, &action),
            Err(Failure::Secret)
        );
    }
    assert!(matches!(
        act(
            &mut fake,
            &Vec::new(),
            &numbered(&window, "Email"),
            &Action::Press
        ),
        Err(Failure::NoAction(_))
    ));
    assert!(matches!(
        act(
            &mut fake,
            &Vec::new(),
            &numbered(&window, "Later"),
            &Action::Press
        ),
        Err(Failure::NoAction(_))
    ));
    act(&mut fake, &Vec::new(), &password, &Action::Focus)
        .expect("a password field can take the keyboard");
    assert_eq!(fake.done, [(vec![1, 1], Action::Focus)]);
}

#[test]
fn an_app_that_does_not_answer_on_the_way_down_is_busy_and_nothing_is_done() {
    let window = sign_in();
    let mut fake = Fake::of(window.clone());
    fake.busy = Some(vec![1]);
    assert_eq!(
        act(
            &mut fake,
            &Vec::new(),
            &numbered(&window, "Next"),
            &Action::Press
        ),
        Err(Failure::Busy)
    );
    assert!(fake.done.is_empty());
}
