//! What the running parts are built from the settings: the model, the embedding API, the relayed
//! servers, the channels, and the secrets they read.

use std::path::PathBuf;
use std::sync::Arc;

use dotori_connectors::channel::card::Cards;
use dotori_connectors::channel::discord::DiscordChannel;
use dotori_connectors::channel::discord::DiscordConfig;
use dotori_connectors::channel::earlier::HeardBefore;
use dotori_connectors::channel::slack::SlackChannel;
use dotori_connectors::channel::slack::SlackConfig;
use dotori_connectors::channel::telegram::TelegramChannel;
use dotori_connectors::channel::telegram::TelegramConfig;
use dotori_connectors::llm::DEFAULT_SYSTEM;
use dotori_connectors::llm::FALLBACK_LANGUAGE;
use dotori_connectors::llm::agent::AgentConfig;
use dotori_connectors::llm::agent::AgentModel;
use dotori_connectors::llm::anthropic::Anthropic;
use dotori_connectors::llm::anthropic::AnthropicConfig;
use dotori_connectors::llm::openai::OpenAi;
use dotori_connectors::llm::openai::OpenAiConfig;
use dotori_connectors::llm::openai_compatible::OpenAiCompatible;
use dotori_connectors::llm::openai_compatible::OpenAiCompatibleConfig;
use dotori_core::llm::Meter;
use dotori_core::llm::Model;
use dotori_mcp::oauth::Store;
use dotori_mcp::relay::Auth;
use dotori_mcp::relay::GivenToken;
use dotori_mcp::relay::Login;
use dotori_mcp::relay::Reach;
use dotori_mcp::relay::RelayConfig;
use dotori_memory::Embedding;
use dotori_memory::EmbeddingConfig;
use dotori_secret::Secret;

use crate::home::Home;
use crate::language::Language;
use crate::split_model::Split;
use crate::words::words;

use super::ANTHROPIC_KEY;
use super::Ask;
use super::Asked;
use super::AssistantSettings;
use super::DISCORD_KEY;
use super::EMBEDDING_KEY;
use super::MODEL_KEY;
use super::ModelError;
use super::ModelSettings;
use super::OPENAI_KEY;
use super::ProviderSettings;
use super::RelaySettings;
use super::RunnerKind;
use super::SLACK_APP_KEY;
use super::SLACK_BOT_KEY;
use super::Settings;
use super::TELEGRAM_KEY;
use super::forms::discord_id;
use super::local_model;

fn token_names<'a>(servers: impl IntoIterator<Item = &'a RelaySettings>) -> Vec<String> {
    servers
        .into_iter()
        .flat_map(|server| {
            std::iter::once(server.variable()).chain(server.vault_names().map(str::to_owned))
        })
        .collect()
}

impl Settings {
    /// Builds the main session's model, reading keys through `key`, that counts the tokens of
    /// no call, such as one built only to check a key.
    pub(crate) fn model(
        &self,
        home: &Home,
        key: impl Fn(&str) -> Option<Secret<String>>,
    ) -> Result<Arc<dyn Model>, ModelError> {
        self.counted_model(home, key, None)
    }

    /// Builds the main session's model, reading keys through `key` and counting the tokens of
    /// every call on `meter`. While the summary model is not the chat model, or carries a context
    /// window of its own, the work behind the conversation goes to a second model. A coding agent
    /// chosen to carry the conversation does all of it, and needs no key.
    pub(crate) fn counted_model(
        &self,
        home: &Home,
        key: impl Fn(&str) -> Option<Secret<String>>,
        meter: Option<Arc<dyn Meter>>,
    ) -> Result<Arc<dyn Model>, ModelError> {
        let system = self.named(DEFAULT_SYSTEM);
        if let Some(kind) = self.chat_agent {
            let agent = kind.agent();
            if !agent.chats() {
                return Err(ModelError::Other(format!(
                    "{} cannot carry the conversation",
                    agent.program()
                )));
            }
            let provider = self
                .sub_sessions
                .iter()
                .flat_map(|sessions| sessions.providers.iter())
                .find(|provider| provider.kind == kind);
            let program = chat_program(kind, provider, || agent.find())?;
            let model = AgentModel::new(AgentConfig {
                agent,
                program,
                model: provider.and_then(|provider| provider.model.clone()),
                account: provider
                    .and_then(|provider| provider.account.as_deref())
                    .map(|account| home.account(account)),
                folder: home.chat_agent(),
                hidden_env: self.guarded_secrets(),
                system,
            })
            .map_err(ModelError::Other)?;
            return Ok(Arc::new(model));
        }
        let chat_window = self.model.context_window();
        let chat = self.model_named(
            self.model.chat_model(),
            chat_window,
            &system,
            &key,
            meter.clone(),
        )?;
        let same_model = self.model.summary_model() == self.model.chat_model();
        let summary_window = self.model.summary_context_window();
        if same_model && (summary_window.is_none() || summary_window == chat_window) {
            return Ok(chat);
        }
        let summary = self.model_named(
            self.model.summary_model(),
            summary_window,
            &system,
            &key,
            meter,
        )?;
        Ok(Arc::new(Split::new(chat, summary)))
    }

    pub(super) fn named(&self, system: &str) -> String {
        let name = AssistantSettings::name_of(self.assistant.as_ref());
        let language = crate::language::current().english_name();
        system
            .replacen("You are dotori,", &format!("You are {name},"), 1)
            .replacen(
                FALLBACK_LANGUAGE,
                &format!("When nothing shows it, write in {language}."),
                1,
            )
    }

    fn model_named(
        &self,
        id: &str,
        context_window: Option<u32>,
        system: &str,
        key: &impl Fn(&str) -> Option<Secret<String>>,
        meter: Option<Arc<dyn Meter>>,
    ) -> Result<Arc<dyn Model>, ModelError> {
        match &self.model {
            ModelSettings::Anthropic {
                base_url,
                max_tokens,
                effort,
                ..
            } => {
                let api_key = key(ANTHROPIC_KEY).ok_or_else(|| ModelError::MissingKey {
                    name: ANTHROPIC_KEY.to_owned(),
                    what: "Anthropic API key",
                })?;
                let mut config = AnthropicConfig::new(api_key);
                id.clone_into(&mut config.model);
                if let Some(base_url) = base_url {
                    config.base_url.clone_from(base_url);
                }
                if let Some(max_tokens) = max_tokens {
                    config.max_tokens = *max_tokens;
                }
                config.context_window = context_window;
                config.effort.clone_from(effort);
                config.system = system.to_owned();
                config.meter = meter;
                Ok(Arc::new(
                    Anthropic::new(config).map_err(|error| ModelError::Other(error.to_string()))?,
                ))
            }
            ModelSettings::Openai {
                base_url,
                max_tokens,
                effort,
                ..
            } => {
                let api_key = key(OPENAI_KEY).ok_or_else(|| ModelError::MissingKey {
                    name: OPENAI_KEY.to_owned(),
                    what: "OpenAI API key",
                })?;
                let mut config = OpenAiConfig::new(api_key, id.to_owned());
                if let Some(base_url) = base_url {
                    config.base_url.clone_from(base_url);
                }
                config.max_tokens = *max_tokens;
                config.context_window = context_window;
                config.effort.clone_from(effort);
                config.system = system.to_owned();
                config.meter = meter;
                Ok(Arc::new(
                    OpenAi::new(config).map_err(|error| ModelError::Other(error.to_string()))?,
                ))
            }
            ModelSettings::OpenaiCompatible {
                base_url,
                max_tokens,
                effort,
                ..
            } => {
                let mut config = OpenAiCompatibleConfig::new(base_url.clone(), id.to_owned());
                config.api_key = key(MODEL_KEY);
                config.max_tokens = *max_tokens;
                config.context_window = context_window;
                config.effort.clone_from(effort);
                config.system = system.to_owned();
                config.meter = meter;
                Ok(Arc::new(
                    OpenAiCompatible::new(config)
                        .map_err(|error| ModelError::Other(error.to_string()))?,
                ))
            }
        }
    }
}

impl Settings {
    /// The embedding API memory search uses, reading its key through `key`.
    pub(crate) fn embedding(
        &self,
        key: impl Fn(&str) -> Option<Secret<String>>,
    ) -> Result<Option<EmbeddingConfig>, String> {
        let Some(chosen) = self
            .memory
            .as_ref()
            .and_then(|memory| memory.embeddings.as_ref())
        else {
            return Ok(None);
        };
        Ok(Some(EmbeddingConfig {
            base_url: chosen.base_url.clone(),
            model: chosen.model.clone(),
            api_key: key(EMBEDDING_KEY),
            dimensions: chosen.dimensions,
        }))
    }

    /// What memory search embeds with: the embedding API the settings name, or else the model
    /// for `language` on this PC, kept in `models`.
    pub(crate) fn search_embedding(
        &self,
        key: impl Fn(&str) -> Option<Secret<String>>,
        language: Language,
        models: PathBuf,
    ) -> Result<Embedding, String> {
        Ok(match self.embedding(key)? {
            Some(config) => Embedding::Api(config),
            None => Embedding::Local {
                model: local_model(language),
                models,
            },
        })
    }

    /// The names the tokens of the servers only the main session reaches go by, in the vault
    /// and as variables, which coding agents must not see.
    pub(crate) fn guarded_secrets(&self) -> Vec<String> {
        token_names(self.mcp.iter().filter(|server| !server.ask.never()))
    }

    /// Every name a secret is kept under for these settings, used now or not.
    pub(crate) fn secret_names(&self) -> Vec<String> {
        let mut names = [
            MODEL_KEY,
            EMBEDDING_KEY,
            ANTHROPIC_KEY,
            OPENAI_KEY,
            SLACK_APP_KEY,
            SLACK_BOT_KEY,
            TELEGRAM_KEY,
            DISCORD_KEY,
        ]
        .map(str::to_owned)
        .to_vec();
        names.extend(token_names(&self.mcp));
        names.sort();
        names.dedup();
        names
    }

    /// The names the settings read a key under now. The sub-session model reads the main
    /// session's key, so it adds none.
    pub(crate) fn used_secrets(&self) -> Vec<String> {
        let mut names: Vec<&str> = self
            .chat_agent
            .is_none()
            .then(|| self.model.provider().key_name())
            .into_iter()
            .collect();
        if self
            .memory
            .as_ref()
            .is_some_and(|memory| memory.embeddings.is_some())
        {
            names.push(EMBEDDING_KEY);
        }
        if self.slack.is_some() {
            names.extend([SLACK_APP_KEY, SLACK_BOT_KEY]);
        }
        if self.telegram.is_some() {
            names.push(TELEGRAM_KEY);
        }
        if self.discord.is_some() {
            names.push(DISCORD_KEY);
        }
        let mut names: Vec<String> = names.into_iter().map(str::to_owned).collect();
        names.extend(
            self.mcp
                .iter()
                .filter_map(|server| server.token_name.clone()),
        );
        names.sort();
        names.dedup();
        names
    }

    /// The relayed tools the owner must allow or a judge must read before each call, by how each
    /// server asks.
    pub(crate) fn asked(&self) -> Asked {
        let prefixes = |ask: Ask| {
            self.mcp
                .iter()
                .filter(|server| server.ask == ask)
                .flat_map(|server| server.servers())
                .map(|(name, _)| format!("{name}__"))
                .collect()
        };
        Asked {
            judged: prefixes(Ask::Auto),
            changes: prefixes(Ask::Changes),
            every: prefixes(Ask::Every),
            ..Asked::default()
        }
    }

    /// The external MCP servers to relay, reading tokens through `key`. `guarded` picks the
    /// servers with tools that wait for the owner or a judge, which only the daemon relays, so
    /// only the main session reaches them; otherwise the rest, which the shared MCP server relays.
    /// A server started as a command inherits none of the variables in `hidden` and gets only
    /// its own token. An HTTP server the owner signed in to reads its login from `logins`.
    pub(crate) fn relays(
        &self,
        key: impl Fn(&str) -> Option<Secret<String>>,
        guarded: bool,
        hidden: &[String],
        logins: &Arc<dyn Store>,
    ) -> (Vec<RelayConfig>, Vec<String>) {
        let mut chosen = Vec::new();
        let mut wrong = Vec::new();
        let mut named = Vec::new();
        for server in &self.mcp {
            let ways = usize::from(server.url.is_some())
                + usize::from(server.command.is_some())
                + usize::from(!server.parts.is_empty());
            if ways != 1 {
                if server.ask.never() != guarded {
                    wrong.push(format!(
                        "{}: give either `url`, `command` or `parts`",
                        server.name
                    ));
                }
                continue;
            }
            let token = server
                .token_name
                .as_deref()
                .and_then(&key)
                .map(|value| GivenToken {
                    variable: server.variable(),
                    value,
                });
            for (name, url) in server.servers() {
                if named.contains(&name) {
                    if server.ask.never() != guarded {
                        wrong.push(format!("{name}: another MCP server already has this name"));
                    }
                    continue;
                }
                named.push(name.clone());
                if server.ask.never() == guarded {
                    continue;
                }
                let reach = match (url, &server.command) {
                    (Some(url), None) => Reach::Http {
                        url: url.to_owned(),
                        auth: match (&server.login, token.clone()) {
                            (Some(login), _) => Auth::Login(Login {
                                name: login.clone(),
                                logins: Arc::clone(logins),
                            }),
                            (_, Some(given)) => Auth::Token(given.value),
                            _ => Auth::None,
                        },
                    },
                    (None, Some(command)) => Reach::Command {
                        program: command.clone(),
                        args: server.args.clone(),
                        token: token.clone(),
                        hidden_env: hidden.to_vec(),
                    },
                    _ => continue,
                };
                chosen.push(RelayConfig { name, reach });
            }
        }
        (chosen, wrong)
    }

    /// The channels besides the app, reading tokens through `key`.
    pub(crate) fn channels(
        &self,
        key: impl Fn(&str) -> Option<Secret<String>>,
        before: &Arc<dyn HeardBefore>,
    ) -> (Vec<Arc<dyn Cards>>, Vec<String>) {
        let mut channels = Vec::new();
        let mut off = Vec::new();
        for (name, built) in [
            ("Slack", self.slack_channel(&key, before)),
            ("Telegram", self.telegram_channel(&key, before)),
            ("Discord", self.discord_channel(&key, before)),
        ] {
            match built {
                Ok(built) => channels.extend(built),
                Err(error) => off.push(format!("{name} is off: {error}")),
            }
        }
        (channels, off)
    }

    fn telegram_channel(
        &self,
        key: &impl Fn(&str) -> Option<Secret<String>>,
        before: &Arc<dyn HeardBefore>,
    ) -> Result<Vec<Arc<dyn Cards>>, String> {
        let Some(telegram) = &self.telegram else {
            return Ok(Vec::new());
        };
        let owner = telegram
            .owner
            .ok_or("give your Telegram user id in the settings window")?;
        let token =
            key(TELEGRAM_KEY).ok_or("give the Telegram bot token in the settings window")?;
        let mut config = TelegramConfig::new(token, owner, only_owner);
        config.before = Arc::clone(before);
        let channel = TelegramChannel::new(config).map_err(|error| error.detail)?;
        Ok(vec![Arc::new(channel)])
    }

    fn discord_channel(
        &self,
        key: &impl Fn(&str) -> Option<Secret<String>>,
        before: &Arc<dyn HeardBefore>,
    ) -> Result<Vec<Arc<dyn Cards>>, String> {
        let Some(discord) = &self.discord else {
            return Ok(Vec::new());
        };
        let owner = discord
            .owner
            .as_deref()
            .map(str::trim)
            .filter(|owner| discord_id(owner))
            .ok_or("give your Discord user id in the settings window")?;
        let token = key(DISCORD_KEY).ok_or("give the Discord bot token in the settings window")?;
        let mut config = DiscordConfig::new(token, owner, only_owner);
        config.before = Arc::clone(before);
        let channel = DiscordChannel::new(config).map_err(|error| error.detail)?;
        Ok(vec![Arc::new(channel)])
    }

    fn slack_channel(
        &self,
        key: &impl Fn(&str) -> Option<Secret<String>>,
        before: &Arc<dyn HeardBefore>,
    ) -> Result<Vec<Arc<dyn Cards>>, String> {
        let Some(slack) = &self.slack else {
            return Ok(Vec::new());
        };
        let owner = slack
            .owner
            .clone()
            .filter(|owner| !owner.trim().is_empty())
            .ok_or("give your Slack user id in the settings window")?;
        let token = |name: &str, what: &str| {
            key(name).ok_or_else(|| format!("give the Slack {what} in the settings window"))
        };
        let mut config = SlackConfig::new(
            token(SLACK_APP_KEY, "app token")?,
            token(SLACK_BOT_KEY, "bot token")?,
            owner.trim(),
            only_owner,
        );
        config.before = Arc::clone(before);
        let channel = SlackChannel::new(config).map_err(|error| error.detail)?;
        Ok(vec![Arc::new(channel)])
    }
}

fn only_owner(owner: &str) -> String {
    (words().chat.only_owner)(owner)
}

/// The program of the coding agent of `kind` that carries the conversation on this PC: the
/// command of its registered provider, or else the one `find` finds.
pub(super) fn chat_program(
    kind: RunnerKind,
    provider: Option<&ProviderSettings>,
    find: impl FnOnce() -> Option<PathBuf>,
) -> Result<PathBuf, ModelError> {
    provider
        .and_then(|provider| provider.command.clone())
        .filter(|command| command.is_file())
        .or_else(find)
        .ok_or(ModelError::NoAgent(kind))
}
