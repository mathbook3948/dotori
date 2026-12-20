//! The sub-session providers the owner chose, and running a sub-session on one of them.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dotori_connectors::sandbox::Sandbox;
use dotori_connectors::sub_session::Approver;
use dotori_connectors::sub_session::cli::CliRunner;
use dotori_connectors::sub_session::cli::CodingAgent;
use dotori_connectors::sub_session::cli::McpServer;
use dotori_core::BoxFuture;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionRunner;
use dotori_core::sub_session::SubSessionSpec;

use crate::home::Home;
use crate::settings::RunnerKind;
use crate::settings::Settings;
use crate::tools;

const SUB_SESSION_LIMIT: Duration = Duration::from_secs(60 * 60);

#[derive(Debug)]
struct Provider {
    id: String,
    kind: RunnerKind,
    command: Option<PathBuf>,
    model: Option<String>,
    account: Option<PathBuf>,
}

struct Providers {
    home: Home,
    shared: Option<Arc<tools::SharedTools>>,
    hidden_env: Vec<String>,
    entries: Vec<Provider>,
    approver: Arc<dyn Approver>,
}

impl Providers {
    fn chosen(&self, asked: Option<&str>) -> Result<&Provider, String> {
        Self::entry_for(&self.entries, asked)
    }

    fn entry_for<'a>(entries: &'a [Provider], asked: Option<&str>) -> Result<&'a Provider, String> {
        match asked {
            Some(asked) => entries
                .iter()
                .find(|provider| provider.id == asked)
                .ok_or_else(|| {
                    format!(
                        "this PC has no sub-session provider with the id `{asked}`; call list_providers for the ones there are"
                    )
                }),
            None => entries.first().ok_or_else(|| {
                String::from(
                    "no sub-session provider is registered; add one in the settings window before handing out a job",
                )
            }),
        }
    }

    async fn work(&self, spec: SubSessionSpec) -> SubSessionOutcome {
        let provider = match self.chosen(spec.provider.as_deref()) {
            Ok(provider) => provider,
            Err(error) => return SubSessionOutcome::Failed(error),
        };
        let agent = match provider.kind {
            RunnerKind::ClaudeCode => CodingAgent::ClaudeCode,
            RunnerKind::Codex => CodingAgent::Codex,
            RunnerKind::OpenCode => CodingAgent::OpenCode,
            RunnerKind::Pi => CodingAgent::Pi,
            RunnerKind::Gemini => CodingAgent::Gemini,
            RunnerKind::Antigravity => CodingAgent::Antigravity,
        };
        CliRunner {
            agent,
            program: provider
                .command
                .clone()
                .or_else(|| agent.find())
                .unwrap_or_else(|| PathBuf::from(agent.program())),
            model: provider.model.clone(),
            account: provider.account.clone(),
            private: self.home.private(),
            sandbox: Some(Arc::new(
                Sandbox::new(&self.home.private())
                    .opening(provider.account.iter().cloned().collect()),
            )),
            mcp: self
                .shared
                .clone()
                .map(|shared| shared as Arc<dyn McpServer>),
            limit: SUB_SESSION_LIMIT,
            hidden_env: self.hidden_env.clone(),
            approver: Arc::clone(&self.approver),
        }
        .run(spec)
        .await
    }
}

impl SubSessionRunner for Providers {
    fn run(&self, spec: SubSessionSpec) -> BoxFuture<'_, SubSessionOutcome> {
        Box::pin(self.work(spec))
    }
}

pub(super) fn chosen_sub_sessions(
    home: &Home,
    settings: &Settings,
    shared: Option<Arc<tools::SharedTools>>,
    approver: Arc<dyn Approver>,
) -> Arc<dyn SubSessionRunner> {
    let sessions = settings.sub_sessions.clone().unwrap_or_default();
    let entries = sessions
        .effective()
        .into_iter()
        .map(|provider| Provider {
            id: provider.id,
            kind: provider.kind,
            command: provider.command,
            model: provider.model,
            account: provider.account.map(|account| home.account(&account)),
        })
        .collect();
    Arc::new(Providers {
        home: home.clone(),
        shared,
        hidden_env: settings.guarded_secrets(),
        entries,
        approver,
    })
}

#[cfg(test)]
#[path = "sub_sessions.test.rs"]
mod tests;
