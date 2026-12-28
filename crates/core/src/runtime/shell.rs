use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use std::time::SystemTime;

use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::task::AbortHandle;
use tokio::task::JoinSet;
use tokio::time;
use tokio::time::Instant;

use crate::agent::AgentState;
use crate::agent::CallId;
use crate::agent::Effect;
use crate::agent::Event;
use crate::agent::GatherId;
use crate::agent::SummaryId;
use crate::agent::step;
use crate::channel::AppWindow;
use crate::channel::Channel;
use crate::channel::ChannelError;
use crate::channel::Traffic;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::conversation::ThreadRef;
use crate::id::ChannelId;
use crate::llm::Model;
use crate::llm::ModelError;
use crate::llm::ModelRequest;
use crate::message::Address;
use crate::message::Content;
use crate::message::Place;
use crate::record::Record;
use crate::record::RecordStore;
use crate::runtime::Ports;
use crate::runtime::caught::caught;
use crate::runtime::inbox::ChannelInbox;
use crate::sub_session::SubSessionOutcome;
use crate::sub_session::SubSessionRunner;
use crate::tool::ToolError;
use crate::tool::Toolbox;
use crate::tool::asked_from;
use crate::tool::in_topic;

const RETRY_FIRST: Duration = Duration::from_millis(100);
const RETRY_MAX: Duration = Duration::from_secs(30);
const NOT_STORED: &str = "it did not run, because dotori could not write to its record first";
const BEFORE_THE_CACHE_ENDS: Duration = Duration::from_secs(30);

/// The only impure part of the agent. Receives events, runs `step`, and executes the effects.
/// Slow work is spawned into `tasks` and returns as an event, so the loop never waits on a port.
pub(crate) struct Shell {
    rx: mpsc::Receiver<Event>,
    tx: mpsc::Sender<Event>,
    shows: mpsc::UnboundedSender<Traffic>,
    app: Arc<dyn AppWindow>,
    working: HashMap<Option<String>, bool>,
    records: mpsc::UnboundedSender<ToKeep>,
    outboxes: HashMap<ChannelId, mpsc::UnboundedSender<Delivery>>,
    model: Arc<dyn Model>,
    toolbox: Arc<dyn Toolbox>,
    sub_sessions: Arc<dyn SubSessionRunner>,
    acks: Acks,
    tool_timeout: Duration,
    gather_for: Duration,
    gathering: HashMap<Option<String>, (GatherId, Instant)>,
    tasks: JoinSet<()>,
    senders: JoinSet<()>,
    model_calls: HashMap<CallId, AbortHandle>,
    summaries: HashMap<SummaryId, AbortHandle>,
    sent: HashMap<Option<String>, Instant>,
    quiet: HashMap<Option<String>, AbortHandle>,
}

enum ToKeep {
    Record(Box<Record>),
    /// Says that every record sent before is stored.
    Stored(oneshot::Sender<()>),
}

/// Who waits to hear whether a result handed in from outside was taken, by the number its event
/// carries.
pub(crate) type Acks = Arc<std::sync::Mutex<HashMap<u64, oneshot::Sender<bool>>>>;

/// One reply waiting in a channel's outbox. Each channel drains its outbox in order.
pub(crate) struct Delivery {
    topic: Option<String>,
    thread: ThreadRef,
    place: Place,
    content: Content,
}

impl Shell {
    /// Starts every channel with its own inbox and outbox. Must run inside a tokio runtime.
    pub(crate) fn start(
        rx: mpsc::Receiver<Event>,
        tx: mpsc::Sender<Event>,
        ports: Ports,
        tool_timeout: Duration,
        gather_for: Duration,
        acks: Acks,
    ) -> Self {
        let mut tasks = JoinSet::new();
        let mut senders = JoinSet::new();
        let shows = spawn_show_worker(&mut senders, Arc::clone(&ports.app));
        let window = Arc::clone(&ports.app);
        let records = spawn_record_writer(&mut senders, ports.records);
        let app: Arc<dyn Channel> = ports.app;
        let mut outboxes = HashMap::new();
        for channel in std::iter::once(app).chain(ports.channels) {
            spawn_channel(
                &mut tasks,
                Arc::clone(&channel),
                Arc::clone(&window),
                tx.clone(),
            );
            let outbox = spawn_outbox(&mut senders, Arc::clone(&channel), tx.clone());
            outboxes.insert(channel.id().clone(), outbox);
        }
        Self {
            rx,
            tx,
            shows,
            app: window,
            working: HashMap::new(),
            records,
            outboxes,
            model: ports.model,
            toolbox: ports.toolbox,
            sub_sessions: ports.sub_sessions,
            acks,
            tool_timeout,
            gather_for,
            gathering: HashMap::new(),
            tasks,
            senders,
            model_calls: HashMap::new(),
            summaries: HashMap::new(),
            sent: HashMap::new(),
            quiet: HashMap::new(),
        }
    }

    pub(crate) async fn run(mut self, mut state: AgentState) {
        'events: while let Some(event) = self.rx.recv().await {
            match &event {
                Event::ModelDone { call, .. } => {
                    self.model_calls.remove(call);
                }
                Event::SummaryDone { summary, .. } => {
                    self.summaries.remove(summary);
                }
                Event::Quiet { topic } => {
                    self.sent.remove(topic);
                    self.quiet.remove(topic);
                }
                _ => {}
            }
            state.room = self.model.room();
            let effects = step(&mut state, event);
            for (topic, ts) in &mut state.topics {
                if ts.flushed < ts.conversation.len() {
                    self.record(topic, &ts.conversation[ts.flushed..]);
                    ts.flushed = ts.conversation.len();
                }
                let busy = ts.working();
                self.tell_working(topic, busy);
                self.wait_for_quiet(topic, busy);
            }
            for effect in effects {
                if matches!(effect, Effect::Stop) {
                    break 'events;
                }
                self.execute(effect);
            }
            while self.tasks.try_join_next().is_some() {}
        }
        self.stop().await;
    }

    fn tell_working(&mut self, topic: &Option<String>, busy: bool) {
        let was = self.working.get(topic).copied().unwrap_or(false);
        if was != busy {
            self.working.insert(topic.clone(), busy);
            self.app.working(topic.as_deref(), busy);
        }
    }

    fn wait_for_quiet(&mut self, topic: &Option<String>, working: bool) {
        if working {
            if let Some(quiet) = self.quiet.remove(topic) {
                quiet.abort();
            }
            return;
        }
        if self.quiet.contains_key(topic) {
            return;
        }
        let (Some(&sent), Some(cache)) = (self.sent.get(topic), self.model.cache()) else {
            return;
        };
        let ends = sent + cache;
        if Instant::now() >= ends {
            return;
        }
        let tx = self.tx.clone();
        let quiet_topic = topic.clone();
        let at = ends - BEFORE_THE_CACHE_ENDS.min(cache);
        let handle = self.tasks.spawn(async move {
            time::sleep_until(at).await;
            let _ = tx.send(Event::Quiet { topic: quiet_topic }).await;
        });
        self.quiet.insert(topic.clone(), handle);
    }

    async fn stop(mut self) {
        let busy_topics: Vec<Option<String>> = self
            .working
            .iter()
            .filter(|&(_, &busy)| busy)
            .map(|(topic, _)| topic.clone())
            .collect();
        for topic in busy_topics {
            self.tell_working(&topic, false);
        }
        self.rx.close();
        self.acks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        drop(self.outboxes);
        drop(self.shows);
        drop(self.records);
        let _ = time::timeout(self.tool_timeout, async {
            while self.senders.join_next().await.is_some() {}
        })
        .await;
        self.senders.shutdown().await;
        self.tasks.shutdown().await;
    }

    pub(crate) fn record(&self, topic: &Option<String>, entries: &[Entry]) {
        let at = SystemTime::now();
        for entry in entries {
            let _ = self.records.send(ToKeep::Record(Box::new(Record {
                at,
                topic: topic.clone(),
                entry: entry.clone(),
            })));
        }
    }

    fn stored(&self) -> impl Future<Output = Result<(), &'static str>> + use<> {
        let (tell, told) = oneshot::channel();
        let _ = self.records.send(ToKeep::Stored(tell));
        let timeout = self.tool_timeout;
        async move {
            match time::timeout(timeout, told).await {
                Ok(Ok(())) => Ok(()),
                _ => Err(NOT_STORED),
            }
        }
    }

    fn execute(&mut self, effect: Effect) {
        match effect {
            Effect::Deliver {
                topic,
                thread,
                to,
                content,
            } => self.deliver(topic, thread, to, content),
            Effect::Show(traffic) => {
                let _ = self.shows.send(traffic);
            }
            Effect::CallModel {
                topic,
                call,
                conversation,
                gather,
            } => {
                self.sent.insert(topic.clone(), Instant::now());
                if let Some(quiet) = self.quiet.remove(&topic) {
                    quiet.abort();
                }
                let model = Arc::clone(&self.model);
                let toolbox = Arc::clone(&self.toolbox);
                let tx = self.tx.clone();
                let gathered = self
                    .gathering
                    .get(&topic)
                    .copied()
                    .filter(|(current, _)| Some(*current) == gather)
                    .filter(|_| model.restarts_when_dropped())
                    .map(|(_, ends)| ends);
                let handle = self.tasks.spawn(async move {
                    if let Some(gathered) = gathered {
                        time::sleep_until(gathered).await;
                    }
                    let result = caught(|| {
                        model.complete(ModelRequest {
                            conversation,
                            tools: toolbox.specs(),
                            context: None,
                            attached: Vec::new(),
                            time_zone: None,
                            topic,
                        })
                    })
                    .await
                    .unwrap_or_else(|detail| Err(ModelError::other(detail)));
                    let holds_words = result.as_ref().is_ok_and(|reply| {
                        reply.actions.iter().any(|action| {
                            matches!(action, Action::UseTool(call) if toolbox.holds_words(call))
                        })
                    });
                    let _ = tx
                        .send(Event::ModelDone {
                            call,
                            result,
                            holds_words,
                        })
                        .await;
                });
                self.model_calls.insert(call, handle);
            }
            Effect::Summarize {
                summary,
                mut request,
            } => {
                if let Some(branch) = &mut request.branch {
                    branch.request.tools = self.toolbox.specs();
                }
                let model = Arc::clone(&self.model);
                let tx = self.tx.clone();
                let handle = self.tasks.spawn(async move {
                    let result = caught(|| model.summarize(request))
                        .await
                        .unwrap_or_else(|detail| Err(ModelError::other(detail)));
                    let _ = tx.send(Event::SummaryDone { summary, result }).await;
                });
                self.summaries.insert(summary, handle);
            }
            Effect::CancelSummary(summary) => {
                if let Some(handle) = self.summaries.remove(&summary) {
                    handle.abort();
                }
            }
            Effect::CancelModel(call) => {
                if let Some(handle) = self.model_calls.remove(&call) {
                    handle.abort();
                }
            }
            Effect::Gather { topic, gather } => {
                let tx = self.tx.clone();
                let ends = Instant::now() + self.gather_for;
                self.gathering.insert(topic, (gather, ends));
                self.tasks.spawn(async move {
                    time::sleep_until(ends).await;
                    let _ = tx.send(Event::Gathered(gather)).await;
                });
            }
            Effect::RunTool {
                topic,
                run,
                call,
                origin,
            } => {
                let toolbox = Arc::clone(&self.toolbox);
                let tx = self.tx.clone();
                let timeout = self.tool_timeout;
                let waits = self.toolbox.waits_for_owner(&call);
                let stored = self.stored();
                self.tasks.spawn(in_topic(
                    topic,
                    asked_from(origin, async move {
                        let result = match stored.await {
                            Err(why) => Err(ToolError {
                                detail: String::from(why),
                            }),
                            Ok(()) => {
                                match time::timeout(timeout, caught(|| toolbox.run(call))).await {
                                    Ok(Ok(result)) => result,
                                    Ok(Err(detail)) => Err(ToolError { detail }),
                                    Err(_) => Err(ToolError {
                                        detail: format!("timed out after {timeout:?}"),
                                    }),
                                }
                            }
                        };
                        let asked_owner = result
                            .as_ref()
                            .is_ok_and(|output| waits || output.waits_for_owner);
                        let _ = tx
                            .send(Event::ToolDone {
                                run,
                                result,
                                asked_owner,
                            })
                            .await;
                    }),
                ));
            }
            Effect::SpawnSubSession {
                topic,
                sub_session,
                spec,
                origin,
            } => {
                let runner = Arc::clone(&self.sub_sessions);
                let tx = self.tx.clone();
                let stored = self.stored();
                self.tasks.spawn(in_topic(
                    topic,
                    asked_from(origin, async move {
                        let reply = match stored.await {
                            Err(why) => SubSessionOutcome::Failed(String::from(why)).into(),
                            Ok(()) => caught(|| runner.run(spec))
                                .await
                                .unwrap_or_else(|why| SubSessionOutcome::Failed(why).into()),
                        };
                        let _ = tx
                            .send(Event::SubSessionDone {
                                sub_session,
                                outcome: reply.outcome,
                                session: reply.session,
                            })
                            .await;
                    }),
                ));
            }
            Effect::Failed {
                topic,
                failure,
                detail,
                origin,
            } => self.app.failed(topic.as_deref(), failure, detail, origin),
            Effect::Retried { topic } => self.app.retried(topic.as_deref()),
            Effect::Acknowledge(ack, taken) => {
                let waiting = self
                    .acks
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .remove(&ack);
                if let Some(waiting) = waiting {
                    let _ = waiting.send(taken);
                }
            }
            Effect::Stop => {}
        }
    }

    fn deliver(&mut self, topic: Option<String>, thread: ThreadRef, to: Address, content: Content) {
        let delivery = Delivery {
            topic,
            thread,
            place: to.place,
            content,
        };
        if let Some(outbox) = self.outboxes.get(&to.channel) {
            let _ = outbox.send(delivery);
        }
    }
}

fn spawn_channel(
    tasks: &mut JoinSet<()>,
    channel: Arc<dyn Channel>,
    app: Arc<dyn AppWindow>,
    tx: mpsc::Sender<Event>,
) {
    tasks.spawn(async move {
        let id = channel.id().clone();
        let inbox = Arc::new(ChannelInbox::new(id.clone(), app, tx.clone()));
        let result = caught(|| channel.run(inbox))
            .await
            .unwrap_or_else(|detail| Err(ChannelError { detail }));
        let _ = tx
            .send(Event::ChannelEnded {
                channel: id,
                result,
            })
            .await;
    });
}

fn spawn_outbox(
    tasks: &mut JoinSet<()>,
    channel: Arc<dyn Channel>,
    tx: mpsc::Sender<Event>,
) -> mpsc::UnboundedSender<Delivery> {
    let (outbox, mut deliveries) = mpsc::unbounded_channel::<Delivery>();
    tasks.spawn(async move {
        while let Some(delivery) = deliveries.recv().await {
            let result =
                caught(|| channel.deliver(delivery.place.clone(), delivery.content.clone()))
                    .await
                    .unwrap_or_else(|detail| Err(ChannelError { detail }));
            let event = Event::DeliveryDone {
                topic: delivery.topic,
                thread: delivery.thread,
                place: delivery.place,
                text: delivery.content.as_str().to_owned(),
                result,
            };
            let _ = tx.send(event).await;
        }
    });
    outbox
}

fn spawn_show_worker(
    tasks: &mut JoinSet<()>,
    app: Arc<dyn AppWindow>,
) -> mpsc::UnboundedSender<Traffic> {
    let (shows, mut traffic) = mpsc::unbounded_channel::<Traffic>();
    tasks.spawn(async move {
        while let Some(item) = traffic.recv().await {
            let _ = caught(|| app.show(item)).await;
        }
    });
    shows
}

fn spawn_record_writer(
    senders: &mut JoinSet<()>,
    store: Arc<dyn RecordStore>,
) -> mpsc::UnboundedSender<ToKeep> {
    let (records, mut incoming) = mpsc::unbounded_channel::<ToKeep>();
    senders.spawn(async move {
        let mut pending = Vec::new();
        let mut waiting = Vec::new();
        let mut backoff = RETRY_FIRST;
        let mut next = None;
        loop {
            if pending.is_empty() && next.is_none() {
                next = incoming.recv().await;
                if next.is_none() {
                    return;
                }
            }
            while let Some(item) = next.take().or_else(|| incoming.try_recv().ok()) {
                match item {
                    ToKeep::Record(record) => pending.push(*record),
                    ToKeep::Stored(tell) => waiting.push(tell),
                }
            }
            let batch = pending.clone();
            if batch.is_empty() || matches!(caught(|| store.append(batch)).await, Ok(Ok(()))) {
                pending.clear();
                for tell in waiting.drain(..) {
                    let _ = tell.send(());
                }
                backoff = RETRY_FIRST;
            } else {
                time::sleep(backoff).await;
                backoff = (backoff * 2).min(RETRY_MAX);
            }
        }
    });
    records
}
