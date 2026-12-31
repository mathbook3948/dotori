//! Sub-session runners. Each one takes a brief and returns one outcome.

use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use dotori_reach::Private;
use dotori_reach::Reach;

use dotori_core::BoxFuture;
use dotori_core::sub_session::SubSessionSpec;

use crate::agent::PermissionAsk;

pub mod cli;
mod results;

static MADE: AtomicU64 = AtomicU64::new(0);

/// What a sub-session is told about itself, on top of its brief.
pub const SUB_SESSION_SYSTEM: &str = "\
You are a sub-session of dotori, the owner's personal assistant, which handed you a task.
The task's description is all you know, and nobody will answer questions. Finish the task with your tools.
Never write a password, token or one-time code in your final answer, and never ask for one to be sent to you. When the task needs a login you do not have, say which site or service it is for: the main session asks the owner on a card.
When you are done, give your whole result in one final answer. The main session reads only that.
Your final answer ends everything you started, a command in the background too, so wait for what you still need before you give it. A long command may run for hours.
When one of your own tools does what a dotori tool does, use dotori's: fetch_url for web pages, read_document to read PDF, Word, and Hangul (HWP) documents, even when the task names another program for that, and search_memory for what the owner said before.
Read a web page with fetch_url first, and open it in dotori's browser only when fetch_url cannot show it, such as a page behind a login.";

/// Answers what a coding agent asks leave for in a sub-session.
pub trait Approver: Send + Sync + 'static {
    /// Whether the sub-session `spec` may do what `ask` names.
    fn approve(&self, spec: &SubSessionSpec, ask: PermissionAsk) -> BoxFuture<'_, bool>;
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AllowAll;

#[cfg(test)]
impl Approver for AllowAll {
    fn approve(&self, _spec: &SubSessionSpec, _ask: PermissionAsk) -> BoxFuture<'_, bool> {
        Box::pin(async { true })
    }
}

/// The folder a sub-session works in. One dotori made for a job that named none goes when the
/// job ends.
#[derive(Debug)]
pub struct Workplace {
    path: PathBuf,
    made: bool,
}

impl Workplace {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether dotori made it for the job, so nothing of anyone else's is in it.
    pub fn made(&self) -> bool {
        self.made
    }
}

impl Drop for Workplace {
    fn drop(&mut self) {
        if self.made {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

const SYSTEM_FOLDERS: [&str; 12] = [
    "/etc",
    "/bin",
    "/sbin",
    "/lib",
    "/lib64",
    "/boot",
    "/dev",
    "/proc",
    "/sys",
    "/System",
    "/Library",
    "/private/etc",
];

const SYSTEM_PLACES: [&str; 4] = [
    "SystemRoot",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramData",
];

/// The folder a sub-session works in: the one its job is about, or a new empty folder outside
/// dotori's folder when the job names none. Of dotori's folder `private`, a job may name only
/// what is in its work folder. A folder no sub-session may work in is refused with the reason.
pub fn working_folder(private: &Private, asked: Option<&str>) -> Result<Workplace, String> {
    let Some(asked) = asked else {
        let path = std::env::temp_dir().join(format!(
            "dotori-sub-session-{}-{}",
            std::process::id(),
            MADE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path)
            .map_err(|error| format!("cannot make {}: {error}", path.display()))?;
        return Ok(Workplace { path, made: true });
    };
    let asked = Path::new(asked);
    let shown = asked.display();
    if !asked.is_absolute() {
        return Err(format!(
            "{shown} is not a folder on this PC: give the whole path"
        ));
    }
    let folder = asked
        .canonicalize()
        .ok()
        .filter(|folder| folder.is_dir())
        .ok_or_else(|| format!("{shown} is not a folder on this PC"))?;
    let asked = |path: PathBuf| Workplace {
        path: plain(path),
        made: false,
    };
    if private
        .open
        .canonicalize()
        .is_ok_and(|own| folder.starts_with(own))
    {
        return Ok(asked(folder));
    }
    let homes = || {
        ["HOME", "USERPROFILE"]
            .into_iter()
            .filter_map(std::env::var_os)
            .filter_map(|home| PathBuf::from(home).canonicalize().ok())
    };
    let dotori = private
        .folder
        .canonicalize()
        .is_ok_and(|root| folder.starts_with(&root) || root.starts_with(&folder));
    let why = if folder.parent().is_none() || homes().any(|home| home.starts_with(&folder)) {
        "it is the whole home folder or more"
    } else if dotori {
        "dotori keeps its own files there"
    } else if system(&folder) {
        "it belongs to the system"
    } else if Reach::here(None).secret_within(&folder) {
        "keys, tokens or logins are kept in it"
    } else {
        return Ok(asked(folder));
    };
    Err(format!(
        "{shown} is not a folder a sub-session may work in, because {why}: pick the project folder \
         itself"
    ))
}

fn system(folder: &Path) -> bool {
    let named = SYSTEM_PLACES
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from);
    let listed = SYSTEM_FOLDERS.iter().map(PathBuf::from);
    listed
        .chain(named)
        .filter_map(|root| root.canonicalize().ok())
        .any(|root| folder.starts_with(root))
        || (folder.starts_with("/usr") && !folder.starts_with("/usr/local"))
}

fn plain(folder: PathBuf) -> PathBuf {
    let stripped = folder
        .to_string_lossy()
        .strip_prefix(r"\\?\")
        .filter(|rest| !rest.starts_with("UNC\\"))
        .map(PathBuf::from);
    stripped.unwrap_or(folder)
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
