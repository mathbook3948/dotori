use std::io::Cursor;

use super::*;

#[test]
fn a_file_and_its_requests_arrive_as_sent() {
    let mut sent = Vec::new();
    send_file(&mut sent, Format::Docx, b"bytes").expect("sent");
    ask_page(&mut sent, 3).expect("asked");
    let mut input = Cursor::new(sent);
    assert_eq!(
        read_file(&mut input).expect("read"),
        (Format::Docx, b"bytes".to_vec())
    );
    assert_eq!(read_request(&mut input).expect("read"), Some(3));
    assert_eq!(read_request(&mut input).expect("read"), None);
}

#[test]
fn answers_arrive_as_written() {
    let answers = [
        Answer::Opened(7),
        Answer::Page(String::from("# 제목\n\n본문")),
        Answer::Failed(String::from("damaged")),
    ];
    let mut written = Vec::new();
    for answer in &answers {
        write_answer(&mut written, answer).expect("wrote");
    }
    let mut input = Cursor::new(written);
    for answer in answers {
        assert_eq!(read_answer(&mut input).expect("read"), answer);
    }
    assert!(read_answer(&mut input).is_err());
}

#[test]
fn an_answer_claiming_too_much_is_refused_before_it_is_read() {
    let mut bytes = vec![b'P'];
    bytes.extend_from_slice(&(MAX_TEXT + 1).to_le_bytes());
    let error = read_answer(&mut Cursor::new(bytes)).expect_err("refused");
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn a_cut_off_answer_or_file_is_an_error() {
    let mut bytes = vec![b'P'];
    bytes.extend_from_slice(&10u64.to_le_bytes());
    bytes.extend_from_slice(b"short");
    assert!(read_answer(&mut Cursor::new(bytes)).is_err());
    let mut file = vec![b'p'];
    file.extend_from_slice(&10u64.to_le_bytes());
    assert!(read_file(&mut Cursor::new(file)).is_err());
    let mut big = vec![b'p'];
    big.extend_from_slice(&(MAX_FILE + 1).to_le_bytes());
    assert!(read_file(&mut Cursor::new(big)).is_err());
}
