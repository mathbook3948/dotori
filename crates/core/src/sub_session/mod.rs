mod told;

pub use told::JobInbox;
pub use told::JobLine;
pub use told::KeptSession;
pub use told::Telling;
pub use told::Told;
pub use told::Untold;

use crate::BoxFuture;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::message::Attachment;
use crate::message::Missed;

/// What the main session hands to a sub-session. The brief is the only context it gets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubSessionSpec {
    /// The job's own name, which tells two jobs with the same words apart and names it to the
    /// windows that show it. A job from before jobs were named has none.
    pub id: String,
    pub title: String,
    pub brief: String,
    /// An absolute folder on this PC the work is about, which the sub-session works in.
    pub folder: Option<String>,
    /// The id of the provider the main session named. Without one, the first provider of the
    /// only PC that has any runs it.
    pub provider: Option<String>,
    /// The PC that runs it, as the PC running the main session wrote it down when it handed the
    /// job out. A job from before PCs were written down has none, and its PC is the one that
    /// recorded it.
    pub pc: Option<String>,
    /// The earlier job this run continues, when the main session resumed a finished sub-session
    /// rather than starting a fresh one. Its card in the conversation stays that job's card.
    pub job: Option<String>,
    /// The coding agent's own session id to resume, taken from the earlier run's result.
    pub session: Option<String>,
    /// The topic that delegated this job, or `None` for the default conversation.
    pub topic: Option<String>,
    /// The files the main session gives the job, where they are now. Once they are on the PC that
    /// runs it the brief names them there and this is empty, so the record never holds any.
    pub files: Vec<Attachment>,
}

impl SubSessionSpec {
    /// The id of the card this job shows on in the conversation: the original job's id when
    /// continuing an earlier job, or this run's own id.
    pub fn card_id(&self) -> &str {
        self.job.as_deref().unwrap_or(&self.id)
    }

    /// Whether its coding agent's session can be continued later. The folder dotori makes for a
    /// job that names none goes when the job ends, and its session with it.
    pub fn can_be_continued(&self) -> bool {
        self.folder.is_some()
    }
}

/// The tool that hands a job to a sub-session.
pub const DELEGATE: &str = "delegate";

/// The tool that lists the providers the main session may name, on this PC and on the linked
/// ones. The main session gets `delegate` only along with it.
pub const LIST_PROVIDERS: &str = "list_providers";

/// The tool that stops a job still running, offered along with `list_providers`.
pub const STOP_JOB: &str = "stop_job";

/// The tool that tells how the jobs with no result yet go, offered along with `list_providers`.
pub const LIST_JOBS: &str = "list_jobs";

/// The tool that says words to a job still running, offered along with `list_providers`.
pub const SAY_TO_JOB: &str = "say_to_job";

/// The only thing that flows back to the main session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubSessionOutcome {
    Finished(String),
    Failed(String),
    /// Ended on request before it finished.
    Stopped(String),
    /// Never got to work, as the agent does not have the model the owner chose for it. It ends
    /// like this each time until the owner chooses another.
    NoModel(String),
    /// Ended because the agent's plan had no usage left, as the agent itself told apart from
    /// other failures. `resets` is when it has some again, in milliseconds since the Unix epoch,
    /// when the agent told that too.
    Limited {
        why: String,
        resets: Option<i64>,
    },
}

impl SubSessionOutcome {
    pub fn text(&self) -> &str {
        match self {
            Self::Finished(text)
            | Self::Failed(text)
            | Self::Stopped(text)
            | Self::NoModel(text)
            | Self::Limited { why: text, .. } => text,
        }
    }
}

/// A file a sub-session left as part of its result. Every PC that has it keeps it under the same
/// name in the folder of that run, so the name alone finds it on each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultFile {
    pub name: String,
    pub size: u64,
}

/// The files a sub-session left as part of its result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResultFiles {
    pub kept: Vec<ResultFile>,
    /// The ones that were not kept, or did not reach the PC that runs the main session.
    pub missed: Vec<Missed>,
}

/// Where a sub-session ran and what ran it, as they were called then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ran {
    pub pc: String,
    /// The code of the coding agent, which tells its mark.
    pub agent: String,
    /// What the owner calls the provider.
    pub provider: String,
    /// The model the owner chose for it, or `None` when the agent picks its own.
    pub model: Option<String>,
}

/// What a sub-session run returned: its outcome, the files it left as part of its result,
/// where it ran unless it never started and, when the coding agent kept a session that can be
/// resumed in the same folder later, that session's id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubSessionReply {
    pub outcome: SubSessionOutcome,
    pub session: Option<String>,
    pub files: ResultFiles,
    pub ran: Option<Ran>,
}

/// What the model reads for a sub-session that ended with the dotori it ran in.
pub const CUT_OFF: &str = "dotori stopped while this job ran, so the job ended before it was \
    done. What it did until then stands. Check that before you start it again.";

impl From<SubSessionOutcome> for SubSessionReply {
    fn from(outcome: SubSessionOutcome) -> Self {
        Self {
            outcome,
            session: None,
            files: ResultFiles::default(),
            ran: None,
        }
    }
}

/// One thing a sub-session does as it works, as dotori shows it to the owner. It names what was
/// done to what, and never carries a command, code, or the agent's own words. What cannot be
/// named this way is no step, and the owner is not told of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Searched the web for the words.
    Search(String),
    /// Opened a web page on the site.
    Open(String),
    /// Read the file of that name.
    Read(String),
    /// Wrote the file of that name whole, as when it made it.
    Write(String),
    /// Changed or removed the file of that name.
    Change(String),
    /// Looked through files for something.
    Look,
    /// Ran a command.
    Run,
    /// Used dotori's browser.
    Browse,
    /// Looked through what the owner said before.
    Recall,
    /// Searched the connector of that name for the words.
    Find(String, String),
    /// Used the connector of that name.
    Use(String),
}

/// Hears each step of a sub-session as it happens.
pub trait Steps: Send + Sync + 'static {
    fn step(&self, step: Step);
}

impl Steps for () {
    fn step(&self, _step: Step) {}
}

pub trait SubSessionRunner: Send + Sync + 'static {
    /// Core supervises the returned future and reports exactly one outcome, `Failed` on panic.
    fn run(&self, spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply>;

    /// Runs `spec` as [`SubSessionRunner::run`] does and takes what is said to it through `inbox`
    /// meanwhile. A runner that takes no words drops the inbox, so saying any fails.
    fn run_reached(&self, spec: SubSessionSpec, inbox: JobInbox) -> BoxFuture<'_, SubSessionReply> {
        drop(inbox);
        self.run(spec)
    }
}

/// The delegations in `marked` that the PC whose key is `pc` runs and that have no result yet,
/// in the order they were handed out. Each entry comes with whether this PC recorded it. A
/// delegation runs on the PC it names, or, naming none, on the PC that recorded it. A result
/// closes a delegation that names its PC whichever PC recorded the result, and one that names
/// none only when this PC recorded it, since two PCs may have handed out the same job.
pub fn open_here(marked: &[(Entry, bool)], pc: Option<&str>) -> Vec<SubSessionSpec> {
    let mut open: Vec<SubSessionSpec> = Vec::new();
    for (entry, mine) in marked {
        match entry {
            Entry::Acted { actions, .. } => {
                for action in actions {
                    if let Action::Delegate(spec) = action {
                        let runs_here = match &spec.pc {
                            Some(runs) => Some(runs.as_str()) == pc,
                            None => *mine,
                        };
                        if runs_here {
                            open.push(spec.clone());
                        }
                    }
                }
            }
            Entry::SubSessionReturned { spec, .. } if spec.pc.is_some() || *mine => {
                if let Some(index) = open.iter().position(|running| running == spec) {
                    open.remove(index);
                }
            }
            _ => {}
        }
    }
    open
}

/// The jobs handed out in `conversation` that have no result yet, whichever PC runs them, in the
/// order they were handed out. A job that could not be continued never starts, so it is none.
pub(crate) fn open_jobs(conversation: &[Entry]) -> Vec<SubSessionSpec> {
    let mut open: Vec<SubSessionSpec> = Vec::new();
    for entry in conversation {
        match entry {
            Entry::Acted { actions, .. } => {
                open.extend(actions.iter().filter_map(|action| match action {
                    Action::Delegate(spec) if spec.job.is_none() || spec.session.is_some() => {
                        Some(spec.clone())
                    }
                    _ => None,
                }));
            }
            Entry::SubSessionReturned { spec, .. } => {
                if let Some(index) = open.iter().position(|running| running == spec) {
                    open.remove(index);
                }
            }
            _ => {}
        }
    }
    open
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
