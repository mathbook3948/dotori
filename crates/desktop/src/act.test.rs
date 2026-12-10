use super::*;
use crate::model::Node;
use crate::model::Role;
use crate::model::States;

fn node(role: Role, name: &str, children: Vec<Node>) -> Node {
    Node {
        role,
        name: name.to_owned(),
        value: None,
        states: States::default(),
        children,
    }
}

struct Fake {
    tree: Node,
    done: Vec<(Vec<usize>, Action)>,
}

impl Fake {
    fn of(tree: Node) -> Self {
        Self {
            tree,
            done: Vec::new(),
        }
    }

    fn at(&self, path: &[usize]) -> Option<&Node> {
        path.iter()
            .try_fold(&self.tree, |node, index| node.children.get(*index))
    }
}

impl Source for Fake {
    type Element = Vec<usize>;

    fn node(&mut self, element: &Vec<usize>, _: Ends) -> Option<Node> {
        let mut node = self.at(element)?.clone();
        node.children.clear();
        Some(node)
    }

    fn children(&mut self, element: &Vec<usize>, most: usize) -> Vec<Vec<usize>> {
        let count = self.at(element).map_or(0, |node| node.children.len());
        (0..count.min(most))
            .map(|index| {
                let mut child = element.clone();
                child.push(index);
                child
            })
            .collect()
    }

    fn act(&mut self, element: &Vec<usize>, action: &Action) -> Result<(), Failure> {
        self.done.push((element.clone(), action.clone()));
        Ok(())
    }
}

fn window() -> Node {
    let mut password = node(Role::TextField, "Password", Vec::new());
    password.states.secret = true;
    let mut off = node(Role::Button, "Later", Vec::new());
    off.states.disabled = true;
    node(
        Role::Group,
        "",
        vec![
            node(Role::Text, "Sign in", Vec::new()),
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

fn target(path: &[u32], role: Role, name: &str) -> Target {
    Target {
        path: path.to_vec(),
        role,
        name: name.to_owned(),
        label: name.to_owned(),
    }
}

#[test]
fn the_element_is_found_again_by_its_path_and_acted_on() {
    let mut fake = Fake::of(window());
    act(
        &mut fake,
        &Vec::new(),
        &target(&[1, 2], Role::Button, "Next"),
        &Action::Press,
    )
    .expect("pressed");
    act(
        &mut fake,
        &Vec::new(),
        &target(&[1, 0], Role::TextField, "Email"),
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
    let mut fake = Fake::of(window());
    for stale in [
        target(&[1, 2], Role::Button, "Back"),
        target(&[1, 2], Role::Link, "Next"),
        target(&[1, 9], Role::Button, "Next"),
        target(&[0, 0, 0], Role::Button, "Next"),
    ] {
        assert_eq!(
            act(&mut fake, &Vec::new(), &stale, &Action::Press),
            Err(Failure::Changed),
            "{stale:?}"
        );
    }
    assert!(fake.done.is_empty());
}

#[test]
fn a_password_field_is_never_set_and_a_turned_off_one_never_pressed() {
    let mut fake = Fake::of(window());
    assert_eq!(
        act(
            &mut fake,
            &Vec::new(),
            &target(&[1, 1], Role::TextField, "Password"),
            &Action::SetText(String::from("hunter2")),
        ),
        Err(Failure::Secret)
    );
    assert!(matches!(
        act(
            &mut fake,
            &Vec::new(),
            &target(&[1, 3], Role::Button, "Later"),
            &Action::Press,
        ),
        Err(Failure::NoAction(_))
    ));
    act(
        &mut fake,
        &Vec::new(),
        &target(&[1, 1], Role::TextField, "Password"),
        &Action::Focus,
    )
    .expect("a password field can take the keyboard");
    assert_eq!(fake.done, [(vec![1, 1], Action::Focus)]);
}
