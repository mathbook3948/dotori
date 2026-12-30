//! The one gate in front of every way the model hands a file's bytes on: reading a file or a
//! document, attaching a file to a message and putting files into a web page. It keeps dotori's
//! own folder, apart from its work folder, and the places that hold the owner's credentials out
//! of reach, follows links to where they really go, and checks an opened file again where it
//! really is.

#![forbid(unsafe_code)]

use std::fs::File;
use std::path::Component;
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;

const HOPS: u8 = 40;

static INSTALLED: OnceLock<Reach> = OnceLock::new();

/// A folder the model leaves alone, apart from `open` inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Private {
    pub folder: PathBuf,
    pub open: PathBuf,
}

impl Private {
    /// Whether the work folder is a plain folder, not a link, whose real place is inside the
    /// private folder. It is made first when it is not there yet.
    pub fn plain_work(&self) -> bool {
        if std::fs::symlink_metadata(&self.open)
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
        {
            let _ = std::fs::create_dir_all(&self.open);
        }
        let plain =
            std::fs::symlink_metadata(&self.open).is_ok_and(|meta| meta.file_type().is_dir());
        let (Ok(open), Ok(folder)) = (self.open.canonicalize(), self.folder.canonicalize()) else {
            return false;
        };
        plain && open != folder && open.starts_with(&folder)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Base {
    Home,
    Config,
    Data,
    AppSupport,
    Roaming,
    Local,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Os {
    All,
    Unix,
    Linux,
    Mac,
    Windows,
}

impl Os {
    fn here(self) -> bool {
        match self {
            Self::All => true,
            Self::Unix => cfg!(unix),
            Self::Linux => cfg!(target_os = "linux"),
            Self::Mac => cfg!(target_os = "macos"),
            Self::Windows => cfg!(windows),
        }
    }
}

/// A file directly inside a place that holds credentials which is not one itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Name(&'static str),
    Suffix(&'static str),
}

impl Keep {
    fn keeps(self, name: &str) -> bool {
        match self {
            Self::Name(kept) => name == kept,
            Self::Suffix(suffix) => name.len() > suffix.len() && name.ends_with(suffix),
        }
    }
}

struct Place {
    os: Os,
    base: Base,
    path: &'static str,
    keep: &'static [Keep],
}

const fn at(os: Os, base: Base, path: &'static str) -> Place {
    Place {
        os,
        base,
        path,
        keep: &[],
    }
}

const SSH_KEPT: &[Keep] = &[
    Keep::Suffix(".pub"),
    Keep::Name("known_hosts"),
    Keep::Name("known_hosts.old"),
    Keep::Name("config"),
];

const PLACES: &[Place] = &[
    Place {
        os: Os::All,
        base: Base::Home,
        path: ".ssh",
        keep: SSH_KEPT,
    },
    at(Os::All, Base::Home, ".gnupg"),
    at(Os::All, Base::Home, ".aws"),
    at(Os::All, Base::Home, ".azure"),
    at(Os::All, Base::Home, ".kube/config"),
    at(Os::All, Base::Home, ".docker/config.json"),
    at(Os::All, Base::Home, ".netrc"),
    at(Os::Windows, Base::Home, "_netrc"),
    at(Os::All, Base::Home, ".npmrc"),
    at(Os::All, Base::Home, ".pypirc"),
    at(Os::All, Base::Home, ".git-credentials"),
    at(Os::All, Base::Home, ".cargo/credentials"),
    at(Os::All, Base::Home, ".cargo/credentials.toml"),
    at(Os::All, Base::Home, ".claude/.credentials.json"),
    at(Os::All, Base::Home, ".claude.json"),
    at(Os::All, Base::Home, ".codex/auth.json"),
    at(Os::All, Base::Home, ".local/share/opencode/auth.json"),
    at(Os::Unix, Base::Data, "opencode/auth.json"),
    at(Os::All, Base::Home, ".pi/agent/auth.json"),
    at(Os::Unix, Base::Config, "gh/hosts.yml"),
    at(Os::Windows, Base::Roaming, "GitHub CLI/hosts.yml"),
    at(Os::Unix, Base::Config, "gcloud"),
    at(Os::Windows, Base::Roaming, "gcloud"),
    at(Os::Mac, Base::Home, "Library/Keychains"),
    at(Os::Mac, Base::Home, "Library/Cookies"),
    at(Os::Mac, Base::Home, "Library/Safari"),
    at(Os::Mac, Base::Home, "Library/Containers/com.apple.Safari"),
    at(
        Os::Mac,
        Base::Home,
        "Library/Group Containers/2BUA8C4S2C.com.1password",
    ),
    at(Os::Mac, Base::AppSupport, "Google/Chrome"),
    at(Os::Mac, Base::AppSupport, "Chromium"),
    at(Os::Mac, Base::AppSupport, "Microsoft Edge"),
    at(Os::Mac, Base::AppSupport, "BraveSoftware"),
    at(Os::Mac, Base::AppSupport, "Firefox"),
    at(Os::Mac, Base::AppSupport, "1Password"),
    at(Os::Mac, Base::AppSupport, "Bitwarden"),
    at(Os::Linux, Base::Data, "keyrings"),
    at(Os::Linux, Base::Config, "google-chrome"),
    at(Os::Linux, Base::Config, "chromium"),
    at(Os::Linux, Base::Config, "microsoft-edge"),
    at(Os::Linux, Base::Config, "BraveSoftware"),
    at(Os::Linux, Base::Config, "1Password"),
    at(Os::Linux, Base::Config, "Bitwarden"),
    at(Os::Linux, Base::Home, ".mozilla"),
    at(Os::Linux, Base::Home, ".password-store"),
    at(Os::Windows, Base::Local, "Google/Chrome/User Data"),
    at(Os::Windows, Base::Local, "Chromium/User Data"),
    at(Os::Windows, Base::Local, "Microsoft/Edge/User Data"),
    at(Os::Windows, Base::Local, "BraveSoftware"),
    at(Os::Windows, Base::Roaming, "Mozilla/Firefox"),
    at(Os::Windows, Base::Local, "Microsoft/Credentials"),
    at(Os::Windows, Base::Roaming, "Microsoft/Credentials"),
    at(Os::Windows, Base::Roaming, "Microsoft/Protect"),
    at(Os::Windows, Base::Local, "1Password"),
    at(Os::Windows, Base::Roaming, "Bitwarden"),
];

/// The folders the places are named from on this PC, each where the system has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bases {
    pub home: Option<PathBuf>,
    pub config: Option<PathBuf>,
    pub data: Option<PathBuf>,
    pub app_support: Option<PathBuf>,
    pub roaming: Option<PathBuf>,
    pub local: Option<PathBuf>,
}

impl Bases {
    /// The folders as this process's environment names them.
    pub fn here() -> Self {
        let var = |name: &str| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        let home = var(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
        let unix = |variable: &str, fallback: &str| {
            cfg!(unix)
                .then(|| var(variable).or_else(|| home.as_ref().map(|home| home.join(fallback))))
                .flatten()
        };
        Self {
            config: unix("XDG_CONFIG_HOME", ".config"),
            data: unix("XDG_DATA_HOME", ".local/share"),
            app_support: cfg!(target_os = "macos")
                .then(|| {
                    home.as_ref()
                        .map(|home| home.join("Library/Application Support"))
                })
                .flatten(),
            roaming: cfg!(windows).then(|| var("APPDATA")).flatten(),
            local: cfg!(windows).then(|| var("LOCALAPPDATA")).flatten(),
            home,
        }
    }

    fn of(&self, base: Base) -> Option<&Path> {
        match base {
            Base::Home => self.home.as_deref(),
            Base::Config => self.config.as_deref(),
            Base::Data => self.data.as_deref(),
            Base::AppSupport => self.app_support.as_deref(),
            Base::Roaming => self.roaming.as_deref(),
            Base::Local => self.local.as_deref(),
        }
    }
}

/// A place that holds credentials, where it really is on this PC, and the files directly inside
/// it that do not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Secret {
    pub at: PathBuf,
    pub keep: &'static [Keep],
}

impl Secret {
    /// Whether the file at `real`, directly inside this place, is one the model may reach.
    pub fn reaches(&self, real: &Path) -> bool {
        !self.holds(real)
    }

    fn holds(&self, real: &Path) -> bool {
        if !(real.starts_with(&self.at) || same_within(real, &self.at)) {
            return false;
        }
        let kept = real
            .parent()
            .is_some_and(|parent| parent == self.at || same_file(parent, &self.at))
            && real
                .file_name()
                .map(|name| name.to_string_lossy())
                .is_some_and(|name| self.keep.iter().any(|keep| keep.keeps(&name)));
        !kept
    }
}

/// Where the model may take a file's bytes from: anywhere but dotori's own folder, apart from its
/// work folder, and the places that hold credentials.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reach {
    private: Option<Private>,
    secrets: Vec<Secret>,
}

impl Reach {
    /// Keeps `private` and every place that holds credentials, named from `bases`, out of reach.
    pub fn new(private: Option<Private>, bases: &Bases) -> Self {
        let mut secrets: Vec<Secret> = Vec::new();
        for place in PLACES.iter().filter(|place| place.os.here()) {
            let Some(base) = bases.of(place.base) else {
                continue;
            };
            let at = followed(&base.join(place.path), &mut HOPS.clone());
            if !secrets.iter().any(|known| known.at == at) {
                secrets.push(Secret {
                    at,
                    keep: place.keep,
                });
            }
        }
        Self { private, secrets }
    }

    /// Keeps `private` and the places that hold credentials on this PC out of reach.
    pub fn here(private: Option<Private>) -> Self {
        Self::new(private, &Bases::here())
    }

    /// The folder kept out of reach apart from its work folder.
    pub fn private(&self) -> Option<&Private> {
        self.private.as_ref()
    }

    /// The places that hold credentials that are there on this PC now.
    pub fn secrets(&self) -> Vec<Secret> {
        self.secrets
            .iter()
            .filter(|secret| std::fs::symlink_metadata(&secret.at).is_ok())
            .cloned()
            .collect()
    }

    /// The real place of the absolute `path`, with links followed, when the model may reach it.
    pub fn file(&self, path: &Path) -> Result<PathBuf, String> {
        if let Some(private) = &self.private
            && !private.plain_work()
        {
            return Err(String::from(
                "dotori's work folder is not a plain folder inside dotori's folder, so these \
                 tools wait until it is one again",
            ));
        }
        let real = followed(path, &mut HOPS.clone());
        self.allowed(&real, path)?;
        Ok(real)
    }

    /// Whether a place that holds credentials is there on this PC at `folder` or somewhere in it.
    pub fn secret_within(&self, folder: &Path) -> bool {
        let real = followed(folder, &mut HOPS.clone());
        self.secrets().iter().any(|secret| {
            secret.holds(&real) || secret.at.starts_with(&real) || same_within(&secret.at, &real)
        })
    }

    /// Checks the file `opened` from `real` where it really is, in case a link changed between
    /// the check and the opening.
    pub fn held(&self, opened: &File, real: &Path, shown: &Path) -> Result<(), String> {
        let at =
            opened_at(opened, real).map_err(|error| format!("{}: {error}", shown.display()))?;
        self.allowed(&at, shown)
    }

    /// The file at the absolute `path`, opened for reading where the model may reach it.
    pub fn open(&self, path: &Path) -> Result<File, String> {
        let real = self.file(path)?;
        let shown = path.display();
        let fail = |error: std::io::Error| format!("{shown}: {error}");
        if !std::fs::metadata(&real).map_err(fail)?.is_file() {
            return Err(format!("{shown} is not a file"));
        }
        let file = opening(&real).map_err(fail)?;
        self.held(&file, &real, path)?;
        if !file.metadata().map_err(fail)?.is_file() {
            return Err(format!("{shown} is not a file"));
        }
        Ok(file)
    }

    fn allowed(&self, real: &Path, shown: &Path) -> Result<(), String> {
        if let Some(private) = &self.private {
            let open = followed(&private.open, &mut HOPS.clone());
            let folder = followed(&private.folder, &mut HOPS.clone());
            let inside = real.starts_with(&folder) || same_within(real, &folder);
            let work = real.starts_with(&open) || same_within(real, &open);
            if (inside && !work) || elsewhere_spelled(real) {
                return Err(format!(
                    "{} is dotori's own; these tools work only in its work folder there",
                    shown.display()
                ));
            }
        }
        if self.secrets.iter().any(|secret| secret.holds(real)) {
            return Err(format!(
                "{} holds the owner's keys, tokens or logins, so dotori does not read it or hand \
                 it on",
                shown.display()
            ));
        }
        Ok(())
    }
}

/// Sets the gate this process holds every file the model names in a message to. Only the first
/// call counts.
pub fn install(reach: Reach) {
    let _ = INSTALLED.set(reach);
}

/// The gate [`install`] set, or one that keeps only the places that hold credentials out of
/// reach when this process set none.
pub fn installed() -> &'static Reach {
    INSTALLED.get_or_init(|| Reach::here(None))
}

fn followed(path: &Path, hops: &mut u8) -> PathBuf {
    let mut real = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                real.pop();
            }
            Component::CurDir => {}
            Component::Prefix(_) | Component::RootDir => real.push(part),
            Component::Normal(_) => {
                real.push(part);
                if let Ok(resolved) = real.canonicalize() {
                    real = resolved;
                } else if *hops > 0
                    && let Ok(target) = std::fs::read_link(&real)
                {
                    *hops -= 1;
                    real.pop();
                    real = followed(&real.join(target), hops);
                }
            }
        }
    }
    real
}

#[cfg(unix)]
fn same_within(path: &Path, folder: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(folder) = std::fs::metadata(folder) else {
        return false;
    };
    path.ancestors()
        .filter_map(|known| std::fs::metadata(known).ok())
        .any(|known| known.dev() == folder.dev() && known.ino() == folder.ino())
}

#[cfg(not(unix))]
fn same_within(_path: &Path, _folder: &Path) -> bool {
    false
}

#[cfg(unix)]
fn same_file(one: &Path, other: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::metadata(one), std::fs::metadata(other)) {
        (Ok(one), Ok(other)) => one.dev() == other.dev() && one.ino() == other.ino(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_file(_one: &Path, _other: &Path) -> bool {
    false
}

fn elsewhere_spelled(path: &Path) -> bool {
    let text = path.to_string_lossy();
    cfg!(windows)
        && (text.starts_with(r"\\?\UNC\")
            || (text.starts_with(r"\\") && !text.starts_with(r"\\?\")))
}

/// Opens `path` for reading without waiting on a pipe or a device that never answers.
#[cfg(unix)]
pub fn opening(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
        .open(path)
}

/// Opens `path` for reading.
#[cfg(not(unix))]
pub fn opening(path: &Path) -> std::io::Result<File> {
    File::open(path)
}

#[cfg(target_os = "linux")]
fn opened_at(opened: &File, _real: &Path) -> std::io::Result<PathBuf> {
    use std::os::fd::AsRawFd;
    std::fs::read_link(format!("/proc/self/fd/{}", opened.as_raw_fd()))
}

#[cfg(target_os = "macos")]
fn opened_at(opened: &File, _real: &Path) -> std::io::Result<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let path = rustix::fs::getpath(opened)?;
    Ok(PathBuf::from(std::ffi::OsString::from_vec(
        path.into_bytes(),
    )))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn opened_at(_opened: &File, real: &Path) -> std::io::Result<PathBuf> {
    real.canonicalize()
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
