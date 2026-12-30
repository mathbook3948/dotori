//! The runners that hand a sub-session to a coding agent's command line, connected to dotori's
//! MCP server.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::sub_session::JobInbox;
use dotori_core::sub_session::JobLine;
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
use crate::agent::McpServer;
use crate::agent::Opening;
use crate::agent::PermissionAsk;
use crate::agent::Protocol;
use crate::agent::launch::Launch;
use crate::agent::launch::OPEN_CODE_CONFIG;
use crate::agent::launch::Place;
use crate::agent::launch::protocol_model;
use crate::agent::launch::work_arguments;
use crate::agent::launch::work_settings;
use crate::sandbox::Sandbox;

/// Runs each sub-session as one conversation with a coding agent over the agent's own protocol.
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
    /// How long the agent may say nothing, with no tool of its own at work, before it is stuck
    /// and ended. An agent at work runs for as long as it takes.
    pub silence: Duration,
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
    async fn work(&self, spec: SubSessionSpec, inbox: JobInbox) -> SubSessionReply {
        match self.attempt(&spec, inbox).await {
            Ok(reply) => reply,
            Err(error) => SubSessionOutcome::Failed(error).into(),
        }
    }

    async fn attempt(
        &self,
        spec: &SubSessionSpec,
        inbox: JobInbox,
    ) -> Result<SubSessionReply, String> {
        if spec.job.is_some() && spec.session.is_none() {
            return Ok(SubSessionOutcome::Failed(String::from(
                "that job has no saved session to continue",
            ))
            .into());
        }
        let protocol = self.agent.protocol();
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
        let outbox =
            Outbox::new().map_err(|error| format!("cannot make a folder for files: {error}"))?;
        let place = Place {
            folder: folder.path(),
            made: folder.made(),
            mcp: address.as_ref(),
        };
        let mut reply = self
            .talk(spec, &place, protocol, &outbox, inbox)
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
        place: &Place<'_>,
        protocol: Protocol,
        outbox: &Outbox,
        inbox: JobInbox,
    ) -> Result<SubSessionReply, String> {
        let mut brief = if spec.session.is_some() {
            spec.brief.clone()
        } else {
            format!("# {}\n\n{}", spec.title, spec.brief)
        };
        brief.push_str(&outbox.told());
        let model = self.model.as_deref();
        let resume = spec.session.as_deref();
        let arguments = work_arguments(
            self.agent,
            place.mcp,
            model,
            resume,
            self.skip_permissions,
            outbox.path(),
        );
        let given = std::env::var(OPEN_CODE_CONFIG)
            .ok()
            .filter(|_| !self.hidden_env.iter().any(|name| name == OPEN_CODE_CONFIG));
        let settings = work_settings(self.agent, place, given.as_deref())?;
        let mut running = Launch {
            agent: self.agent,
            program: &self.program,
            folder: place.folder,
            account: self.account.as_deref(),
            sandbox: self.sandbox.as_deref(),
            hidden_env: &self.hidden_env,
            mcp: place.mcp,
            instructions: Some(SUB_SESSION_SYSTEM),
            arguments,
            env: settings.env,
        }
        .start()
        .await?;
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
                folder: place.folder,
                mcp: place.mcp,
                mcp_in_settings: settings.name_mcp,
                outbox: Some(outbox.path()),
                model: protocol_model(self.agent, model),
                system: (protocol != Protocol::Claude).then_some(SUB_SESSION_SYSTEM),
                only: None,
                resume,
                auto_mode: true,
                skip_permissions: self.skip_permissions,
            },
            brief,
            asker: &asking,
            silence: self.silence,
        };
        let mut reply = job.run(protocol, reader, writer, inbox).await;
        if let SubSessionOutcome::Failed(why) = reply.outcome {
            reply.outcome = SubSessionOutcome::Failed(running.failed(why).await);
        }
        if !spec.can_be_continued() {
            reply.session = None;
        }
        Ok(reply)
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
        self.run_reached(spec, JobLine::new().1)
    }

    fn run_reached(&self, spec: SubSessionSpec, inbox: JobInbox) -> BoxFuture<'_, SubSessionReply> {
        Box::pin(self.work(spec, inbox))
    }
}

#[cfg(test)]
#[path = "cli.test.rs"]
mod tests;
