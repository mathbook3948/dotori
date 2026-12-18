//! Asking the provider which models it serves, and what the model picker says while it asks or
//! after it failed.

use std::thread;

use dotori_connectors::llm::anthropic::Anthropic;
use dotori_connectors::llm::anthropic::AnthropicConfig;
use dotori_connectors::llm::openai::DEFAULT_BASE_URL as OPENAI_ADDRESS;
use dotori_connectors::llm::openai::OpenAi;
use dotori_connectors::llm::openai::OpenAiConfig;
use dotori_connectors::llm::openai_compatible::OpenAiCompatible;
use dotori_connectors::llm::openai_compatible::OpenAiCompatibleConfig;
use dotori_core::llm::CheckError;
use dotori_secret::Secret;
use gpui::App;
use gpui::prelude::*;
use tokio::sync::oneshot;

use crate::settings::Provider;
use crate::words::words;

use super::super::SettingsView;

const CLAUDE_ADDRESS: &str = "https://api.anthropic.com";

/// What the provider answered when asked for its models, as ids and the names to show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::window::settings) enum Served {
    #[default]
    Unasked,
    /// The key is not there yet, so the models offered are the ones dotori knows, if any.
    NoKey,
    Asking,
    Found(Vec<(String, String)>),
    Failed(CheckError),
}

/// Where to ask for models: the provider, its address and the key, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::window::settings) struct Asked {
    pub(in crate::window::settings) provider: Provider,
    pub(in crate::window::settings) address: String,
    pub(in crate::window::settings) key: Option<Secret<String>>,
}

type Listed = Result<Vec<(String, String)>, CheckError>;

/// Asks a provider for the models it lists.
pub(in crate::window::settings) type List = fn(Asked) -> oneshot::Receiver<Listed>;

/// How the window asks for models: over the network, or never in tests, which set their own.
pub(in crate::window::settings) const LIST: List = if cfg!(test) { unasked } else { list_models };

fn unasked(_: Asked) -> oneshot::Receiver<Listed> {
    oneshot::channel().1
}

fn list_models(asked: Asked) -> oneshot::Receiver<Listed> {
    let (tell, told) = oneshot::channel();
    thread::spawn(move || {
        let listed = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| error.to_string())
            .and_then(|runtime| {
                let named = |names: Vec<String>| {
                    names.into_iter().map(|name| (name.clone(), name)).collect()
                };
                match asked.provider {
                    Provider::Anthropic => {
                        let mut config = AnthropicConfig::new(asked.key.unwrap_or_default());
                        config.base_url = asked.address;
                        let claude = Anthropic::new(config).map_err(|error| error.to_string())?;
                        Ok(runtime.block_on(claude.models()))
                    }
                    Provider::Openai => {
                        let mut config = OpenAiConfig::new(asked.key.unwrap_or_default(), "");
                        config.base_url = asked.address;
                        let openai = OpenAi::new(config).map_err(|error| error.to_string())?;
                        Ok(runtime.block_on(openai.models()).map(named))
                    }
                    Provider::OpenaiCompatible => {
                        let mut config = OpenAiCompatibleConfig::new(asked.address, "");
                        config.api_key = asked.key;
                        let server =
                            OpenAiCompatible::new(config).map_err(|error| error.to_string())?;
                        Ok(runtime.block_on(server.models()).map(named))
                    }
                }
            });
        let _ = tell.send(listed.unwrap_or_else(|error| {
            eprintln!("dotori: the models could not be asked for: {error}");
            Err(CheckError::NoAnswer)
        }));
    });
    told
}

impl SettingsView {
    /// The line under the model picker of a provider whose models dotori does not know, while
    /// they are not there to pick.
    pub(in crate::window::settings) fn served_line(
        &self,
        cx: &App,
    ) -> Option<(&'static str, bool)> {
        if self.provider.knows_models() {
            return None;
        }
        let said = &words().settings;
        let no_address = self.base_url.read(cx).text().trim().is_empty();
        match &self.served {
            Served::Unasked if no_address => Some((said.models_need_address, false)),
            Served::NoKey => Some((said.models_need_key, false)),
            Served::Unasked | Served::Asking => Some((said.models_asking, false)),
            Served::Found(names) if names.is_empty() => Some((said.models_none, true)),
            Served::Found(_) => None,
            Served::Failed(CheckError::KeyRefused) => Some((words().onboarding.key_refused, true)),
            Served::Failed(CheckError::NoAnswer) => Some((said.models_failed, true)),
        }
    }

    /// Asks the provider for its models, unless it was already asked with the same address and
    /// key. A Claude key that is not there yet leaves the models dotori knows.
    pub(in crate::window::settings) fn ask_served(&mut self, cx: &mut Context<Self>) {
        let provider = self.provider;
        let typed = self.base_url.read(cx).text().trim().to_owned();
        let address = match (typed.is_empty(), provider) {
            (false, _) => typed,
            (true, Provider::Anthropic) => String::from(CLAUDE_ADDRESS),
            (true, Provider::Openai) => String::from(OPENAI_ADDRESS),
            (true, Provider::OpenaiCompatible) => {
                self.served = Served::Unasked;
                self.served_for = None;
                cx.notify();
                return;
            }
        };
        let typed_key = self.api_key.read(cx).text().trim().to_owned();
        let key = if typed_key.is_empty() {
            crate::vault::lookup(&self.vault)(self.api_key_name())
        } else {
            Some(Secret::new(typed_key))
        };
        if provider.needs_key() && key.is_none() {
            self.served = Served::NoKey;
            self.served_for = None;
            cx.notify();
            return;
        }
        let asked = Asked {
            provider,
            address,
            key,
        };
        let settled = !matches!(self.served, Served::Unasked | Served::NoKey);
        if self.served_for.as_ref() == Some(&asked) && settled {
            return;
        }
        self.served_for = Some(asked.clone());
        self.served = Served::Asking;
        let told = (self.list)(asked.clone());
        self.asking = Some(cx.spawn(async move |view, cx| {
            let found = told.await.unwrap_or(Err(CheckError::NoAnswer));
            let _ = view.update(cx, |view, cx| {
                if view.served_for.as_ref() == Some(&asked) {
                    view.served = match found {
                        Ok(names) => Served::Found(names),
                        Err(error) => Served::Failed(error),
                    };
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    /// Asks for the server's models once the model fields are shown and nothing was asked yet.
    pub(in crate::window::settings) fn ask_served_once(&mut self, cx: &mut Context<Self>) {
        if self.served == Served::Unasked && self.can_ask_served(cx) {
            self.ask_served(cx);
        }
    }

    pub(super) fn can_ask_served(&self, cx: &App) -> bool {
        !(self.provider.needs_address() && self.base_url.read(cx).text().trim().is_empty())
    }
}
