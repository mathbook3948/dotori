//! Sub-sessions that outlive the main session on this PC. Each runs as a task of the daemon, not
//! of the agent, so when the main session moves to another PC the work goes on, and its result
//! goes to whichever PC runs the main session then, this one included.
//!
//! A job for another PC's provider goes to that PC in two steps. This PC offers it; that PC says
//! it is ready, or why not; this PC says go, and only then does that PC start it. Each side gives
//! up after a wait on its own clock: this PC records the job failed when no answer comes, and
//! that PC records it dropped when no go comes. So a job this PC failed never starts there, and
//! a job that never starts never stays open. That PC waits for the go longer than this PC waits
//! for the ready, so a go sent just before this PC would have given up still finds the job.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::RwLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::SystemTime;

use dotori_connectors::peer::hub::Heard;
use dotori_core::BoxFuture;
use dotori_core::conversation::Entry;
use dotori_core::record::Record;
use dotori_core::record::RecordStore;
use dotori_core::runtime::Delivered;
use dotori_core::runtime::Returns;
use dotori_core::sub_session::CUT_OFF;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionReply;
use dotori_core::sub_session::SubSessionRunner;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::sub_session::open_here;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use tokio::time;

use crate::delegated::Delegated;
use crate::fleet::Fleet;
use crate::fleet::Place;
use crate::main_session::Linked;

/// The kind of message that carries a sub-session's result to the PC running the main session.
pub(crate) const RETURNED: &str = "sub_session_returned";
const OFFER: &str = "delegate_offer";
const READY: &str = "delegate_ready";
const REFUSED: &str = "delegate_refused";
const GO: &str = "delegate_go";
const RETRY: Duration = Duration::from_secs(1);
const FORWARD_TRIES: usize = 120;
const READY_WAIT: Duration = Duration::from_secs(30);
const GO_WAIT: Duration = Duration::from_secs(60);

/// Runs sub-sessions as tasks of the daemon and brings each result to the agent that runs the
/// main session: the one here, or, once this PC no longer runs it, the one on the PC that does,
/// after recording the result here as the PC that started it.
#[derive(Default)]
pub(crate) struct Handoff {
    running: Mutex<Vec<(u64, SubSessionSpec, [AbortHandle; 2])>>,
    next: AtomicU64,
    current: Mutex<Option<Returns>>,
    peers: OnceLock<(Linked, Arc<dyn RecordStore>)>,
    quitting: AtomicBool,
    asked: Mutex<HashMap<u64, (String, SubSessionSpec)>>,
    offered: Mutex<HashMap<(String, u64), SubSessionSpec>>,
    delegated: Arc<Delegated>,
}

impl Handoff {
    /// Shows the windows how each job runs through `delegated`.
    pub(crate) fn new(delegated: Arc<Delegated>) -> Self {
        Self {
            delegated,
            ..Self::default()
        }
    }

    /// Lets results go to the other PCs once they are linked, recording them in `records` first.
    pub(crate) fn link(&self, linked: Linked, records: Arc<dyn RecordStore>) {
        let _ = self.peers.set((linked, records));
    }

    /// Sets the agent that takes results now, or none while this PC does not run the main session.
    pub(crate) fn serve(&self, returns: Option<Returns>) {
        *self.current.lock().expect("unpoisoned") = returns;
    }

    /// The sub-sessions whose results have not reached an agent or the record yet, for an agent
    /// starting here to leave open.
    pub(crate) fn running(&self) -> Vec<SubSessionSpec> {
        self.running
            .lock()
            .expect("unpoisoned")
            .iter()
            .map(|(_, spec, _)| spec.clone())
            .collect()
    }

    /// Stops passing results on, as dotori stops on this PC: the agent records what is left as
    /// stopped. Call before the agent shuts down.
    pub(crate) fn quit(&self) {
        self.quitting.store(true, Ordering::SeqCst);
    }

    /// Ends every sub-session still running. Call after the agent shut down.
    pub(crate) fn stop_all(&self) {
        for (_, spec, tasks) in self.running.lock().expect("unpoisoned").drain(..) {
            for task in tasks {
                task.abort();
            }
            let stopped = SubSessionOutcome::Failed(String::from(CUT_OFF));
            self.delegated.ended(&spec, &stopped);
        }
    }

    fn done(&self, id: u64) {
        self.running
            .lock()
            .expect("unpoisoned")
            .retain(|(known, _, _)| *known != id);
    }

    fn current(&self) -> Option<Returns> {
        self.current.lock().expect("unpoisoned").clone()
    }

    async fn settle(
        &self,
        id: u64,
        spec: SubSessionSpec,
        outcome: SubSessionOutcome,
        session: Option<String>,
        notify_card: bool,
    ) {
        if notify_card {
            self.delegated.settled(&spec, &outcome);
        }
        let mut recorded = false;
        loop {
            if self.quitting.load(Ordering::SeqCst) {
                return;
            }
            if let Some(returns) = self.current() {
                match returns
                    .deliver(spec.clone(), outcome.clone(), session.clone(), !recorded)
                    .await
                {
                    Delivered::Taken | Delivered::NotOpen => {
                        self.done(id);
                        return;
                    }
                    Delivered::Gone => {}
                }
            } else if let Some((linked, records)) = self.peers.get()
                && !linked.runs_main()
            {
                if !recorded {
                    let topic = spec.topic.clone();
                    let entry = Entry::SubSessionReturned {
                        spec: spec.clone(),
                        outcome: outcome.clone(),
                        session: session.clone(),
                    };
                    let at = SystemTime::now();
                    if records
                        .append(vec![Record { at, entry, topic }])
                        .await
                        .is_ok()
                    {
                        recorded = true;
                        self.done(id);
                    }
                }
                if recorded
                    && let Some(main) = linked.main_pc()
                    && main != linked.own
                    && linked
                        .hub
                        .send(&main, message(&spec, &outcome, session.as_deref()))
                {
                    return;
                }
            }
            time::sleep(RETRY).await;
        }
    }

    /// Shows a result another PC recorded to the agent running the main session, here or on the
    /// PC that runs it now, for a while.
    pub(crate) async fn show(
        &self,
        spec: SubSessionSpec,
        outcome: SubSessionOutcome,
        session: Option<String>,
    ) {
        if spec.job.is_none() || spec.session.is_some() {
            self.delegated.settled(&spec, &outcome);
        }
        for _ in 0..FORWARD_TRIES {
            if let Some(returns) = self.current() {
                match returns
                    .deliver(spec.clone(), outcome.clone(), session.clone(), false)
                    .await
                {
                    Delivered::Taken | Delivered::NotOpen => return,
                    Delivered::Gone => {}
                }
            } else if let Some((linked, _)) = self.peers.get()
                && let Some(main) = linked.main_pc()
                && main != linked.own
                && linked
                    .hub
                    .send(&main, message(&spec, &outcome, session.as_deref()))
            {
                return;
            }
            time::sleep(RETRY).await;
        }
    }

    /// Shows the agent here what other PCs recorded without telling it: a call the PC that ran the
    /// main session before finished only after the main session moved here, and a job that ended
    /// with the dotori it ran in.
    pub(crate) async fn show_late(&self, mut arrivals: mpsc::UnboundedReceiver<Record>) {
        while let Some(record) = arrivals.recv().await {
            let (call, result) = match record.entry {
                Entry::ToolReturned { call, result } => (call, result),
                Entry::SubSessionReturned {
                    spec,
                    outcome: SubSessionOutcome::Failed(why),
                    session,
                } if why == CUT_OFF => {
                    if self
                        .peers
                        .get()
                        .is_some_and(|(linked, _)| linked.runs_main())
                    {
                        self.show(spec, SubSessionOutcome::Failed(why), session)
                            .await;
                    }
                    continue;
                }
                _ => continue,
            };
            while self
                .peers
                .get()
                .is_some_and(|(linked, _)| linked.runs_main())
            {
                if let Some(returns) = self.current()
                    && returns
                        .deliver_late(record.topic.clone(), call.clone(), result.clone())
                        .await
                        != Delivered::Gone
                {
                    break;
                }
                time::sleep(RETRY).await;
            }
        }
    }

    /// Records as stopped every delegation that names this PC as the one running it and has no
    /// result: none runs while dotori starts. Call before linking to the other PCs.
    pub(crate) async fn close_open(records: &dyn RecordStore, own: &str) -> Result<(), String> {
        let marked: Vec<(Entry, bool)> = records
            .load_marked()
            .await
            .map_err(|error| error.detail)?
            .into_iter()
            .map(|marked| (marked.record.entry, marked.here))
            .collect();
        let at = SystemTime::now();
        let stopped: Vec<Record> = open_here(&marked, Some(own))
            .into_iter()
            .map(|spec| {
                let topic = spec.topic.clone();
                Record {
                    at,
                    entry: Entry::SubSessionReturned {
                        spec,
                        outcome: SubSessionOutcome::Failed(String::from(CUT_OFF)),
                        session: None,
                    },
                    topic,
                }
            })
            .collect();
        if stopped.is_empty() {
            return Ok(());
        }
        records.append(stopped).await.map_err(|error| error.detail)
    }

    fn fail(self: &Arc<Self>, spec: SubSessionSpec, why: String) {
        self.start(spec, Arc::new(Failing(why)));
    }

    fn fail_quietly(self: &Arc<Self>, spec: SubSessionSpec, why: String) {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let handoff = Arc::clone(self);
        let running = spec.clone();
        let mut held = self.running.lock().expect("unpoisoned");
        let outcome = SubSessionOutcome::Failed(why);
        let task = tokio::spawn(async move {
            handoff.settle(id, spec, outcome, None, false).await;
        });
        let handle = task.abort_handle();
        held.push((id, running, [handle.clone(), handle]));
    }

    fn offer(self: &Arc<Self>, key: String, spec: SubSessionSpec) {
        let Some((linked, _)) = self.peers.get() else {
            self.fail(spec, String::from("this PC is linked to no other PC"));
            return;
        };
        let ask = self.next.fetch_add(1, Ordering::SeqCst);
        self.asked
            .lock()
            .expect("unpoisoned")
            .insert(ask, (key.clone(), spec.clone()));
        let name = linked.hub.name_of(&key);
        if !linked.hub.send(
            &key,
            json!({ "kind": OFFER, "ask": ask, "spec": spec_json(&spec) }),
        ) {
            if let Some((_, spec)) = self.take_asked(&key, ask) {
                self.fail(spec, format!("{name} is not linked now"));
            }
            return;
        }
        let handoff = Arc::clone(self);
        tokio::spawn(async move {
            time::sleep(READY_WAIT).await;
            if let Some((_, spec)) = handoff.take_asked(&key, ask) {
                handoff.fail(spec, format!("{name} did not answer in time"));
            }
        });
    }

    fn take_asked(&self, key: &str, ask: u64) -> Option<(String, SubSessionSpec)> {
        let mut asked = self.asked.lock().expect("unpoisoned");
        if asked.get(&ask).is_some_and(|(to, _)| to == key) {
            asked.remove(&ask)
        } else {
            None
        }
    }

    fn take_offered(&self, key: &str, ask: u64) -> Option<SubSessionSpec> {
        self.offered
            .lock()
            .expect("unpoisoned")
            .remove(&(key.to_owned(), ask))
    }

    fn start(self: &Arc<Self>, spec: SubSessionSpec, inner: Arc<dyn SubSessionRunner>) {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let handoff = Arc::clone(self);
        let running = spec.clone();
        let mut held = self.running.lock().expect("unpoisoned");
        self.delegated.started(&spec);
        let work = {
            let spec = spec.clone();
            tokio::spawn(async move { inner.run(spec).await })
        };
        let stops = work.abort_handle();
        let task = tokio::spawn(async move {
            let reply = work.await.unwrap_or_else(|error| {
                SubSessionOutcome::Failed(format!("the sub-session broke down: {error}")).into()
            });
            handoff.delegated.ended(&spec, &reply.outcome);
            handoff
                .settle(id, spec, reply.outcome, reply.session, true)
                .await;
        });
        held.push((id, running, [task.abort_handle(), stops]));
    }
}

/// The sub-session runner the agent sees. It starts the real one through `Handoff`, whose result
/// reaches the agent through `Returns`, so the future the agent waits on never ends by itself.
pub(crate) struct HandedOff {
    handoff: Arc<Handoff>,
    inner: RwLock<Arc<dyn SubSessionRunner>>,
    fleet: Arc<Fleet>,
}

impl HandedOff {
    pub(crate) fn new(
        handoff: Arc<Handoff>,
        inner: Arc<dyn SubSessionRunner>,
        fleet: Arc<Fleet>,
    ) -> Self {
        Self {
            handoff,
            inner: RwLock::new(inner),
            fleet,
        }
    }

    fn inner(&self) -> Arc<dyn SubSessionRunner> {
        Arc::clone(&self.inner.read().expect("unpoisoned"))
    }

    /// Answers another PC's offer of a job and its go, and takes the answers to this PC's
    /// offers. Says whether `heard` was one of them.
    pub(crate) fn hear(&self, heard: &Heard) -> bool {
        let kind = heard.message.get("kind").and_then(Value::as_str);
        if ![OFFER, READY, REFUSED, GO].contains(&kind.unwrap_or_default()) {
            return false;
        }
        let Some(ask) = heard.message.get("ask").and_then(Value::as_u64) else {
            return true;
        };
        let handoff = &self.handoff;
        let Some((linked, _)) = handoff.peers.get() else {
            return true;
        };
        match kind {
            Some(OFFER) => {
                let Some(spec) = heard.message.get("spec").and_then(spec_of) else {
                    return true;
                };
                let why = if linked.main_pc().as_deref() != Some(heard.public_key.as_str()) {
                    Some(String::from(
                        "only the PC that runs the main session may hand out jobs",
                    ))
                } else if self.fleet.place(spec.provider.as_deref()) != Place::Here {
                    Some(String::from("that provider is not one of this PC's"))
                } else {
                    None
                };
                if let Some(why) = why {
                    linked.hub.send(
                        &heard.public_key,
                        json!({ "kind": REFUSED, "ask": ask, "why": why }),
                    );
                    return true;
                }
                handoff
                    .offered
                    .lock()
                    .expect("unpoisoned")
                    .insert((heard.public_key.clone(), ask), spec);
                linked
                    .hub
                    .send(&heard.public_key, json!({ "kind": READY, "ask": ask }));
                let handoff = Arc::clone(handoff);
                let key = heard.public_key.clone();
                tokio::spawn(async move {
                    time::sleep(GO_WAIT).await;
                    if let Some(spec) = handoff.take_offered(&key, ask) {
                        handoff.fail(
                            spec,
                            String::from(
                                "dropped: the PC that runs the main session did not say go in time",
                            ),
                        );
                    }
                });
            }
            Some(READY) => {
                if handoff.take_asked(&heard.public_key, ask).is_some() {
                    linked
                        .hub
                        .send(&heard.public_key, json!({ "kind": GO, "ask": ask }));
                }
            }
            Some(REFUSED) => {
                if let Some((_, spec)) = handoff.take_asked(&heard.public_key, ask) {
                    let why = heard
                        .message
                        .get("why")
                        .and_then(Value::as_str)
                        .unwrap_or("refused");
                    handoff.fail(spec, format!("{} refused: {why}", heard.device));
                }
            }
            _ => {
                if let Some(spec) = handoff.take_offered(&heard.public_key, ask) {
                    handoff.start(spec, self.inner());
                }
            }
        }
        true
    }

    /// Runs the next sub-session on `inner`. One already running finishes on its own runner.
    pub(crate) fn swap(&self, inner: Arc<dyn SubSessionRunner>) {
        *self.inner.write().expect("unpoisoned") = inner;
    }
}

impl SubSessionRunner for HandedOff {
    fn run(&self, spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply> {
        if spec.job.is_some() && spec.session.is_none() {
            self.handoff.fail_quietly(
                spec,
                String::from(
                    "cannot continue that job: either it is still running or its session cannot be resumed",
                ),
            );
            return Box::pin(std::future::pending());
        }
        self.handoff.delegated.handed(&spec);
        let place = self.fleet.place(spec.provider.as_deref());
        if spec.job.is_some()
            && spec.provider.is_none()
            && let Some(expected_pc) = spec.pc.as_deref()
            && !self.fleet.place_matches(&place, expected_pc)
        {
            self.handoff.fail(
                spec,
                String::from(
                    "cannot continue that job: the PC that ran its session is no longer the only provider host",
                ),
            );
            return Box::pin(std::future::pending());
        }
        match place {
            Place::Here => self.handoff.start(spec, self.inner()),
            Place::There(key) => self.handoff.offer(key, spec),
            Place::Nowhere(why) => self.handoff.fail(spec, why),
        }
        Box::pin(std::future::pending())
    }
}

struct Failing(String);

impl SubSessionRunner for Failing {
    fn run(&self, _spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply> {
        let why = self.0.clone();
        Box::pin(async move { SubSessionOutcome::Failed(why).into() })
    }
}

fn spec_json(spec: &SubSessionSpec) -> Value {
    json!({
        "id": spec.id,
        "title": spec.title,
        "brief": spec.brief,
        "folder": spec.folder,
        "provider": spec.provider,
        "pc": spec.pc,
        "job": spec.job,
        "session": spec.session,
        "topic": spec.topic,
    })
}

fn spec_of(sent: &Value) -> Option<SubSessionSpec> {
    let text = |name: &str| sent.get(name).and_then(Value::as_str).map(str::to_owned);
    Some(SubSessionSpec {
        id: text("id").unwrap_or_default(),
        title: text("title")?,
        brief: text("brief")?,
        folder: text("folder"),
        provider: text("provider"),
        pc: text("pc"),
        job: text("job"),
        session: text("session"),
        topic: text("topic"),
    })
}

/// The message that carries a result to another PC.
pub(crate) fn message(
    spec: &SubSessionSpec,
    outcome: &SubSessionOutcome,
    session: Option<&str>,
) -> Value {
    let (finished, text) = match outcome {
        SubSessionOutcome::Finished(text) => (true, text),
        SubSessionOutcome::Failed(text) => (false, text),
    };
    let mut message = spec_json(spec);
    message["kind"] = json!(RETURNED);
    message["finished"] = json!(finished);
    message["text"] = json!(text);
    if let Some(session) = session {
        message["returned_session"] = json!(session);
    }
    message
}

/// The result a message from another PC carries, if it is one.
pub(crate) fn heard(
    message: &Value,
) -> Option<(SubSessionSpec, SubSessionOutcome, Option<String>)> {
    if message.get("kind").and_then(Value::as_str) != Some(RETURNED) {
        return None;
    }
    let spec = spec_of(message)?;
    let said = message.get("text").and_then(Value::as_str)?.to_owned();
    let outcome = if message.get("finished").and_then(Value::as_bool)? {
        SubSessionOutcome::Finished(said)
    } else {
        SubSessionOutcome::Failed(said)
    };
    let session = message
        .get("returned_session")
        .and_then(Value::as_str)
        .map(str::to_owned);
    Some((spec, outcome, session))
}

#[cfg(test)]
#[path = "handoff.test.rs"]
mod tests;
