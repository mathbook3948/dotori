use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use dotori_connectors::attachment::Named;
use dotori_connectors::llm::bring_files;
use dotori_core::BoxFuture;
use dotori_core::carried::Room;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::llm::Branch;
use dotori_core::llm::Model;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::llm::SummaryRequest;
use dotori_core::lock::locked;
use dotori_core::message::Attachment;
use dotori_core::tool::Told;

use crate::answer_place;
use crate::answers;
use crate::desktop::Heed;
use crate::extraction::Activity;
use crate::fleet::Fleet;
use crate::instructions::Attach;
use crate::judge::Brought;
use crate::judge::Judge;
use crate::on_demand;
use crate::outbound::Outbound;
use crate::own_work::Made;
use crate::own_work::OwnWork;
use crate::pc_files;
use crate::pc_tools::PcTools;
use crate::recall::Late;
use crate::recall::Recall;
use crate::routines::Routines;
use crate::saves;
use crate::skills::Skills;
use crate::topics::Topics;

use super::OwnerTurn;
use crate::silent_ends::SilentEnds;

fn joined(parts: [Option<String>; 3]) -> Option<String> {
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// The main session's model, which notes whether the owner spoke last, gives the owner's
/// instructions and topics after the system prompt, attaches related memory to each message, says
/// of each topic's answer whether the owner has read it, brings each file where it is needed, reads routines in the owner's time zone,
/// sends a channel's answer to the one who asked, and tells extraction when it works.
pub(crate) struct MainModel {
    pub(crate) model: Arc<dyn Model>,
    pub(crate) turn: Arc<OwnerTurn>,
    pub(crate) instructions: Arc<Attach>,
    pub(crate) skills: Arc<Skills>,
    pub(crate) topics: Arc<Topics>,
    pub(crate) recall: Arc<Recall>,
    pub(crate) routines: Arc<Routines>,
    pub(crate) activity: Arc<Activity>,
    pub(crate) fleet: Arc<Fleet>,
    pub(crate) heed: Arc<Heed>,
    pub(crate) judge: Arc<Judge>,
    pub(crate) silent_ends: Arc<SilentEnds>,
    pub(crate) outbound: Arc<Outbound>,
    pub(crate) own_work: Arc<OwnWork>,
    pub(crate) pcs: Arc<PcTools>,
}

impl MainModel {
    async fn dressed(&self, mut request: ModelRequest) -> ModelRequest {
        request.context = joined([
            self.instructions.context(request.topic.as_deref()),
            self.skills.index(),
            self.topics.context(request.topic.as_deref()),
        ]);
        self.pcs.place_files(&mut request, self.model.room()).await;
        let zone = self.routines.zone();
        request.time_zone = zone.iana_name().map(str::to_owned);
        let late = if self.model.restarts_when_dropped() {
            Late::LeftOut
        } else {
            Late::Attached
        };
        request.attached = self
            .recall
            .attach(
                request.topic.as_deref(),
                &request.conversation,
                self.model.room(),
                &zone,
                late,
            )
            .await;
        request.attached.extend(answers::notes(
            request.topic.as_deref(),
            &request.conversation,
        ));
        saves::as_known(&mut request.conversation);
        on_demand::wrapped(&mut request.conversation);
        request
    }
}

impl MainModel {
    async fn bring_files(&self, reply: &mut ModelReply) -> Brought {
        let brought = Mutex::new(Brought::default());
        let came = &brought;
        bring_files(reply, |file: Attachment, to: Option<String>| {
            Box::pin(async move {
                let named = Named {
                    path: file.path,
                    pc: file.pc,
                };
                let (path, pc) = (named.path.clone(), named.pc.clone());
                let file = self
                    .pcs
                    .bring(named, to.as_deref())
                    .await
                    .map_err(|error| Told::from(error).text())?;
                locked(came).came(&file.path, &path, pc.as_deref());
                Ok(file)
            })
        })
        .await;
        let mut brought = std::mem::take(&mut *locked(&brought));
        for action in &mut reply.actions {
            if let Action::Delegate(spec) = action {
                let files = std::mem::take(&mut spec.files);
                brought.go_to(&spec.id, &files);
                pc_files::in_brief(&mut spec.brief, &files);
            }
        }
        brought
    }
}

impl Model for MainModel {
    fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        let topic = request.topic.clone();
        self.activity.moved();
        self.turn.heard(topic.as_deref(), &request.conversation);
        self.heed.asked(topic.as_deref(), &request.conversation);
        self.judge.heard(topic.as_deref(), &request.conversation);
        self.silent_ends
            .called(topic.as_deref(), &request.conversation);
        self.outbound.heard(topic.as_deref(), &request.conversation);
        let made = Made::of(&request.conversation);
        let mut jobs = ResumableJobs::from_conversation(&request.conversation);
        Box::pin(async move {
            let conversation = topic.is_some().then(|| request.conversation.clone());
            let request = self.dressed(request).await;
            let mut reply = self.model.complete(request).await;
            self.activity.moved();
            if let Ok(reply) = &mut reply {
                on_demand::unwrapped(&mut reply.actions);
                saves::told_apart(&mut reply.actions);
                if let Some(conversation) = &conversation {
                    answer_place::settle(conversation, &mut reply.actions);
                }
                for action in &mut reply.actions {
                    if let Action::Delegate(spec) = action {
                        spec.id = uuid::Uuid::now_v7().to_string();
                        spec.topic = topic.clone();
                        if let Some(root) = spec.job.clone() {
                            if let Some(found) = jobs.take(&root) {
                                if spec.title.trim().is_empty() {
                                    spec.title = found.title;
                                }
                                spec.folder = found.folder;
                                spec.provider = found.provider;
                                spec.pc = found
                                    .pc
                                    .or_else(|| self.fleet.runs_on(spec.provider.as_deref()));
                                spec.session = Some(found.session);
                            } else {
                                spec.session = None;
                            }
                        } else {
                            if spec.provider.is_none() {
                                spec.provider = self.fleet.default_provider();
                            }
                            spec.pc = self.fleet.runs_on(spec.provider.as_deref());
                        }
                    }
                }
                let brought = self.bring_files(reply).await;
                self.judge.acts(topic.as_deref(), &reply.actions, &brought);
                self.own_work
                    .acts(topic.as_deref(), made, &reply.actions, self.fleet.any());
                if let Some(conversation) = &conversation {
                    self.silent_ends
                        .acted(topic.as_deref(), conversation, &reply.actions);
                }
                self.outbound
                    .acts(topic.as_deref(), &reply.actions, &brought)
                    .await;
            }
            reply
        })
    }

    fn summarize(&self, mut request: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        request.time_zone = self.routines.zone().iana_name().map(str::to_owned);
        Box::pin(async move {
            if let Some(branch) = request.branch.take() {
                request.branch = Some(Branch {
                    request: self.dressed(branch.request).await,
                    kept: branch.kept,
                });
            }
            let summary = self.model.summarize(request).await;
            if let Err(error) = &summary {
                eprintln!(
                    "dotori: the conversation could not be summarized: {}",
                    error.detail
                );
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

struct Resumable {
    title: String,
    folder: Option<String>,
    provider: Option<String>,
    pc: Option<String>,
    session: String,
}

#[derive(Default)]
struct ResumableJobs {
    open: HashMap<String, usize>,
    saved: HashMap<String, Resumable>,
}

impl ResumableJobs {
    fn from_conversation(conversation: &[Entry]) -> Self {
        let mut jobs = Self::default();
        for entry in conversation {
            match entry {
                Entry::Acted { actions, .. } => {
                    for action in actions {
                        if let Action::Delegate(spec) = action {
                            let card = spec.card_id();
                            if !card.is_empty() {
                                *jobs.open.entry(card.to_owned()).or_default() += 1;
                            }
                        }
                    }
                }
                Entry::SubSessionReturned { spec, session, .. } => {
                    let card = spec.card_id();
                    if !card.is_empty() {
                        if let Some(count) = jobs.open.get_mut(card) {
                            *count = count.saturating_sub(1);
                        }
                        if let Some(session) = session {
                            jobs.saved.insert(
                                card.to_owned(),
                                Resumable {
                                    title: spec.title.clone(),
                                    folder: spec.folder.clone(),
                                    provider: spec.provider.clone(),
                                    pc: spec.pc.clone(),
                                    session: session.clone(),
                                },
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        jobs
    }

    fn take(&mut self, root: &str) -> Option<Resumable> {
        if self.open.get(root).copied().unwrap_or(0) > 0 {
            return None;
        }
        let found = self.saved.remove(root)?;
        *self.open.entry(root.to_owned()).or_default() += 1;
        Some(found)
    }
}
