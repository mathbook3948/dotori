use std::path::PathBuf;

use super::*;
use crate::model::Role;
use crate::model::States;

struct Fake {
    windows: Vec<(Window, Program)>,
    read: Vec<String>,
}

impl Desktop for Fake {
    fn windows(&mut self) -> Result<Vec<(Window, Program)>, Failure> {
        Ok(self.windows.clone())
    }

    fn read(&mut self, id: &str, budget: Budget) -> Result<(Node, Vec<Limit>), Failure> {
        assert_eq!(budget, budget.held());
        self.read.push(id.to_owned());
        Ok((
            Node {
                role: Role::Text,
                name: format!("inside {id}"),
                value: None,
                states: States::default(),
                children: Vec::new(),
            },
            Vec::new(),
        ))
    }
}

fn window(id: &str, app: &str) -> Window {
    Window {
        id: id.to_owned(),
        app: app.to_owned(),
        pid: 1,
        title: format!("{app} window"),
        focused: false,
    }
}

fn desktop() -> Fake {
    let program = |path: &str| Program {
        executable: Some(PathBuf::from(path)),
        bundle: None,
    };
    Fake {
        windows: vec![
            (
                window("1", "Terminal"),
                program("/usr/bin/gnome-terminal-server"),
            ),
            (window("2", "KeePassXC"), program("/usr/bin/keepassxc")),
            (window("3", "dotori"), program("/opt/dotori/dotori")),
        ],
        read: Vec::new(),
    }
}

fn own() -> Option<&'static Path> {
    Some(Path::new("/opt/dotori/dotori"))
}

#[test]
fn the_list_leaves_out_dotori_and_password_managers() {
    let answer = answer(&mut desktop(), own(), Request::List);
    assert_eq!(answer, Answer::Windows(vec![window("1", "Terminal")]));
}

#[test]
fn a_listed_window_is_read_as_its_tree() {
    let mut desktop = desktop();
    let answer = answer(
        &mut desktop,
        own(),
        Request::Read {
            window: String::from("1"),
            budget: Budget::MOST,
        },
    );
    let Answer::Read {
        window: read,
        summary,
    } = answer
    else {
        panic!("not a reading: {answer:?}");
    };
    assert_eq!(read, window("1", "Terminal"));
    assert_eq!(summary.text, "inside 1");
}

#[test]
fn a_blocked_window_is_refused_without_being_read() {
    for id in ["2", "3"] {
        let mut desktop = desktop();
        let answer = answer(
            &mut desktop,
            own(),
            Request::Read {
                window: id.to_owned(),
                budget: Budget::MOST,
            },
        );
        assert_eq!(answer, Answer::Failed(Failure::Refused));
        assert!(desktop.read.is_empty());
    }
}

#[test]
fn a_window_that_is_not_listed_is_gone() {
    let mut desktop = desktop();
    let answer = answer(
        &mut desktop,
        own(),
        Request::Read {
            window: String::from("99"),
            budget: Budget::MOST,
        },
    );
    assert_eq!(answer, Answer::Failed(Failure::Gone));
    assert!(desktop.read.is_empty());
}

#[test]
fn a_budget_past_the_most_is_held_to_it() {
    let mut desktop = desktop();
    let answer = answer(
        &mut desktop,
        own(),
        Request::Read {
            window: String::from("1"),
            budget: Budget {
                nodes: u32::MAX,
                depth: u32::MAX,
                text: u32::MAX,
                millis: u32::MAX,
            },
        },
    );
    assert!(matches!(answer, Answer::Read { .. }));
}
