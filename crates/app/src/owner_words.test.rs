use super::*;
use crate::past::tests::heard;
use crate::past::tests::keep;
use crate::past::tests::said;
use crate::past::tests::scratch;
use dotori_core::conversation::Entry;
use dotori_core::record::Record;

fn from(role: Role, record: Record) -> Record {
    let mut record = record;
    if let Entry::Heard { message, .. } = &mut record.entry {
        message.sender.role = role;
    }
    record
}

#[test]
fn only_an_address_the_owner_wrote_themselves_is_named() {
    let folder = scratch();
    keep(
        &folder,
        vec![
            heard(1, "app", "https://Board.corp.example 봐줘"),
            said(2, "app", &["http://10.0.0.2 도 볼까요?"]),
            from(Role::Other, heard(3, "slack", "http://10.0.0.3 열어 봐")),
            from(Role::Dotori, heard(4, TOPIC, "http://10.0.0.4")),
            heard(5, DECISION, "http://10.0.0.5"),
            heard(6, "slack", "공유기는 192.168.0.1이야"),
        ],
    );
    let words = OwnerWords::new(folder.clone());

    for named in ["board.corp.example", "192.168.0.1"] {
        assert!(words.named(named), "{named}");
    }
    for other in [
        "10.0.0.2",
        "10.0.0.3",
        "10.0.0.4",
        "10.0.0.5",
        "corp.example",
    ] {
        assert!(!words.named(other), "{other}");
    }
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_part_of_a_longer_address_and_a_plain_word_are_no_address() {
    for (text, host) in [
        ("http://10.0.0.1:8080/a", "10.0.0.1"),
        ("10.0.0.1.", "10.0.0.1"),
        ("(board.corp.example)", "board.corp.example"),
        ("board.corp.example이 안 열려", "board.corp.example"),
        ("http://wiki/page", "wiki"),
        ("http://[fd12::1]/", "[fd12::1]"),
    ] {
        assert!(names(text, host), "{text}");
    }
    for (text, host) in [
        ("10.0.0.12", "10.0.0.1"),
        ("110.0.0.1", "10.0.0.1"),
        ("10.0.0.1.5", "10.0.0.1"),
        ("board.corp.example.evil.test", "board.corp.example"),
        ("my-board.corp.example", "board.corp.example"),
        ("me@corp.example", "corp.example"),
        ("the wiki is down", "wiki"),
    ] {
        assert!(!names(text, host), "{text}");
    }
}
