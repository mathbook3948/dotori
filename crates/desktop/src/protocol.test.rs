use std::io::Cursor;

use super::*;
use crate::model::Near;
use crate::model::Role;
use crate::model::Step;

fn window() -> Window {
    Window {
        id: String::from("4242"),
        app: String::from("Terminal"),
        program: String::from("com.apple.Terminal"),
        pid: 77,
        title: String::from("~/dotori"),
        focused: true,
    }
}

#[test]
fn requests_and_answers_arrive_as_sent() {
    let requests = [
        Request::List,
        Request::Read {
            window: String::from("4242"),
            budget: Budget::MOST,
        },
        Request::Capture {
            window: String::from("4242"),
        },
        Request::Act {
            window: String::from("4242"),
            program: String::from("com.apple.Terminal"),
            target: Target {
                path: vec![1],
                steps: vec![Step {
                    role: Role::Group,
                    name: String::from("대화"),
                }],
                role: Role::Button,
                name: String::from("보내기"),
                label: String::from("보내기"),
                near: Some(Near {
                    depth: 0,
                    text: String::from("대화 보내기"),
                }),
            },
            action: Action::SetText(String::from("안녕하세요")),
            budget: Budget::MOST,
        },
    ];
    let answers = [
        Answer::Windows(vec![window()]),
        Answer::Read {
            window: window(),
            summary: Summary {
                text: String::from("[1] text field: 터미널\n  $ ls\n  README.md"),
                refs: vec![Target {
                    path: vec![0, 2],
                    steps: Vec::new(),
                    role: Role::TextField,
                    name: String::from("터미널"),
                    label: String::from("터미널"),
                    near: None,
                }],
            },
        },
        Answer::Failed(Failure::NotAllowed),
        Answer::Failed(Failure::Changed),
        Answer::Failed(Failure::Gone),
        Answer::Failed(Failure::Unanswered),
        Answer::Failed(Failure::Busy),
        Answer::Failed(Failure::Unidentified),
        Answer::Failed(Failure::Other(String::from("broken"))),
    ];
    let mut wire = Vec::new();
    for request in &requests {
        write_message(&mut wire, request).expect("written");
    }
    for answer in &answers {
        write_message(&mut wire, answer).expect("written");
    }
    let mut lines = wire.split_inclusive(|byte| *byte == b'\n');
    for request in requests {
        let read: Request =
            read_message(&mut Cursor::new(lines.next().expect("line"))).expect("read");
        assert_eq!(read, request);
    }
    for answer in answers {
        let read: Answer =
            read_message(&mut Cursor::new(lines.next().expect("line"))).expect("read");
        assert_eq!(read, answer);
    }
}

#[test]
fn a_message_that_is_not_one_is_refused() {
    let garbled = read_message::<Answer>(&mut Cursor::new(b"{\"Windows\": 3}\n".to_vec()));
    assert_eq!(
        garbled.expect_err("refused").kind(),
        io::ErrorKind::InvalidData
    );
    let cut_off = read_message::<Answer>(&mut Cursor::new(b"{\"Windows\": [".to_vec()));
    assert!(cut_off.is_err());
}

#[test]
fn a_message_longer_than_the_limit_is_refused_without_reading_it_all() {
    struct Endless;
    impl io::Read for Endless {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            buffer.fill(b' ');
            Ok(buffer.len())
        }
    }
    let error = read_message::<Answer>(&mut Endless).expect_err("refused");
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}
