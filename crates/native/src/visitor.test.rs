use std::io::Read;
use std::net::TcpListener;
use std::net::TcpStream;

use super::*;

fn address(text: &str) -> SocketAddr {
    text.parse().expect("an address")
}

#[test]
fn a_connection_of_this_user_is_told_from_one_nobody_opened() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("listening");
    let to = listener.local_addr().expect("an address");
    let _visitor = TcpStream::connect(to).expect("connected");
    let (_heard, from) = listener.accept().expect("accepted");

    assert!(opened_by_this_user(from, to));
    assert!(!opened_by_this_user(to, address("127.0.0.1:1")));
}

#[cfg(target_os = "linux")]
#[test]
fn a_program_this_process_started_is_not_the_user() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("listening");
    let to = listener.local_addr().expect("an address");
    let mut visiting = crate::command("bash");
    visiting
        .arg("-c")
        .arg(format!(
            "(exec 3<>/dev/tcp/127.0.0.1/{}; read -r gone <&3); true",
            to.port()
        ))
        .stdin(std::process::Stdio::null());
    let mut visitor = crate::spawn(&mut visiting).expect("started");
    let (mut heard, from) = listener.accept().expect("accepted");

    assert!(!opened_by_this_user(from, to));

    heard.shutdown(std::net::Shutdown::Write).expect("ended");
    let _ = heard.read(&mut [0]);
    visitor.wait().expect("ended");
}

#[test]
fn what_each_system_prints_of_a_connection_is_read() {
    let (from, to) = (address("100.64.0.9:52814"), address("100.64.0.9:47820"));
    assert!(is_line_of("n100.64.0.9:52814->100.64.0.9:47820", from, to));
    assert!(!is_line_of("n100.64.0.9:47820->100.64.0.9:52814", from, to));
    assert!(!is_line_of("p812", from, to));

    let line = "  TCP    100.64.0.9:52814     100.64.0.9:47820     ESTABLISHED     8120";
    assert_eq!(opener(line, from, to), Some(8120));
    assert_eq!(opener(line, to, from), None);
}
