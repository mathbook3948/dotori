//! Sub-sessions that outlive the main session on this PC. Each runs as a task of the daemon, not
//! of the agent, so when the main session moves to another PC the work goes on, and its result
//! goes to whichever PC runs the main session then, this one included.
//!
//! A job for another PC's provider goes to that PC in two steps. This PC offers it; that PC says
//! it is ready, or why not; this PC says go, and only then does that PC start it. Any of these
//! words may be lost with the line that carried it, so this PC says its word again until that PC
//! answers it, and that PC answers a word it hears again as it did the first time, starting the
//! job once. That PC may also not know yet which PC runs the main session, as while the PCs link
//! again, so its refusal for that reason is final only once the offer has had its wait. Each side gives up after a wait on its own clock: this PC records the job failed
//! when no answer to the offer comes, and that PC records it dropped when no go comes. So a job
//! this PC failed never starts there, and a job that never starts never stays open. That PC waits
//! for the go longer than this PC waits for the ready, so a go sent just before this PC would
//! have given up still finds the job. This PC says go for as long as that PC is one of the
//! owner's: a PC that was off meanwhile either recorded how the job ended or, having started again
//! without it, refuses the go, and only that refusal ends the job. So that PC never forgets that
//! it took an offer, and keeps no more of it than that. A PC that runs a dotori from before words were said again
//! is told each word once.
//!
//! A stop for a job on another PC waits for that PC's answer, so a stop nobody took never counts
//! as one that worked. Words said to a job that runs elsewhere go the same way.

use std::collections::HashMap;
use std::hash::DefaultHasher;
use std::hash::Hash;
use std::hash::Hasher;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::RwLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::SystemTime;

use dotori_connectors::attachment::ResultFilesForm;
use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::hub::Hub;
use dotori_core::BoxFuture;
use dotori_core::clock::now_ms;
use dotori_core::conversation::Entry;
use dotori_core::record::Record;
use dotori_core::record::RecordStore;
use dotori_core::runtime::Delivered;
use dotori_core::runtime::Returns;
use dotori_core::sub_session::CUT_OFF;
use dotori_core::sub_session::JobLine;
use dotori_core::sub_session::ResultFiles;
use dotori_core::sub_session::SAY_TO_JOB;
use dotori_core::sub_session::STOP_JOB;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionReply;
use dotori_core::sub_session::SubSessionRunner;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::sub_session::Told;
use dotori_core::sub_session::Untold;
use dotori_core::sub_session::open_here;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_link::window::JobLimit;
use dotori_link::window::JobNow;
use dotori_link::window::JobRan;
use serde::Deserialize;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::task::AbortHandle;
use tokio::time;

use crate::confirm::Asking;
use crate::delegated::Delegated;
use crate::file_relay::FileRelay;
use crate::fleet::Fleet;
use crate::fleet::Place;
use crate::judge;
use crate::main_session::Linked;
use crate::main_session::Route;
use crate::outbound::Outbound;
use crate::topics::MAX_SEND_CHARS;

/// The kind of message that carries a sub-session's result to the PC running the main session.
pub(crate) const RETURNED: &str = "sub_session_returned";
const OFFER: &str = "delegate_offer";
const READY: &str = "delegate_ready";
const REFUSED: &str = "delegate_refused";
const GO: &str = "delegate_go";
const WITHDRAWN: &str = "delegate_withdrawn";
const TAKEN: &str = "delegate_taken";
const STOP: &str = "delegate_stop";
const STOP_ANSWERED: &str = "delegate_stop_answered";
const TELL: &str = "delegate_tell";
const TELL_ANSWERED: &str = "delegate_tell_answered";
const WORDS: [&str; 10] = [
    OFFER,
    READY,
    REFUSED,
    GO,
    WITHDRAWN,
    TAKEN,
    STOP,
    STOP_ANSWERED,
    TELL,
    TELL_ANSWERED,
];
const FOR_NOW: &str = "for_now";
const SAY_AGAIN: Duration = Duration::from_secs(2);
const AWAY_LOOK: Duration = Duration::from_secs(30);
const AWAY_LOOKS: u32 = 10;
const RETRY: Duration = Duration::from_secs(1);
const FORWARD_TRIES: usize = 120;
const READY_WAIT: Duration = Duration::from_secs(30);
const GO_WAIT: Duration = Duration::from_secs(60);
const STOP_WAIT: Duration = Duration::from_secs(10);
const TELL_WAIT: Duration = Duration::from_secs(10);
const TELL_THERE_WAIT: Duration = Duration::from_secs(15);
const STARTED_AGAIN: &str = "dotori started again there, so the job is not running. What it may \
    have done until then stands. Check that before you start it again.";
const TAKEN_AWAY: &str = "the PC it was handed to is no longer one of the owner's PCs, and it \
    never said whether it started the job. What it may have done stands. Check that before you \
    start it again.";
const STOPPED_ON_REQUEST: &str = "stopped on request before it finished";

/// How a request to stop a job went.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Stopping {
    /// It ran on this PC and ends now.
    Here,
    /// It ran on another PC, which said it ends now.
    There,
    /// The PC that runs it is out of reach. The job counts as stopped from now on, and that PC ends
    /// it once it is back and reads so in the record.
    Later,
}

/// Why no job took a stop or words.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NoJob {
    Ended,
    Unknown,
    Unreachable,
}

/// Why words said to a job did not reach it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NotTold {
    NoJob(NoJob),
    NotStarted,
    /// Its agent takes no words while it works.
    Cannot,
    Refused,
    /// Its agent did not say in time that it took them, so they may have reached it or not.
    Unconfirmed,
}

/// A job with no result yet.
#[derive(Debug)]
pub(crate) struct OpenJob {
    pub(crate) spec: SubSessionSpec,
    /// The name of the PC it was handed to, once PCs are linked.
    pub(crate) pc: Option<String>,
    pub(crate) going: Going,
}

/// How a job with no result yet goes, as far as this PC knows.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Going {
    NotStarted,
    Running(JobNow),
    /// It ended, and its result is on its way.
    Ended,
    /// Its PC told nothing of it, as an older dotori does not, or is not known, as for a job from
    /// before PCs were written down.
    Untold,
    /// Its PC is not linked now, so how it goes is known only as last told, if at all.
    OutOfReach(Option<JobNow>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum LocalStop {
    Stopping,
    Ending,
    Absent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum LocalTell {
    Told,
    AfterAnswer,
    Ending,
    NotStarted,
    Cannot,
    Refused,
    Unconfirmed,
    Absent,
}

impl From<Result<Told, Untold>> for LocalTell {
    fn from(went: Result<Told, Untold>) -> Self {
        match went {
            Ok(Told::Now) => Self::Told,
            Ok(Told::AfterAnswer) => Self::AfterAnswer,
            Err(Untold::Ended) => Self::Ending,
            Err(Untold::Cannot) => Self::Cannot,
            Err(Untold::Refused) => Self::Refused,
        }
    }
}

impl LocalTell {
    fn told(self) -> Result<Told, NotTold> {
        match self {
            Self::Told => Ok(Told::Now),
            Self::AfterAnswer => Ok(Told::AfterAnswer),
            Self::Ending => Err(NotTold::NoJob(NoJob::Ended)),
            Self::Absent => Err(NotTold::NoJob(NoJob::Unknown)),
            Self::NotStarted => Err(NotTold::NotStarted),
            Self::Cannot => Err(NotTold::Cannot),
            Self::Refused => Err(NotTold::Refused),
            Self::Unconfirmed => Err(NotTold::Unconfirmed),
        }
    }
}

type Answer = (String, Value);

type Went = oneshot::Receiver<Result<Told, Untold>>;

async fn heard_back(told: Result<Went, LocalTell>) -> LocalTell {
    match told {
        Ok(went) => match time::timeout(TELL_WAIT, went).await {
            Ok(Ok(went)) => went.into(),
            Ok(Err(_)) => LocalTell::Ending,
            Err(_) => LocalTell::Unconfirmed,
        },
        Err(untold) => untold,
    }
}

struct Asked {
    pc: String,
    spec: SubSessionSpec,
    went: bool,
    refused: Option<String>,
}

struct Offered {
    said: u64,
    waiting: Option<SubSessionSpec>,
}

impl Offered {
    fn new(spec: SubSessionSpec) -> Self {
        Self {
            said: said(&spec),
            waiting: Some(spec),
        }
    }
}

fn said(spec: &SubSessionSpec) -> u64 {
    let mut hasher = DefaultHasher::new();
    spec_json(spec).to_string().hash(&mut hasher);
    hasher.finish()
}

struct Run {
    id: u64,
    spec: SubSessionSpec,
    settling: AbortHandle,
    work: Option<AbortHandle>,
    line: JobLine,
}

/// Runs sub-sessions as tasks of the daemon and brings each result to the agent that runs the
/// main session: the one here, or, once this PC no longer runs it, the one on the PC that does,
/// after recording the result here as the PC that started it.
#[derive(Default)]
pub(crate) struct Handoff {
    running: Mutex<Vec<Run>>,
    next: AtomicU64,
    current: Mutex<Option<Returns>>,
    peers: OnceLock<(Linked, Arc<dyn RecordStore>)>,
    quitting: AtomicBool,
    asks: AtomicU64,
    asked: Mutex<HashMap<u64, Asked>>,
    offered: Mutex<HashMap<(String, u64), Offered>>,
    remote: Mutex<HashMap<String, String>>,
    answers: Mutex<HashMap<u64, mpsc::UnboundedSender<Answer>>>,
    delegated: Arc<Delegated>,
    files: OnceLock<Arc<FileRelay>>,
}

impl Handoff {
    /// Shows the windows how each job runs through `delegated`.
    pub(crate) fn new(delegated: Arc<Delegated>) -> Self {
        Self {
            delegated,
            asks: AtomicU64::new(now_ms().cast_unsigned()),
            ..Self::default()
        }
    }

    /// Lets results go to the other PCs once they are linked, recording them in `records` first.
    pub(crate) fn link(&self, linked: Linked, records: Arc<dyn RecordStore>) {
        let _ = self.peers.set((linked, records));
    }

    /// Lets the files other PCs' jobs left come here through `files`.
    pub(crate) fn bring_files_with(&self, files: Arc<FileRelay>) {
        let _ = self.files.set(files);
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
            .map(|run| run.spec.clone())
            .collect()
    }

    /// Stops passing results on, as dotori stops on this PC: the agent records what is left as
    /// stopped. Call before the agent shuts down.
    pub(crate) fn quit(&self) {
        self.quitting.store(true, Ordering::SeqCst);
    }

    /// Ends every sub-session still running. Call after the agent shut down.
    pub(crate) fn stop_all(&self) {
        for run in self.running.lock().expect("unpoisoned").drain(..) {
            run.settling.abort();
            if let Some(work) = run.work {
                work.abort();
            }
            let stopped = SubSessionOutcome::Failed(String::from(CUT_OFF));
            self.delegated.ended(&run.spec, &stopped);
        }
    }

    /// The jobs with no result yet that dotori handed out in any topic, on whichever PC they run,
    /// or `None` while no agent runs here. A job on a PC the owner took away is none of them.
    pub(crate) async fn open_jobs(&self) -> Option<Vec<OpenJob>> {
        let open = self.current()?.open_jobs().await?;
        let hub = self.peers.get().map(|(linked, _)| &linked.hub);
        let approved = hub.map(|hub| hub.approved()).unwrap_or_default();
        let reached: Vec<String> = hub
            .map(|hub| hub.linked().into_iter().map(|(pc, _)| pc).collect())
            .unwrap_or_default();
        let jobs = open.into_iter().filter_map(|spec| {
            let elsewhere = spec
                .pc
                .as_ref()
                .filter(|pc| hub.is_some_and(|hub| hub.own() != pc.as_str()));
            if elsewhere.is_some_and(|pc| !approved.contains(pc)) {
                return None;
            }
            let going = self.going(&spec, elsewhere.map(|pc| reached.contains(pc)));
            let pc = hub.zip(spec.pc.as_deref()).map(|(hub, pc)| hub.name_of(pc));
            Some(OpenJob { spec, pc, going })
        });
        Some(jobs.collect())
    }

    /// Has the main session here tell the owner of each job whose PC stays out of reach. The time
    /// is counted in looks, so that one this PC slept through does not count.
    pub(crate) async fn tell_of_away(self: Arc<Self>) {
        let mut away: Vec<(SubSessionSpec, u32)> = Vec::new();
        loop {
            time::sleep(AWAY_LOOK).await;
            self.look_for_away(&mut away).await;
        }
    }

    async fn look_for_away(&self, away: &mut Vec<(SubSessionSpec, u32)>) {
        let before = std::mem::take(away);
        for OpenJob { spec, pc, going } in self.open_jobs().await.unwrap_or_default() {
            if !matches!(going, Going::OutOfReach(_)) {
                continue;
            }
            let looks = before
                .iter()
                .find(|(known, _)| *known == spec)
                .map_or(1, |(_, looks)| looks.saturating_add(1));
            if looks >= AWAY_LOOKS
                && let (Some(returns), Some(pc)) = (self.current(), pc)
            {
                returns.away(spec.clone(), pc).await;
            }
            away.push((spec, looks));
        }
    }

    fn going(&self, spec: &SubSessionSpec, elsewhere: Option<bool>) -> Going {
        let waits = {
            let asked = self.asked.lock().expect("unpoisoned");
            asked
                .values()
                .any(|asked| !asked.went && asked.spec == *spec)
        };
        if waits {
            return Going::NotStarted;
        }
        let now = self.delegated.now(spec.card_id());
        match (elsewhere, now) {
            (Some(false), now) => Going::OutOfReach(now.filter(|now| now.ended.is_none())),
            (_, Some(now)) if now.ended.is_some() => Going::Ended,
            (_, Some(now)) => Going::Running(now),
            (None, None) if spec.pc.is_some() || self.peers.get().is_none() => Going::NotStarted,
            (_, None) => Going::Untold,
        }
    }

    /// Ends the job whose card id is `job`, wherever it runs. Its result reaches the main session
    /// marked stopped, as any result does. A job that already ended or never was says so, and so
    /// does one whose PC does not answer, as one that is off or runs an older dotori.
    pub(crate) async fn stop(self: &Arc<Self>, job: &str) -> Result<Stopping, NoJob> {
        if job.is_empty() {
            return Err(NoJob::Unknown);
        }
        match self.stop_here(job) {
            LocalStop::Stopping => return Ok(Stopping::Here),
            LocalStop::Ending => return Err(NoJob::Ended),
            LocalStop::Absent => {}
        }
        let word = json!({ "kind": STOP, "job": job });
        let answer = self.ask_there(job, &word, STOP_WAIT, LocalStop::Absent);
        match answer.await {
            Ok(LocalStop::Stopping) => Ok(Stopping::There),
            Ok(LocalStop::Ending | LocalStop::Absent) => Err(NoJob::Ended),
            Err(NoJob::Unreachable) if self.stop_out_of_reach(job).await => Ok(Stopping::Later),
            Err(why) => Err(why),
        }
    }

    async fn stop_out_of_reach(self: &Arc<Self>, job: &str) -> bool {
        let open = self.open_jobs().await.unwrap_or_default();
        let away = open
            .into_iter()
            .find(|open| open.spec.card_id() == job && matches!(open.going, Going::OutOfReach(_)));
        let Some(away) = away else {
            return false;
        };
        self.remote.lock().expect("unpoisoned").remove(job);
        self.asked
            .lock()
            .expect("unpoisoned")
            .retain(|_, asked| asked.spec != away.spec);
        let stopped = SubSessionOutcome::Stopped(String::from(STOPPED_ON_REQUEST));
        self.end_unstarted(away.spec, stopped, true);
        true
    }

    fn stopped_elsewhere(&self, spec: &SubSessionSpec, outcome: &SubSessionOutcome) {
        let mut running = self.running.lock().expect("unpoisoned");
        running.retain(|run| {
            if run.spec != *spec || run.work.is_none() {
                return true;
            }
            run.settling.abort();
            if let Some(work) = &run.work {
                work.abort();
            }
            self.delegated.ended(spec, outcome);
            false
        });
    }

    /// Says `words` to the job whose card id is `job`, wherever it runs. It counts as told only
    /// once the PC that runs it says that its agent took the words or is sure to get them.
    pub(crate) async fn tell(&self, job: &str, words: &str) -> Result<Told, NotTold> {
        if job.is_empty() {
            return Err(NotTold::NoJob(NoJob::Unknown));
        }
        let here = heard_back(self.tell_here(job, words)).await;
        if here != LocalTell::Absent {
            return here.told();
        }
        let word = json!({ "kind": TELL, "job": job, "words": words });
        let answer = self.ask_there(job, &word, TELL_THERE_WAIT, LocalTell::Absent);
        answer.await.map_err(NotTold::NoJob)?.told()
    }

    fn tell_here(&self, job: &str, words: &str) -> Result<Went, LocalTell> {
        if job.is_empty() {
            return Err(LocalTell::Absent);
        }
        {
            let running = self.running.lock().expect("unpoisoned");
            let mut ending = false;
            for run in running.iter().filter(|run| run.spec.card_id() == job) {
                if run.work.as_ref().is_some_and(|work| !work.is_finished()) {
                    let told = run.line.tell(words.to_owned());
                    return told.map_err(|untold| Err(untold).into());
                }
                ending = true;
            }
            if ending {
                return Err(LocalTell::Ending);
            }
        }
        let asked = {
            let asked = self.asked.lock().expect("unpoisoned");
            asked
                .values()
                .any(|asked| !asked.went && asked.spec.card_id() == job)
        };
        let offered = {
            let offered = self.offered.lock().expect("unpoisoned");
            offered
                .values()
                .filter_map(|offered| offered.waiting.as_ref())
                .any(|spec| spec.card_id() == job)
        };
        Err(if asked || offered {
            LocalTell::NotStarted
        } else {
            LocalTell::Absent
        })
    }

    async fn ask_there<A: DeserializeOwned + PartialEq>(
        &self,
        job: &str,
        word: &Value,
        wait: Duration,
        absent: A,
    ) -> Result<A, NoJob> {
        let now = self.delegated.now(job);
        if matches!(&now, Some(now) if now.ended.is_some()) {
            self.remote.lock().expect("unpoisoned").remove(job);
            return Err(NoJob::Ended);
        }
        let runs_on = self.remote.lock().expect("unpoisoned").get(job).cloned();
        let nowhere = match (&runs_on, &now) {
            (Some(_), _) => NoJob::Ended,
            (None, Some(_)) => NoJob::Unreachable,
            (None, None) => NoJob::Unknown,
        };
        let Some((linked, _)) = self.peers.get() else {
            return Err(nowhere);
        };
        let asked = match runs_on {
            Some(pc) => vec![pc],
            None => linked.hub.linked().into_iter().map(|(pc, _)| pc).collect(),
        };
        match self
            .answer_from(&linked.hub, asked, word, wait, absent)
            .await
        {
            Some(Some(answer)) => Ok(answer),
            Some(None) => Err(nowhere),
            None => Err(NoJob::Unreachable),
        }
    }

    async fn answer_from<A: DeserializeOwned + PartialEq>(
        &self,
        hub: &Hub,
        pcs: Vec<String>,
        word: &Value,
        wait: Duration,
        absent: A,
    ) -> Option<Option<A>> {
        let ask = self.next.fetch_add(1, Ordering::SeqCst);
        let (answer, mut answers) = mpsc::unbounded_channel();
        {
            let mut waiting = self.answers.lock().expect("unpoisoned");
            waiting.retain(|_, waiting| !waiting.is_closed());
            waiting.insert(ask, answer);
        }
        let mut said = word.clone();
        said["ask"] = json!(ask);
        let mut silent = pcs;
        let mut all_reached = true;
        silent.retain(|pc| {
            let reached = hub.send(pc, said.clone());
            all_reached &= reached;
            reached
        });
        let heard = time::timeout(wait, async {
            while !silent.is_empty() {
                let (pc, answer) = answers.recv().await?;
                let Ok(answer) = serde_json::from_value::<A>(answer) else {
                    continue;
                };
                if !silent.contains(&pc) {
                    continue;
                }
                if answer != absent {
                    return Some(Some(answer));
                }
                silent.retain(|waiting| *waiting != pc);
            }
            all_reached.then_some(None)
        })
        .await;
        heard.ok().flatten()
    }

    fn stop_here(self: &Arc<Self>, job: &str) -> LocalStop {
        if job.is_empty() {
            return LocalStop::Absent;
        }
        {
            let running = self.running.lock().expect("unpoisoned");
            let mut settling = false;
            for run in running.iter().filter(|run| run.spec.card_id() == job) {
                if let Some(work) = run.work.as_ref() {
                    if !work.is_finished() {
                        work.abort();
                        return LocalStop::Stopping;
                    }
                    settling = true;
                }
            }
            if settling {
                return LocalStop::Ending;
            }
        }
        let stopped = SubSessionOutcome::Stopped(String::from(STOPPED_ON_REQUEST));
        let ask = {
            let asked = self.asked.lock().expect("unpoisoned");
            asked
                .iter()
                .find(|(_, asked)| !asked.went && asked.spec.card_id() == job)
                .map(|(ask, _)| *ask)
        };
        if let Some(asked) = ask.and_then(|ask| self.withdraw(ask)) {
            self.start(asked.spec, Arc::new(Ended(stopped)));
            return LocalStop::Stopping;
        }
        let offered = {
            let mut offered = self.offered.lock().expect("unpoisoned");
            offered
                .values_mut()
                .find(|offered| {
                    let waiting = offered.waiting.as_ref();
                    waiting.is_some_and(|spec| spec.card_id() == job)
                })
                .and_then(|offered| offered.waiting.take())
        };
        if let Some(spec) = offered {
            self.start(spec, Arc::new(Ended(stopped)));
            return LocalStop::Stopping;
        }
        LocalStop::Absent
    }

    fn still_runs(&self, job: &str) -> bool {
        let here = self.running().iter().any(|spec| spec.card_id() == job);
        let handed = {
            let asked = self.asked.lock().expect("unpoisoned");
            asked.values().any(|asked| asked.spec.card_id() == job)
        };
        let shown = self.delegated.now(job);
        here || handed || shown.is_some_and(|now| now.ended.is_none())
    }

    fn done(&self, id: u64) {
        self.running
            .lock()
            .expect("unpoisoned")
            .retain(|run| run.id != id);
    }

    fn current(&self) -> Option<Returns> {
        self.current.lock().expect("unpoisoned").clone()
    }

    async fn settle(
        &self,
        id: u64,
        spec: SubSessionSpec,
        reply: SubSessionReply,
        notify_card: bool,
    ) {
        if notify_card {
            self.delegated.settled(&spec, &reply);
        }
        let mut recorded = false;
        loop {
            if self.quitting.load(Ordering::SeqCst) {
                return;
            }
            if let Some(returns) = self.current() {
                match returns
                    .deliver(spec.clone(), reply.clone(), !recorded)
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
                        outcome: reply.outcome.clone(),
                        session: reply.session.clone(),
                        files: reply.files.clone(),
                        ran: reply.ran.clone(),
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
                    && linked.hub.send(&main, message(&spec, &reply))
                {
                    return;
                }
            }
            time::sleep(RETRY).await;
        }
    }

    fn ended_there(&self, spec: &SubSessionSpec, reply: &SubSessionReply) {
        self.remote
            .lock()
            .expect("unpoisoned")
            .remove(spec.card_id());
        self.asked
            .lock()
            .expect("unpoisoned")
            .retain(|_, asked| asked.spec != *spec);
        if spec.job.is_none() || spec.session.is_some() {
            self.delegated.settled(spec, reply);
        }
    }

    /// Shows a result another PC recorded to the agent running the main session, here or on the
    /// PC that runs it now, for a while.
    pub(crate) async fn show(&self, spec: SubSessionSpec, reply: SubSessionReply) {
        self.ended_there(&spec, &reply);
        let mut brought: Option<ResultFiles> = None;
        for _ in 0..FORWARD_TRIES {
            if self.current().is_some() && brought.is_none() {
                brought = Some(self.bring(&spec, reply.files.clone()).await);
            }
            if let (Some(returns), Some(files)) = (self.current(), &brought) {
                match returns
                    .deliver(
                        spec.clone(),
                        SubSessionReply {
                            files: files.clone(),
                            ..reply.clone()
                        },
                        false,
                    )
                    .await
                {
                    Delivered::Taken | Delivered::NotOpen => return,
                    Delivered::Gone => {}
                }
            } else if let Some((linked, _)) = self.peers.get()
                && let Some(main) = linked.main_pc()
                && main != linked.own
                && linked.hub.send(&main, message(&spec, &reply))
            {
                return;
            }
            time::sleep(RETRY).await;
        }
    }

    async fn bring(&self, spec: &SubSessionSpec, files: ResultFiles) -> ResultFiles {
        let (Some(relay), Some((linked, _)), Some(pc)) =
            (self.files.get(), self.peers.get(), spec.pc.as_deref())
        else {
            return files;
        };
        if files.kept.is_empty() || pc == linked.own {
            return files;
        }
        relay.bring_results(pc, &spec.id, files).await
    }

    /// Shows the agent here what other PCs recorded without telling it: a call the PC that ran the
    /// main session before finished only after the main session moved here, a job that ended with the dotori it ran in,
    /// and what came of a card. Tells `route` what the owner said that they heard.
    pub(crate) async fn show_late(
        &self,
        mut arrivals: mpsc::UnboundedReceiver<Record>,
        asking: &Arc<Asking>,
        route: &Route,
    ) {
        while let Some(record) = arrivals.recv().await {
            let (call, result) = match record.entry {
                Entry::ToolReturned { call, result } => (call, result),
                Entry::Card(step) => {
                    asking.arrived(step);
                    continue;
                }
                Entry::Heard { message, .. } => {
                    route.recorded(&message.id);
                    continue;
                }
                Entry::SubSessionReturned {
                    spec,
                    outcome: SubSessionOutcome::Failed(why),
                    session,
                    files,
                    ran,
                } if why == CUT_OFF => {
                    if self
                        .peers
                        .get()
                        .is_some_and(|(linked, _)| linked.runs_main())
                    {
                        self.show(
                            spec,
                            SubSessionReply {
                                outcome: SubSessionOutcome::Failed(why),
                                session,
                                files,
                                ran,
                            },
                        )
                        .await;
                    }
                    continue;
                }
                Entry::SubSessionReturned {
                    spec,
                    outcome,
                    session,
                    files,
                    ran,
                } => {
                    if matches!(outcome, SubSessionOutcome::Stopped(_)) {
                        self.stopped_elsewhere(&spec, &outcome);
                    }
                    let reply = SubSessionReply {
                        outcome,
                        session,
                        files,
                        ran,
                    };
                    self.show_recorded(spec, reply).await;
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

    async fn show_recorded(&self, spec: SubSessionSpec, reply: SubSessionReply) {
        let mut brought: Option<ResultFiles> = None;
        while self
            .peers
            .get()
            .is_some_and(|(linked, _)| linked.runs_main())
        {
            if self.current().is_some() && brought.is_none() {
                brought = Some(self.bring(&spec, reply.files.clone()).await);
            }
            if let (Some(returns), Some(files)) = (self.current(), &brought) {
                let delivered = returns
                    .deliver(
                        spec.clone(),
                        SubSessionReply {
                            files: files.clone(),
                            ..reply.clone()
                        },
                        false,
                    )
                    .await;
                match delivered {
                    Delivered::Taken => return self.ended_there(&spec, &reply),
                    Delivered::NotOpen => return,
                    Delivered::Gone => {}
                }
            }
            time::sleep(RETRY).await;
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
                        files: ResultFiles::default(),
                        ran: None,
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
        self.start(spec, Arc::new(Ended(SubSessionOutcome::Failed(why))));
    }

    fn fail_quietly(self: &Arc<Self>, spec: SubSessionSpec, why: String) {
        self.end_unstarted(spec, SubSessionOutcome::Failed(why), false);
    }

    fn end_unstarted(
        self: &Arc<Self>,
        spec: SubSessionSpec,
        outcome: SubSessionOutcome,
        on_card: bool,
    ) {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let handoff = Arc::clone(self);
        let running = spec.clone();
        let mut held = self.running.lock().expect("unpoisoned");
        let task = tokio::spawn(async move {
            handoff.settle(id, spec, outcome.into(), on_card).await;
        });
        held.push(Run {
            id,
            spec: running,
            settling: task.abort_handle(),
            work: None,
            line: JobLine::new().0,
        });
    }

    fn offer(self: &Arc<Self>, key: String, spec: SubSessionSpec, answers_again: bool) {
        let Some((linked, _)) = self.peers.get() else {
            self.fail(spec, String::from("this PC is linked to no other PC"));
            return;
        };
        let ask = self.asks.fetch_add(1, Ordering::SeqCst);
        let name = linked.hub.name_of(&key);
        self.asked.lock().expect("unpoisoned").insert(
            ask,
            Asked {
                pc: key,
                spec,
                went: false,
                refused: None,
            },
        );
        let sent = self.say(ask);
        let handoff = Arc::clone(self);
        tokio::spawn(async move {
            if answers_again {
                handoff.say_until_answered(ask).await;
            } else if sent {
                time::sleep(READY_WAIT).await;
            }
            if let Some(asked) = handoff.withdraw(ask) {
                let why = asked.refused.unwrap_or_else(|| {
                    format!(
                        "{name} did not answer, so the job never started and is not running. Hand \
                         it out again as a new job if it is still needed."
                    )
                });
                handoff.fail(asked.spec, why);
            }
        });
    }

    fn say(&self, ask: u64) -> bool {
        let said = {
            let asked = self.asked.lock().expect("unpoisoned");
            asked.get(&ask).map(|asked| {
                let word = if asked.went {
                    json!({ "kind": GO, "ask": ask })
                } else {
                    json!({ "kind": OFFER, "ask": ask, "spec": spec_json(&asked.spec) })
                };
                (asked.pc.clone(), word)
            })
        };
        said.zip(self.peers.get())
            .is_some_and(|((pc, word), (linked, _))| linked.hub.send(&pc, word))
    }

    async fn say_until_answered(self: &Arc<Self>, ask: u64) {
        let offered = time::Instant::now();
        loop {
            time::sleep(SAY_AGAIN).await;
            let went = {
                let asked = self.asked.lock().expect("unpoisoned");
                asked.get(&ask).map(|asked| asked.went)
            };
            match went {
                None => return,
                Some(false) if offered.elapsed() >= READY_WAIT => return,
                Some(_) if self.quitting.load(Ordering::SeqCst) => return,
                Some(true) if self.taken_away(ask) => return,
                Some(_) => {
                    self.say(ask);
                }
            }
        }
    }

    fn taken_away(self: &Arc<Self>, ask: u64) -> bool {
        let Some((linked, _)) = self.peers.get() else {
            return false;
        };
        let approved = linked.hub.approved();
        let spec = {
            let mut asked = self.asked.lock().expect("unpoisoned");
            if asked
                .get(&ask)
                .is_none_or(|asked| approved.contains(&asked.pc))
            {
                return false;
            }
            asked.remove(&ask).map(|asked| asked.spec)
        };
        if let Some(spec) = spec {
            self.remote
                .lock()
                .expect("unpoisoned")
                .remove(spec.card_id());
            self.fail(spec, String::from(TAKEN_AWAY));
        }
        true
    }

    fn withdraw(&self, ask: u64) -> Option<Asked> {
        let withdrawn = {
            let mut asked = self.asked.lock().expect("unpoisoned");
            if asked.get(&ask).is_none_or(|asked| asked.went) {
                return None;
            }
            asked.remove(&ask)?
        };
        if let Some((linked, _)) = self.peers.get() {
            linked
                .hub
                .send(&withdrawn.pc, json!({ "kind": WITHDRAWN, "ask": ask }));
        }
        Some(withdrawn)
    }

    fn refused_for_now(&self, key: &str, ask: u64, why: String) {
        let mut asked = self.asked.lock().expect("unpoisoned");
        if let Some(asked) = asked.get_mut(&ask).filter(|asked| asked.pc == key) {
            asked.refused = Some(why);
        }
    }

    fn take_asked(&self, key: &str, ask: u64) -> Option<SubSessionSpec> {
        let mut asked = self.asked.lock().expect("unpoisoned");
        if asked.get(&ask).is_some_and(|asked| asked.pc == key) {
            asked.remove(&ask).map(|asked| asked.spec)
        } else {
            None
        }
    }

    fn go(&self, key: &str, ask: u64, answers_again: bool) {
        {
            let mut asked = self.asked.lock().expect("unpoisoned");
            let Some(asked) = asked
                .get_mut(&ask)
                .filter(|asked| asked.pc == key && !asked.went)
            else {
                return;
            };
            asked.went = true;
            let card = asked.spec.card_id();
            if !card.is_empty() {
                self.remote
                    .lock()
                    .expect("unpoisoned")
                    .insert(card.to_owned(), key.to_owned());
            }
        }
        self.say(ask);
        if !answers_again {
            self.take_asked(key, ask);
        }
    }

    fn take_offered(&self, key: &str, ask: u64) -> Option<SubSessionSpec> {
        self.offered
            .lock()
            .expect("unpoisoned")
            .get_mut(&(key.to_owned(), ask))?
            .waiting
            .take()
    }

    fn waits(&self, key: &str, ask: u64) -> Option<bool> {
        self.offered
            .lock()
            .expect("unpoisoned")
            .get(&(key.to_owned(), ask))
            .map(|offered| offered.waiting.is_some())
    }

    fn start(self: &Arc<Self>, spec: SubSessionSpec, inner: Arc<dyn SubSessionRunner>) {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let handoff = Arc::clone(self);
        let running = spec.clone();
        let mut held = self.running.lock().expect("unpoisoned");
        self.delegated.started(&spec);
        let (line, inbox) = JobLine::new();
        let session = line.session_kept();
        let work = {
            let spec = spec.clone();
            tokio::spawn(async move { inner.run_reached(spec, inbox).await })
        };
        let stops = work.abort_handle();
        let task = tokio::spawn(async move {
            let mut reply = work.await.unwrap_or_else(|error| {
                if error.is_cancelled() {
                    SubSessionReply {
                        session: session.get().filter(|_| spec.can_be_continued()),
                        ..SubSessionOutcome::Stopped(String::from(STOPPED_ON_REQUEST)).into()
                    }
                } else {
                    SubSessionOutcome::Failed(format!("the sub-session broke down: {error}")).into()
                }
            });
            handoff.delegated.ended(&spec, &reply.outcome);
            if reply.ran.is_none() {
                let shown = handoff.delegated.now(spec.card_id());
                reply.ran = shown.and_then(|now| now.ran).map(JobRan::into_ran);
            }
            handoff.settle(id, spec, reply, true).await;
        });
        held.push(Run {
            id,
            spec: running,
            settling: task.abort_handle(),
            work: Some(stops),
            line,
        });
    }
}

/// Whether `heard` is a word two PCs say to hand a job over or to stop one. None of them waits for
/// the disk, so whoever hears them takes them apart from what does.
pub(crate) fn of_a_job(heard: &Heard) -> bool {
    let kind = heard.message.get("kind").and_then(Value::as_str);
    kind.is_some_and(|kind| WORDS.contains(&kind))
}

/// The sub-session runner the agent sees. It starts the real one through `Handoff`, whose result
/// reaches the agent through `Returns`, so the future the agent waits on never ends by itself.
pub(crate) struct HandedOff {
    handoff: Arc<Handoff>,
    inner: RwLock<Arc<dyn SubSessionRunner>>,
    fleet: Arc<Fleet>,
    outbound: OnceLock<Arc<Outbound>>,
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
            outbound: OnceLock::new(),
        }
    }

    /// Lets `outbound` keep a job from starting.
    pub(crate) fn checked_by(&self, outbound: Arc<Outbound>) {
        let _ = self.outbound.set(outbound);
    }

    fn inner(&self) -> Arc<dyn SubSessionRunner> {
        Arc::clone(&self.inner.read().expect("unpoisoned"))
    }

    /// Hears every word of `heard` that is about a job, in the order they came.
    pub(crate) async fn hear_all(self: Arc<Self>, mut heard: mpsc::UnboundedReceiver<Heard>) {
        while let Some(heard) = heard.recv().await {
            self.hear(&heard);
        }
    }

    /// Answers another PC's offer of a job, its go, its withdrawal and a stop, and takes the
    /// answers to this PC's offers. Says whether `heard` was one of them.
    pub(crate) fn hear(&self, heard: &Heard) -> bool {
        let kind = heard.message.get("kind").and_then(Value::as_str);
        if kind == Some(STOP) {
            self.answer_stop(heard);
            return true;
        }
        if kind == Some(TELL) {
            self.answer_tell(heard);
            return true;
        }
        if matches!(kind, Some(STOP_ANSWERED | TELL_ANSWERED)) {
            self.take_answer(heard);
            return true;
        }
        if !of_a_job(heard) {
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
                if let Some(spec) = heard.message.get("spec").and_then(spec_of) {
                    self.answer_offer(linked, heard, ask, spec);
                }
            }
            Some(READY) => {
                let answers_again = self.fleet.answers_again(&heard.public_key);
                handoff.go(&heard.public_key, ask, answers_again);
            }
            Some(REFUSED) => {
                let why = heard.message.get("why").and_then(Value::as_str);
                let why = format!("{} refused: {}", heard.device, why.unwrap_or("refused"));
                if heard.message.get(FOR_NOW).and_then(Value::as_bool) == Some(true) {
                    handoff.refused_for_now(&heard.public_key, ask, why);
                } else if let Some(spec) = handoff.take_asked(&heard.public_key, ask) {
                    handoff.fail(spec, why);
                }
            }
            Some(TAKEN) => {
                handoff.take_asked(&heard.public_key, ask);
            }
            Some(WITHDRAWN) => {
                handoff.take_offered(&heard.public_key, ask);
            }
            _ => {
                let known = handoff.waits(&heard.public_key, ask).is_some();
                if let Some(spec) = handoff.take_offered(&heard.public_key, ask) {
                    handoff.start(spec, self.inner());
                }
                let answer = if known {
                    json!({ "kind": TAKEN, "ask": ask })
                } else {
                    json!({ "kind": REFUSED, "ask": ask, "why": STARTED_AGAIN })
                };
                linked.hub.send(&heard.public_key, answer);
            }
        }
        true
    }

    fn answer_offer(&self, linked: &Linked, heard: &Heard, ask: u64, spec: SubSessionSpec) {
        let handoff = &self.handoff;
        let from = &heard.public_key;
        let known = {
            let offered = handoff.offered.lock().expect("unpoisoned");
            offered
                .get(&(from.clone(), ask))
                .filter(|offered| offered.said == said(&spec))
                .map(|offered| offered.waiting.is_some())
        };
        if let Some(waiting) = known {
            let kind = if waiting { READY } else { TAKEN };
            linked.hub.send(from, json!({ "kind": kind, "ask": ask }));
            return;
        }
        let not_main = linked.main_pc().as_ref() != Some(from);
        let why = if not_main {
            Some("only the PC that runs the main session may hand out jobs")
        } else if self.fleet.place(spec.provider.as_deref()) != Place::Here {
            Some("that provider is not one of this PC's")
        } else {
            None
        };
        if let Some(why) = why {
            linked.hub.send(
                from,
                json!({ "kind": REFUSED, "ask": ask, "why": why, FOR_NOW: not_main }),
            );
            return;
        }
        handoff
            .offered
            .lock()
            .expect("unpoisoned")
            .insert((from.clone(), ask), Offered::new(spec));
        linked.hub.send(from, json!({ "kind": READY, "ask": ask }));
        let handoff = Arc::clone(handoff);
        let key = from.clone();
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

    fn answer_stop(&self, heard: &Heard) {
        let job = heard.message.get("job").and_then(Value::as_str);
        let ask = heard.message.get("ask").and_then(Value::as_u64);
        if let (Some(job), Some(ask)) = (job, ask)
            && let Some((linked, _)) = self.handoff.peers.get()
        {
            let (handoff, hub) = (Arc::clone(&self.handoff), Arc::clone(&linked.hub));
            let (job, asker) = (job.to_owned(), heard.public_key.clone());
            let mut answer = self.handoff.stop_here(&job);
            tokio::spawn(async move {
                if answer == LocalStop::Absent && handoff.stop_out_of_reach(&job).await {
                    answer = LocalStop::Stopping;
                }
                hub.send(
                    &asker,
                    json!({ "kind": STOP_ANSWERED, "ask": ask, "answer": answer }),
                );
            });
        }
    }

    fn answer_tell(&self, heard: &Heard) {
        let text = |name: &str| heard.message.get(name).and_then(Value::as_str);
        let ask = heard.message.get("ask").and_then(Value::as_u64);
        let (Some(job), Some(words), Some(ask)) = (text("job"), text("words"), ask) else {
            return;
        };
        let Some((linked, _)) = self.handoff.peers.get() else {
            return;
        };
        let told = self.handoff.tell_here(job, words);
        let hub = Arc::clone(&linked.hub);
        let from = heard.public_key.clone();
        tokio::spawn(async move {
            let answer = heard_back(told).await;
            hub.send(
                &from,
                json!({ "kind": TELL_ANSWERED, "ask": ask, "answer": answer }),
            );
        });
    }

    fn take_answer(&self, heard: &Heard) {
        let ask = heard.message.get("ask").and_then(Value::as_u64);
        if let (Some(ask), Some(answer)) = (ask, heard.message.get("answer"))
            && let Some(waiting) = self.handoff.answers.lock().expect("unpoisoned").get(&ask)
        {
            let _ = waiting.send((heard.public_key.clone(), answer.clone()));
        }
    }

    /// Runs the next sub-session on `inner`. One already running finishes on its own runner.
    pub(crate) fn swap(&self, inner: Arc<dyn SubSessionRunner>) {
        *self.inner.write().expect("unpoisoned") = inner;
    }
}

impl SubSessionRunner for HandedOff {
    fn run(&self, spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply> {
        if spec.job.is_some() && spec.session.is_none() {
            let why = if self.handoff.still_runs(spec.card_id()) {
                "that job has not ended yet, so nothing was added to it. Say it to the job with \
                 say_to_job, or continue it once its result arrives."
            } else {
                "that job kept no session to continue, as when it never started, so nothing \
                 started and nothing is running. Hand it out as a new job without `job` if it is \
                 still needed."
            };
            self.handoff.fail_quietly(spec, String::from(why));
            return Box::pin(std::future::pending());
        }
        if let Some(why) = self
            .outbound
            .get()
            .and_then(|outbound| outbound.stops_job(&spec.id))
        {
            self.handoff.fail_quietly(spec, judge::stopped(&why));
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
            Place::There(key) => {
                let answers_again = self.fleet.answers_again(&key);
                self.handoff.offer(key, spec, answers_again);
            }
            Place::Nowhere(why) => self.handoff.fail(spec, why),
        }
        Box::pin(std::future::pending())
    }
}

struct Ended(SubSessionOutcome);

impl SubSessionRunner for Ended {
    fn run(&self, _spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply> {
        let outcome = self.0.clone();
        Box::pin(async move { outcome.into() })
    }
}

/// The main session's toolbox with `stop_job` and `say_to_job` added while any provider is there to name.
pub(crate) struct RunningJobs {
    pub(crate) handoff: Arc<Handoff>,
    pub(crate) fleet: Arc<Fleet>,
    pub(crate) rest: Arc<dyn Toolbox>,
}

#[derive(Deserialize)]
struct StopInput {
    job: String,
}

#[derive(Deserialize)]
struct TellInput {
    job: String,
    message: String,
}

fn of_running_jobs(call: &ToolCall) -> bool {
    [STOP_JOB, SAY_TO_JOB].contains(&call.name.as_str())
}

fn no_job(job: &str, why: &NoJob) -> String {
    match why {
        NoJob::Ended => format!("job `{job}` already ended"),
        NoJob::Unknown => format!("no job has the id `{job}`"),
        NoJob::Unreachable => format!("the PC that runs job `{job}` did not answer"),
    }
}

async fn stop_job(handoff: &Arc<Handoff>, input: &StopInput) -> Result<String, String> {
    let job = input.job.trim();
    match handoff.stop(job).await {
        Ok(Stopping::Here) => Ok(format!(
            "Job `{job}` is stopping. Its result arrives as a message of its own."
        )),
        Ok(Stopping::There) => Ok(format!(
            "Job `{job}` is stopping on the PC that runs it. Its result arrives as a message of \
             its own."
        )),
        Ok(Stopping::Later) => Ok(format!(
            "The PC that runs job `{job}` is not connected now. The job counts as stopped from \
             now on, and that PC ends it once it is connected again. Until then it may still \
             work there, but no result of it arrives. Its stopped result arrives as a message of \
             its own, and the work can then be handed to another PC as a new job."
        )),
        Err(_) if job.is_empty() => Err(String::from("job must not be empty")),
        Err(why @ NoJob::Unreachable) => Err(format!(
            "{}, so it may still be running. If it did stop, its result arrives as a message of \
             its own.",
            no_job(job, &why)
        )),
        Err(why) => Err(no_job(job, &why)),
    }
}

async fn say_to_job(handoff: &Handoff, input: &TellInput) -> Result<String, String> {
    let job = input.job.trim();
    let words = input.message.trim();
    if job.is_empty() || words.is_empty() {
        return Err(String::from("job and message must not be empty"));
    }
    if words.chars().count() > MAX_SEND_CHARS {
        return Err(format!(
            "message must be at most {MAX_SEND_CHARS} characters"
        ));
    }
    match handoff.tell(job, words).await {
        Ok(Told::Now) => Ok(format!(
            "Job `{job}` got it and reads it once the tool it runs now ends."
        )),
        Ok(Told::AfterAnswer) => Ok(format!(
            "Job `{job}` waits for the owner's answer to a card now, and is handed it right after \
             that, unless it ends first."
        )),
        Err(NotTold::NoJob(NoJob::Ended)) => Err(format!(
            "job `{job}` already ended, so it did not get this. Once its result is here, continue \
             it with delegate and its `job` id if this is still needed."
        )),
        Err(NotTold::NoJob(why @ NoJob::Unreachable)) => Err(format!(
            "{}, so it is not known to have got this. That PC may be off, or run a dotori too old \
             for this.",
            no_job(job, &why)
        )),
        Err(NotTold::NoJob(why)) => Err(no_job(job, &why)),
        Err(NotTold::NotStarted) => Err(format!(
            "job `{job}` has not started yet, so it did not get this. Say it again once it runs."
        )),
        Err(NotTold::Cannot) => Err(format!(
            "the coding agent of job `{job}` takes no messages while it works, so it did not get \
             this. If this cannot wait for the result, stop the job with stop_job and, once its \
             stopped result is here, continue it with delegate and its `job` id. A job that was given no \
             folder starts over as a new one."
        )),
        Err(NotTold::Refused) => Err(format!(
            "the coding agent of job `{job}` turned this down, as when it is just finishing."
        )),
        Err(NotTold::Unconfirmed) => Err(format!(
            "the coding agent of job `{job}` did not confirm in time, so it may not have got this."
        )),
    }
}

fn input<T: DeserializeOwned>(call: &ToolCall) -> Result<T, ToolError> {
    serde_json::from_str(&call.input)
        .map_err(|error| ToolError::new(format!("invalid input: {error}")))
}

impl Toolbox for RunningJobs {
    fn specs(&self) -> Vec<ToolSpec> {
        let mut specs = self.rest.specs();
        if self.fleet.any() {
            specs.push(ToolSpec {
                name: ToolName::own(STOP_JOB),
                description: String::from(
                    "Stops a sub-session job that is still running, on whichever PC runs it, \
                     and ends its coding agent. Use it when the owner asks to stop a job or the \
                     job is no longer needed. Its result still arrives as a message of its own, \
                     marked stopped. What it already changed stays, and a job that was given a \
                     folder can then be continued with delegate.",
                ),
                input_schema: String::from(
                    r#"{"type":"object","properties":{"job":{"type":"string","description":"The job id the `delegate` call returned, or the `job` of a `<sub_session>`."}},"required":["job"],"additionalProperties":false}"#,
                ),
            });
            specs.push(ToolSpec {
                name: ToolName::own(SAY_TO_JOB),
                description: String::from(
                    "Says something to a sub-session job while it runs, on whichever PC runs it, \
                     to change its course or add what it needs to know. It goes on with the same \
                     work and reads this once the tool it runs now ends. It does not answer you: \
                     its one result still arrives as a message of its own. Some coding agents take \
                     nothing while they work, and the result of this call says so.",
                ),
                input_schema: String::from(
                    r#"{"type":"object","properties":{"job":{"type":"string","description":"The job id the `delegate` call returned, or the `job` list_jobs shows."},"message":{"type":"string","description":"What to tell it. It knows only its brief and what it did so far."}},"required":["job","message"],"additionalProperties":false}"#,
                ),
            });
        }
        specs
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        if !of_running_jobs(&call) {
            return self.rest.run(call);
        }
        Box::pin(async move {
            let told = if call.name == STOP_JOB {
                stop_job(&self.handoff, &input(&call)?).await
            } else {
                say_to_job(&self.handoff, &input(&call)?).await
            };
            told.map(ToolOutput::from).map_err(ToolError::new)
        })
    }

    fn waits_for_owner(&self, call: &ToolCall) -> bool {
        !of_running_jobs(call) && self.rest.waits_for_owner(call)
    }

    fn only_reads(&self, call: &ToolCall) -> bool {
        self.rest.only_reads(call)
    }

    fn holds_words(&self, call: &ToolCall) -> bool {
        of_running_jobs(call) || self.rest.holds_words(call)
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
        files: Vec::new(),
    })
}

/// The message that carries a result to another PC.
pub(crate) fn message(
    spec: &SubSessionSpec,
    SubSessionReply {
        outcome,
        session,
        files,
        ran,
    }: &SubSessionReply,
) -> Value {
    let mut message = spec_json(spec);
    message["kind"] = json!(RETURNED);
    message["finished"] = json!(matches!(outcome, SubSessionOutcome::Finished(_)));
    if matches!(outcome, SubSessionOutcome::Stopped(_)) {
        message["stopped"] = json!(true);
    }
    if matches!(outcome, SubSessionOutcome::NoModel(_)) {
        message["no_model"] = json!(true);
    }
    if let Some(limit) = JobLimit::of(outcome) {
        message["limit"] = json!(limit);
    }
    message["text"] = json!(outcome.text());
    if let Some(session) = session {
        message["returned_session"] = json!(session);
    }
    let files = ResultFilesForm::of(files);
    if !files.is_empty() {
        message["files"] = json!(files);
    }
    if let Some(ran) = ran {
        message["ran"] = json!(JobRan::of(ran));
    }
    message
}

/// The result a message from another PC carries, if it is one.
pub(crate) fn heard(message: &Value) -> Option<(SubSessionSpec, SubSessionReply)> {
    if message.get("kind").and_then(Value::as_str) != Some(RETURNED) {
        return None;
    }
    let spec = spec_of(message)?;
    let said = message.get("text").and_then(Value::as_str)?.to_owned();
    let outcome = if message.get("finished").and_then(Value::as_bool)? {
        SubSessionOutcome::Finished(said)
    } else if message.get("stopped").and_then(Value::as_bool) == Some(true) {
        SubSessionOutcome::Stopped(said)
    } else if message.get("no_model").and_then(Value::as_bool) == Some(true) {
        SubSessionOutcome::NoModel(said)
    } else {
        let limit = message
            .get("limit")
            .and_then(|limit| JobLimit::deserialize(limit).ok());
        JobLimit::ended(limit, said)
    };
    let session = message
        .get("returned_session")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let files = message
        .get("files")
        .and_then(|files| ResultFilesForm::deserialize(files).ok())
        .unwrap_or_default()
        .into_files();
    let ran = message
        .get("ran")
        .and_then(|ran| JobRan::deserialize(ran).ok())
        .map(JobRan::into_ran);
    Some((
        spec,
        SubSessionReply {
            outcome,
            session,
            files,
            ran,
        },
    ))
}

#[cfg(test)]
#[path = "handoff.test.rs"]
mod tests;
