//! The sandboxes the shell commands of dotori's own model, the coding agents of sub-sessions and
//! the document parser run in. The one for commands hides dotori's folder, apart from the
//! folders it opens again, the places that hold the owner's credentials when asked to, and the
//! details of processes outside the sandbox, and leaves the rest of the PC and the network as
//! they are. The parser's gets no network, writes nothing, and reads little more than its own
//! program and the system's libraries. macOS has a sandbox built in; Linux uses bubblewrap once
//! it runs for the owner's user; Windows has none.

use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use tokio::process::Command;
use tokio::time;

use dotori_reach::Private;
use dotori_reach::Reach;
use dotori_reach::Secret;

/// Where `dotori protect install` puts a copy of bubblewrap that the system lets make user
/// namespaces, for a Linux that keeps them from other programs.
pub const HELPER: &str = "/usr/local/libexec/dotori/bwrap";

const SEATBELT: &str = "/usr/bin/sandbox-exec";
const BUBBLEWRAP: [&str; 3] = [HELPER, "/usr/bin/bwrap", "/bin/bwrap"];
const PROBE: Duration = Duration::from_secs(10);

/// What confines a command on this PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confinement {
    /// macOS's Seatbelt, through `sandbox-exec` and a profile dotori writes.
    Seatbelt,
    /// bubblewrap, by the program at this path.
    Bubblewrap(PathBuf),
}

/// Why a command the sandbox should hold is refused instead of run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// The work folder is not a plain folder inside dotori's folder, so opening it again could
    /// open more than it.
    WorkNotPlain,
    /// The sandbox this PC has did not run.
    Failed,
}

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::WorkNotPlain => {
                "dotori's work folder is not a plain folder inside dotori's folder, so no command \
                 runs until it is one again"
            }
            Self::Failed => {
                "the sandbox commands run in did not start on this PC, so no command runs until it does"
            }
        })
    }
}

/// The sandbox for one dotori folder. It looks for a confinement that works each time it is
/// asked until one does, and keeps that one.
#[derive(Debug)]
pub struct Sandbox {
    private: Private,
    opened: Vec<PathBuf>,
    secrets: Option<Reach>,
    closed: Option<u16>,
    found: OnceLock<Confinement>,
}

impl Sandbox {
    /// A sandbox that hides `private.folder` and opens `private.open` inside it again.
    pub fn new(private: &Private) -> Self {
        Self {
            private: private.clone(),
            opened: Vec::new(),
            secrets: None,
            closed: None,
            found: OnceLock::new(),
        }
    }

    /// The same sandbox that also hides every place `reach` keeps out of reach for holding the
    /// owner's credentials, as they are on this PC when a command starts.
    #[must_use]
    pub fn hiding_secrets(mut self, reach: Reach) -> Self {
        self.secrets = Some(reach);
        self
    }

    /// The same sandbox that on macOS also keeps commands from connecting to `port` on any PC,
    /// where dotori takes a page a program of the owner opened for the owner's.
    #[must_use]
    pub fn closing(mut self, port: u16) -> Self {
        self.closed = Some(port);
        self
    }

    /// The same sandbox that also opens `folders` inside the hidden folder again.
    #[must_use]
    pub fn opening(mut self, folders: Vec<PathBuf>) -> Self {
        self.opened = folders;
        self
    }

    /// The confinement a command runs in now, `None` when this PC has none and commands run as
    /// they are, or why a command must not run.
    pub async fn ready(&self) -> Result<Option<&Confinement>, Blocked> {
        let candidates = candidates();
        if candidates.is_empty() {
            return Ok(None);
        }
        if !self.private.plain_work() {
            return Err(Blocked::WorkNotPlain);
        }
        if let Some(found) = self.found.get() {
            return Ok(Some(found));
        }
        for candidate in candidates {
            if self.works(&candidate).await {
                return Ok(Some(self.found.get_or_init(|| candidate)));
            }
        }
        if cfg!(target_os = "macos") {
            Err(Blocked::Failed)
        } else {
            Ok(None)
        }
    }

    /// `line` for `sh` to run in `folder`, inside `confinement`.
    pub fn command(&self, confinement: &Confinement, line: &str, folder: &Path) -> Command {
        let mut command = self.program(confinement, Path::new("/bin/sh"), folder);
        command.arg("-c").arg(line);
        command
    }

    /// `program` to run in `folder`, inside `confinement`, with its arguments still to add.
    pub fn program(&self, confinement: &Confinement, program: &Path, folder: &Path) -> Command {
        let hidden = real(&self.private.folder);
        let open: Vec<PathBuf> = std::iter::once(&self.private.open)
            .chain(&self.opened)
            .map(|folder| real(folder))
            .collect();
        let secrets = self
            .secrets
            .as_ref()
            .map(Reach::secrets)
            .unwrap_or_default();
        let mut command = match confinement {
            Confinement::Seatbelt => {
                let above: Vec<&Path> = hidden
                    .ancestors()
                    .skip(1)
                    .filter(|folder| folder.parent().is_some())
                    .collect();
                let kept: Vec<PathBuf> = secrets.iter().flat_map(kept_files).collect();
                let mut command = Command::from(dotori_native::command(SEATBELT));
                command.arg("-D").arg(param("HIDDEN", &hidden));
                for (n, folder) in open.iter().enumerate() {
                    command.arg("-D").arg(param(&format!("OPEN{n}"), folder));
                }
                for (n, folder) in above.iter().enumerate() {
                    command.arg("-D").arg(param(&format!("ABOVE{n}"), folder));
                }
                for (n, secret) in secrets.iter().enumerate() {
                    command
                        .arg("-D")
                        .arg(param(&format!("SECRET{n}"), &secret.at));
                }
                for (n, file) in kept.iter().enumerate() {
                    command.arg("-D").arg(param(&format!("KEPT{n}"), file));
                }
                command.arg("-p").arg(profile(Counts {
                    open: open.len(),
                    above: above.len(),
                    secrets: secrets.len(),
                    kept: kept.len(),
                    closed: self.closed,
                }));
                command
            }
            Confinement::Bubblewrap(program) => {
                let mut command = Command::from(dotori_native::command(program));
                command
                    .args(["--die-with-parent", "--new-session", "--unshare-pid"])
                    .args(["--dev-bind", "/", "/", "--proc", "/proc", "--tmpfs"])
                    .arg(&hidden);
                for folder in &open {
                    command.arg("--bind").arg(folder).arg(folder);
                }
                for secret in &secrets {
                    if secret.at.is_dir() {
                        command.arg("--tmpfs").arg(&secret.at);
                        for file in kept_files(secret) {
                            command.arg("--ro-bind").arg(&file).arg(&file);
                        }
                    } else {
                        command.arg("--ro-bind").arg("/dev/null").arg(&secret.at);
                    }
                }
                command.arg("--chdir").arg(folder).arg("--");
                command
            }
        };
        command.arg(program).current_dir(folder);
        command
    }

    /// `program` to run as the document parser inside `confinement`, with its arguments still
    /// to add: no network, nothing to write, and nothing to read but the program and the
    /// system's libraries.
    pub fn parser(&self, confinement: &Confinement, program: &Path) -> std::process::Command {
        let program = real(program);
        let mut command = match confinement {
            Confinement::Seatbelt => {
                let hidden = real(&self.private.folder);
                let secrets = self
                    .secrets
                    .as_ref()
                    .map(Reach::secrets)
                    .unwrap_or_default();
                let beside = program
                    .parent()
                    .map(|folder| match folder.file_name() {
                        Some(name) if name == "MacOS" => folder.parent().unwrap_or(folder),
                        _ => folder,
                    })
                    .unwrap_or(&program)
                    .to_path_buf();
                let mut command = dotori_native::command(SEATBELT);
                command
                    .arg("-D")
                    .arg(param("PROGRAM", &program))
                    .arg("-D")
                    .arg(param("BESIDE", &beside))
                    .arg("-D")
                    .arg(param("HIDDEN", &hidden));
                for (n, secret) in secrets.iter().enumerate() {
                    command
                        .arg("-D")
                        .arg(param(&format!("SECRET{n}"), &secret.at));
                }
                command.arg("-p").arg(parser_profile(secrets.len()));
                command
            }
            Confinement::Bubblewrap(bubblewrap) => {
                let mut command = dotori_native::command(bubblewrap);
                command
                    .args(["--die-with-parent", "--new-session", "--unshare-all"])
                    .args(["--ro-bind", "/usr", "/usr"]);
                for top in ["/lib", "/lib64", "/lib32"] {
                    match std::fs::read_link(top) {
                        Ok(target) => {
                            command.arg("--symlink").arg(target).arg(top);
                        }
                        Err(_) => {
                            command.args(["--ro-bind-try", top, top]);
                        }
                    }
                }
                command
                    .args(["--ro-bind-try", "/etc/ld.so.cache", "/etc/ld.so.cache"])
                    .arg("--ro-bind")
                    .arg(&program)
                    .arg(&program)
                    .args(["--proc", "/proc", "--dev", "/dev", "--remount-ro", "/"])
                    .args(["--chdir", "/", "--"]);
                command
            }
        };
        command.arg(&program).current_dir("/");
        command
    }

    async fn works(&self, candidate: &Confinement) -> bool {
        let mut probe = self.command(candidate, "exit 0", &self.private.open);
        probe
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let Ok(mut child) = dotori_native::spawn_async(&mut probe) else {
            return false;
        };
        matches!(
            time::timeout(PROBE, child.wait()).await,
            Ok(Ok(status)) if status.success()
        )
    }
}

struct Counts {
    open: usize,
    above: usize,
    secrets: usize,
    kept: usize,
    closed: Option<u16>,
}

fn profile(counts: Counts) -> String {
    let mut profile = String::from(
        "(version 1)\n\
         (allow default)\n\
         (deny file* (subpath (param \"HIDDEN\")))\n\
         (allow file-read-metadata (literal (param \"HIDDEN\")))\n",
    );
    for n in 0..counts.open {
        profile.push_str(&format!(
            "(allow file* (subpath (param \"OPEN{n}\")))\n\
             (deny file-write-unlink file-write-create (literal (param \"OPEN{n}\")))\n"
        ));
    }
    profile.push_str(
        "(deny process-info*)\n\
         (allow process-info-listpids)\n\
         (allow process-info* (target same-sandbox))\n\
         (deny sysctl-read (sysctl-name-prefix \"kern.procargs\"))\n",
    );
    for n in 0..counts.above {
        profile.push_str(&format!(
            "(deny file-write-unlink file-write-create (literal (param \"ABOVE{n}\")))\n"
        ));
    }
    for n in 0..counts.secrets {
        profile.push_str(&format!(
            "(deny file* (subpath (param \"SECRET{n}\")))\n\
             (allow file-read-metadata (literal (param \"SECRET{n}\")))\n"
        ));
    }
    for n in 0..counts.kept {
        profile.push_str(&format!(
            "(allow file-read* (literal (param \"KEPT{n}\")))\n"
        ));
    }
    if let Some(port) = counts.closed {
        profile.push_str(&format!(
            "(deny network-outbound (remote tcp \"*:{port}\"))\n"
        ));
    }
    profile
}

fn parser_profile(secrets: usize) -> String {
    let mut profile = String::from(
        "(version 1)\n\
         (allow default)\n\
         (deny network*)\n\
         (deny file-write*)\n\
         (allow file-write-data (literal \"/dev/null\"))\n\
         (deny process-fork)\n\
         (deny process-exec)\n\
         (deny mach-lookup)\n\
         (deny mach-register)\n\
         (deny ipc-posix-shm*)\n\
         (deny ipc-posix-sem*)\n\
         (deny iokit-open)\n\
         (deny user-preference*)\n\
         (allow process-exec (literal (param \"PROGRAM\")))\n\
         (deny file-read* (subpath \"/Users\") (subpath \"/Volumes\") (subpath \"/private/tmp\") \
         (subpath \"/private/var/folders\") (subpath \"/opt\"))\n\
         (allow file-read-metadata)\n\
         (allow file-read* (subpath (param \"BESIDE\")))\n\
         (deny file* (subpath (param \"HIDDEN\")))\n",
    );
    for n in 0..secrets {
        profile.push_str(&format!("(deny file* (subpath (param \"SECRET{n}\")))\n"));
    }
    profile.push_str("(allow file-read* process-exec (literal (param \"PROGRAM\")))\n");
    profile
}

fn kept_files(secret: &Secret) -> Vec<PathBuf> {
    if secret.keep.is_empty() {
        return Vec::new();
    }
    let Ok(listed) = std::fs::read_dir(&secret.at) else {
        return Vec::new();
    };
    listed
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| secret.reaches(path))
        .collect()
}

fn candidates() -> Vec<Confinement> {
    if cfg!(target_os = "macos") {
        return Path::new(SEATBELT)
            .is_file()
            .then_some(Confinement::Seatbelt)
            .into_iter()
            .collect();
    }
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    BUBBLEWRAP
        .iter()
        .map(PathBuf::from)
        .filter(|program| root_owned(program))
        .map(Confinement::Bubblewrap)
        .collect()
}

/// Whether `program` is a file that only root can change, in folders only root can change.
#[cfg(unix)]
pub fn root_owned(program: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(real) = program.canonicalize() else {
        return false;
    };
    let closed = |path: &Path| {
        std::fs::metadata(path).is_ok_and(|meta| meta.uid() == 0 && meta.mode() & 0o022 == 0)
    };
    std::fs::metadata(&real).is_ok_and(|meta| meta.is_file()) && real.ancestors().all(closed)
}

/// Whether `program` is a file that only root can change, in folders only root can change.
#[cfg(not(unix))]
pub fn root_owned(_program: &Path) -> bool {
    false
}

fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn param(name: &str, path: &Path) -> String {
    format!("{name}={}", path.display())
}

#[cfg(test)]
#[path = "sandbox.test.rs"]
mod tests;
