//! The sub-session providers the owner chose, and running a sub-session on one of them.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dotori_connectors::agent::McpServer;
use dotori_connectors::sandbox::Sandbox;
use dotori_connectors::sub_session::Approver;
use dotori_connectors::sub_session::cli::CliRunner;
use dotori_core::BoxFuture;
use dotori_core::sub_session::JobInbox;
use dotori_core::sub_session::JobLine;
use dotori_core::sub_session::Ran;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionReply;
use dotori_core::sub_session::SubSessionRunner;
use dotori_core::sub_session::SubSessionSpec;

use crate::delegated::Delegated;
use crate::home::Home;
use crate::peers;
use crate::settings::RunnerKind;
use crate::settings::Settings;
use crate::tools;
use crate::words::words;

const STUCK_AFTER: Duration = Duration::from_secs(30 * 60);

#[derive(Debug)]
struct Provider {
    id: String,
    label: String,
    kind: RunnerKind,
    command: Option<PathBuf>,
    model: Option<String>,
    account: Option<PathBuf>,
    skip_permissions: bool,
}

struct Providers {
    home: Home,
    pc: String,
    shared: Option<Arc<tools::SharedTools>>,
    hidden_env: Vec<String>,
    entries: Vec<Provider>,
    approver: Arc<dyn Approver>,
    delegated: Arc<Delegated>,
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

    async fn work(&self, spec: SubSessionSpec, inbox: JobInbox) -> SubSessionReply {
        let provider = match self.chosen(spec.provider.as_deref()) {
            Ok(provider) => provider,
            Err(error) => return SubSessionOutcome::Failed(error).into(),
        };
        let ran = Ran {
            pc: self.pc.clone(),
            agent: provider.kind.code().to_owned(),
            provider: provider.label.clone(),
            model: provider.model.clone(),
        };
        self.delegated.taken(&spec, &ran);
        let agent = provider.kind.agent();
        let reply = CliRunner {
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
                    .closing(peers::port())
                    .opening(provider.account.iter().cloned().collect()),
            )),
            mcp: self
                .shared
                .clone()
                .map(|shared| shared as Arc<dyn McpServer>),
            silence: STUCK_AFTER,
            hidden_env: self.hidden_env.clone(),
            approver: Arc::clone(&self.approver),
            steps: self.delegated.steps(&spec),
            skip_permissions: provider.skip_permissions,
        }
        .run_reached(spec, inbox)
        .await;
        SubSessionReply {
            outcome: match reply.outcome {
                SubSessionOutcome::NoModel(why) => SubSessionOutcome::NoModel(no_model(&why, &ran)),
                outcome => outcome,
            },
            ran: Some(ran),
            ..reply
        }
    }
}

fn no_model(why: &str, ran: &Ran) -> String {
    let (provider, pc) = (&ran.provider, &ran.pc);
    format!(
        "{why}. The owner chose this model for the provider {provider} on the PC {pc}, so every \
         job handed to it ends like this until they choose another. Tell the owner now, in plain \
         words and once, that {provider} on {pc} cannot use the chosen model and that they can \
         change it under {} in the settings of that PC. Hand {provider} no job until they say it \
         is changed or ask for {provider} again. Until then use another provider or do the work yourself.",
        words().settings.sub_sessions
    )
}

impl SubSessionRunner for Providers {
    fn run(&self, spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply> {
        self.run_reached(spec, JobLine::new().1)
    }

    fn run_reached(&self, spec: SubSessionSpec, inbox: JobInbox) -> BoxFuture<'_, SubSessionReply> {
        Box::pin(self.work(spec, inbox))
    }
}

pub(super) fn chosen_sub_sessions(
    home: &Home,
    settings: &Settings,
    shared: Option<Arc<tools::SharedTools>>,
    approver: Arc<dyn Approver>,
    delegated: Arc<Delegated>,
) -> Arc<dyn SubSessionRunner> {
    let sessions = settings.sub_sessions.clone().unwrap_or_default();
    let entries = sessions
        .effective()
        .into_iter()
        .map(|provider| Provider {
            id: provider.id,
            label: provider.label,
            kind: provider.kind,
            command: provider.command,
            model: provider.model,
            account: provider.account.map(|account| home.account(&account)),
            skip_permissions: provider.skip_permissions,
        })
        .collect();
    Arc::new(Providers {
        home: home.clone(),
        pc: peers::name(settings),
        shared,
        hidden_env: settings.guarded_secrets(),
        entries,
        approver,
        delegated,
    })
}

#[cfg(test)]
#[path = "sub_sessions.test.rs"]
mod tests;
