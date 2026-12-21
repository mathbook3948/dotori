use dotori_core::llm::Failure;
use serde::Deserialize;
use serde::Deserializer;
use serde::Serialize;
use serde::Serializer;

/// How a [`Failure`] is written in a file or on a wire, for `#[serde(with = "...")]`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(remote = "Failure", rename_all = "snake_case")]
pub enum FailureForm {
    Key,
    Missing,
    Busy,
    Unreachable,
    Unfinished,
    NoAgent,
    #[serde(other)]
    Other,
}

#[derive(Serialize, Deserialize)]
struct Said {
    #[serde(default, with = "FailureForm")]
    failure: Failure,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cause: Option<Cause>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Cause {
    NoAgent,
    #[serde(other)]
    Unknown,
}

/// Writes a [`Failure`] as `failure` and `cause` beside the other fields, for
/// `#[serde(flatten, with = "...")]`. A failure a 0.1.7 dotori does not know goes out as `other`,
/// with the failure itself as `cause`, which such a dotori skips.
pub mod told {
    use super::*;

    pub fn serialize<S: Serializer>(failure: &Failure, serializer: S) -> Result<S::Ok, S::Error> {
        let (failure, cause) = match failure {
            Failure::NoAgent => (Failure::Other, Some(Cause::NoAgent)),
            known => (*known, None),
        };
        Said { failure, cause }.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Failure, D::Error> {
        let said = Said::deserialize(deserializer)?;
        Ok(match said.cause {
            Some(Cause::NoAgent) => Failure::NoAgent,
            Some(Cause::Unknown) | None => said.failure,
        })
    }
}

#[cfg(test)]
#[path = "failure.test.rs"]
mod tests;
