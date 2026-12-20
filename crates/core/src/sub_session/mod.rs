use crate::BoxFuture;
use crate::conversation::Action;
use crate::conversation::Entry;

/// What the main session hands to a sub-session. The brief is the only context it gets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubSessionSpec {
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
}

/// The tool that hands a job to a sub-session.
pub const DELEGATE: &str = "delegate";

/// The tool that lists the providers the main session may name, on this PC and on the linked
/// ones. The main session gets `delegate` only along with it.
pub const LIST_PROVIDERS: &str = "list_providers";

/// The only thing that flows back to the main session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubSessionOutcome {
    Finished(String),
    Failed(String),
}

pub trait SubSessionRunner: Send + Sync + 'static {
    /// Core supervises the returned future and reports exactly one outcome, `Failed` on panic.
    fn run(&self, spec: SubSessionSpec) -> BoxFuture<'_, SubSessionOutcome>;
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

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
