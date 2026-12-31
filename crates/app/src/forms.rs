//! Cards that ask the owner to type something dotori keeps: a secret that routine checks send by
//! name to the hosts the card names, or a connector and what it signs in with. What the owner
//! types goes from the window to the vault and never to the model, which hears only what came of
//! the card, on the decision channel.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::Filled;
use dotori_connectors::peer::hub::Heard;
use dotori_core::lock::locked;
use dotori_core::tool::Told;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolSpec;
use dotori_link::form;
use dotori_link::form::Came;
use dotori_link::form::Closed;
use dotori_link::form::Form;
use dotori_mcp::oauth::Credential;
use dotori_secret::Secret;
use serde_json::Value;
use serde_json::json;
use tokio::sync::oneshot;

use crate::confirm::Asking;
use crate::connector_add;
use crate::connector_add::Draft;
use crate::connector_add::Refused;
use crate::desktop::Hand;
use crate::main_session::Linked;
use crate::secrets;
use crate::secrets::Terms;
use crate::settings::Ask;
use crate::settings::RelaySettings;
use crate::vault::Vault;
use crate::words::connectors::PRESETS;
use crate::words::connectors::SignIn;

pub(crate) const ALREADY_SHOWN_TO_THE_OWNER: &str =
    "The card already says this to the owner, so do not say it again.";

/// The tool that shows the owner a form card.
pub(crate) const ADD: &str = "ask_owner_to_add";
const SECRET: &str = "secret";
const CONNECTOR: &str = "connector";
const FILL: &str = "form_fill";

type Typed = Option<BTreeMap<String, Secret<String>>>;

/// The form cards that wait for the owner.
pub(crate) struct Forms {
    app: Arc<AppChannel>,
    vault: Arc<Vault>,
    settings: PathBuf,
    waiting: Mutex<HashMap<u64, oneshot::Sender<Typed>>>,
    shown: Mutex<HashSet<u64>>,
    open: Mutex<Vec<(Option<String>, Asked)>>,
    hand: OnceLock<Hand>,
}

impl Forms {
    pub(crate) fn new(app: Arc<AppChannel>, vault: Arc<Vault>, settings: PathBuf) -> Self {
        Self {
            app,
            vault,
            settings,
            waiting: Mutex::new(HashMap::new()),
            shown: Mutex::new(HashSet::new()),
            open: Mutex::new(Vec::new()),
            hand: OnceLock::new(),
        }
    }

    /// Shows each form card from now on only once no act holds `hand`.
    pub(crate) fn show_between_acts(&self, hand: Hand) {
        let _ = self.hand.set(hand);
    }

    pub(crate) fn spec() -> ToolSpec {
        ToolSpec {
            name: ToolName::own(ADD),
            description: String::from(
                "Shows the owner a card in the chat window to add something to dotori that only \
                 they may give, so they never type it in the chat. Call it only when the owner \
                 asked for it, or asked for something that needs it.\n\
                 - `secret`: a secret that routine checks and script connectors send with \
                 `vault(name)`, and with `commands` one that run_shell gives commands too, such as \
                 for a server, a database or a program on the PC. It is a token or password alone, \
                 or with `login` an id and password, which \
                 anything that signs in to an account needs, such as a mailbox. The owner types \
                 it on the card and it goes to the vault: you never see it. Name it as the owner \
                 knows the service, such as `todoist`, and give the hosts it is for, each \
                 one exact name or IP address, also inside the owner's network, such as \
                 `imap.gmail.com`; with `commands` it may have none. An id and password \
                 for one host are kept as a linked site, which the browser can log in to as well; \
                 for several, such as a mailbox's IMAP and SMTP hosts, under `name`. A \
                 secret of the same name is replaced, and the card shows the owner the hosts it \
                 went to.\n\
                 - `connector`: an external MCP server, by its Streamable HTTP `address`, under a \
                 `name` of lowercase letters, digits, `_` and `-` that prefixes its tools. Set \
                 `token` when the server takes a token the owner makes on its site; otherwise the \
                 owner signs in to it in the browser when it asks for that. For a custom HTTP API \
                 or implicit-TLS protocol (such as IMAP) without an external MCP server, use \
                 `save_connector` instead. To delete any connector, use `remove_connector`.",
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "what": { "enum": [SECRET, CONNECTOR] },
                    "name": { "type": "string", "maxLength": 40 },
                    "hosts": { "type": "array", "items": { "type": "string" }, "maxItems": 8, "description": "A secret's hosts." },
                    "login": { "type": "boolean", "description": "A secret that is an account's id and password, in place of a token." },
                    "commands": { "type": "boolean", "description": "A secret for commands too." },
                    "address": { "type": "string", "description": "A connector's server." },
                    "token": { "type": "boolean", "description": "A connector that takes a token." }
                },
                "required": ["what", "name"],
                "additionalProperties": false
            })
            .to_string(),
        }
    }

    /// Whether the conversation `topic` may show a card for `asked`: not while the same card
    /// still waits there, as a card waits for as long as the owner needs.
    pub(crate) fn opens(&self, topic: &Option<String>, asked: &Asked) -> bool {
        let mut open = locked(&self.open);
        let new = !open.iter().any(|(at, one)| at == topic && one == asked);
        if new {
            open.push((topic.clone(), asked.clone()));
        }
        new
    }

    /// Lets the same card as `asked` be shown in `topic` again.
    pub(crate) fn ended(&self, topic: &Option<String>, asked: &Asked) {
        locked(&self.open).retain(|(at, one)| at != topic || one != asked);
    }

    /// Whether a form card still waits for the owner.
    pub(crate) fn waits(&self) -> bool {
        !locked(&self.waiting).is_empty()
    }

    /// Stops waiting for every form card, as the main session ends here. The windows go on showing
    /// them, for the next main session to take up.
    pub(crate) fn let_go(&self) {
        locked(&self.waiting).clear();
        locked(&self.shown).clear();
    }

    /// Takes what the owner typed on the card `id`. A card answered already is passed over, and
    /// one that waits no more, as one from before dotori kept its cards, closes as lapsed.
    pub(crate) fn fill(&self, (id, typed): Filled) {
        let waiting = locked(&self.waiting).remove(&id);
        if let Some(waiting) = waiting {
            let _ = waiting.send(typed);
            return;
        }
        if !self.knows(id)
            && let Some((topic, form)) = self.app.waiting_form(id)
        {
            let said = crate::asked::form_came(&form, &Closed::Lapsed);
            self.app
                .form_closed(topic.as_deref(), id, Closed::Lapsed, said);
        }
    }

    /// Whether the main session here has shown the card `id`.
    pub(crate) fn knows(&self, id: u64) -> bool {
        locked(&self.shown).contains(&id)
    }

    /// Shows the card the model asked for as the card `id`, and says what came of it once the
    /// owner answered it. It gives nothing when the main session ended here first.
    pub(crate) async fn run(&self, id: u64, asked: Asked) -> Result<Option<String>, String> {
        let vault = Arc::clone(&self.vault);
        match asked {
            Asked::Secret(mut asked) => {
                let looked = Arc::clone(&vault);
                let shown = asked.clone();
                let (name, by_name, replaces) =
                    tokio::task::spawn_blocking(move || shown.looked_up(&looked))
                        .await
                        .map_err(|error| error.to_string())??;
                asked.name = name;
                let form = Form::Secret {
                    name: asked.name.clone(),
                    hosts: asked.hosts.clone(),
                    login: asked.login,
                    commands: asked.commands,
                    replaces,
                };
                self.settle(id, form, move |values| {
                    asked.keep(&vault, &values, by_name)?;
                    Ok(asked.kept(by_name))
                })
                .await
            }
            Asked::Connector(asked) => {
                let settings = self.settings.clone();
                let name = asked.name.clone();
                let taken =
                    tokio::task::spawn_blocking(move || connector_add::taken(&settings, &name))
                        .await
                        .map_err(|error| error.to_string())??;
                if taken {
                    return Err(format!(
                        "a connector named `{}` is already added; pick another name",
                        asked.name
                    ));
                }
                let form = Form::Connector {
                    name: asked.name.clone(),
                    address: asked.address.clone(),
                    token: asked.token,
                };
                let settings = self.settings.clone();
                self.settle(id, form, move |values| {
                    asked.keep(&settings, &vault, &values)?;
                    Ok(asked.kept())
                })
                .await
            }
        }
    }

    async fn settle(
        &self,
        id: u64,
        form: Form,
        keep: impl FnOnce(BTreeMap<String, Secret<String>>) -> Result<Kept, String> + Send + 'static,
    ) -> Result<Option<String>, String> {
        let (closed, said) = match self.ask(id, &form).await {
            Answer::Filled(values) => {
                let kept = tokio::task::spawn_blocking(move || keep(values))
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|kept| kept);
                match kept {
                    Ok(Kept { happened, then }) => (
                        Closed::Kept,
                        Told::happened(happened).next(match then {
                            Some(then) => format!("{ALREADY_SHOWN_TO_THE_OWNER} {then}"),
                            None => String::from(ALREADY_SHOWN_TO_THE_OWNER),
                        }),
                    ),
                    Err(why) => (
                        Closed::Failed { why: why.clone() },
                        Told::happened(format!(
                            "dotori could not keep what the owner gave, so nothing was kept: {why}"
                        )),
                    ),
                }
            }
            Answer::Later => (
                Closed::Later,
                Told::happened("The owner put the card off, so nothing was kept.")
                    .next(ALREADY_SHOWN_TO_THE_OWNER),
            ),
            Answer::LetGo => return Ok(None),
        };
        Ok(Some(self.close(id, form, closed, &said)))
    }

    /// Shows `form` as the card `id` and waits for the owner's answer.
    pub(crate) async fn ask(&self, id: u64, form: &Form) -> Answer {
        let (typed, answer) = oneshot::channel();
        locked(&self.waiting).insert(id, typed);
        locked(&self.shown).insert(id);
        let still = match self.hand.get() {
            Some(hand) => Some(hand.lock().await),
            None => None,
        };
        let topic = dotori_core::tool::topic();
        if self.app.waiting_form(id).is_none() {
            self.app.form(
                topic.as_deref(),
                id,
                form.clone(),
                crate::asked::form_face(form),
            );
        }
        drop(still);
        let typed = answer.await;
        locked(&self.waiting).remove(&id);
        match typed {
            Ok(Some(values)) => Answer::Filled(values),
            Ok(None) => Answer::Later,
            Err(_) => Answer::LetGo,
        }
    }

    /// Closes the card `id` in the windows, and gives `said` for the model headed by what came
    /// of the card.
    pub(crate) fn close(&self, id: u64, form: Form, closed: Closed, said: &Told) -> String {
        let topic = dotori_core::tool::topic();
        self.app.form_closed(
            topic.as_deref(),
            id,
            closed.clone(),
            crate::asked::form_came(&form, &closed),
        );
        Came { id, form, closed }.told(&said.text())
    }
}

/// What the owner did with a form card.
pub(crate) enum Answer {
    /// Sent it, with what they typed in each field.
    Filled(BTreeMap<String, Secret<String>>),
    /// Put it off or declined it.
    Later,
    /// Had not answered when the main session ended here.
    LetGo,
}

/// Takes what the owner typed on a form card. The PC that runs the main session holds the card,
/// so another PC passes on what was typed in its own windows over the encrypted link, but never
/// what was passed on to it already.
pub(crate) async fn filled(
    asking: &Asking,
    forms: &Forms,
    linked: Option<&Linked>,
    filled: Filled,
    passed_on: bool,
) {
    match linked {
        Some(linked) if !linked.runs_main() => {
            if !passed_on && let Some(main) = linked.main_pc() {
                let (id, values) = filled;
                linked
                    .hub
                    .send(&main, json!({ "kind": FILL, "id": id, "values": values }));
            }
        }
        _ => {
            asking.comes(filled.0).await;
            forms.fill(filled);
        }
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

/// A form card as the model asked for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Secret(SecretAsked),
    Connector(ConnectorAsked),
}

impl Asked {
    /// Reads what the model asked for, refusing a card dotori would not show.
    pub(crate) fn parse(input: &str) -> Result<Self, String> {
        let input: Value = serde_json::from_str(input)
            .map_err(|error| format!("the input is not JSON: {error}"))?;
        match input.get("what").and_then(Value::as_str) {
            Some(SECRET) => SecretAsked::parse(&input).map(Self::Secret),
            Some(CONNECTOR) => ConnectorAsked::parse(&input).map(Self::Connector),
            _ => Err(String::from("`what` is `secret` or `connector`")),
        }
    }
}

/// A secret card as the model asked for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SecretAsked {
    name: String,
    hosts: Vec<String>,
    login: bool,
    commands: bool,
}

impl SecretAsked {
    fn parse(input: &Value) -> Result<Self, String> {
        let name = secrets::name_of(
            input
                .get("name")
                .and_then(Value::as_str)
                .ok_or("`name` is required")?,
        )?;
        let set = |key: &str| input.get(key).and_then(Value::as_bool) == Some(true);
        let (login, commands) = (set("login"), set("commands"));
        let given: Vec<String> = match input.get("hosts") {
            Some(hosts) => hosts
                .as_array()
                .ok_or("`hosts` is a list of hosts")?
                .as_slice(),
            None => &[],
        }
        .iter()
        .map(|host| host.as_str().map(str::to_owned).ok_or("each host is text"))
        .collect::<Result<_, _>>()?;
        let hosts = secrets::hosts_of(&given, commands)?;
        Ok(Self {
            name,
            hosts,
            login,
            commands,
        })
    }

    fn looked_up(&self, vault: &Vault) -> Result<(String, bool, Option<Vec<String>>), String> {
        let replaced = secrets::replaced(vault, &self.name)?;
        let by_name = !self.login
            || self.commands
            || self.hosts.len() > 1
            || replaced
                .as_ref()
                .is_some_and(|hosts| hosts.contains(&self.hosts[0]));
        if !by_name {
            let origin = format!("https://{}", self.hosts[0]);
            let name = crate::accounts::label_of(vault, &origin)?;
            return Ok((name.unwrap_or_else(|| self.name.clone()), false, None));
        }
        Ok((self.name.clone(), true, replaced))
    }

    fn keep(
        &self,
        vault: &Arc<Vault>,
        typed: &BTreeMap<String, Secret<String>>,
        by_name: bool,
    ) -> Result<(), String> {
        let value = |key: &str| {
            typed
                .get(key)
                .map(|value| value.expose().as_str())
                .unwrap_or_default()
        };
        let terms = Terms {
            hosts: &self.hosts,
            id: None,
            commands: self.commands,
        };
        if self.login && by_name {
            secrets::keep_pair(
                vault,
                &self.name,
                value(form::ID),
                value(form::PASSWORD),
                terms,
            )
        } else if self.login {
            secrets::keep_login(
                vault,
                &self.name,
                &self.hosts[0],
                value(form::ID),
                value(form::PASSWORD),
            )
        } else {
            secrets::keep(vault, &self.name, value(form::VALUE), terms)
        }
    }

    fn kept(&self, by_name: bool) -> Kept {
        let (name, hosts) = (&self.name, self.hosts.join(", "));
        if self.commands {
            Kept {
                happened: format!(
                    "The owner gave {} for {name}, and the vault keeps {name} for commands{}.",
                    if self.login {
                        "an id and password"
                    } else {
                        "a secret"
                    },
                    if hosts.is_empty() {
                        String::new()
                    } else {
                        format!(" that connect to {hosts}")
                    }
                ),
                then: Some(format!(
                    "Name it in the `vault` of run_shell. list_vault shows {name}'s id."
                )),
            }
        } else if self.login && by_name {
            Kept {
                happened: format!(
                    "The owner gave an id and password for {name}, and the vault keeps them to \
                     send the password only to {hosts}."
                ),
                then: Some(opens_as(name)),
            }
        } else if self.login {
            Kept {
                happened: format!(
                    "The owner gave an id and password for {name} ({hosts}), and the vault \
                     keeps them as a linked site."
                ),
                then: Some(opens_as(&hosts)),
            }
        } else {
            Kept {
                happened: format!(
                    "The owner gave the secret {name}, and the vault keeps it to send only to \
                     {hosts}."
                ),
                then: None,
            }
        }
    }
}

fn opens_as(name: &str) -> String {
    format!(
        "A routine's check or a script connector opens it as vault('{name}'), with the account's \
         id in `.id`."
    )
}

/// A connector card as the model asked for it. A server dotori offers in the settings signs in
/// as the settings say, and any other has every call that changes things read by the judge
/// until the owner changes it in the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ConnectorAsked {
    name: String,
    address: String,
    token: bool,
    ask: Ask,
}

impl ConnectorAsked {
    fn parse(input: &Value) -> Result<Self, String> {
        let text = |key: &str| {
            input
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .ok_or_else(|| format!("`{key}` is required"))
        };
        let name = text("name")?;
        if !connector_add::name_fits(name) {
            return Err(String::from(
                "`name` is at most 32 lowercase letters, digits, `_` and `-`",
            ));
        }
        let address = text("address")?;
        if !connector_add::card_address_fits(address) {
            return Err(String::from(
                "`address` is an https:// address, or http:// only on this PC (localhost)",
            ));
        }
        let (token, ask) = match PRESETS.iter().find(|preset| preset.address == address) {
            Some(preset) => (
                matches!(preset.sign_in, SignIn::Token { .. }),
                if preset.asks { Ask::Auto } else { Ask::Never },
            ),
            None => (
                input.get("token").and_then(Value::as_bool) == Some(true),
                Ask::Auto,
            ),
        };
        Ok(Self {
            name: name.to_owned(),
            address: address.to_owned(),
            token,
            ask,
        })
    }

    fn keep(
        &self,
        settings: &std::path::Path,
        vault: &Vault,
        typed: &BTreeMap<String, Secret<String>>,
    ) -> Result<(), String> {
        let token = typed
            .get(form::VALUE)
            .filter(|token| !token.expose().trim().is_empty())
            .cloned();
        if self.token && token.is_none() {
            return Err(String::from("no token was typed"));
        }
        let login = typed
            .get(form::SIGNED_IN)
            .map(|text| Credential::read(text.expose()).ok_or("the sign-in could not be read"))
            .transpose()?;
        let draft = Draft {
            server: RelaySettings {
                name: self.name.clone(),
                url: Some(self.address.clone()),
                ask: self.ask,
                ..RelaySettings::default()
            },
            token: if self.token { token } else { None },
            client_secret: None,
        };
        connector_add::keep(settings, vault, draft, login)
            .map(drop)
            .map_err(|refused| match refused {
                Refused::Taken | Refused::Gone => {
                    format!("a connector named `{}` was added meanwhile", self.name)
                }
                Refused::Vault(why) | Refused::Settings(why) => why,
            })
    }

    fn kept(&self) -> Kept {
        Kept {
            happened: format!(
                "The owner added the connector {name} ({address}). Its tools come in a moment.",
                name = self.name,
                address = self.address,
            ),
            then: None,
        }
    }
}

struct Kept {
    happened: String,
    then: Option<String>,
}

#[cfg(test)]
#[path = "forms.test.rs"]
mod tests;
