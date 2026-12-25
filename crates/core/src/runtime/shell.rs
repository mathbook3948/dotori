use std::collections::HashMap;
use std::mem;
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

const RETRY_FIRST: Duration = Duration::from_millis(100);
const RETRY_MAX: Duration = Duration::from_secs(30);
const BEFORE_THE_CACHE_ENDS: Duration = Duration::from_secs(30);

/// The only impure part of the agent. Receives events, runs `step`, and executes the effects.
/// Slow work is spawned into `tasks` and returns as an event, so the loop never waits on a port.
pub(crate) struct Shell {
    rx: mpsc::Receiver<Event>,
    tx: mpsc::Sender<Event>,
    shows: mpsc::UnboundedSender<Traffic>,
    app: Arc<dyn AppWindow>,
    working: bool,
    records: mpsc::UnboundedSender<Record>,
    outboxes: HashMap<ChannelId, mpsc::UnboundedSender<Delivery>>,
    model: Arc<dyn Model>,
    toolbox: Arc<dyn Toolbox>,
    sub_sessions: Arc<dyn SubSessionRunner>,
    acks: Acks,
    tool_timeout: Duration,
    gather_for: Duration,
    gathering: Option<(GatherId, Instant)>,
    tasks: JoinSet<()>,
    senders: JoinSet<()>,
    model_calls: HashMap<CallId, AbortHandle>,
    summaries: HashMap<SummaryId, AbortHandle>,
    sent: Option<Instant>,
    quiet: Option<AbortHandle>,
}

/// Who waits to hear whether a result handed in from outside was taken, by the number its event
/// carries.
pub(crate) type Acks = Arc<std::sync::Mutex<HashMap<u64, oneshot::Sender<bool>>>>;

/// One reply waiting in a channel's outbox. Each channel drains its outbox in order.
pub(crate) struct Delivery {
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
            working: false,
            records,
            outboxes,
            model: ports.model,
            toolbox: ports.toolbox,
            sub_sessions: ports.sub_sessions,
            acks,
            tool_timeout,
            gather_for,
            gathering: None,
            tasks,
            senders,
            model_calls: HashMap::new(),
            summaries: HashMap::new(),
            sent: None,
            quiet: None,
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
                Event::Quiet => self.sent = None,
                _ => {}
            }
            let recorded = state.conversation.len();
            state.room = self.model.room();
            let effects = step(&mut state, event);
            let end = state
                .conversation
                .len()
                .saturating_sub(mem::take(&mut state.unrecorded))
                .max(recorded);
            self.record(state.conversation.get(recorded..end).unwrap_or_default());
            self.tell_working(state.working());
            self.wait_for_quiet(state.working());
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

    fn tell_working(&mut self, busy: bool) {
        if self.working != busy {
            self.working = busy;
            self.app.working(busy);
        }
    }

    fn wait_for_quiet(&mut self, working: bool) {
        if working {
            if let Some(quiet) = self.quiet.take() {
                quiet.abort();
            }
            return;
        }
        if self.quiet.is_some() {
            return;
        }
        let (Some(sent), Some(cache)) = (self.sent, self.model.cache()) else {
            return;
        };
        let ends = sent + cache;
        if Instant::now() >= ends {
            return;
        }
        let tx = self.tx.clone();
        let at = ends - BEFORE_THE_CACHE_ENDS.min(cache);
        self.quiet = Some(self.tasks.spawn(async move {
            time::sleep_until(at).await;
            let _ = tx.send(Event::Quiet).await;
        }));
    }

    async fn stop(mut self) {
        self.tell_working(false);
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

    pub(crate) fn record(&self, entries: &[Entry]) {
        let at = SystemTime::now();
        for entry in entries {
            let _ = self.records.send(Record {
                at,
                entry: entry.clone(),
            });
        }
    }

    fn execute(&mut self, effect: Effect) {
        match effect {
            Effect::Deliver {
                thread,
                to,
                content,
            } => self.deliver(thread, to, content),
            Effect::Show(traffic) => {
                let _ = self.shows.send(traffic);
            }
            Effect::CallModel {
                call,
                conversation,
                gather,
            } => {
                self.sent = Some(Instant::now());
                if let Some(quiet) = self.quiet.take() {
                    quiet.abort();
                }
                let model = Arc::clone(&self.model);
                let toolbox = Arc::clone(&self.toolbox);
                let tx = self.tx.clone();
                let gathered = self
                    .gathering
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
            Effect::Gather(gather) => {
                let tx = self.tx.clone();
                let ends = Instant::now() + self.gather_for;
                self.gathering = Some((gather, ends));
                self.tasks.spawn(async move {
                    time::sleep_until(ends).await;
                    let _ = tx.send(Event::Gathered(gather)).await;
                });
            }
            Effect::RunTool { run, call, origin } => {
                let toolbox = Arc::clone(&self.toolbox);
                let tx = self.tx.clone();
                let timeout = self.tool_timeout;
                let waits = self.toolbox.waits_for_owner(&call);
                self.tasks.spawn(asked_from(origin, async move {
                    let result = match time::timeout(timeout, caught(|| toolbox.run(call))).await {
                        Ok(Ok(result)) => result,
                        Ok(Err(detail)) => Err(ToolError { detail }),
                        Err(_) => Err(ToolError {
                            detail: format!("timed out after {timeout:?}"),
                        }),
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
                }));
            }
            Effect::SpawnSubSession {
                sub_session,
                spec,
                origin,
            } => {
                let runner = Arc::clone(&self.sub_sessions);
                let tx = self.tx.clone();
                self.tasks.spawn(asked_from(origin, async move {
                    let reply = caught(|| runner.run(spec))
                        .await
                        .unwrap_or_else(|why| SubSessionOutcome::Failed(why).into());
                    let _ = tx
                        .send(Event::SubSessionDone {
                            sub_session,
                            outcome: reply.outcome,
                            session: reply.session,
                        })
                        .await;
                }));
            }
            Effect::Failed {
                failure,
                detail,
                origin,
            } => self.app.failed(failure, detail, origin),
            Effect::Retried => self.app.retried(),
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

    fn deliver(&mut self, thread: ThreadRef, to: Address, content: Content) {
        let delivery = Delivery {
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
) -> mpsc::UnboundedSender<Record> {
    let (records, mut incoming) = mpsc::unbounded_channel::<Record>();
    senders.spawn(async move {
        let mut pending = Vec::new();
        let mut backoff = RETRY_FIRST;
        loop {
            if pending.is_empty() {
                match incoming.recv().await {
                    Some(record) => pending.push(record),
                    None => return,
                }
            }
            while let Ok(record) = incoming.try_recv() {
                pending.push(record);
            }
            let batch = pending.clone();
            if let Ok(Ok(())) = caught(|| store.append(batch)).await {
                pending.clear();
                backoff = RETRY_FIRST;
            } else {
                time::sleep(backoff).await;
                backoff = (backoff * 2).min(RETRY_MAX);
            }
        }
    });
    records
}
