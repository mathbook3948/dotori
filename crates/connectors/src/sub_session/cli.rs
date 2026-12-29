//! The runners that hand a sub-session to a coding agent's command line, connected to dotori's
//! MCP server.

use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::sub_session::Step;
use dotori_core::sub_session::Steps;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionReply;
use dotori_core::sub_session::SubSessionRunner;
use dotori_core::sub_session::SubSessionSpec;
use dotori_reach::Private;

use super::Approver;
use super::SUB_SESSION_SYSTEM;
use super::results::Outbox;
use super::working_folder;
use crate::agent::Asker;
use crate::agent::CodingAgent;
use crate::agent::Job;
use crate::agent::McpAddress;
use crate::agent::McpServer;
use crate::agent::Opening;
use crate::agent::PermissionAsk;
use crate::agent::Protocol;
use crate::agent::launch::Launch;
use crate::agent::launch::protocol_model;
use crate::agent::launch::tail;
use crate::agent::launch::work_arguments;
use crate::sandbox::Sandbox;

/// Runs each sub-session as one run of a coding agent in `folder`: one non-interactive command,
/// or one conversation over the agent's own protocol for an agent that has one.
pub struct CliRunner {
    pub agent: CodingAgent,
    pub program: PathBuf,
    /// The model the agent is asked for. Without one the agent uses its own default.
    pub model: Option<String>,
    /// The folder of the account the agent signs in with, if it has one of its own.
    pub account: Option<PathBuf>,
    /// dotori's folder, of which a job may name only the work folder to work in.
    pub private: Private,
    /// The sandbox the agent runs in where this PC has one, which hides dotori's folder.
    pub sandbox: Option<Arc<Sandbox>>,
    pub mcp: Option<Arc<dyn McpServer>>,
    pub limit: Duration,
    /// Environment variables the coding agent must not see, such as tokens of servers only the
    /// main session may reach.
    pub hidden_env: Vec<String>,
    /// Answers what the agent asks leave for, for an agent that asks.
    pub approver: Arc<dyn Approver>,
    /// Hears what the agent does, for an agent that tells.
    pub steps: Arc<dyn Steps>,
    /// Whether the owner opted to skip tool permission prompts for this runner.
    pub skip_permissions: bool,
}

impl std::fmt::Debug for CliRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CliRunner")
            .field("agent", &self.agent)
            .field("program", &self.program)
            .field("model", &self.model)
            .field("account", &self.account)
            .field("private", &self.private)
            .field("skip_permissions", &self.skip_permissions)
            .finish_non_exhaustive()
    }
}

impl CliRunner {
    async fn work(&self, spec: SubSessionSpec) -> SubSessionReply {
        match self.attempt(&spec).await {
            Ok(reply) => reply,
            Err(error) => SubSessionOutcome::Failed(error).into(),
        }
    }

    async fn attempt(&self, spec: &SubSessionSpec) -> Result<SubSessionReply, String> {
        if spec.job.is_some() && spec.session.is_none() {
            return Ok(SubSessionOutcome::Failed(String::from(
                "that job has no saved session to continue",
            ))
            .into());
        }
        let protocol = self.agent.protocol();
        if spec.session.is_some() && protocol.is_none() {
            return Ok(SubSessionOutcome::Failed(format!(
                "{} cannot resume a previous session",
                self.agent.program()
            ))
            .into());
        }
        let folder = match working_folder(&self.private, spec.folder.as_deref()) {
            Ok(folder) => folder,
            Err(refused) => return Ok(SubSessionOutcome::Failed(refused).into()),
        };
        let address = match &self.mcp {
            Some(mcp) => Some(
                mcp.address()
                    .await
                    .map_err(|error| format!("dotori's tools are down: {error}"))?,
            ),
            None => None,
        };
        let folder = folder.path();
        let outbox =
            Outbox::new().map_err(|error| format!("cannot make a folder for files: {error}"))?;
        let mut reply = self
            .talk(spec, folder, address.as_ref(), protocol, &outbox)
            .await
            .unwrap_or_else(|error| SubSessionOutcome::Failed(error).into());
        let (work, run) = (self.private.open.clone(), spec.id.clone());
        reply.files = tokio::task::spawn_blocking(move || outbox.collect(&work, &run))
            .await
            .unwrap_or_default();
        Ok(reply)
    }

    async fn talk(
        &self,
        spec: &SubSessionSpec,
        folder: &Path,
        address: Option<&McpAddress>,
        protocol: Option<Protocol>,
        outbox: &Outbox,
    ) -> Result<SubSessionReply, String> {
        let mut brief = if spec.session.is_some() {
            spec.brief.clone()
        } else {
            format!("# {}\n\n{}", spec.title, spec.brief)
        };
        brief.push_str(&outbox.told());
        let model = self.model.as_deref();
        let resume = spec.session.as_deref();
        let mut arguments = work_arguments(
            self.agent,
            SUB_SESSION_SYSTEM,
            address,
            model,
            resume,
            self.skip_permissions,
            outbox.path(),
        );
        if protocol.is_none() {
            arguments.push(String::from("--"));
            arguments.push(brief.clone());
        }
        let mut running = Launch {
            agent: self.agent,
            program: &self.program,
            folder,
            account: self.account.as_deref(),
            sandbox: self.sandbox.as_deref(),
            hidden_env: &self.hidden_env,
            mcp: address,
            arguments,
            env: Vec::new(),
        }
        .start()
        .await?;
        let Some(protocol) = protocol else {
            return Ok(self.once(running.output(self.limit).await?).into());
        };
        let Some((reader, writer)) = running.talk() else {
            return Ok(
                SubSessionOutcome::Failed(String::from("the agent has no input or output")).into(),
            );
        };
        let asking = Asking {
            approver: self.approver.as_ref(),
            steps: self.steps.as_ref(),
            spec,
        };
        let job = Job {
            opening: Opening {
                agent: self.agent,
                folder,
                mcp: address,
                model: protocol_model(self.agent, model),
                system: (protocol != Protocol::Claude).then_some(SUB_SESSION_SYSTEM),
                only: None,
                resume,
                auto_mode: true,
                skip_permissions: self.skip_permissions,
            },
            brief,
            asker: &asking,
            limit: self.limit,
        };
        let answer = job.run(protocol, reader, writer).await;
        let mut reply = job.reply(answer);
        if let SubSessionOutcome::Failed(why) = reply.outcome {
            reply.outcome = SubSessionOutcome::Failed(running.failed(why).await);
        }
        if spec.folder.is_none() {
            reply.session = None;
        }
        Ok(reply)
    }

    fn once(&self, output: std::process::Output) -> SubSessionOutcome {
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            let shown = if stderr.trim().is_empty() {
                stdout
            } else {
                stderr
            };
            return SubSessionOutcome::Failed(format!(
                "{} ended with {}: {}",
                self.agent.program(),
                output.status,
                tail(shown.trim())
            ));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let text = text.trim();
        if text.is_empty() {
            SubSessionOutcome::Failed(format!("{} gave no final answer", self.agent.program()))
        } else {
            SubSessionOutcome::Finished(text.to_owned())
        }
    }
}

struct Asking<'a> {
    approver: &'a dyn Approver,
    steps: &'a dyn Steps,
    spec: &'a SubSessionSpec,
}

impl Asker for Asking<'_> {
    fn allow(&self, ask: PermissionAsk) -> BoxFuture<'_, bool> {
        self.approver.approve(self.spec, ask)
    }

    fn step(&self, step: Step) {
        self.steps.step(step);
    }
}

impl SubSessionRunner for CliRunner {
    fn run(&self, spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply> {
        Box::pin(self.work(spec))
    }
}

#[cfg(test)]
#[path = "cli.test.rs"]
mod tests;
