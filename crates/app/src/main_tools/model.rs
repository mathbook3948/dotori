use std::sync::Arc;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::carried::Room;
use dotori_core::conversation::Action;
use dotori_core::llm::Branch;
use dotori_core::llm::Model;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::llm::SummaryRequest;

use crate::desktop::Heed;
use crate::extraction::Activity;
use crate::fleet::Fleet;
use crate::instructions::Attach;
use crate::judge::Judge;
use crate::recall::Recall;
use crate::routines::Routines;
use crate::skills::Skills;

use super::OwnerTurn;

fn joined(instructions: Option<String>, skills: Option<String>) -> Option<String> {
    match (instructions, skills) {
        (Some(instructions), Some(skills)) => Some(format!("{instructions}\n\n{skills}")),
        (instructions, skills) => instructions.or(skills),
    }
}

/// The main session's model, which notes whether the owner spoke last, gives the owner's
/// instructions after the system prompt, attaches related memory to each message, reads
/// routines in the owner's time zone, and tells extraction when it works and summarizes.
pub(crate) struct MainModel {
    pub(crate) model: Arc<dyn Model>,
    pub(crate) turn: Arc<OwnerTurn>,
    pub(crate) instructions: Arc<Attach>,
    pub(crate) skills: Arc<Skills>,
    pub(crate) recall: Arc<Recall>,
    pub(crate) routines: Arc<Routines>,
    pub(crate) activity: Arc<Activity>,
    pub(crate) fleet: Arc<Fleet>,
    pub(crate) heed: Arc<Heed>,
    pub(crate) judge: Arc<Judge>,
}

impl MainModel {
    async fn dressed(&self, mut request: ModelRequest) -> ModelRequest {
        request.context = joined(self.instructions.context(), self.skills.index());
        let zone = self.routines.zone();
        request.time_zone = zone.iana_name().map(str::to_owned);
        request.attached = self.recall.attach(&request.conversation, &zone).await;
        request
    }
}

impl Model for MainModel {
    fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        eprintln!("ZZ {} call last={}", dotori_core::clock::now_ms() % 1_000_000, request.conversation.last().map(|e| format!("{e:?}").chars().take(160).collect::<String>()).unwrap_or_default());
        self.activity.moved();
        self.turn.heard(&request.conversation);
        self.heed.asked(&request.conversation);
        self.judge.heard(&request.conversation);
        Box::pin(async move {
            let request = self.dressed(request).await;
            let mut reply = self.model.complete(request).await;
            self.activity.moved();
            if let Ok(reply) = &mut reply {
                self.judge.acts(&reply.actions);
                for action in &mut reply.actions {
                    if let Action::Delegate(spec) = action {
                        spec.id = uuid::Uuid::now_v7().to_string();
                        spec.pc = self.fleet.runs_on(spec.provider.as_deref());
                    }
                }
            }
            reply
        })
    }

    fn summarize(&self, mut request: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        eprintln!("ZZ {} summary asked", dotori_core::clock::now_ms() % 1_000_000);
        request.time_zone = self.routines.zone().iana_name().map(str::to_owned);
        Box::pin(async move {
            if let Some(branch) = request.branch.take() {
                request.branch = Some(Branch {
                    request: self.dressed(branch.request).await,
                    kept: branch.kept,
                });
            }
            let summary = self.model.summarize(request).await;
            match &summary {
                Ok(_) => self.activity.summarized(),
                Err(error) => eprintln!(
                    "dotori: the conversation could not be summarized: {}",
                    error.detail
                ),
            }
            summary
        })
    }

    fn restarts_when_dropped(&self) -> bool {
        self.model.restarts_when_dropped()
    }

    fn room(&self) -> Room {
        self.model.room()
    }

    fn cache(&self) -> Option<Duration> {
        self.model.cache()
    }

    fn measure(&self) -> BoxFuture<'_, ()> {
        self.model.measure()
    }
}
