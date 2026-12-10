use std::path::Path;
use std::path::PathBuf;

/// Why the windows of a program are never listed or read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The program is dotori itself.
    Dotori,
    /// The program keeps the owner's passwords.
    PasswordManager,
    /// The program asks the owner for a password or a permission for the operating system.
    SecurityPrompt,
}

/// How the operating system knows a program: what it runs from, and on macOS its bundle id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    pub executable: Option<PathBuf>,
    pub bundle: Option<String>,
}

impl Program {
    /// What names the program to tell it from others: its bundle id, else the file it runs
    /// from, else nothing.
    #[must_use]
    pub fn name(&self) -> String {
        self.bundle.clone().unwrap_or_else(|| {
            self.executable
                .as_deref()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
    }
}

enum Mark {
    Bundle(&'static str),
    Executable(&'static str),
}

use Mark::Bundle;
use Mark::Executable;
use Why::PasswordManager;
use Why::SecurityPrompt;

const BLOCKED: &[(Mark, Why)] = &[
    (Bundle("com.1password.1password"), PasswordManager),
    (Bundle("com.agilebits.onepassword7"), PasswordManager),
    (Executable("1password"), PasswordManager),
    (Bundle("com.bitwarden.desktop"), PasswordManager),
    (Executable("bitwarden"), PasswordManager),
    (Bundle("org.keepassxc.keepassxc"), PasswordManager),
    (Executable("keepassxc"), PasswordManager),
    (Executable("keepass"), PasswordManager),
    (Bundle("com.dashlane.dashlanephonefinal"), PasswordManager),
    (Executable("dashlane"), PasswordManager),
    (Bundle("com.lastpass.lastpassmacdesktop"), PasswordManager),
    (Bundle("in.sinew.enpass-desktop"), PasswordManager),
    (Executable("enpass"), PasswordManager),
    (Bundle("me.proton.pass.electron"), PasswordManager),
    (Executable("proton pass"), PasswordManager),
    (
        Bundle("com.keepersecurity.passwordmanager"),
        PasswordManager,
    ),
    (Executable("keeperpasswordmanager"), PasswordManager),
    (Bundle("com.nordsec.nordpass"), PasswordManager),
    (Executable("nordpass"), PasswordManager),
    (Bundle("com.siber.roboform"), PasswordManager),
    (Executable("roboform"), PasswordManager),
    (Bundle("com.apple.keychainaccess"), PasswordManager),
    (Bundle("com.apple.passwords"), PasswordManager),
    (Executable("seahorse"), PasswordManager),
    (Executable("kwalletmanager5"), PasswordManager),
    (Executable("kwalletmanager"), PasswordManager),
    (Bundle("com.apple.securityagent"), SecurityPrompt),
    (
        Bundle("com.apple.localauthentication.uiagent"),
        SecurityPrompt,
    ),
    (Executable("coreautha"), SecurityPrompt),
    (Executable("consent"), SecurityPrompt),
    (Executable("logonui"), SecurityPrompt),
    (Executable("credentialuibroker"), SecurityPrompt),
    (
        Executable("polkit-gnome-authentication-agent-1"),
        SecurityPrompt,
    ),
    (
        Executable("polkit-kde-authentication-agent-1"),
        SecurityPrompt,
    ),
    (
        Executable("polkit-mate-authentication-agent-1"),
        SecurityPrompt,
    ),
    (Executable("xfce-polkit"), SecurityPrompt),
    (Executable("lxpolkit"), SecurityPrompt),
    (Executable("lxqt-policykit-agent"), SecurityPrompt),
    (Executable("hyprpolkitagent"), SecurityPrompt),
    (Executable("polkit-agent-helper-1"), SecurityPrompt),
    (Executable("gcr-prompter"), SecurityPrompt),
    (Executable("ksecretd"), SecurityPrompt),
    (Executable("kwalletd5"), SecurityPrompt),
    (Executable("kwalletd6"), SecurityPrompt),
    (Executable("pinentry"), SecurityPrompt),
    (Executable("pinentry-gnome3"), SecurityPrompt),
    (Executable("pinentry-gtk-2"), SecurityPrompt),
    (Executable("pinentry-qt"), SecurityPrompt),
];

const TERMINALS: &[Mark] = &[
    Bundle("com.apple.terminal"),
    Bundle("com.googlecode.iterm2"),
    Bundle("dev.warp.warp-stable"),
    Bundle("com.mitchellh.ghostty"),
    Bundle("io.alacritty"),
    Bundle("net.kovidgoyal.kitty"),
    Bundle("com.github.wez.wezterm"),
    Bundle("co.zeit.hyper"),
    Bundle("org.tabby"),
    Bundle("com.raphaelamorim.rio"),
    Executable("windowsterminal"),
    Executable("openconsole"),
    Executable("conhost"),
    Executable("cmd"),
    Executable("powershell"),
    Executable("pwsh"),
    Executable("mintty"),
    Executable("alacritty"),
    Executable("kitty"),
    Executable("wezterm-gui"),
    Executable("ghostty"),
    Executable("warp"),
    Executable("hyper"),
    Executable("tabby"),
    Executable("rio"),
    Executable("gnome-terminal-server"),
    Executable("gnome-terminal"),
    Executable("kgx"),
    Executable("ptyxis"),
    Executable("ptyxis-agent"),
    Executable("konsole"),
    Executable("xterm"),
    Executable("uxterm"),
    Executable("urxvt"),
    Executable("rxvt"),
    Executable("st"),
    Executable("foot"),
    Executable("tilix"),
    Executable("terminator"),
    Executable("xfce4-terminal"),
    Executable("mate-terminal"),
    Executable("lxterminal"),
    Executable("qterminal"),
    Executable("terminology"),
    Executable("sakura"),
    Executable("guake"),
    Executable("yakuake"),
    Executable("tilda"),
];

/// Why the windows of `program` are never listed or read, if they are not. `own` is the
/// executable dotori runs from.
#[must_use]
pub fn blocked(program: &Program, own: Option<&Path>) -> Option<Why> {
    if let (Some(executable), Some(own)) = (&program.executable, own)
        && same_file(executable, own)
    {
        return Some(Why::Dotori);
    }
    let known = Known::of(program);
    BLOCKED
        .iter()
        .find_map(|(mark, why)| known.is(mark).then_some(*why))
}

/// Whether `program` is a terminal, whose windows are read but never acted on.
#[must_use]
pub fn terminal(program: &Program) -> bool {
    let known = Known::of(program);
    TERMINALS.iter().any(|mark| known.is(mark))
}

struct Known {
    bundle: Option<String>,
    stem: Option<String>,
}

impl Known {
    fn of(program: &Program) -> Self {
        let executable = program
            .executable
            .as_deref()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().to_lowercase());
        Self {
            bundle: program.bundle.as_deref().map(str::to_lowercase),
            stem: executable.map(|name| name.strip_suffix(".exe").unwrap_or(&name).to_owned()),
        }
    }

    fn is(&self, mark: &Mark) -> bool {
        match mark {
            Bundle(id) => self.bundle.as_deref() == Some(*id),
            Executable(name) => self.stem.as_deref() == Some(*name),
        }
    }
}

fn same_file(one: &Path, other: &Path) -> bool {
    match (std::fs::canonicalize(one), std::fs::canonicalize(other)) {
        (Ok(one), Ok(other)) => one == other,
        _ => one == other,
    }
}

#[cfg(test)]
#[path = "blocked.test.rs"]
mod tests;
