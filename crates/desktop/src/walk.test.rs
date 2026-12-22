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
    fetched: usize,
    busy: Option<Vec<usize>>,
    gone: Option<Vec<usize>>,
}

impl Fake {
    fn of(tree: Node) -> Self {
        Self {
            trees: vec![tree],
            walks: 0,
            fetched: 0,
            busy: None,
            gone: None,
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
    type Error = Failure;

    fn node(&mut self, element: &Vec<usize>, keep: Ends) -> Result<Node, Failure> {
        if self.busy.as_ref() == Some(element) {
            return Err(Failure::Busy);
        }
        if self.gone.as_ref() == Some(element) {
            return Err(Failure::Gone);
        }
        let node = self.at(element).ok_or(Failure::Gone)?;
        Ok(Node {
            role: node.role,
            name: node.name.clone(),
            value: node.value.as_deref().map(|value| shown(keep.of(value))),
            states: node.states.clone(),
            children: Vec::new(),
        })
    }

    fn children(&mut self, element: &Vec<usize>, most: usize) -> Result<Vec<Vec<usize>>, Failure> {
        let count = self
            .at(element)
            .map_or(0, |node| node.children.len())
            .min(most);
        self.fetched += count;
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
        Ok(children)
    }
}

struct Ticks(Duration);

impl Ticks {
    fn new() -> Self {
        Self(Duration::ZERO)
    }
}

impl Clock for Ticks {
    fn elapsed(&mut self) -> Duration {
        self.0 += Duration::from_millis(1);
        self.0
    }

    fn wait(&mut self, time: Duration) {
        self.0 += time;
    }
}

fn read(source: &mut Fake, budget: Budget) -> Result<(Node, Vec<Limit>), Failure> {
    super::read(source, &Vec::new(), budget, &mut Ticks::new())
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
    let (read, cut) = read(&mut Fake::of(tree.clone()), Budget::MOST).expect("read");
    assert_eq!(read, tree);
    assert!(cut.is_empty());
}

#[test]
fn reading_stops_at_the_node_budget_and_says_so() {
    let budget = Budget {
        nodes: 5,
        ..Budget::MOST
    };
    let (read, cut) = read(&mut Fake::of(wide(20)), budget).expect("read");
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
    let (read, cut) = read(&mut Fake::of(deep), budget).expect("read");
    assert_eq!(names(&read), ["0", "1", "2"]);
    assert_eq!(cut, [Limit::Depth]);
}

#[test]
fn reading_stops_when_its_time_runs_out_says_so_and_does_not_read_again() {
    let mut slow = Fake::of(wide(200));
    let budget = Budget {
        millis: 5,
        ..Budget::MOST
    };
    let (read, cut) = read(&mut slow, budget).expect("read");
    assert!(read.children.len() < 200);
    assert_eq!(cut, [Limit::Time]);
    assert_eq!(slow.walks, 1, "a reading cut by its time is not read again");
}

#[test]
fn a_nearly_empty_tree_is_not_read_again_past_the_reading_time() {
    let mut lazy = Fake::of(node(Role::Group, "window", Vec::new()));
    lazy.trees.push(wide(12));
    let budget = Budget {
        millis: 500,
        ..Budget::MOST
    };
    let (read, _) = read(&mut lazy, budget).expect("read");
    assert!(read.children.is_empty());
    assert_eq!(lazy.walks, 1, "the wait would run past the reading's time");
}

#[test]
fn a_huge_list_is_asked_for_no_more_children_than_the_budget_takes() {
    let budget = Budget {
        nodes: 50,
        ..Budget::MOST
    };
    let mut huge = Fake::of(wide(100_000));
    let (read, cut) = read(&mut huge, budget).expect("read");
    assert_eq!(read.children.len(), 49);
    assert_eq!(cut, [Limit::Nodes]);
    assert!(huge.fetched <= 50 + 1, "fetched {}", huge.fetched);
}

#[test]
fn a_huge_list_at_the_depth_limit_is_asked_for_one_child_only() {
    let budget = Budget {
        depth: 0,
        ..Budget::MOST
    };
    let mut huge = Fake::of(wide(100_000));
    let (read, cut) = read(&mut huge, budget).expect("read");
    assert!(read.children.is_empty());
    assert_eq!(cut, [Limit::Depth]);
    assert_eq!(huge.fetched, 1);
}

#[test]
fn a_gone_window_reads_as_gone() {
    struct Gone;
    impl Source for Gone {
        type Element = ();
        type Error = Failure;
        fn node(&mut self, (): &(), _: Ends) -> Result<Node, Failure> {
            Err(Failure::Gone)
        }
        fn children(&mut self, (): &(), _: usize) -> Result<Vec<()>, Failure> {
            Ok(Vec::new())
        }
    }
    assert_eq!(
        super::read(&mut Gone, &(), Budget::MOST, &mut Ticks::new()),
        Err(Failure::Gone)
    );
}

#[test]
fn an_element_whose_app_does_not_answer_fails_the_reading_rather_than_drop_out_of_it() {
    let mut stalled = Fake::of(wide(12));
    stalled.busy = Some(vec![4]);
    assert_eq!(read(&mut stalled, Budget::MOST), Err(Failure::Busy));
}

#[test]
fn an_element_that_went_away_keeps_its_place_so_the_ones_after_it_are_found_again() {
    let mut source = Fake::of(wide(9));
    source.gone = Some(vec![3]);

    let (tree, cut) = read(&mut source, Budget::MOST).expect("read");

    assert!(cut.is_empty());
    assert_eq!(tree.children.len(), 9);
    assert_eq!(tree.children[3], node(Role::Other, "", Vec::new()));
    let after = source.at(&[4]).expect("listed").name.clone();
    assert_eq!(tree.children[4].name, after);
}

#[test]
fn a_nearly_empty_tree_is_read_once_more_after_a_wait() {
    let mut lazy = Fake::of(node(Role::Group, "window", Vec::new()));
    lazy.trees.push(wide(12));
    let (read, _) = read(&mut lazy, Budget::MOST).expect("read");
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

    let (read, _) = read(&mut Fake::of(tree), Budget::MOST).expect("read");

    let field = &read.children[0];
    assert!(field.name.chars().count() < 2100);
    assert!(field.name.ends_with("[... cut]"));
    let value = field.value.as_deref().expect("value");
    assert!(value.starts_with(&"a".repeat(2000)));
    assert!(value.ends_with(&format!("{}{}", "a".repeat(1000), "z".repeat(5000))));
    assert!(value.contains("[... 2000 characters cut ...]"));
    assert_eq!(read.children[1].value, None);
}

#[test]
fn a_value_whose_cut_the_system_does_not_count_still_says_it_was_cut() {
    let text = Text::Ends {
        head: String::from("first"),
        cut: None,
        tail: String::from("last"),
    };
    assert_eq!(shown(text), "first\n[... characters cut ...]\nlast");
}
