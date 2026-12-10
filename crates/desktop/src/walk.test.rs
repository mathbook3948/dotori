use super::*;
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
    trees: Vec<Node>,
    walks: usize,
    pause: Duration,
}

impl Fake {
    fn of(tree: Node) -> Self {
        Self {
            trees: vec![tree],
            walks: 0,
            pause: Duration::ZERO,
        }
    }

    fn tree(&self) -> &Node {
        &self.trees[self.walks.min(self.trees.len() - 1)]
    }

    fn at(&self, path: &[usize]) -> Option<&Node> {
        path.iter()
            .try_fold(self.tree(), |node, index| node.children.get(*index))
    }
}

impl Source for Fake {
    type Element = Vec<usize>;

    fn node(&mut self, element: &Vec<usize>) -> Option<Node> {
        std::thread::sleep(self.pause);
        self.at(element).cloned()
    }

    fn children(&mut self, element: &Vec<usize>) -> Vec<Vec<usize>> {
        let count = self.at(element).map_or(0, |node| node.children.len());
        let children = (0..count)
            .map(|index| {
                let mut child = element.clone();
                child.push(index);
                child
            })
            .collect();
        if element.is_empty() {
            self.walks += 1;
        }
        children
    }
}

fn wide(count: usize) -> Node {
    node(
        Role::Group,
        "window",
        (0..count)
            .map(|index| node(Role::Button, &format!("b{index}"), Vec::new()))
            .collect(),
    )
}

fn names(node: &Node) -> Vec<String> {
    let mut all = vec![node.name.clone()];
    for child in &node.children {
        all.extend(names(child));
    }
    all
}

#[test]
fn a_tree_within_the_budget_is_read_whole_and_uncut() {
    let tree = wide(10);
    let (read, cut) = read(&mut Fake::of(tree.clone()), &Vec::new(), Budget::MOST).expect("read");
    assert_eq!(read, tree);
    assert!(cut.is_empty());
}

#[test]
fn reading_stops_at_the_node_budget_and_says_so() {
    let budget = Budget {
        nodes: 5,
        ..Budget::MOST
    };
    let (read, cut) = read(&mut Fake::of(wide(20)), &Vec::new(), budget).expect("read");
    assert_eq!(names(&read), ["window", "b0", "b1", "b2", "b3"]);
    assert_eq!(cut, [Limit::Nodes]);
}

#[test]
fn reading_stops_at_the_depth_budget_and_says_so() {
    let deep = node(
        Role::Group,
        "0",
        vec![node(
            Role::Group,
            "1",
            vec![node(
                Role::Group,
                "2",
                vec![node(Role::Group, "3", vec![wide(10)])],
            )],
        )],
    );
    let budget = Budget {
        depth: 2,
        ..Budget::MOST
    };
    let (read, cut) = read(&mut Fake::of(deep), &Vec::new(), budget).expect("read");
    assert_eq!(names(&read), ["0", "1", "2"]);
    assert_eq!(cut, [Limit::Depth]);
}

#[test]
fn reading_stops_when_its_time_runs_out_and_says_so() {
    let mut slow = Fake::of(wide(200));
    slow.pause = Duration::from_millis(5);
    let budget = Budget {
        millis: 100,
        ..Budget::MOST
    };
    let started = Instant::now();
    let (read, cut) = read(&mut slow, &Vec::new(), budget).expect("read");
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(read.children.len() < 200);
    assert_eq!(cut, [Limit::Time]);
}

#[test]
fn a_gone_window_reads_as_nothing() {
    struct Gone;
    impl Source for Gone {
        type Element = ();
        fn node(&mut self, (): &()) -> Option<Node> {
            None
        }
        fn children(&mut self, (): &()) -> Vec<()> {
            Vec::new()
        }
    }
    assert_eq!(read(&mut Gone, &(), Budget::MOST), None);
}

#[test]
fn a_nearly_empty_tree_is_read_once_more_after_a_wait() {
    let mut lazy = Fake::of(node(Role::Group, "window", Vec::new()));
    lazy.trees.push(wide(12));
    let (read, _) = read(&mut lazy, &Vec::new(), Budget::MOST).expect("read");
    assert_eq!(read.children.len(), 12, "the second reading is kept");
}

#[test]
fn long_text_is_cut_with_a_marker_and_a_password_value_is_never_kept() {
    let mut field = node(Role::TextField, &"n".repeat(5000), Vec::new());
    field.value = Some(format!("{}{}", "a".repeat(5000), "z".repeat(5000)));
    let mut password = node(Role::TextField, "Password", Vec::new());
    password.value = Some(String::from("hunter2"));
    password.states.secret = true;
    let tree = node(Role::Group, "window", vec![field, password]);

    let (read, _) = read(&mut Fake::of(tree), &Vec::new(), Budget::MOST).expect("read");

    let field = &read.children[0];
    assert!(field.name.chars().count() < 2100);
    assert!(field.name.ends_with("[... cut]"));
    let value = field.value.as_deref().expect("value");
    assert!(value.starts_with(&"a".repeat(2000)));
    assert!(value.ends_with(&format!("{}{}", "a".repeat(1000), "z".repeat(5000))));
    assert!(value.contains("[... 2000 characters cut ...]"));
    assert_eq!(read.children[1].value, None);
}
