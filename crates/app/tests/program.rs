#![allow(
    clippy::disallowed_methods,
    reason = "tests start programs as they are, with no window to keep closed"
)]

#[cfg(windows)]
const PE_OFFSET: usize = 0x3c;
#[cfg(windows)]
const SUBSYSTEM: usize = 4 + 20 + 68;
#[cfg(windows)]
const WINDOWS_GUI: u16 = 2;

#[cfg(windows)]
#[test]
fn the_windows_program_starts_without_a_console_window() {
    let program = std::fs::read(env!("CARGO_BIN_EXE_dotori")).expect("the program reads");
    let at = |offset: usize, length: usize| &program[offset..offset + length];
    let header = u32::from_le_bytes(at(PE_OFFSET, 4).try_into().expect("four bytes")) as usize;
    assert_eq!(at(header, 4), b"PE\0\0", "a PE program");
    let subsystem = u16::from_le_bytes(at(header + SUBSYSTEM, 2).try_into().expect("two bytes"));
    assert_eq!(
        subsystem, WINDOWS_GUI,
        "a windowed program, which Windows opens no console for"
    );
}

#[test]
fn the_program_names_its_version() {
    let ran = std::process::Command::new(env!("CARGO_BIN_EXE_dotori"))
        .arg("--version")
        .output()
        .expect("the program runs");

    assert!(ran.status.success(), "{ran:?}");
    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        format!("dotori {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn the_program_answers_what_asks_for_a_password_with_the_one_secret() {
    let ask = |question: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_dotori"))
            .arg(question)
            .env("PW", "pw-tulip")
            .env("DOTORI_ASKPASS", "PW")
            .env("DOTORI_ASKPASS_ID", "mina")
            .env("DOTORI_ASKPASS_HOSTS", "10.0.0.8,git.example.com")
            .output()
            .expect("the program runs")
    };
    let said = |question: &str| {
        String::from_utf8_lossy(&ask(question).stdout)
            .trim_end()
            .to_owned()
    };
    assert_eq!(said("mina@10.0.0.8's password: "), "pw-tulip");
    assert_eq!(said("Username for 'https://git.example.com': "), "mina");
    let elsewhere = ask("mina@10.0.0.9's password: ");
    assert!(!elsewhere.status.success());
    assert!(elsewhere.stdout.is_empty());
    let trust = ask("Are you sure you want to continue connecting (yes/no/[fingerprint])? ");
    assert!(!trust.status.success());
    assert!(trust.stdout.is_empty());
}
