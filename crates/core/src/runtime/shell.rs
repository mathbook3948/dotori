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
use crate::agent::Beside;
use crate::agent::CallId;
use crate::agent::Effect;
use crate::agent::Ended;
use crate::agent::Event;
use crate::agent::GatherId;
use crate::agent::Left;
use crate::agent::SummaryId;
use crate::agent::left_running;
use crate::agent::step;
use crate::channel::AppWindow;
use crate::channel::Channel;
use crate::channel::ChannelError;
use crate::channel::Traffic;
use crate::conversation::Entry;
use crate::conversation::ThreadRef;
use crate::id::ChannelId;
use crate::llm::Model;
use crate::llm::ModelError;
use crate::llm::ModelRequest;
use crate::lock::locked;
use crate::message::Content;
use crate::message::Place;
use crate::record::Record;
use crate::record::RecordStore;
use crate::runtime::Ports;
use crate::runtime::caught::caught;
use crate::runtime::inbox::ChannelInbox;
use crate::sub_session::SubSessionOutcome;
use crate::sub_session::SubSessionRunner;
use crate::sub_session::SubSessionSpec;
use crate::tool::Ends;
use crate::tool::ToolError;
use crate::tool::Toolbox;
use crate::tool::asked_from;
use crate::tool::in_topic;

const RETRY_FIRST: Duration = Duration::from_millis(100);
const RETRY_MAX: Duration = Duration::from_secs(30);
const WORDS_GO_FIRST: Duration = Duration::from_secs(5);
const REPLIES_GO_FIRST: Duration = Duration::from_secs(5);
const NOT_STORED: &str = "it did not run, because dotori could not write to its record first";
const BEFORE_THE_CACHE_ENDS: Duration = Duration::from_secs(30);

/// The only impure part of the agent. Receives events, runs `step`, and executes the effects.
/// Slow work is spawned into `tasks` and returns as an event, so the loop never waits on a port.
pub(crate) struct Shell {
    rx: mpsc::Receiver<Event>,
    tx: mpsc::Sender<Event>,
    ends: mpsc::UnboundedReceiver<Event>,
    end: mpsc::UnboundedSender<Event>,
    shows: mpsc::UnboundedSender<ToShow>,
    app: Arc<dyn AppWindow>,
    working: HashMap<Option<String>, bool>,
    records: mpsc::UnboundedSender<ToKeep>,
    outboxes: HashMap<ChannelId, mpsc::UnboundedSender<Delivery>>,
    model: Arc<dyn Model>,
    toolbox: Arc<dyn Toolbox>,
    left_running: Arc<dyn Ends>,
    sub_sessions: Arc<dyn SubSessionRunner>,
    acks: Acks,
    tool_timeout: Duration,
    gather_for: Duration,
    gathering: HashMap<Option<String>, (GatherId, Instant)>,
    tasks: JoinSet<()>,
    calls: JoinSet<()>,
    senders: JoinSet<()>,
    keepers: JoinSet<()>,
    model_calls: HashMap<CallId, AbortHandle>,
    summaries: HashMap<SummaryId, AbortHandle>,
    sent: HashMap<Option<String>, Instant>,
    quiet: HashMap<Option<String>, AbortHandle>,
    before_cards: HashMap<Option<String>, BeforeCards>,
}

struct BeforeCards {
    undelivered: usize,
    calls: Vec<oneshot::Sender<()>>,
    cards_wait_until: Instant,
}

enum ToShow {
    Traffic(Traffic),
    /// Lets these calls go on once everything before is shown.
    Reached(Vec<oneshot::Sender<()>>),
}

enum ToKeep {
    Record(Box<Record>),
    /// Says that every record sent before is stored.
    Stored(oneshot::Sender<()>),
}

/// Who hears that the agent stopped, and then of what it had started.
pub(crate) struct Stops {
    pub(crate) left: oneshot::Sender<Vec<Left>>,
    pub(crate) late: mpsc::UnboundedSender<Left>,
}

/// Who waits for the agent's answer to an event from outside, by the number its event carries.
pub(crate) type Acks = Arc<std::sync::Mutex<HashMap<u64, Waiting>>>;

#[derive(Debug)]
pub(crate) enum Waiting {
    /// To hear whether a result handed in was taken.
    Taken(oneshot::Sender<bool>),
    /// To hear which jobs have no result yet.
    OpenJobs(oneshot::Sender<Vec<SubSessionSpec>>),
}

/// One reply waiting in a channel's outbox. Each channel drains its outbox in order.
pub(crate) struct Delivery {
    topic: Option<String>,
    thread: ThreadRef,
    place: Place,
    content: Content,
    before_card: bool,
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
        let mut keepers = JoinSet::new();
        let (end, ends) = mpsc::unbounded_channel();
        let shows = spawn_show_worker(&mut keepers, Arc::clone(&ports.app));
        let window = Arc::clone(&ports.app);
        let records = spawn_record_writer(&mut keepers, ports.records);
        let app: Arc<dyn Channel> = ports.app;
        let mut outboxes = HashMap::new();
        for channel in std::iter::once(app).chain(ports.channels) {
            spawn_channel(
                &mut tasks,
                Arc::clone(&channel),
                Arc::clone(&window),
                tx.clone(),
                Arc::clone(&acks),
            );
            let outbox = spawn_outbox(&mut senders, Arc::clone(&channel), end.clone());
            outboxes.insert(channel.id().clone(), outbox);
        }
        Self {
            rx,
            tx,
            ends,
            end,
            shows,
            app: window,
            working: HashMap::new(),
            records,
            outboxes,
            model: ports.model,
            toolbox: ports.toolbox,
            left_running: ports.ends,
            sub_sessions: ports.sub_sessions,
            acks,
            tool_timeout,
            gather_for,
            gathering: HashMap::new(),
            tasks,
            calls: JoinSet::new(),
            senders,
            keepers,
            model_calls: HashMap::new(),
            summaries: HashMap::new(),
            sent: HashMap::new(),
            quiet: HashMap::new(),
            before_cards: HashMap::new(),
        }
    }

    /// Runs until told to stop, and tells `stops` the turns that stopped before the model had its
    /// say. Calls and deliveries under way then go on, and `stops` hears of each that ends.
    pub(crate) async fn run(mut self, mut state: AgentState, stops: Stops) {
        'events: loop {
            let event = tokio::select! {
                Some(event) = self.rx.recv() => event,
                Some(event) = self.ends.recv() => event,
                else => break,
            };
            let before_card = match &event {
                Event::DeliveryDone {
                    topic,
                    before_card: true,
                    ..
                } => Some(topic.clone()),
                _ => None,
            };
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
            self.record_new(&mut state);
            for (topic, ts) in &state.topics {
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
            if let Some(topic) = before_card {
                self.went_before_card(&topic);
            }
            while self.tasks.try_join_next().is_some() {}
            while self.calls.try_join_next().is_some() {}
        }
        self.stop(state, stops).await;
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

    async fn stop(mut self, mut state: AgentState, stops: Stops) {
        let busy_topics: Vec<Option<String>> = self
            .working
            .iter()
            .filter(|&(_, &busy)| busy)
            .map(|(topic, _)| topic.clone())
            .collect();
        for topic in busy_topics {
            self.tell_working(&topic, false);
        }
        self.outboxes.clear();
        let senders_end = Instant::now() + self.tool_timeout;
        let _ = time::timeout(REPLIES_GO_FIRST.min(self.tool_timeout), async {
            loop {
                tokio::select! {
                    sent = self.senders.join_next() => if sent.is_none() { break },
                    Some(event) = self.rx.recv() => self.take_last(&mut state, event),
                    Some(event) = self.ends.recv() => self.take_last(&mut state, event),
                }
            }
        })
        .await;
        self.tasks.shutdown().await;
        self.rx.close();
        while let Some(event) = self.rx.recv().await {
            self.take_last(&mut state, event);
        }
        while let Ok(event) = self.ends.try_recv() {
            self.take_last(&mut state, event);
        }
        self.take_ends(&mut state);
        locked(&self.acks).clear();
        self.record_new(&mut state);
        let _ = self.stored().await;
        let _ = stops.left.send(state.left(self.toolbox.as_ref()));
        while !(self.senders.is_empty() && self.calls.is_empty()) {
            tokio::select! {
                Some(event) = self.ends.recv() => self.take_late(&mut state, event, &stops.late).await,
                Some(_) = self.senders.join_next() => {}
                Some(_) = self.calls.join_next() => {}
                () = time::sleep_until(senders_end), if !self.senders.is_empty() => {
                    self.senders.shutdown().await;
                }
            }
        }
        while let Ok(event) = self.ends.try_recv() {
            self.take_late(&mut state, event, &stops.late).await;
        }
        drop(self.shows);
        drop(self.records);
        let _ = time::timeout(self.tool_timeout, async {
            while self.keepers.join_next().await.is_some() {}
        })
        .await;
        self.keepers.shutdown().await;
    }

    async fn take_late(
        &self,
        state: &mut AgentState,
        event: Event,
        late: &mpsc::UnboundedSender<Left>,
    ) {
        let ended = match &event {
            Event::ToolDone { run, .. } => state
                .tools
                .get(run)
                .map(|topic| (topic.clone(), Ended::Call)),
            Event::DeliveryDone {
                topic,
                result: Err(_),
                ..
            } => Some((topic.clone(), Ended::Delivery)),
            _ => None,
        };
        self.take_last(state, event);
        self.record_new(state);
        if let Some((topic, ended)) = ended
            && let Some(left) = state.left_since(&topic, ended, self.toolbox.as_ref())
        {
            let _ = self.stored().await;
            let _ = late.send(left);
        }
    }

    fn take_last(&self, state: &mut AgentState, event: Event) {
        if !matches!(
            event,
            Event::Received { .. }
                | Event::DeliveryDone { .. }
                | Event::ToolDone { .. }
                | Event::ReturnedLate { record: true, .. }
        ) {
            return;
        }
        for effect in step(state, event) {
            if let Effect::Show(traffic) = effect {
                let _ = self.shows.send(ToShow::Traffic(traffic));
            }
        }
    }

    fn take_ends(&self, state: &mut AgentState) {
        let ended: Vec<Event> = state
            .topics
            .iter()
            .flat_map(|(topic, ts)| {
                left_running(&ts.conversation[ts.settled..])
                    .into_iter()
                    .filter_map(|(call, running)| {
                        Some(Event::ReturnedLate {
                            topic: topic.clone(),
                            call,
                            result: self.left_running.ended(&running)?,
                            record: true,
                            ack: None,
                        })
                    })
            })
            .collect();
        for event in ended {
            self.take_last(state, event);
        }
    }

    fn record_new(&self, state: &mut AgentState) {
        for (topic, ts) in &mut state.topics {
            let lasting = ts.lasting();
            if ts.flushed < lasting {
                self.record(topic, &ts.conversation[ts.flushed..lasting]);
                ts.flushed = lasting;
            }
        }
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
                before_card,
            } => self.deliver(
                to.channel,
                Delivery {
                    topic,
                    thread,
                    place: to.place,
                    content,
                    before_card,
                },
            ),
            Effect::Show(traffic) => {
                let _ = self.shows.send(ToShow::Traffic(traffic));
            }
            Effect::CallModel {
                topic,
                call,
                conversation,
                gather,
                apart,
            } => {
                if !apart {
                    self.sent.insert(topic.clone(), Instant::now());
                }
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
                            files: crate::llm::FilesHere::default(),
                        })
                    })
                    .await
                    .unwrap_or_else(|detail| Err(ModelError::other(detail)));
                    let beside = result
                        .as_ref()
                        .map(|reply| Beside::of(&reply.actions, toolbox.as_ref()))
                        .unwrap_or_default();
                    let _ = tx
                        .send(Event::ModelDone {
                            call,
                            result,
                            beside,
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
                let end = self.end.clone();
                let timeout = self.tool_timeout;
                let waits = self.toolbox.waits_for_owner(&call);
                let words = waits.then(|| self.words_before_card(&topic)).flatten();
                let stored = self.stored();
                self.calls.spawn(in_topic(
                    topic,
                    asked_from(origin, async move {
                        if let Some((until, went)) = words {
                            let _ = time::timeout_at(until, went).await;
                        }
                        let result = match stored.await {
                            Err(why) => Err(ToolError::new(String::from(why))),
                            Ok(()) => {
                                match time::timeout(timeout, caught(|| toolbox.run(call))).await {
                                    Ok(Ok(result)) => result,
                                    Ok(Err(detail)) => Err(ToolError::new(detail)),
                                    Err(_) => {
                                        Err(ToolError::new(format!("timed out after {timeout:?}")))
                                    }
                                }
                            }
                        };
                        let asked_owner = result
                            .as_ref()
                            .is_ok_and(|output| waits || output.waits_for_owner);
                        let _ = end.send(Event::ToolDone {
                            run,
                            result,
                            asked_owner,
                        });
                    }),
                ));
            }
            Effect::AwaitEnd {
                topic,
                call,
                running,
            } => {
                let left_running = Arc::clone(&self.left_running);
                let tx = self.tx.clone();
                self.tasks.spawn(async move {
                    let result = caught(|| left_running.end_of(running))
                        .await
                        .unwrap_or_else(|detail| Err(ToolError::new(detail)));
                    let _ = tx
                        .send(Event::ReturnedLate {
                            topic,
                            call,
                            result,
                            record: true,
                            ack: None,
                        })
                        .await;
                });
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
                        let _ = tx.send(Event::SubSessionDone { sub_session, reply }).await;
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
                if let Some(Waiting::Taken(waiting)) = self.waiting(ack) {
                    let _ = waiting.send(taken);
                }
            }
            Effect::TellOpenJobs(ask, open) => {
                if let Some(Waiting::OpenJobs(waiting)) = self.waiting(ask) {
                    let _ = waiting.send(open);
                }
            }
            Effect::Stop => {}
        }
    }

    fn waiting(&self, ack: u64) -> Option<Waiting> {
        locked(&self.acks).remove(&ack)
    }

    fn deliver(&mut self, to: ChannelId, delivery: Delivery) {
        let Some(outbox) = self.outboxes.get(&to) else {
            return;
        };
        let topic = delivery.before_card.then(|| delivery.topic.clone());
        if outbox.send(delivery).is_err() {
            return;
        }
        if let Some(topic) = topic {
            self.forget_overdue_words(&topic);
            let until = Instant::now() + WORDS_GO_FIRST;
            let words = self.before_cards.entry(topic).or_insert(BeforeCards {
                undelivered: 0,
                calls: Vec::new(),
                cards_wait_until: until,
            });
            words.undelivered += 1;
            words.cards_wait_until = until;
        }
    }

    fn words_before_card(
        &mut self,
        topic: &Option<String>,
    ) -> Option<(Instant, oneshot::Receiver<()>)> {
        self.forget_overdue_words(topic);
        let words = self.before_cards.get_mut(topic)?;
        let (went, wait) = oneshot::channel();
        words.calls.push(went);
        Some((words.cards_wait_until, wait))
    }

    fn forget_overdue_words(&mut self, topic: &Option<String>) {
        if self
            .before_cards
            .get(topic)
            .is_some_and(|words| words.cards_wait_until <= Instant::now())
        {
            self.before_cards.remove(topic);
        }
    }

    fn went_before_card(&mut self, topic: &Option<String>) {
        let Some(words) = self.before_cards.get_mut(topic) else {
            return;
        };
        words.undelivered = words.undelivered.saturating_sub(1);
        if words.undelivered == 0
            && let Some(words) = self.before_cards.remove(topic)
        {
            let _ = self.shows.send(ToShow::Reached(words.calls));
        }
    }
}

fn spawn_channel(
    tasks: &mut JoinSet<()>,
    channel: Arc<dyn Channel>,
    app: Arc<dyn AppWindow>,
    tx: mpsc::Sender<Event>,
    acks: Acks,
) {
    tasks.spawn(async move {
        let id = channel.id().clone();
        let inbox = Arc::new(ChannelInbox::new(id.clone(), app, tx.clone(), acks));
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
    end: mpsc::UnboundedSender<Event>,
) -> mpsc::UnboundedSender<Delivery> {
    let (outbox, mut deliveries) = mpsc::unbounded_channel::<Delivery>();
    tasks.spawn(async move {
        while let Some(delivery) = deliveries.recv().await {
            let result = caught(|| {
                let (place, content) = (delivery.place.clone(), delivery.content.clone());
                if delivery.before_card {
                    channel.deliver_before_card(place, content)
                } else {
                    channel.deliver(place, content)
                }
            })
            .await
            .unwrap_or_else(|detail| Err(ChannelError { detail }));
            let event = Event::DeliveryDone {
                topic: delivery.topic,
                thread: delivery.thread,
                place: delivery.place,
                text: delivery.content.as_str().to_owned(),
                files: delivery.content.traffic_files(channel.id()),
                before_card: delivery.before_card,
                result,
            };
            let _ = end.send(event);
        }
    });
    outbox
}

fn spawn_show_worker(
    tasks: &mut JoinSet<()>,
    app: Arc<dyn AppWindow>,
) -> mpsc::UnboundedSender<ToShow> {
    let (shows, mut to_show) = mpsc::unbounded_channel::<ToShow>();
    tasks.spawn(async move {
        while let Some(item) = to_show.recv().await {
            match item {
                ToShow::Traffic(traffic) => {
                    let _ = caught(|| app.show(traffic)).await;
                }
                ToShow::Reached(calls) => {
                    for call in calls {
                        let _ = call.send(());
                    }
                }
            }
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
