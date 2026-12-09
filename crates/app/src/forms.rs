//! Cards that ask the owner to type something dotori keeps, such as a secret that routine checks
//! send by name to the hosts the card names. What the owner types goes from the window to the
//! vault and never to the model, which hears only what came of the card, on the decision
//! channel.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::Filled;
use dotori_connectors::channel::form;
use dotori_connectors::channel::form::Came;
use dotori_connectors::channel::form::Closed;
use dotori_connectors::channel::form::Form;
use dotori_connectors::peer::hub::Heard;
use dotori_core::tool::ToolSpec;
use dotori_secret::Secret;
use serde_json::Value;
use serde_json::json;
use tokio::sync::oneshot;
use tokio::time;

use crate::main_session::Linked;
use crate::secrets;
use crate::vault::Vault;

pub(crate) const ALREADY_SHOWN_TO_THE_OWNER: &str =
    "The card already says so to the owner: do not say it again.";

/// The tool that shows the owner a form card.
pub(crate) const ADD: &str = "ask_owner_to_add";
const WAIT: Duration = Duration::from_secs(10 * 60);
const SECRET: &str = "secret";
const FILL: &str = "form_fill";

type Typed = Option<BTreeMap<String, Secret<String>>>;

/// The form cards that wait for the owner.
pub(crate) struct Forms {
    app: Arc<AppChannel>,
    vault: Arc<Vault>,
    waiting: Mutex<HashMap<u64, oneshot::Sender<Typed>>>,
}

impl Forms {
    pub(crate) fn new(app: Arc<AppChannel>, vault: Arc<Vault>) -> Self {
        Self {
            app,
            vault,
            waiting: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn spec() -> ToolSpec {
        ToolSpec {
            name: String::from(ADD),
            description: String::from(
                "Shows the owner a card in the chat window to give dotori a secret that routine \
                 checks send with `vault(name)`: an API token, or an id and password with `login`. \
                 The owner types it on the card and it goes to the vault: you never see it. Name \
                 it as the owner knows the service, such as `todoist`, and give the hosts it may \
                 be sent to, each one exact name such as `api.todoist.com`. An id and password \
                 go to the one host of the site, and the browser can log in with them too. A \
                 secret of the same name is replaced, and the card shows the owner the hosts it \
                 went to. Call it only right after the owner asked to give one, or asked for a \
                 routine that needs one.",
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "what": { "enum": [SECRET] },
                    "name": { "type": "string", "maxLength": 40 },
                    "hosts": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 8 },
                    "login": { "type": "boolean", "description": "An id and password, in place of a token." }
                },
                "required": ["what", "name", "hosts"],
                "additionalProperties": false
            })
            .to_string(),
        }
    }

    /// Takes what the owner typed on the card `id`. A card that no longer waits is passed over.
    pub(crate) fn fill(&self, (id, typed): Filled) {
        let waiting = self
            .waiting
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&id);
        if let Some(waiting) = waiting {
            let _ = waiting.send(typed);
        }
    }

    /// Shows the card the model asked for as the card `id`, and says what came of it once the
    /// owner answered or it waited too long.
    pub(crate) async fn run(&self, id: u64, asked: Asked) -> Result<String, String> {
        let vault = Arc::clone(&self.vault);
        let (name, login) = (asked.name.clone(), asked.login);
        let replaces = tokio::task::spawn_blocking(move || secrets::replaced(&vault, &name, login))
            .await
            .map_err(|error| error.to_string())??;
        let form = Form::Secret {
            name: asked.name.clone(),
            hosts: asked.hosts.clone(),
            login: asked.login,
            replaces,
        };
        let (closed, said) = match self.ask(id, &form).await {
            Answer::Filled(values) => {
                let vault = Arc::clone(&self.vault);
                let kept_as = asked.clone();
                let kept = tokio::task::spawn_blocking(move || kept_as.keep(&vault, &values))
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|kept| kept);
                match kept {
                    Ok(()) => (
                        Closed::Kept,
                        format!("{} {ALREADY_SHOWN_TO_THE_OWNER}", asked.kept()),
                    ),
                    Err(why) => (
                        Closed::Failed { why: why.clone() },
                        format!(
                            "dotori could not keep what the owner typed, so nothing was kept: {why}"
                        ),
                    ),
                }
            }
            Answer::Later => (
                Closed::Later,
                format!(
                    "The owner put the card off, so nothing was kept. {ALREADY_SHOWN_TO_THE_OWNER}"
                ),
            ),
            Answer::Lapsed => (
                Closed::Lapsed,
                String::from(
                    "The owner did not answer the card in time, so it closed and nothing was kept.",
                ),
            ),
        };
        Ok(self.close(id, form, closed, &said))
    }

    /// Shows `form` as the card `id` and waits for the owner's answer.
    pub(crate) async fn ask(&self, id: u64, form: &Form) -> Answer {
        let (typed, answer) = oneshot::channel();
        self.waiting
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id, typed);
        self.app.form(id, form.clone());
        let typed = time::timeout(WAIT, answer).await;
        self.waiting
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&id);
        match typed {
            Ok(Ok(Some(values))) => Answer::Filled(values),
            Ok(Ok(None)) => Answer::Later,
            Ok(Err(_)) | Err(_) => Answer::Lapsed,
        }
    }

    /// Closes the card `id` in the windows, and gives `said` for the model headed by what came
    /// of the card.
    pub(crate) fn close(&self, id: u64, form: Form, closed: Closed, said: &str) -> String {
        self.app.form_closed(id, closed.clone());
        Came { id, form, closed }.told(said)
    }
}

/// What the owner did with a form card.
pub(crate) enum Answer {
    /// Sent it, with what they typed in each field.
    Filled(BTreeMap<String, Secret<String>>),
    /// Put it off or declined it.
    Later,
    /// Left it until it closed.
    Lapsed,
}

/// Takes what the owner typed on a form card in a window here. The PC that runs the main session
/// holds the card, so another PC passes it on there over the encrypted link.
pub(crate) fn filled(forms: &Forms, linked: Option<&Linked>, filled: Filled) {
    match linked {
        Some(linked) if !linked.runs_main() => {
            if let Some(main) = linked.main_pc() {
                let (id, values) = filled;
                linked
                    .hub
                    .send(&main, json!({ "kind": FILL, "id": id, "values": values }));
            }
        }
        _ => forms.fill(filled),
    }
}

/// What the owner typed on a form card in another PC's window, if `heard` passes it on.
pub(crate) fn heard(heard: &Heard) -> Option<Filled> {
    if heard.message.get("kind").and_then(Value::as_str) != Some(FILL) {
        return None;
    }
    Some((
        heard.message.get("id").and_then(Value::as_u64)?,
        serde_json::from_value(heard.message.get("values")?.clone()).ok()?,
    ))
}

/// A secret card as the model asked for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    name: String,
    hosts: Vec<String>,
    login: bool,
}

impl Asked {
    /// Reads what the model asked for, refusing a card dotori would not show.
    pub(crate) fn parse(input: &str) -> Result<Self, String> {
        let input: Value = serde_json::from_str(input)
            .map_err(|error| format!("the input is not JSON: {error}"))?;
        if input.get("what").and_then(Value::as_str) != Some(SECRET) {
            return Err(String::from("`what` is `secret`"));
        }
        let name = secrets::name_of(
            input
                .get("name")
                .and_then(Value::as_str)
                .ok_or("`name` is required")?,
        )?;
        let given: Vec<String> = input
            .get("hosts")
            .and_then(Value::as_array)
            .ok_or("`hosts` is a list of hosts")?
            .iter()
            .map(|host| host.as_str().map(str::to_owned).ok_or("each host is text"))
            .collect::<Result<_, _>>()?;
        let hosts = secrets::hosts_of(&given)?;
        let login = input.get("login").and_then(Value::as_bool) == Some(true);
        if login && hosts.len() != 1 {
            return Err(String::from(
                "an id and password go to one site, so give its one host",
            ));
        }
        Ok(Self { name, hosts, login })
    }

    fn keep(
        &self,
        vault: &Arc<Vault>,
        typed: &BTreeMap<String, Secret<String>>,
    ) -> Result<(), String> {
        let value = |key: &str| {
            typed
                .get(key)
                .map(|value| value.expose().as_str())
                .unwrap_or_default()
        };
        if self.login {
            secrets::keep_login(
                vault,
                &self.name,
                &self.hosts[0],
                value(form::ID),
                value(form::PASSWORD),
            )
        } else {
            secrets::keep(vault, &self.name, value(form::VALUE), &self.hosts)
        }
    }

    fn kept(&self) -> String {
        let hosts = self.hosts.join(", ");
        if self.login {
            format!(
                "The owner gave an id and password for {name} ({hosts}); the vault keeps them as a \
                 linked site. Routine checks open them with `vault('{name}')`, and the browser \
                 logs in with them through fill_login.",
                name = self.name
            )
        } else {
            format!(
                "The owner gave the secret `{name}`; the vault keeps it, sent only to {hosts}. \
                 Routine checks open it with `vault('{name}')`.",
                name = self.name
            )
        }
    }
}

#[cfg(test)]
#[path = "forms.test.rs"]
mod tests;
