//! The owner's leave for a routine's check to open what the vault keeps with `vault(name)`. Leave
//! holds for one check as written, with the names its `meta` lists: a check or a list that
//! changes needs the owner's leave again, so no edit turns a check the owner allowed into another.

use std::sync::Arc;

use dotori_connectors::channel::form::Closed;
use dotori_connectors::channel::form::Form;
use dotori_connectors::channel::form::Lent;
use dotori_core::tool::Told;
use dotori_mcp::routine::NoSecrets;
use dotori_mcp::routine::Opened;
use dotori_mcp::routine::Secrets;
use dotori_mcp::routine::Web;
use sha2::Digest as _;
use sha2::Sha256;
use tokio::sync::mpsc;

use crate::confirm::Asking;
use crate::confirm::Outcome;
use crate::forms::ALREADY_SHOWN_TO_THE_OWNER;
use crate::forms::Answer;
use crate::forms::Forms;
use crate::routines;
use crate::routines::Draft;
use crate::routines::Routines;
use crate::routines::file;
use crate::secrets;
use crate::vault::Vault;
use crate::vault::now_ms;

const PREFIX: &str = "grant:";

/// Where the vault keeps the owner's leave for the check in `source` to open `names`.
pub(crate) fn key(names: &[String], source: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(names.join("\n").as_bytes());
    hash.update([0]);
    hash.update(file::code(source).as_bytes());
    let digest: String = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{PREFIX}{digest}")
}

/// Whether the owner let the check in `source` open `names`. A check that opens nothing needs no
/// leave.
pub(crate) fn granted(vault: &Vault, names: &[String], source: &str) -> Result<bool, String> {
    Ok(names.is_empty() || vault.get(&key(names, source))?.is_some())
}

/// Keeps the owner's leave for the check in `source` to open `names`.
pub(crate) fn allow(vault: &Vault, names: &[String], source: &str) -> Result<(), String> {
    vault.set(&key(names, source), &names.join("\n"), now_ms())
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

/// The leave every routine that opens the vault now has, or would need.
pub(crate) fn in_use(routines: &Routines) -> Result<Vec<String>, String> {
    let mut keys = Vec::new();
    for routine in routines.list()?.routines {
        if !routine.meta.vault_names.is_empty() {
            keys.push(key(
                &routine.meta.vault_names,
                &routines.source(&routine.stem)?,
            ));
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
                hosts: secrets::hosts_for(vault, name)?.ok_or_else(|| {
                    Told::happened(format!("the vault keeps nothing named {name}"))
                        .next("Ask the owner to give it with ask_owner_to_add first, or to link the site.")
                        .text()
                })?,
            })
        })
        .collect()
}

/// What a routine's check may do with the vault as it is saved.
pub(crate) enum Opening {
    /// Open what it lists, or nothing when it lists nothing.
    Allowed(Box<dyn Secrets>),
    /// Wait for the owner's leave to open these, which the vault keeps.
    Asks(Vec<Lent>),
}

/// Whether the check in `source` may open `names` now, or must ask the owner first. A name the
/// vault does not keep is refused.
pub(crate) fn opening(
    vault: &Arc<Vault>,
    names: &[String],
    source: &str,
) -> Result<Opening, String> {
    let lent = lent(vault, names)?;
    if granted(vault, names, source)? {
        Ok(Opening::Allowed(secrets_for(vault, names, source)?))
    } else {
        Ok(Opening::Asks(lent))
    }
}

/// What the check in `source`, with `names` in its `meta`, may open: nothing when it lists
/// nothing, and an error that says so when the owner has not allowed it.
pub(crate) fn secrets_for(
    vault: &Arc<Vault>,
    names: &[String],
    source: &str,
) -> Result<Box<dyn Secrets>, String> {
    if names.is_empty() {
        return Ok(Box::new(NoSecrets));
    }
    if !granted(vault, names, source)? {
        return Err(format!(
            "the owner has not allowed this check to open {} from the vault",
            names.join(", ")
        ));
    }
    Ok(Box::new(VaultSecrets {
        vault: Arc::clone(vault),
        names: names.to_vec(),
    }))
}

/// Asks the owner for leave on a card, and tells the main session what came of it.
pub(crate) struct Leave {
    pub(crate) vault: Arc<Vault>,
    pub(crate) forms: Arc<Forms>,
    pub(crate) asking: Arc<Asking>,
    pub(crate) outcomes: mpsc::UnboundedSender<Outcome>,
}

impl Leave {
    /// Shows the owner a card asking whether the saved routine `draft` may open `lent`. Once
    /// they allow it, its check is tried with them; once they decline, the routine is paused. The
    /// main session hears what came of it on the decision channel, as the call `tool`.
    pub(crate) fn ask(
        self: &Arc<Self>,
        tool: &str,
        draft: Draft,
        lent: Vec<Lent>,
        web: Arc<dyn Web>,
        routines: Arc<Routines>,
    ) {
        let leave = Arc::clone(self);
        let tool = tool.to_owned();
        let id = self.asking.next_id();
        tokio::spawn(async move {
            let form = Form::Grant {
                routine: draft.meta.name.clone(),
                secrets: lent,
            };
            let (closed, said) = match leave.forms.ask(id, &form).await {
                Answer::Filled(_) => leave.allowed(&draft, web.as_ref()).await,
                Answer::Later => {
                    let paused = pause(&routines, &draft).await;
                    (
                        Closed::Later,
                        Told::happened(format!(
                            "The owner did not let the routine \"{}\" open {} from the vault, so \
                             it is paused{paused}.",
                            draft.meta.name,
                            draft.meta.vault_names.join(", ")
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
        let (names, source) = (draft.meta.vault_names.clone(), draft.source.clone());
        let kept = tokio::task::spawn_blocking(move || allow(&vault, &names, &source))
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
        let allowed = format!(
            "The owner let the routine \"{}\" open {} from the vault.",
            draft.meta.name,
            draft.meta.vault_names.join(", ")
        );
        let tried = match secrets_for(&self.vault, &draft.meta.vault_names, &draft.source) {
            Ok(secrets) => routines::try_check(&draft.source, web, secrets.as_ref()).await,
            Err(error) => Err(error),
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
