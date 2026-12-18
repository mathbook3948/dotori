use std::path::PathBuf;

use super::*;
use crate::model::Role;
use crate::model::States;

struct Fake {
    windows: Vec<(Window, Program)>,
    read: Vec<String>,
    busy: bool,
    typing: bool,
    above: bool,
    frame: Frame,
}

const FRAME: Frame = Frame {
    x: 100,
    y: 50,
    width: 3000,
    height: 2000,
};

const SHOWN: [u8; 4] = [10, 200, 30, 255];

impl Desktop for Fake {
    fn windows(&mut self) -> Result<Vec<(Window, Program)>, Failure> {
        Ok(self.windows.clone())
    }

    fn read(&mut self, id: &str, budget: Budget) -> Result<(Node, Vec<Limit>), Failure> {
        assert_eq!(budget, budget.held());
        self.read.push(id.to_owned());
        if self.busy {
            return Err(Failure::Busy);
        }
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

    fn act(&mut self, id: &str, target: &Target, action: &Action) -> Result<(), Failure> {
        self.read
            .push(format!("{action:?} {} in {id}", target.label));
        Ok(())
    }

    fn owner_using(&mut self) -> bool {
        self.typing
    }

    fn runs_above(&mut self, _window: &Window) -> bool {
        self.above
    }

    fn capture(&mut self, window: &Window) -> Result<Pixels, Failure> {
        self.read.push(window.id.clone());
        Ok(Pixels {
            width: 3000,
            height: 2000,
            rgba: SHOWN.repeat(3000 * 2000),
            frame: dotori_native::desktop::Frame {
                x: FRAME.x,
                y: FRAME.y,
                width: FRAME.width,
                height: FRAME.height,
            },
        })
    }

    fn frame(&mut self, _window: &Window) -> Result<Frame, Failure> {
        Ok(self.frame)
    }

    fn click(&mut self, window: &Window, at: (i32, i32), times: usize) -> Result<(), Failure> {
        self.read.push(format!(
            "{times} click at {},{} in {}",
            at.0, at.1, window.id
        ));
        Ok(())
    }
}

fn path_of(app: &str) -> &'static str {
    match app {
        "Terminal" => "/usr/bin/gnome-terminal-server",
        "KeePassXC" => "/usr/bin/keepassxc",
        "dotori" => "/opt/dotori/dotori",
        "Notes" => "/usr/bin/gnome-text-editor",
        _ => "",
    }
}

fn window(id: &str, app: &str) -> Window {
    Window {
        id: id.to_owned(),
        app: app.to_owned(),
        program: path_of(app).to_owned(),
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
            (window("4", "Notes"), program("/usr/bin/gnome-text-editor")),
        ],
        read: Vec::new(),
        busy: false,
        typing: false,
        above: false,
        frame: FRAME,
    }
}

fn own() -> Option<&'static Path> {
    Some(Path::new("/opt/dotori/dotori"))
}

#[test]
fn the_list_leaves_out_dotori_and_password_managers() {
    let answer = answer(&mut desktop(), own(), Request::List);
    assert_eq!(
        answer,
        Answer::Windows(vec![window("1", "Terminal"), window("4", "Notes")])
    );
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

#[test]
fn a_listed_window_is_captured_within_the_picture_bounds() {
    let mut desktop = desktop();
    let answer = answer(
        &mut desktop,
        own(),
        Request::Capture {
            window: String::from("1"),
        },
    );
    let Answer::Captured {
        window: shown,
        picture,
    } = answer
    else {
        panic!("not a picture: {answer:?}");
    };
    assert_eq!(shown, window("1", "Terminal"));
    assert_eq!(picture.frame, FRAME);
    assert!(picture.width.max(picture.height) <= LONG_EDGE);
    assert!(tokens(picture.width, picture.height) <= MOST_TOKENS);
    let decoded = image::load_from_memory(&picture.bytes)
        .expect("decodes")
        .into_rgba8();
    assert_eq!(decoded.dimensions(), (picture.width, picture.height));
    let middle = decoded.get_pixel(picture.width / 2, picture.height / 2).0;
    assert!(
        middle
            .iter()
            .zip(SHOWN)
            .all(|(got, sent)| got.abs_diff(sent) <= 3),
        "{middle:?}"
    );
}

#[test]
fn a_blocked_or_unlisted_window_is_never_captured() {
    for (id, failure) in [
        ("2", Failure::Refused),
        ("3", Failure::Refused),
        ("99", Failure::Gone),
    ] {
        let mut desktop = desktop();
        let answer = answer(
            &mut desktop,
            own(),
            Request::Capture {
                window: id.to_owned(),
            },
        );
        assert_eq!(answer, Answer::Failed(failure));
        assert!(desktop.read.is_empty(), "window {id} was never touched");
    }
}

fn act_on(id: &str) -> Request {
    let app = match id {
        "1" => "Terminal",
        "2" => "KeePassXC",
        "3" => "dotori",
        _ => "Notes",
    };
    act_as(id, path_of(app))
}

fn act_as(id: &str, program: &str) -> Request {
    Request::Act {
        window: id.to_owned(),
        program: program.to_owned(),
        target: Target {
            path: vec![0],
            steps: vec![Step {
                role: Role::Group,
                name: String::new(),
            }],
            role: Role::Button,
            name: String::from("Save"),
            label: String::from("Save"),
            near: None,
        },
        action: Action::Press,
        budget: Budget::MOST,
    }
}

#[test]
fn an_action_is_done_and_the_window_read_again_after_it() {
    let mut desktop = desktop();
    let answer = answer(&mut desktop, own(), act_on("4"));
    let Answer::Acted {
        window: acted,
        summary,
    } = answer
    else {
        panic!("not acted: {answer:?}");
    };
    assert_eq!(acted, window("4", "Notes"));
    assert_eq!(summary.text, "inside 4");
    assert_eq!(desktop.read, ["Press Save in 4", "4"]);
}

#[test]
fn a_window_whose_app_does_not_answer_after_an_action_may_have_taken_it() {
    let mut desktop = desktop();
    desktop.busy = true;
    assert_eq!(
        answer(&mut desktop, own(), act_on("4")),
        Answer::Failed(Failure::Unanswered)
    );
    assert_eq!(desktop.read, ["Press Save in 4", "4"]);
}

#[test]
fn nothing_is_done_while_the_owner_uses_the_pc() {
    let mut desktop = desktop();
    desktop.typing = true;
    assert_eq!(
        answer(&mut desktop, own(), act_on("4")),
        Answer::Failed(Failure::OwnerUsing)
    );
    assert!(desktop.read.is_empty());
}

#[test]
fn a_window_of_an_app_run_above_dotori_is_never_acted_on() {
    let mut desktop = desktop();
    desktop.above = true;
    assert_eq!(
        answer(&mut desktop, own(), act_on("4")),
        Answer::Failed(Failure::Elevated)
    );
    assert!(desktop.read.is_empty());
}

#[test]
fn a_terminal_is_read_but_never_acted_on() {
    for (id, failure) in [
        ("1", Failure::ReadOnly),
        ("2", Failure::Refused),
        ("3", Failure::Refused),
        ("99", Failure::Gone),
    ] {
        let mut desktop = desktop();
        assert_eq!(
            answer(&mut desktop, own(), act_on(id)),
            Answer::Failed(failure)
        );
        assert!(desktop.read.is_empty(), "window {id} was never touched");
    }
}

#[test]
fn a_window_now_shown_by_another_program_or_by_one_unknown_is_never_acted_on() {
    let mut desktop = desktop();
    assert_eq!(
        answer(&mut desktop, own(), act_as("4", "/usr/bin/other")),
        Answer::Failed(Failure::Gone)
    );
    desktop.windows[3].0.program = String::new();
    assert_eq!(
        answer(&mut desktop, own(), act_as("4", "")),
        Answer::Failed(Failure::Unidentified)
    );
    assert!(desktop.read.is_empty());
}

fn shown_around(color: [u8; 3]) -> Around {
    let part = image::RgbImage::from_pixel(AROUND.0, AROUND.1, image::Rgb(color));
    let mut png = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png),
        &part,
        AROUND.0,
        AROUND.1,
        image::ExtendedColorType::Rgb8,
    )
    .expect("encodes");
    Around {
        left: 570,
        top: 0,
        png,
    }
}

fn click_on(id: &str, spot: Spot, times: u8) -> Request {
    Request::Click {
        window: id.to_owned(),
        program: path_of("Notes").to_owned(),
        spot,
        around: shown_around([SHOWN[0], SHOWN[1], SHOWN[2]]),
        times,
        budget: Budget::MOST,
    }
}

fn spot(x: u32, y: u32) -> Spot {
    Spot {
        frame: FRAME,
        width: 1500,
        height: 1000,
        x,
        y,
    }
}

#[test]
fn a_click_in_a_picture_lands_where_the_point_shows_on_screen() {
    let mut desktop = desktop();
    let answer = answer(&mut desktop, own(), click_on("4", spot(750, 0), 2));
    assert!(matches!(answer, Answer::Acted { .. }), "{answer:?}");
    assert_eq!(desktop.read, ["4", "2 click at 1601,51 in 4", "4"]);
}

#[test]
fn a_click_is_never_done_once_the_window_shows_something_else_around_the_point() {
    let mut desktop = desktop();
    let Request::Click {
        window,
        program,
        spot,
        times,
        budget,
        ..
    } = click_on("4", spot(750, 0), 1)
    else {
        unreachable!();
    };
    let redrawn = Request::Click {
        window,
        program,
        spot,
        around: shown_around([200, 30, 10]),
        times,
        budget,
    };
    assert_eq!(
        answer(&mut desktop, own(), redrawn),
        Answer::Failed(Failure::Redrawn)
    );
    assert_eq!(desktop.read, ["4"], "only the fresh picture was taken");
}

#[test]
fn a_click_is_never_done_once_the_window_moved_or_outside_its_picture() {
    let mut desktop = desktop();
    desktop.frame.x += 1;
    assert_eq!(
        answer(&mut desktop, own(), click_on("4", spot(10, 10), 1)),
        Answer::Failed(Failure::Moved)
    );
    let mut desktop = self::desktop();
    let outside = answer(&mut desktop, own(), click_on("4", spot(1500, 10), 1));
    assert!(
        matches!(outside, Answer::Failed(Failure::NoAction(_))),
        "{outside:?}"
    );
    assert!(desktop.read.is_empty());
}

#[test]
fn a_click_keeps_every_check_an_act_has() {
    let mut desktop = desktop();
    desktop.typing = true;
    assert_eq!(
        answer(&mut desktop, own(), click_on("4", spot(10, 10), 1)),
        Answer::Failed(Failure::OwnerUsing)
    );
    let mut desktop = self::desktop();
    let terminal = Request::Click {
        window: String::from("1"),
        program: path_of("Terminal").to_owned(),
        spot: spot(10, 10),
        around: shown_around([0, 0, 0]),
        times: 1,
        budget: Budget::MOST,
    };
    assert_eq!(
        answer(&mut desktop, own(), terminal),
        Answer::Failed(Failure::ReadOnly)
    );
    assert!(desktop.read.is_empty());
}
