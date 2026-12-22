//! Asking the provider which models it serves, and what is said in place of them while it is
//! asked or after it failed.

use dotori_connectors::llm::anthropic::Anthropic;
use dotori_connectors::llm::anthropic::AnthropicConfig;
use dotori_connectors::llm::openai::DEFAULT_BASE_URL as OPENAI_ADDRESS;
use dotori_connectors::llm::openai::OpenAi;
use dotori_connectors::llm::openai::OpenAiConfig;
use dotori_connectors::llm::openai_compatible::OpenAiCompatible;
use dotori_connectors::llm::openai_compatible::OpenAiCompatibleConfig;
use dotori_core::llm::CheckError;
use dotori_secret::Secret;

use crate::words::words;

use super::Provider;

const CLAUDE_ADDRESS: &str = "https://api.anthropic.com";

/// What the provider answered when asked for its models, as ids and the names to show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Served {
    #[default]
    Unasked,
    /// The key is not there yet, so the models offered are the ones dotori knows, if any.
    NoKey,
    Asking,
    Found(Vec<(String, String)>),
    Failed(CheckError),
}

impl Served {
    /// The line that stands under the chat model of `provider` while its models are not there to
    /// pick, and whether it warns. A provider whose models dotori knows needs none.
    pub(crate) fn line(&self, provider: Provider, address: &str) -> Option<(&'static str, bool)> {
        if provider.knows_models() {
            return None;
        }
        let said = &words().settings;
        match self {
            Self::Unasked if address.trim().is_empty() => Some((said.models_need_address, false)),
            Self::NoKey => Some((said.models_need_key, false)),
            Self::Unasked | Self::Asking => Some((said.models_asking, false)),
            Self::Found(names) if names.is_empty() => Some((said.models_none, true)),
            Self::Found(_) => None,
            Self::Failed(CheckError::KeyRefused) => Some((words().onboarding.key_refused, true)),
            Self::Failed(CheckError::NoAnswer) => Some((said.models_failed, true)),
        }
    }
}

impl From<Listed> for Served {
    fn from(listed: Listed) -> Self {
        match listed {
            Ok(names) => Self::Found(names),
            Err(error) => Self::Failed(error),
        }
    }
}

/// Where to ask for models: the provider, its address and the key, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(crate) provider: Provider,
    pub(crate) address: String,
    pub(crate) key: Option<Secret<String>>,
}

impl Asked {
    /// Where to ask `provider` at the `typed` address, or its own when none is typed. Gives why it
    /// cannot be asked yet when the address or the key is missing.
    pub(crate) fn of(
        provider: Provider,
        typed: &str,
        key: Option<Secret<String>>,
    ) -> Result<Self, Served> {
        let typed = typed.trim();
        let address = match usual_address(provider) {
            _ if !typed.is_empty() => typed,
            Some(usual) => usual,
            None => return Err(Served::Unasked),
        };
        if provider.needs_key() && key.is_none() {
            return Err(Served::NoKey);
        }
        Ok(Self {
            provider,
            address: address.to_owned(),
            key,
        })
    }
}

/// The address `provider` is reached at when the settings name none.
pub(crate) fn usual_address(provider: Provider) -> Option<&'static str> {
    match provider {
        Provider::Anthropic => Some(CLAUDE_ADDRESS),
        Provider::Openai => Some(OPENAI_ADDRESS),
        Provider::OpenaiCompatible => None,
    }
}

pub(crate) type Listed = Result<Vec<(String, String)>, CheckError>;

/// Asks a provider for the models it lists. Blocks while it asks.
pub(crate) fn list(asked: Asked) -> Listed {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())
        .and_then(|runtime| {
            let named =
                |names: Vec<String>| names.into_iter().map(|name| (name.clone(), name)).collect();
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
        })
        .unwrap_or_else(|error| {
            eprintln!("dotori: the models could not be asked for: {error}");
            Err(CheckError::NoAnswer)
        })
}
