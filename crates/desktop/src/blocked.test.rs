use super::*;

fn executable(path: &str) -> Program {
    Program {
        executable: Some(PathBuf::from(path)),
        bundle: None,
    }
}

fn bundle(id: &str) -> Program {
    Program {
        executable: None,
        bundle: Some(id.to_owned()),
    }
}

#[test]
fn password_managers_are_blocked_on_every_system() {
    for program in [
        bundle("com.1password.1password"),
        bundle("com.apple.keychainaccess"),
        executable("Bitwarden.exe"),
        executable("1Password.exe"),
        executable("/usr/bin/keepassxc"),
        executable("/opt/1Password/1password"),
    ] {
        assert_eq!(
            blocked(&program, None),
            Some(Why::PasswordManager),
            "{program:?}"
        );
    }
}

#[test]
fn security_prompts_are_blocked_on_every_system() {
    for program in [
        bundle("com.apple.SecurityAgent"),
        executable("consent.exe"),
        executable("LogonUI.exe"),
        executable("CredentialUIBroker.exe"),
        executable("/usr/lib/policykit-1-gnome/polkit-gnome-authentication-agent-1"),
    ] {
        assert_eq!(
            blocked(&program, None),
            Some(Why::SecurityPrompt),
            "{program:?}"
        );
    }
}

#[test]
fn dotori_itself_is_blocked_wherever_it_runs_from() {
    let own = std::env::current_exe().expect("this test's executable");
    let program = Program {
        executable: Some(own.clone()),
        bundle: None,
    };
    assert_eq!(blocked(&program, Some(&own)), Some(Why::Dotori));
    assert_eq!(blocked(&program, None), None);
}

#[test]
fn terminals_editors_and_browsers_are_readable() {
    for program in [
        bundle("com.apple.Terminal"),
        bundle("com.googlecode.iterm2"),
        executable("WindowsTerminal.exe"),
        executable("/usr/bin/gnome-terminal-server"),
        executable("/usr/share/code/code"),
        executable("chrome.exe"),
        Program::default(),
    ] {
        assert_eq!(blocked(&program, None), None, "{program:?}");
    }
}

#[test]
fn a_name_that_only_contains_a_blocked_one_is_readable() {
    assert_eq!(
        blocked(&executable("/usr/bin/keepassxc-cli-viewer"), None),
        None
    );
    assert_eq!(
        blocked(&bundle("com.1password.1password.helper"), None),
        None
    );
}

#[test]
fn terminals_are_known_on_every_system_and_nothing_else_is() {
    for program in [
        bundle("com.apple.Terminal"),
        bundle("com.googlecode.iterm2"),
        executable("WindowsTerminal.exe"),
        executable("powershell.exe"),
        executable("/usr/libexec/gnome-terminal-server"),
        executable("/usr/bin/konsole"),
    ] {
        assert!(terminal(&program), "{program:?}");
        assert_eq!(blocked(&program, None), None, "{program:?}");
    }
    for program in [
        bundle("com.anthropic.claudefordesktop"),
        executable("Code.exe"),
        executable("/usr/bin/gedit"),
    ] {
        assert!(!terminal(&program), "{program:?}");
    }
}
