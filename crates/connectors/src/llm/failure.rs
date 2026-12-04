use dotori_core::llm::Failure;
use serde::Deserialize;
use serde::Serialize;

/// How a [`Failure`] is written in a file or on a wire, for `#[serde(with = "...")]`.
#[derive(Serialize, Deserialize)]
#[serde(remote = "Failure", rename_all = "snake_case")]
pub(crate) enum FailureForm {
    Key,
    Missing,
    Busy,
    Unreachable,
    Unfinished,
    Other,
}
