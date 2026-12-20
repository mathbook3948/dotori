//! Sub-session runners. Each one takes a brief and returns one outcome.

use std::path::Component;
use std::path::Path;
use std::path::PathBuf;

use dotori_core::BoxFuture;
use dotori_core::sub_session::SubSessionSpec;
use serde_json::Value;

mod acp;
pub mod cli;
mod codex;
#[cfg(test)]
pub(crate) mod fake;
mod rpc;

const PRIVATE: [&str; 2] = ["AppData", "Library"];

/// What a sub-session is told about itself, on top of its brief.
pub const SUB_SESSION_SYSTEM: &str = "\
You are a sub-session of dotori, the owner's personal assistant, which handed you a task.
The task's description is all you know, and nobody will answer questions. Finish the task with your tools.
When you are done, give your whole result in one final answer. The main session reads only that.
When one of your own tools does what a dotori tool does, use dotori's: fetch_url for web pages, read_document for PDF, Word, and Hangul (HWP) documents, and search_memory for what the owner said before.
Read a web page with fetch_url first, and open it in dotori's browser only when fetch_url cannot show it, such as a page behind a login.";

/// What a coding agent asks leave to do in a sub-session, as the agent words it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PermissionAsk {
    pub title: String,
    /// What sort of thing it does, such as `edit` or `execute`, when the agent says.
    pub kind: Option<String>,
    /// The input of the tool it would call, when the agent shows it.
    pub input: Option<Value>,
    /// The files it would touch.
    pub paths: Vec<String>,
}

/// Answers what a coding agent asks leave for in a sub-session.
pub trait Approver: Send + Sync + 'static {
    /// Whether the sub-session `spec` may do what `ask` names.
    fn approve(&self, spec: &SubSessionSpec, ask: PermissionAsk) -> BoxFuture<'_, bool>;
}

/// Lets a sub-session do everything it asks.
#[derive(Clone, Copy, Debug, Default)]
pub struct AllowAll;

impl Approver for AllowAll {
    fn approve(&self, _spec: &SubSessionSpec, _ask: PermissionAsk) -> BoxFuture<'_, bool> {
        Box::pin(async { true })
    }
}

/// Refuses everything a sub-session asks, for an agent whose own review used to answer.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct DeclineAll;

impl Approver for DeclineAll {
    fn approve(&self, _spec: &SubSessionSpec, _ask: PermissionAsk) -> BoxFuture<'_, bool> {
        Box::pin(async { false })
    }
}

/// The folder a sub-session works in: the one its job is about, or dotori's work folder `work`
/// when the job names none. A folder no sub-session may work in is refused with the reason.
pub fn working_folder(work: &Path, asked: Option<&str>) -> Result<PathBuf, String> {
    let Some(asked) = asked else {
        std::fs::create_dir_all(work)
            .map_err(|error| format!("cannot make {}: {error}", work.display()))?;
        return Ok(work.to_path_buf());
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
    if work.canonicalize().is_ok_and(|own| folder.starts_with(own)) {
        return Ok(plain(folder));
    }
    let hidden = folder.components().any(|part| match part {
        Component::Normal(name) => name.to_string_lossy().starts_with('.'),
        _ => false,
    });
    let private = ["HOME", "USERPROFILE"]
        .into_iter()
        .filter_map(std::env::var_os)
        .filter_map(|home| PathBuf::from(home).canonicalize().ok())
        .any(|home| {
            home.starts_with(&folder)
                || PRIVATE
                    .iter()
                    .any(|name| folder.starts_with(home.join(name)))
        });
    let dotori = work
        .parent()
        .and_then(|root| root.canonicalize().ok())
        .is_some_and(|root| folder.starts_with(&root));
    if hidden || private || dotori || folder.parent().is_none() {
        return Err(format!(
            "{shown} is not a folder a sub-session may work in: pick the project folder itself"
        ));
    }
    Ok(plain(folder))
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
