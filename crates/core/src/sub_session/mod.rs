use crate::BoxFuture;

/// What the main session hands to a sub-session. The brief is the only context it gets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubSessionSpec {
    pub title: String,
    pub brief: String,
    /// An absolute folder on this PC the work is about, which the sub-session works in.
    pub folder: Option<String>,
    /// The label of the provider the main session named, when the owner registered more than one.
    pub provider: Option<String>,
}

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
