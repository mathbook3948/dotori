//! The owner's leave for a routine's check to open what the vault keeps with `vault(name)` and to
//! call the tools its `meta` lists as `tools.<name>(...)`. Leave holds for one check as written,
//! with the secrets and the tools its `meta` lists: a check or a list that changes needs the
//! owner's leave again, so no edit turns a check the owner allowed into another.

use std::sync::Arc;

use dotori_connectors::channel::form::Closed;
use dotori_connectors::channel::form::Form;
use dotori_connectors::channel::form::Lent;
use dotori_core::clock::now_ms;
use dotori_core::tool::Told;
use dotori_mcp::routine::NoSecrets;
use dotori_mcp::routine::Opened;
use dotori_mcp::routine::Secrets;
use dotori_mcp::routine::Web;
use sha2::Digest as _;
use sha2::Sha256;
use tokio::sync::mpsc;

use crate::check_tools::CheckToolbox;
use crate::check_tools::Mode;
use crate::confirm::Asking;
use crate::confirm::Outcome;
use crate::forms::ALREADY_SHOWN_TO_THE_OWNER;
use crate::forms::Answer;
use crate::forms::Forms;
use crate::routines;
use crate::routines::Draft;
use crate::routines::Meta;
use crate::routines::Routines;
use crate::routines::file;
use crate::secrets;
use crate::vault::Vault;

const PREFIX: &str = "grant:";
const WITH_TOOLS: u8 = 1;

/// What a check asks the owner's leave for: the secrets it opens from the vault and the tools it
/// calls.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Uses {
    pub(crate) vault_names: Vec<String>,
    pub(crate) tools: Vec<String>,
}

impl Uses {
    pub(crate) fn of(meta: &Meta) -> Self {
        Self {
            vault_names: meta.vault_names.clone(),
            tools: meta.tool_names.clone(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.vault_names.is_empty() && self.tools.is_empty()
    }

    /// What the check does with them, as a predicate: `open a from the vault and call b, c`.
    pub(crate) fn said(&self) -> String {
        let mut parts = Vec::new();
        if !self.vault_names.is_empty() {
            parts.push(format!(
                "open {} from the vault",
                self.vault_names.join(", ")
            ));
        }
        if !self.tools.is_empty() {
            parts.push(format!("call the tools {}", self.tools.join(", ")));
        }
        parts.join(" and ")
    }
}

/// What a card asking for leave names: the secrets with the hosts they go to, and the tools.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Lending {
    pub(crate) secrets: Vec<Lent>,
    pub(crate) tools: Vec<String>,
}

/// Where the vault keeps the owner's leave for the check in `source` to use `uses`. A check that
/// lists no tool keeps the key it always had, so leave given before tools existed still holds.
/// One that lists tools starts with a byte no secret's name can start with, so no list of secrets
/// and code can make the same key.
pub(crate) fn key(uses: &Uses, source: &str) -> String {
    let mut hash = Sha256::new();
    if !uses.tools.is_empty() {
        hash.update([WITH_TOOLS]);
    }
    hash.update(uses.vault_names.join("\n").as_bytes());
    hash.update([0]);
    if !uses.tools.is_empty() {
        hash.update(uses.tools.join("\n").as_bytes());
        hash.update([0]);
    }
    hash.update(file::code(source).as_bytes());
    let digest: String = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{PREFIX}{digest}")
}

/// Whether the owner let the check in `source` use `uses`. A check that uses nothing needs no
/// leave.
pub(crate) fn granted(vault: &Vault, uses: &Uses, source: &str) -> Result<bool, String> {
    Ok(uses.is_empty() || vault.get(&key(uses, source))?.is_some())
}

/// Keeps the owner's leave for the check in `source` to use `uses`.
pub(crate) fn allow(vault: &Vault, uses: &Uses, source: &str) -> Result<(), String> {
    vault.set(&key(uses, source), &uses.said(), now_ms())
}

/// Removes every leave but the ones under `kept`, as when a routine changed or was removed.
pub(crate) fn keep_only(vault: &Vault, kept: &[String]) -> Result<(), String> {
    for name in vault.names()? {
        if name.starts_with(PREFIX) && !kept.contains(&name) {
            vault.remove(&name, now_ms())?;
        }
    }
    Ok(())
}

/// The leave every routine that uses the vault or tools now has, or would need.
pub(crate) fn in_use(routines: &Routines) -> Result<Vec<String>, String> {
    let mut keys = Vec::new();
    for routine in routines.list()?.routines {
        let uses = Uses::of(&routine.meta);
        if !uses.is_empty() {
            keys.push(key(&uses, &routines.source(&routine.stem)?));
        }
    }
    Ok(keys)
}

/// What a card asking for leave names: each of `names` with the hosts it goes to. A name the
/// vault does not keep is refused, in words the model can act on.
pub(crate) fn lent(vault: &Vault, names: &[String]) -> Result<Vec<Lent>, String> {
    names
        .iter()
        .map(|name| {
            Ok(Lent {
                name: name.clone(),
                hosts: match secrets::hosts_for(vault, name)? {
                    Some(hosts) => hosts,
                    None => return Err(secrets::missing(vault, name, None)?),
                },
            })
        })
        .collect()
}

/// What a routine's check may do with the vault and the tools as it is saved.
pub(crate) enum Opening {
    /// Open what it lists, or nothing when it lists nothing.
    Allowed(Box<dyn Secrets>),
    /// Wait for the owner's leave to use these, which the vault keeps.
    Asks(Lending),
}

/// Whether the check in `source` may use `uses` now, or must ask the owner first. A name the
/// vault does not keep is refused.
pub(crate) fn opening(vault: &Arc<Vault>, uses: &Uses, source: &str) -> Result<Opening, String> {
    let secrets = lent(vault, &uses.vault_names)?;
    if granted(vault, uses, source)? {
        Ok(Opening::Allowed(secrets_for(vault, uses, source)?))
    } else {
        Ok(Opening::Asks(Lending {
            secrets,
            tools: uses.tools.clone(),
        }))
    }
}

/// What the check in `source`, with `uses` in its `meta`, may open from the vault: nothing when
/// it lists no secret, and an error that says so when the owner has not allowed it.
pub(crate) fn secrets_for(
    vault: &Arc<Vault>,
    uses: &Uses,
    source: &str,
) -> Result<Box<dyn Secrets>, String> {
    if uses.is_empty() {
        return Ok(Box::new(NoSecrets));
    }
    if !granted(vault, uses, source)? {
        return Err(format!(
            "the owner has not allowed this check to {}",
            uses.said()
        ));
    }
    if uses.vault_names.is_empty() {
        return Ok(Box::new(NoSecrets));
    }
    Ok(Box::new(VaultSecrets {
        vault: Arc::clone(vault),
        names: uses.vault_names.clone(),
    }))
}

/// Asks the owner for leave on a card, and tells the main session what came of it.
pub(crate) struct Leave {
    pub(crate) vault: Arc<Vault>,
    pub(crate) forms: Arc<Forms>,
    pub(crate) asking: Arc<Asking>,
    pub(crate) checks: Arc<dyn CheckToolbox>,
    pub(crate) outcomes: mpsc::UnboundedSender<Outcome>,
}

impl Leave {
    /// Shows the owner a card asking whether the saved routine `draft` may use `lending`. Once
    /// they allow it, its check is tried with them; once they decline, the routine is paused. The
    /// main session hears what came of it on the decision channel, as the call `tool`.
    pub(crate) fn ask(
        self: &Arc<Self>,
        tool: &str,
        draft: Draft,
        lending: Lending,
        web: Arc<dyn Web>,
        routines: Arc<Routines>,
    ) {
        let leave = Arc::clone(self);
        let tool = tool.to_owned();
        let id = self.asking.next_id();
        tokio::spawn(async move {
            let form = Form::Grant {
                routine: draft.meta.name.clone(),
                secrets: lending.secrets,
                tools: lending.tools,
            };
            let (closed, said) = match leave.forms.ask(id, &form).await {
                Answer::Filled(_) => leave.allowed(&draft, web.as_ref()).await,
                Answer::Later => {
                    let paused = pause(&routines, &draft).await;
                    (
                        Closed::Later,
                        Told::happened(format!(
                            "The owner did not let the routine \"{}\" {}, so it is paused{paused}.",
                            draft.meta.name,
                            Uses::of(&draft.meta).said()
                        ))
                        .next(ALREADY_SHOWN_TO_THE_OWNER),
                    )
                }
                Answer::Lapsed => {
                    let paused = pause(&routines, &draft).await;
                    (
                        Closed::Lapsed,
                        Told::happened(format!(
                            "The owner did not answer the card in time, so the routine \"{}\" \
                             is paused{paused}.",
                            draft.meta.name
                        ))
                        .next("Ask again when they are back."),
                    )
                }
            };
            let text = leave.forms.close(id, form, closed, &said);
            let _ = leave.outcomes.send(Outcome {
                id,
                call: None,
                tool,
                text,
            });
        });
    }

    async fn allowed(&self, draft: &Draft, web: &dyn Web) -> (Closed, Told) {
        let vault = Arc::clone(&self.vault);
        let (uses, source) = (Uses::of(&draft.meta), draft.source.clone());
        let kept = tokio::task::spawn_blocking(move || allow(&vault, &uses, &source))
            .await
            .map_err(|error| error.to_string())
            .and_then(|kept| kept);
        if let Err(why) = kept {
            return (
                Closed::Failed { why: why.clone() },
                Told::happened(format!(
                    "dotori could not keep the owner's leave, so the check cannot run: {why}"
                )),
            );
        }
        let uses = Uses::of(&draft.meta);
        let allowed = format!(
            "The owner let the routine \"{}\" {}.",
            draft.meta.name,
            uses.said()
        );
        let tried = match (
            secrets_for(&self.vault, &uses, &draft.source),
            self.checks.tools_for(&draft.meta.tool_names, Mode::Try),
        ) {
            (Ok(secrets), Ok(tools)) => {
                routines::try_check(&draft.source, web, secrets.as_ref(), tools.as_ref()).await
            }
            (Err(error), _) | (_, Err(error)) => Err(error),
        };
        let told = match tried {
            Ok(tried) => {
                Told::happened(format!("{allowed}\n{tried}")).next(ALREADY_SHOWN_TO_THE_OWNER)
            }
            Err(error) => Told::happened(format!("{allowed}\n{error}")).next(format!(
                "{ALREADY_SHOWN_TO_THE_OWNER} Fix the check with edit_routine."
            )),
        };
        (Closed::Kept, told)
    }
}

async fn pause(routines: &Arc<Routines>, draft: &Draft) -> String {
    let routines = Arc::clone(routines);
    let stem = draft.stem.clone();
    let paused =
        tokio::task::spawn_blocking(move || routines.set_enabled(&stem, false, now_ms())).await;
    match paused {
        Ok(Ok(())) => String::new(),
        Ok(Err(error)) => format!(" (pausing it failed: {error})"),
        Err(error) => format!(" (pausing it failed: {error})"),
    }
}

struct VaultSecrets {
    vault: Arc<Vault>,
    names: Vec<String>,
}

impl Secrets for VaultSecrets {
    fn open(&self, name: &str, id: Option<&str>) -> Result<Opened, String> {
        if !self.names.iter().any(|listed| listed == name) {
            return Err(format!(
                "`{name}` is not in this routine's `secrets`, which are {}",
                self.names.join(", ")
            ));
        }
        secrets::open(&self.vault, name, id)
    }
}

#[cfg(test)]
#[path = "grants.test.rs"]
mod tests;
