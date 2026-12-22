//! What a runner of sub-sessions runs with and how its state and its accounts are worded, for
//! the settings window and for a phone.

use std::path::PathBuf;

use dotori_core::clock::now_ms;

use crate::home::Home;
use crate::provider_status::Account;
use crate::provider_status::Status;
use crate::words::facts;
use crate::words::words;

use super::ProviderSettings;
use super::RunnerKind;

/// The program and the account a runner of `kind` runs with, which its state and its models hang
/// on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Runs {
    pub(crate) kind: RunnerKind,
    pub(crate) program: Option<PathBuf>,
    pub(crate) account: Option<PathBuf>,
}

impl Runs {
    pub(crate) fn of(home: &Home, runner: &ProviderSettings) -> Self {
        Self {
            kind: runner.kind,
            program: runner.command.clone(),
            account: runner.account.as_deref().map(|id| home.account(id)),
        }
    }
}

/// How much a state asks of the owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mood {
    Fine,
    Warns,
    Fails,
}

/// The words for `status`, the version they are followed by, and how they are meant. `None`
/// while the agent is still being looked at.
pub(crate) fn state_words(status: &Status) -> Option<(String, &str, Mood)> {
    let words = &words().settings;
    Some(match status {
        Status::Checking => return None,
        Status::Missing => (words.account_missing.to_owned(), "", Mood::Fails),
        Status::SignedOut { version } => {
            (words.account_needs_login.to_owned(), version, Mood::Warns)
        }
        Status::Present { version } => (words.account_present.to_owned(), version, Mood::Fine),
        Status::Ready {
            version,
            account,
            plan,
        } => {
            let said = match plan {
                Some(plan) if account.is_none() => (words.account_signed_in_with)(plan),
                _ => words.account_signed_in.to_owned(),
            };
            (said, version, Mood::Fine)
        }
        Status::Failed => (words.account_failed.to_owned(), "", Mood::Warns),
    })
}

/// The words for `status` in one line.
pub(crate) fn state_line(status: &Status) -> Option<String> {
    state_words(status).map(|(said, version, _)| facts(&said, &[version]))
}

/// The name `account` goes by, or the agent's own sign-in when there is none, whose `status`
/// says who it is.
pub(crate) fn account_title(account: Option<&Account>, status: Option<&Status>) -> String {
    let words = &words().settings;
    match (account, status) {
        (Some(account), _) => account
            .named()
            .unwrap_or_else(|| words.account_unnamed.to_owned()),
        (
            None,
            Some(Status::Ready {
                account: Some(email),
                ..
            }),
        ) => email.clone(),
        (None, _) => words.account_default.to_owned(),
    }
}

/// The id of a new account of `kind`, which its folder goes by.
pub(crate) fn new_account_id(kind: RunnerKind) -> String {
    let slug = match kind {
        RunnerKind::ClaudeCode => "claude",
        other => other.code(),
    };
    format!("{slug}-{}", now_ms())
}
