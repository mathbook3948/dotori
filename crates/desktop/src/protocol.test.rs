use std::io::Cursor;

use super::*;

fn window() -> Window {
    Window {
        id: String::from("4242"),
        app: String::from("Terminal"),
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
    ];
    let answers = [
        Answer::Windows(vec![window()]),
        Answer::Read {
            window: window(),
            summary: Summary {
                text: String::from("[1] text field: 터미널\n  $ ls\n  README.md"),
                refs: vec![vec![0, 2]],
            },
        },
        Answer::Failed(Failure::NotAllowed),
        Answer::Failed(Failure::Gone),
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
