use std::sync::Arc;
use std::time::SystemTime;

use dotori_core::BoxFuture;
use dotori_core::tool::Told;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_link::form::Lent;
use dotori_mcp::routine::NoSecrets;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;

use crate::check_tools::Mode;
use crate::confirm::APP_WIDE;
use crate::confirm::By;
use crate::grants;
use crate::grants::Uses;
use crate::routines;
use crate::routines::Draft;

use super::MainTools;
use super::ms;

pub(super) fn routine_specs() -> [ToolSpec; 3] {
    let schedule = json!({
        "type": "object",
        "description": "When it runs, in the owner's time zone. Once: {\"date\": \"2026-12-24\", \"at\": \"14:00\"}. On days: {\"at\": [\"08:00\", \"20:00\"]} with one of `days` ([\"mon\", \"fri\"], every day when left out), `month_days` ([1, 15, -1], -1 is the last day) or `month_weekday` ({\"nth\": -1, \"day\": \"fri\"}, nth 1 to 5 or -1 for the last), and `every_weeks` (2 for every other week). Repeating: {\"every_minutes\": 5, \"between\": [\"09:00\", \"15:30\"], \"days\": [\"mon\", \"tue\", \"wed\", \"thu\", \"fri\"]}. Any of them but once can have `from` and `until` dates.",
        "properties": {
            "date": { "type": "string" },
            "at": { "type": ["string", "array"], "items": { "type": "string" } },
            "days": { "type": "array", "items": { "enum": ["mon", "tue", "wed", "thu", "fri", "sat", "sun"] } },
            "month_days": { "type": "array", "items": { "type": "integer" } },
            "month_weekday": { "type": "object", "properties": { "nth": { "type": "integer" }, "day": { "type": "string" } } },
            "every_weeks": { "type": "integer", "minimum": 1, "maximum": 4 },
            "every_minutes": { "type": "integer", "minimum": 1, "maximum": 720 },
            "between": { "type": "array", "items": { "type": "string" } },
            "from": { "type": "string" },
            "until": { "type": "string" }
        }
    });
    let deliver = json!({
        "enum": ["chat", "telegram", "discord", "slack"],
        "description": "Where the result also goes, as a direct message to the owner. The chat window always shows it. Leave it out for the chat window only."
    });
    let check = json!({
        "type": "string",
        "description": "JavaScript with `async function check({ fetch, state, now, vault, tools })`, run before the routine to see whether you are needed. Return a value, such as the price that crossed a line, to run the routine with it; return nothing to skip this time without waking you. `fetch(url, { method, headers, body })` reaches public addresses and gives `{ status, ok, headers, text(), json(), secret(path) }`; an object `body` is sent as JSON. `state.get(key)` and `state.set(key, value)` keep values from one run to the next, such as whether it already told the owner. `now` is a Date. `vault(name)` opens a secret `secrets` lists: `.secret()` gives a placeholder text that dotori swaps for the value only in a fetch over https to the secret's hosts, so put it in a header or body as it is, as in `headers: { Authorization: 'Bearer ' + vault('todoist').secret() }`. A linked site's login opens by its host, as `vault('www.example.com')`, and also has `.id`; `vault(host, id)` picks one of several. `vault.base64(text)` encodes text with placeholders, as for Basic auth. `res.secret('access_token')` takes a token from a JSON answer as a placeholder for that host, before `text()` or `json()`. Cookies a server sets go back to it on their own. `tools.<name>(input)` calls a tool `tools` lists, by the name and with the input you would give it, and gives `{ text, files, json() }`, or throws the tool's error; a call that would wait for the owner's OK fails, and a placeholder from the vault is refused in its input. `tools.fill_login({ id, password, submit })` logs in in the check's own browser tab, after `tools.read_page({ url })`, and never asks the owner: it fills only when one trusted account the vault keeps for that page fits (with several trusted, name one with `account`), or one kept id on a page that asks for the id alone, and otherwise throws, so use it only for a site the owner already let you log in to without asking. A check that lists tools may run 5 minutes and call 30 times. The trial run before saving runs only tools that read, and stops, passing, before the first that changes things. Use it for anything a script can decide alone, so you are not woken for nothing."
    });
    let secrets = json!({
        "type": "array",
        "items": { "type": "string" },
        "maxItems": 8,
        "description": "The names in the vault the check opens with `vault(name)`, as list_vault lists them."
    });
    let hosts = json!({
        "type": "array",
        "items": { "type": "string" },
        "maxItems": 8,
        "description": "Only with `tools`: the host names, such as api.example.com, the check's `fetch`, fetch_url and read_page may reach. A check that lists tools reaches nowhere else."
    });
    let tools = json!({
        "type": "array",
        "items": { "type": "string" },
        "maxItems": 12,
        "description": "The names of the tools the check calls as `tools.<name>(input)`, such as read_desktop or a connector's read tool. Only tools that need nobody's OK are allowed: not the ones that reach the owner in the browser, change files or run commands, or that the owner set to ask. The one exception is fill_login, which in a check never asks the owner. A check that lists tools reaches only the `hosts` it lists, with `fetch`, fetch_url or read_page, and one that lists a tool that reads this PC, such as read_file or read_desktop, cannot run run_in_browser, whose code reaches any host."
    });
    let description = json!({
        "type": "string",
        "maxLength": 200,
        "description": routines::ABOUT_DESCRIPTION
    });
    let watch = json!({
        "type": "object",
        "description": "For something the owner waits for once, such as \"답장 오면 알려 줘\" or a parcel's arrival: one read dotori repeats without you until it happens. dotori then sends you what happened, with the owner's words, and the routine ends by itself. Read the place first, so you know the call shows what matters, and give that same call here. It goes with no `check` and no `task`.",
        "properties": {
            "tool": { "type": "string", "description": "A tool that only reads and needs nobody's OK: fetch_url or read_page with a `url`, or a connector's read tool." },
            "input": { "type": "object", "description": "The input of that tool, as you gave it, such as the address of the mail thread." },
            "waits_for": { "type": "string", "maxLength": 300, "description": "What has to show there for the wait to be over, plain enough for someone who sees only that place, such as \"a new mail from Kim Jiwon in this thread\"." }
        },
        "required": ["tool", "input", "waits_for"]
    });
    let topic = json!({
        "type": "string",
        "maxLength": 40,
        "description": "Optional conversation channel id (from `list_topics`) where this routine runs and posts its messages. Leave out (or empty string on edit) for the default conversation."
    });
    [
        ToolSpec {
            name: ToolName::own(routines::ADD),
            description: String::from(
                "Sets up a routine when the owner asks for something to happen regularly, at a \
                 set time, or when something changes, such as a price going below a line. When \
                 it runs, `task` comes to you as a message on the `routine` channel, in a thread \
                 named after the routine, with what the check returned if it has one: do the \
                 task then and say the result in that thread. The message starts with \
                 `<routine_delivery>`, which names where that answer also goes. A routine \
                 that watches for a change has a `check`, which runs every few minutes without \
                 you. A routine without a check runs at most every 30 minutes. A routine \
                 whose check opens the vault or calls tools is shown to the owner on a card \
                 first and saved only when they allow it; any other is saved at once. To \
                 wait for one thing and tell the owner once, give `watch` instead of \
                 `check` and `task`: it needs no card, and you may add it after you read \
                 the place. Its `schedule` may be left out: every 30 minutes in the day, \
                 for 14 days. Include the night only when the owner wants it.",
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "maxLength": 60, "description": "A short name, such as \"아침 브리핑\"." },
                    "schedule": schedule,
                    "task": { "type": "string", "maxLength": 1000, "description": "What to do when it runs, in the owner's words." },
                    "deliver_to": deliver,
                    "topic": topic,
                    "description": description,
                    "check": check,
                    "secrets": secrets,
                    "tools": tools,
                    "hosts": hosts,
                    "watch": watch
                },
                "required": ["name", "description"]
            })
            .to_string(),
        },
        ToolSpec {
            name: ToolName::own(routines::EDIT),
            description: String::from(
                "Changes a routine when the owner asks: give its `name` now and only the fields \
                 that change. `new_name` renames it, `enabled` false pauses it and true starts \
                 it again, `check` replaces its check, and an empty `check` removes it. When \
                 a change alters what the routine does, give a `description` that says it. A \
                 change that makes the check open the vault or call tools it was not allowed \
                 before is shown to the owner on a card first; any other is saved at once.",
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "new_name": { "type": "string", "maxLength": 60 },
                    "schedule": schedule,
                    "task": { "type": "string", "maxLength": 1000 },
                    "deliver_to": deliver,
                    "topic": topic,
                    "enabled": { "type": "boolean" },
                    "description": description,
                    "check": check,
                    "secrets": secrets,
                    "tools": tools,
                    "hosts": hosts
                },
                "required": ["name"]
            })
            .to_string(),
        },
        ToolSpec {
            name: ToolName::own(routines::REMOVE),
            description: String::from("Removes a routine by its name, when the owner asks."),
            input_schema: json!({
                "type": "object",
                "properties": { "name": { "type": "string" } },
                "required": ["name"]
            })
            .to_string(),
        },
    ]
}

/// The fields of the card that asks the owner to set up or change a routine. It shows the whole
/// routine as it would be saved, never only what changed, and says what it does with its
/// description and what its check may reach, never with the task the model reads or the check's
/// code.
pub(crate) mod shown {
    pub(crate) const NAME: &str = "routine_name";
    pub(crate) const SCHEDULE: &str = "routine_schedule";
    pub(crate) const DESCRIPTION: &str = "routine_description";
    pub(crate) const DELIVER: &str = "routine_deliver";
    pub(crate) const SECRETS: &str = "routine_secrets";
    pub(crate) const TOOLS: &str = "routine_tools";
    pub(crate) const HOSTS: &str = "routine_hosts";
    /// The call as the model made it, which only dotori reads.
    pub(crate) const ASKED: &str = "routine_asked";
    /// The whole file the card would save, which only dotori reads, so an allowed card saves
    /// nothing once the routine became another.
    pub(crate) const SAVED: &str = "routine_saved";
}

fn pauses(input: &Value) -> bool {
    input.get("enabled") == Some(&Value::Bool(false))
        && input
            .as_object()
            .is_some_and(|fields| fields.keys().all(|key| key == "name" || key == "enabled"))
}

fn card(draft: &Draft, lent: &[Lent]) -> Map<String, Value> {
    let meta = &draft.meta;
    let mut fields = Map::new();
    fields.insert(String::from(shown::NAME), json!(meta.name));
    fields.insert(String::from(shown::SCHEDULE), json!(meta.schedule.said()));
    if !meta.description.is_empty() {
        fields.insert(String::from(shown::DESCRIPTION), json!(meta.description));
    }
    if meta.deliver_to != routines::Deliver::Chat {
        fields.insert(String::from(shown::DELIVER), json!(meta.deliver_to.name()));
    }
    if !lent.is_empty() {
        let shown_hosts = if meta.tool_names.is_empty() {
            &[][..]
        } else {
            meta.hosts.as_slice()
        };
        let lines = crate::asked::vault_lines(lent, shown_hosts);
        fields.insert(String::from(shown::SECRETS), json!(lines));
    }
    if !meta.tool_names.is_empty() {
        fields.insert(String::from(shown::TOOLS), json!(meta.tool_names));
        fields.insert(String::from(shown::HOSTS), json!(meta.hosts));
    }
    fields.insert(String::from(shown::SAVED), json!(draft.source));
    fields
}

struct Allowed {
    tools: MainTools,
}

impl Toolbox for Allowed {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let saved = async {
                let mut shown: Map<String, Value> =
                    serde_json::from_str(&call.input).map_err(|error| error.to_string())?;
                shown.remove(APP_WIDE);
                let asked = shown
                    .remove(shown::ASKED)
                    .and_then(|asked| asked.as_str().map(str::to_owned))
                    .ok_or("the allowed routine could not be read")?;
                let input: Value =
                    serde_json::from_str(&asked).map_err(|error| error.to_string())?;
                let (draft, lent) = self.tools.drafted(&call.name, input).await?;
                if card(&draft, &lent) != shown {
                    return Err(Told::happened(
                        "the routine is not what the owner saw on the card any more, so nothing \
                         was saved; ask again",
                    ));
                }
                Ok::<_, Told>(self.tools.save_routine(&call.name, draft).await?)
            };
            saved.await.map(ToolOutput::from).map_err(ToolError::from)
        })
    }
}

impl MainTools {
    /// Sets up or changes a routine as `call` asks. One whose check opens the vault or calls
    /// tools the owner has not yet let that same check use goes on a card and is saved only once
    /// they allow it there. Any other is saved right after the owner spoke. Both come from the
    /// one draft made here.
    pub(super) async fn routine(&self, call: ToolCall) -> Result<ToolOutput, ToolError> {
        let failed = ToolError::new;
        self.turn.owners().map_err(failed)?;
        let input: Value = match serde_json::from_str(&call.input) {
            Ok(Value::Object(mut fields)) => {
                if call.name == routines::ADD && fields.contains_key("watch") {
                    let said = self.turn.said().map_err(failed)?;
                    fields.insert(
                        String::from("task"),
                        Value::from(routines::task_from(&said)),
                    );
                }
                Value::Object(self.routines.dated(fields, ms(SystemTime::now())))
            }
            Ok(other) => other,
            Err(error) => return Err(failed(format!("the input is not JSON: {error}"))),
        };
        let pauses = call.name == routines::EDIT && pauses(&input);
        let asked = input.to_string();
        let (draft, lent) = self.drafted(&call.name, input).await?;
        if pauses {
            self.turn.spoke().map_err(failed)?;
            let routines = Arc::clone(&self.routines);
            let name = draft.meta.name.clone();
            tokio::task::spawn_blocking(move || routines.save(&draft, ms(SystemTime::now())))
                .await
                .map_err(|error| failed(error.to_string()))?
                .map_err(failed)?;
            return Ok(ToolOutput::from(format!("Paused the routine \"{name}\".")));
        }
        if self.granted(&draft).await.map_err(failed)? {
            if call.name != routines::ADD || draft.meta.watch.is_none() {
                self.turn.spoke().map_err(failed)?;
            }
            return self
                .save_routine(&call.name, draft)
                .await
                .map(ToolOutput::from)
                .map_err(failed);
        }
        let leave = self
            .leave
            .clone()
            .ok_or_else(|| failed(String::from("a routine cannot be set up here")))?;
        let mut fields = card(&draft, &lent);
        fields.insert(String::from(shown::ASKED), Value::from(asked));
        let card = ToolCall {
            input: Value::Object(fields).to_string(),
            ..call
        };
        leave
            .asking
            .ask(card, self.allowed_routine(), By::Routines)
            .await
    }

    pub(super) fn allowed_routine(&self) -> Arc<dyn Toolbox> {
        Arc::new(Allowed {
            tools: self.clone(),
        })
    }

    async fn granted(&self, draft: &Draft) -> Result<bool, String> {
        let uses = Uses::of(&draft.meta);
        if uses.is_empty() {
            return Ok(true);
        }
        let Some(leave) = &self.leave else {
            return Ok(false);
        };
        let (vault, source) = (Arc::clone(&leave.vault), draft.source.clone());
        tokio::task::spawn_blocking(move || grants::granted(&vault, &uses, &source))
            .await
            .map_err(|error| error.to_string())?
    }

    async fn drafted(&self, name: &str, input: Value) -> Result<(Draft, Vec<Lent>), Told> {
        let routines = Arc::clone(&self.routines);
        let adding = name == routines::ADD;
        let lists_tools = adding || input.get("tools").is_some();
        let now = ms(SystemTime::now());
        let vault = self.leave.as_ref().map(|leave| Arc::clone(&leave.vault));
        let topics = self.topics.as_ref().map(|tools| Arc::clone(&tools.topics));
        let (draft, lent) = tokio::task::spawn_blocking(move || {
            let draft = if adding {
                routines.draft_add(&input, now)
            } else {
                routines.draft_edit(&input, now)
            }?;
            if let (Some(topics), Some(topic_id)) = (&topics, draft.meta.topic.as_deref())
                && !topics.has_active(topic_id)?
            {
                return Err(Told::from(format!(
                    "no active topic with id `{topic_id}`; call `list_topics` to get a valid topic id"
                )));
            }
            let lent = match (&vault, draft.meta.vault_names.is_empty()) {
                (_, true) => Vec::new(),
                (Some(vault), false) => grants::lent(vault, &draft.meta.vault_names)?,
                (None, false) => {
                    return Err(Told::happened("a routine here cannot open the vault").next("Leave out `secrets`."));
                }
            };
            Ok::<_, Told>((draft, lent))
        })
        .await
        .map_err(|error| error.to_string())??;
        if lists_tools {
            self.listable(&draft.meta.tool_names)?;
        }
        if let Some(connector_tools) = &self.connectors {
            let connectors = Arc::clone(&connector_tools.connectors);
            let settings_path = connector_tools.settings.clone();
            let tool_names = draft.meta.tool_names.clone();
            let routine_hosts = draft.meta.hosts.clone();
            tokio::task::spawn_blocking(move || {
                let settings = crate::settings::Settings::load(&settings_path)?;
                for tool in &tool_names {
                    let Some((server, _)) = tool.split_once("__") else {
                        continue;
                    };
                    if crate::connector_add::taken_by_mcp(&settings.mcp, server) {
                        continue;
                    }
                    if let Some(meta) = connectors.meta_only(server)? {
                        let missing: Vec<&str> = meta
                            .hosts
                            .iter()
                            .map(String::as_str)
                            .filter(|host| {
                                !routine_hosts
                                    .iter()
                                    .any(|allowed| allowed.eq_ignore_ascii_case(host))
                            })
                            .collect();
                        if !missing.is_empty() {
                            return Err(format!(
                                "`{tool}` connects to {}; list those hosts in the routine's `hosts`",
                                missing.join(", ")
                            ));
                        }
                    }
                }
                Ok::<(), String>(())
            })
            .await
            .map_err(|error| error.to_string())??;
        }
        Ok((draft, lent))
    }

    async fn save_routine(&self, tool: &str, draft: Draft) -> Result<String, String> {
        let uses = Uses::of(&draft.meta);
        let vault = self.leave.as_ref().map(|leave| Arc::clone(&leave.vault));
        if !uses.is_empty() {
            let vault = vault
                .clone()
                .ok_or("a routine here cannot be allowed to use the vault or tools")?;
            let (uses, source) = (uses.clone(), draft.source.clone());
            tokio::task::spawn_blocking(move || grants::allow(&vault, &uses, &source))
                .await
                .map_err(|error| error.to_string())??;
        }
        let watched = match &draft.meta.watch {
            Some(watch) if tool == routines::ADD => Some(
                routines::try_watch(watch, self.checks.as_ref())
                    .await
                    .map_err(|error| format!("{error}; nothing was saved"))?,
            ),
            _ => None,
        };
        let tried = match draft.check() {
            Some(source) => {
                let secrets = match &vault {
                    Some(vault) => grants::secrets_for(vault, &uses, &draft.source)?,
                    None => Box::new(NoSecrets),
                };
                let tools =
                    self.checks
                        .tools_for(&draft.meta.tool_names, &draft.meta.hosts, Mode::Try)?;
                Some(
                    routines::try_check(
                        source,
                        &draft.meta,
                        self.web.as_ref(),
                        secrets.as_ref(),
                        tools.as_ref(),
                    )
                    .await,
                )
            }
            None => None,
        };
        let routines = Arc::clone(&self.routines);
        let saved = draft.clone();
        let save = !matches!(tried, Some(Err(_)));
        tokio::task::spawn_blocking(move || {
            if save {
                routines.save(&saved, ms(SystemTime::now()))?;
            }
            if let Some(state) = watched {
                routines.checked(&saved.stem, &Ok(state), ms(SystemTime::now()))?;
            }
            if let Some(vault) = vault {
                grants::keep_only(&vault, &grants::in_use(&routines)?)?;
            }
            Ok::<(), String>(())
        })
        .await
        .map_err(|error| error.to_string())??;
        let tried = match tried {
            Some(Err(error)) => return Err(format!("{error}; nothing was saved")),
            Some(Ok(tried)) => format!("\n{tried}"),
            None => String::new(),
        };
        let done = if tool == routines::ADD {
            "Set up"
        } else {
            "Changed"
        };
        Ok(format!(
            "{done} the routine \"{}\": {}.{tried}",
            draft.meta.name,
            draft.meta.schedule.said()
        ))
    }
}
