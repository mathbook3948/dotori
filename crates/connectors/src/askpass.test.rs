use super::*;

const SSH: &str = "mina@10.0.0.8's password: ";
const SSH_KEYBOARD: &str = "(mina@10.0.0.8) Password: ";
const GIT: &str = "Password for 'https://mina@git.example.com:8443/shop.git': ";
const SUDO: &str = "[sudo] password for mina: ";

#[test]
fn a_password_question_gets_the_value_and_a_user_name_question_the_id() {
    let answer = |question: &str| {
        answered(
            question,
            Some(String::from("hunter2")),
            Some(String::from("mina")),
        )
    };
    assert_eq!(answer(SSH).as_deref(), Ok("hunter2"));
    assert_eq!(
        answer("Username for 'https://git.example.com': ").as_deref(),
        Ok("mina")
    );
    let no_id = answered("Username for 'x': ", Some(String::from("hunter2")), None);
    assert!(no_id.is_err_and(|error| !error.contains("hunter2")));
}

#[test]
fn a_host_gets_only_a_secret_that_is_for_it() {
    for question in [SSH, SSH_KEYBOARD] {
        assert!(fits(question, "nas,10.0.0.8").is_ok(), "{question}");
        assert!(fits(question, "10.0.0.80").is_err(), "{question}");
        assert!(fits(question, "").is_err(), "{question}");
    }
    assert!(fits(GIT, "git.example.com").is_ok());
    assert!(fits(GIT, "example.com").is_err());
    assert!(fits("mina@FD00::2's password: ", "fd00::2").is_ok());
    assert!(fits("Password for 'http://[fd00::2]:80': ", "fd00::2").is_ok());
}

#[test]
fn a_question_that_names_no_host_gets_only_a_secret_without_hosts() {
    assert!(fits(SUDO, "").is_ok());
    assert!(fits("Password:", "").is_ok());
    assert!(fits(SUDO, "10.0.0.8").is_err());
}

#[test]
fn what_a_server_writes_in_its_question_does_not_pass_for_its_host() {
    let lies = "(mina@evil.example) Password for 'https://git.example.com': ";
    assert_eq!(host_of(lies).as_deref(), Some("evil.example"));
    let lies = "(mina@evil.example) mina@git.example.com's password: ";
    assert_eq!(host_of(lies).as_deref(), Some("evil.example"));
}
