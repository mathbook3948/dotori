//! Who does each one-PC-at-a-time job, such as running the main session. The PC that claims a
//! job first holds it and says so to the others every few seconds. When the others stop hearing
//! it, the first of them to claim takes over. A claim counts only once every linked PC agreed
//! to it, so two linked PCs that claim at once never both hold the job. No majority is asked:
//! two PCs cut off from each other can both hold a job until they link again, and then one
//! steps down.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;

use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::time;

use crate::peer::hub::Heard;
use crate::peer::hub::Hub;

/// How often a holder says it still holds its jobs.
pub const RENEW: Duration = Duration::from_secs(5);
/// How long a job stays with a PC no one has heard from.
pub const TTL: Duration = Duration::from_secs(20);

/// How fast leases move: how often a holder says it still holds its jobs, and how long a job
/// stays with a PC no one has heard from. Every linked PC must use the same pace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pace {
    pub renew: Duration,
    pub ttl: Duration,
}

impl Pace {
    /// The pace of real PCs.
    pub const USUAL: Self = Self {
        renew: RENEW,
        ttl: TTL,
    };

    /// A pace that renews every `renew` and keeps a silent holder's job four times as long, as
    /// the usual pace does.
    #[must_use]
    pub fn renewing_every(renew: Duration) -> Self {
        Self {
            renew,
            ttl: renew * 4,
        }
    }
}

/// A moment, kept on two clocks: one that never goes back and one that keeps counting while the
/// PC sleeps. Time since a moment is the longer of the two, so a PC that slept knows it did.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    steady: Instant,
    wall: SystemTime,
}

impl Moment {
    pub fn now() -> Self {
        Self {
            steady: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    /// The moment `age` before this one.
    #[must_use]
    pub fn earlier_by(&self, age: Duration) -> Self {
        Self {
            steady: self.steady.checked_sub(age).unwrap_or(self.steady),
            wall: self.wall.checked_sub(age).unwrap_or(self.wall),
        }
    }

    /// This moment as the PC's clock shows it.
    pub fn wall(&self) -> SystemTime {
        self.wall
    }

    pub fn since(&self, earlier: &Self) -> Duration {
        let steady = self.steady.saturating_duration_since(earlier.steady);
        let wall = self.wall.duration_since(earlier.wall).unwrap_or_default();
        steady.max(wall)
    }
}

#[derive(Clone, Debug)]
struct Holding {
    holder: String,
    term: u64,
    heard: Moment,
    agreed: BTreeSet<String>,
    confirmed: bool,
}

impl Holding {
    fn new(holder: &str, term: u64, heard: Moment) -> Self {
        Self {
            holder: holder.to_owned(),
            term,
            heard,
            agreed: BTreeSet::new(),
            confirmed: false,
        }
    }
}

/// The time before a claim in which another PC may have done the job without this PC knowing,
/// as while this PC slept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    /// The PC last known to hold the job, if this PC heard of any since it started.
    pub holder: Option<String>,
    /// When that PC was last heard to hold it.
    pub from: Option<SystemTime>,
    /// When this PC claimed the job.
    pub to: SystemTime,
}

impl Gap {
    /// Whether another PC may have done, unheard, what came due at `at` and is done up to
    /// `within` later.
    pub fn covers(&self, at: SystemTime, within: Duration) -> bool {
        self.from.is_none_or(|from| from < at + within) && at < self.to
    }
}

/// Why a job left the PC that held it, as this PC saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// This PC's dotori is ending and let its jobs go.
    Stopped,
    /// This PC stopped wanting the job, for the reason named.
    Declined(&'static str),
    /// This PC could not say it held the job for a whole lease, as when it slept.
    Slept,
    /// The holder said it let the job go.
    LetGo,
    /// The holder was not heard for a whole lease.
    Silent,
    /// Another PC's claim won over the holder's.
    Outranked,
}

impl Why {
    /// A word for the reason, as it is written down.
    pub fn word(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::Declined(reason) => reason,
            Self::Slept => "slept",
            Self::LetGo => "let_go",
            Self::Silent => "silent",
            Self::Outranked => "outranked",
        }
    }
}

/// A change of who holds a job, as this PC came to see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    pub job: String,
    pub from: Option<String>,
    pub to: Option<String>,
    /// Why the job left `from`. None when no PC held it before, or when this PC saw no reason.
    pub why: Option<Why>,
}

/// What this PC knows about who holds each job. It decides; the keeper below talks.
#[derive(Debug)]
pub struct Book {
    own: String,
    pace: Pace,
    started: Moment,
    awake: Moment,
    jobs: BTreeMap<String, Holding>,
    released: BTreeMap<String, u64>,
    known: BTreeMap<String, (String, Moment)>,
    gaps: BTreeMap<String, Gap>,
}

impl Book {
    pub fn new(own: impl Into<String>, now: Moment) -> Self {
        Self::paced(own, now, Pace::USUAL)
    }

    pub fn paced(own: impl Into<String>, now: Moment, pace: Pace) -> Self {
        Self {
            own: own.into(),
            pace,
            started: now,
            awake: now,
            jobs: BTreeMap::new(),
            released: BTreeMap::new(),
            known: BTreeMap::new(),
            gaps: BTreeMap::new(),
        }
    }

    /// The PC holding `job` now, if anyone does as far as this PC knows.
    pub fn holder(&self, job: &str, now: Moment) -> Option<&str> {
        self.jobs
            .get(job)
            .filter(|holding| {
                holding.holder == self.own || now.since(&holding.heard) < self.pace.ttl
            })
            .map(|holding| holding.holder.as_str())
    }

    pub fn holds(&self, job: &str) -> bool {
        self.jobs
            .get(job)
            .is_some_and(|holding| holding.holder == self.own)
    }

    /// Whether another PC held `job` when last heard and has not been heard for a whole lease.
    pub fn silent(&self, job: &str, now: Moment) -> bool {
        self.jobs.get(job).is_some_and(|holding| {
            holding.holder != self.own && now.since(&holding.heard) >= self.pace.ttl
        })
    }

    /// Takes in that `holder` says it holds `job` in `term`, and whether every PC linked to it
    /// agreed. A higher term wins, and between equal terms the smaller key does.
    pub fn heard(&mut self, job: &str, holder: &str, term: u64, confirmed: bool, now: Moment) {
        self.heard_of(job, holder, term, confirmed, now, Duration::ZERO);
    }

    /// Takes in what another PC knows of `holder` holding `job`, last heard from the holder
    /// `age` ago. Only word from the holder itself keeps a job with it: news passed on is as old
    /// as it was when it was passed on, so PCs that link again and again never keep a job with a
    /// holder none of them hears.
    pub fn heard_of(
        &mut self,
        job: &str,
        holder: &str,
        term: u64,
        confirmed: bool,
        now: Moment,
        age: Duration,
    ) {
        if self.let_go_after(job, term).is_some() {
            return;
        }
        let at = now.earlier_by(age);
        self.know(job, holder, at);
        let wins = match self.jobs.get(job) {
            None => true,
            Some(known) => {
                (term, std::cmp::Reverse(holder)) > (known.term, std::cmp::Reverse(&known.holder))
                    || (term == known.term && holder == known.holder)
                    || (known.holder != self.own && now.since(&known.heard) >= self.pace.ttl)
            }
        };
        if wins {
            match self.jobs.get_mut(job) {
                Some(known) if known.holder == holder && known.term == term => {
                    if now.since(&at) < now.since(&known.heard) {
                        known.heard = at;
                    }
                    known.confirmed |= confirmed && holder != self.own;
                }
                _ => {
                    let mut holding = Holding::new(holder, term, at);
                    holding.confirmed = confirmed && holder != self.own;
                    self.jobs.insert(job.to_owned(), holding);
                }
            }
        }
    }

    fn know(&mut self, job: &str, holder: &str, at: Moment) {
        let newer = self
            .known
            .get(job)
            .is_none_or(|(_, known)| known.wall <= at.wall);
        if newer {
            self.known.insert(job.to_owned(), (holder.to_owned(), at));
        }
    }

    /// The time before this PC's claim of `job` in which another PC may have done it unheard,
    /// while this PC holds it.
    pub fn gap(&self, job: &str) -> Option<&Gap> {
        self.gaps.get(job).filter(|_| self.holds(job))
    }

    /// Notes that no other PC there is could have done `job` before this PC's claim.
    pub fn nothing_unheard(&mut self, job: &str) {
        self.gaps.remove(job);
    }

    /// The term `job` was let go after, when a claim of it in `term` is too old to count.
    pub fn let_go_after(&self, job: &str, term: u64) -> Option<u64> {
        self.released
            .get(job)
            .copied()
            .filter(|released| *released >= term)
    }

    /// Takes in that the holder of `job` let it go after `term`.
    pub fn released(&mut self, job: &str, term: u64, now: Moment) {
        if self
            .jobs
            .get(job)
            .is_some_and(|holding| holding.term <= term)
            && let Some(holding) = self.jobs.remove(job)
        {
            self.know(job, &holding.holder, now);
        }
        let mark = self.released.entry(job.to_owned()).or_default();
        *mark = (*mark).max(term);
    }

    /// Claims `job` if no one holds it and this PC has waited long enough to hear any holder,
    /// or every other PC it knows has already told it what it holds. Gives the term claimed.
    pub fn claim(&mut self, job: &str, now: Moment, everyone_told: bool) -> Option<u64> {
        if self.holder(job, now).is_some() {
            return None;
        }
        if !everyone_told && now.since(&self.started) < self.pace.ttl {
            return None;
        }
        let term = self
            .jobs
            .get(job)
            .map(|holding| holding.term)
            .into_iter()
            .chain(self.released.get(job).copied())
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let known = self.known.get(job);
        self.gaps.insert(
            job.to_owned(),
            Gap {
                holder: known
                    .map(|(holder, _)| holder.clone())
                    .filter(|holder| *holder != self.own),
                from: known.map(|(_, at)| at.wall),
                to: now.wall,
            },
        );
        self.jobs
            .insert(job.to_owned(), Holding::new(&self.own, term, now));
        Some(term)
    }

    /// Whether this PC takes `holder` as the holder of `job` in `term`, and so tells it so.
    pub fn agrees(&self, job: &str, holder: &str, term: u64) -> bool {
        self.jobs
            .get(job)
            .is_some_and(|holding| holding.holder == holder && holding.term == term)
    }

    /// Takes in that the PC `peer` takes this PC as the holder of `job` in `term`. Says whether
    /// that confirmed the claim just now, with the PCs in `linked`.
    pub fn agreed(&mut self, job: &str, peer: &str, term: u64, linked: &BTreeSet<String>) -> bool {
        let Some(holding) = self.jobs.get_mut(job).filter(|holding| {
            holding.holder == self.own && holding.term == term && !holding.confirmed
        }) else {
            return false;
        };
        holding.agreed.insert(peer.to_owned());
        self.confirmed(job, linked)
    }

    /// Whether this PC holds `job` and every PC in `linked` has agreed to it. A claim two PCs
    /// make before they hear each other is confirmed on one of them at most, since the loser
    /// agrees to the winner and the winner never to the loser. Once confirmed, a claim stays so
    /// for its term, also when another PC links later.
    pub fn confirmed(&mut self, job: &str, linked: &BTreeSet<String>) -> bool {
        let own = self.own.clone();
        let Some(holding) = self
            .jobs
            .get_mut(job)
            .filter(|holding| holding.holder == own)
        else {
            return false;
        };
        if !holding.confirmed && linked.is_subset(&holding.agreed) {
            holding.confirmed = true;
        }
        holding.confirmed
    }

    /// The PC holding `job` now as every PC may act on it: one whose claim is confirmed, so all
    /// linked PCs change over at the same moment.
    pub fn settled_holder(
        &mut self,
        job: &str,
        now: Moment,
        linked: &BTreeSet<String>,
    ) -> Option<String> {
        let holder = self.holder(job, now)?.to_owned();
        let confirmed = if holder == self.own {
            self.confirmed(job, linked)
        } else {
            self.jobs.get(job).is_some_and(|holding| holding.confirmed)
        };
        confirmed.then_some(holder)
    }

    /// Notes that this PC told the others it still holds `job`.
    pub fn renewed(&mut self, job: &str, now: Moment) {
        if let Some(holding) = self.jobs.get_mut(job)
            && holding.holder == self.own
        {
            holding.heard = now;
            let own = self.own.clone();
            self.know(job, &own, now);
        }
    }

    fn slept(&self, now: Moment) -> bool {
        now.since(&self.awake) >= self.pace.ttl
    }

    /// Notes that this PC is running at `now`, and says whether it could not run for a whole
    /// lease before, as when it slept. What it knew then about the others is old news: the
    /// lines it had may be long gone, and the others may hold other jobs now. So it waits to
    /// hear them again as if it just started, and its keeper hangs up those lines so they link
    /// again.
    pub fn woke(&mut self, now: Moment) -> bool {
        let slept = self.slept(now);
        self.awake = now;
        if slept {
            self.started = now;
        }
        slept
    }

    /// Whether [`Self::lapse`] has a job to let go. A keeper that lapses claims what is free in the
    /// same step, so a PC alone is never seen without a job it keeps.
    pub fn overdue(&self, now: Moment) -> bool {
        self.jobs.values().any(|holding| self.lapses(holding, now))
    }

    fn lapses(&self, holding: &Holding, now: Moment) -> bool {
        holding.holder == self.own && now.since(&holding.heard) >= self.pace.ttl
    }

    /// Lets go of every job this PC held but could not renew in time, as after a sleep. Gives
    /// the jobs let go.
    pub fn lapse(&mut self, now: Moment) -> Vec<String> {
        let lapsed: Vec<String> = self
            .jobs
            .iter()
            .filter(|(_, holding)| self.lapses(holding, now))
            .map(|(job, _)| job.clone())
            .collect();
        for job in &lapsed {
            if let Some(holding) = self.jobs.remove(job) {
                let mark = self.released.entry(job.clone()).or_default();
                *mark = (*mark).max(holding.term);
            }
        }
        if !lapsed.is_empty() {
            self.started = now;
        }
        lapsed
    }

    /// The jobs this PC holds, with their terms.
    pub fn held(&self) -> Vec<(String, u64)> {
        self.jobs
            .iter()
            .filter(|(_, holding)| holding.holder == self.own)
            .map(|(job, holding)| (job.clone(), holding.term))
            .collect()
    }

    /// Every job someone holds as far as this PC knows, with holder, term, whether the claim is
    /// confirmed, and how long ago the holder was last heard.
    pub fn known(&self, now: Moment) -> Vec<(String, String, u64, bool, Duration)> {
        self.jobs
            .iter()
            .filter(|(_, holding)| {
                holding.holder == self.own || now.since(&holding.heard) < self.pace.ttl
            })
            .map(|(job, holding)| {
                (
                    job.clone(),
                    holding.holder.clone(),
                    holding.term,
                    holding.confirmed,
                    if holding.holder == self.own {
                        Duration::ZERO
                    } else {
                        now.since(&holding.heard)
                    },
                )
            })
            .collect()
    }
}

/// Talks for this PC's lease book: claims the jobs it wants, renews what it holds, and tells
/// each job's watchers who holds it now.
#[derive(Debug)]
pub struct Keeper {
    hub: Arc<Hub>,
    pace: Pace,
    book: Mutex<Book>,
    wanted: Mutex<BTreeSet<String>>,
    told: Mutex<BTreeSet<String>>,
    stopping: AtomicBool,
    holders: Mutex<BTreeMap<String, watch::Sender<Option<String>>>>,
    why: Mutex<BTreeMap<String, Why>>,
    moved: mpsc::UnboundedSender<Move>,
    moves: Mutex<Option<mpsc::UnboundedReceiver<Move>>>,
}

impl Keeper {
    /// Starts keeping the jobs in `wanted` and watching who holds them.
    pub fn start(hub: Arc<Hub>, own: String, wanted: &[&str]) -> Arc<Self> {
        Self::start_paced(hub, own, wanted, Pace::USUAL)
    }

    /// Starts keeping the jobs in `wanted` at `pace`, which every linked PC must share.
    pub fn start_paced(hub: Arc<Hub>, own: String, wanted: &[&str], pace: Pace) -> Arc<Self> {
        let holders = wanted
            .iter()
            .map(|job| ((*job).to_owned(), watch::channel(None).0))
            .collect();
        let (moved, moves) = mpsc::unbounded_channel();
        let keeper = Arc::new(Self {
            hub,
            pace,
            book: Mutex::new(Book::paced(own, Moment::now(), pace)),
            wanted: Mutex::new(wanted.iter().map(|job| (*job).to_owned()).collect()),
            told: Mutex::new(BTreeSet::new()),
            stopping: AtomicBool::new(false),
            holders: Mutex::new(holders),
            why: Mutex::default(),
            moved,
            moves: Mutex::new(Some(moves)),
        });
        tokio::spawn(Arc::clone(&keeper).keep());
        keeper
    }

    /// Starts or stops claiming `job` when it is free. A job this PC holds stays held until it
    /// lapses or is released.
    pub fn want(&self, job: &str, wanted: bool) {
        let mut jobs = self.wanted.lock().expect("unpoisoned");
        if wanted {
            jobs.insert(job.to_owned());
        } else {
            jobs.remove(job);
        }
    }

    /// Every change of who holds a watched job since this keeper started, with why the job left
    /// its holder. They are given out once.
    pub fn moves(&self) -> Option<mpsc::UnboundedReceiver<Move>> {
        self.moves.lock().expect("unpoisoned").take()
    }

    fn because(&self, job: &str, why: Why) {
        self.why
            .lock()
            .expect("unpoisoned")
            .entry(job.to_owned())
            .or_insert(why);
    }

    /// Who holds `job`, now and as it changes. Any job can be watched, also one this PC does
    /// not want.
    pub fn watch(&self, job: &str) -> Option<watch::Receiver<Option<String>>> {
        let linked = self.linked();
        let now = self
            .book
            .lock()
            .expect("unpoisoned")
            .settled_holder(job, Moment::now(), &linked);
        Some(
            self.holders
                .lock()
                .expect("unpoisoned")
                .entry(job.to_owned())
                .or_insert_with(|| watch::channel(now).0)
                .subscribe(),
        )
    }

    /// Whether this PC still holds `job`, with its claim confirmed by every linked PC. Ask
    /// before acting for the job toward the outside.
    pub fn holds(&self, job: &str) -> bool {
        let now = Moment::now();
        let overdue = self.book.lock().expect("unpoisoned").overdue(now);
        if overdue {
            self.step_at(now);
        }
        let linked = self.linked();
        self.book
            .lock()
            .expect("unpoisoned")
            .confirmed(job, &linked)
    }

    /// The time before this PC took `job` in which another PC may have done it unheard.
    pub fn gap(&self, job: &str) -> Option<Gap> {
        self.book.lock().expect("unpoisoned").gap(job).cloned()
    }

    fn linked(&self) -> BTreeSet<String> {
        self.hub.linked().into_iter().map(|(key, _)| key).collect()
    }

    /// Takes a message about leases from another PC. Says whether it was one. One that waited
    /// while this PC slept is no word of who holds what now, so it counts for nothing, also when
    /// it is the first sign that this PC woke.
    pub fn hear(&self, heard: &Heard) -> bool {
        let now = Moment::now();
        let slept = self.book.lock().expect("unpoisoned").slept(now);
        if slept {
            self.step_at(now);
        }
        let kind = heard.message.get("kind").and_then(Value::as_str);
        if matches!(kind, Some("leases" | "agreed" | "released")) && self.hub.from_ended_line(heard)
        {
            return true;
        }
        match kind {
            Some("linked") => {
                let known = self.book.lock().expect("unpoisoned").known(now);
                let leases: Vec<Value> = known
                    .into_iter()
                    .map(|(job, holder, term, confirmed, age)| {
                        json!({
                            "job": job,
                            "holder": holder,
                            "term": term,
                            "confirmed": confirmed,
                            "age_ms": u64::try_from(age.as_millis()).unwrap_or(u64::MAX),
                        })
                    })
                    .collect();
                self.hub.send(
                    &heard.public_key,
                    json!({ "kind": "leases", "leases": leases }),
                );
                false
            }
            Some("leases") => {
                let mut agreed = Vec::new();
                let mut too_old = Vec::new();
                {
                    let mut book = self.book.lock().expect("unpoisoned");
                    for lease in heard
                        .message
                        .get("leases")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        if let (Some(job), Some(holder), Some(term)) = (
                            lease.get("job").and_then(Value::as_str),
                            lease.get("holder").and_then(Value::as_str),
                            lease.get("term").and_then(Value::as_u64),
                        ) {
                            let confirmed = lease
                                .get("confirmed")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            let age = lease
                                .get("age_ms")
                                .and_then(Value::as_u64)
                                .filter(|_| holder != heard.public_key)
                                .map_or(Duration::ZERO, Duration::from_millis);
                            if book.silent(job, now) {
                                self.because(job, Why::Silent);
                            }
                            book.heard_of(job, holder, term, confirmed, now, age);
                            if holder == heard.public_key
                                && let Some(after) = book.let_go_after(job, term)
                            {
                                too_old
                                    .push(json!({ "kind": "released", "job": job, "term": after }));
                            }
                            if !confirmed
                                && holder == heard.public_key
                                && book.agrees(job, holder, term)
                            {
                                agreed.push(json!({ "job": job, "term": term }));
                            }
                        }
                    }
                }
                if !agreed.is_empty() {
                    self.hub.send(
                        &heard.public_key,
                        json!({ "kind": "agreed", "leases": agreed }),
                    );
                }
                for released in too_old {
                    self.hub.send(&heard.public_key, released);
                }
                self.told
                    .lock()
                    .expect("unpoisoned")
                    .insert(heard.public_key.clone());
                self.tell();
                true
            }
            Some("agreed") => {
                let linked = self.linked();
                let mut confirmed = Vec::new();
                {
                    let mut book = self.book.lock().expect("unpoisoned");
                    for lease in heard
                        .message
                        .get("leases")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        if let (Some(job), Some(term)) = (
                            lease.get("job").and_then(Value::as_str),
                            lease.get("term").and_then(Value::as_u64),
                        ) && book.agreed(job, &heard.public_key, term, &linked)
                        {
                            confirmed.push(json!({
                                "job": job,
                                "holder": book.own,
                                "term": term,
                                "confirmed": true,
                            }));
                        }
                    }
                }
                if !confirmed.is_empty() {
                    self.hub
                        .broadcast(&json!({ "kind": "leases", "leases": confirmed }));
                    self.tell();
                }
                true
            }
            Some("released") => {
                if let (Some(job), Some(term)) = (
                    heard.message.get("job").and_then(Value::as_str),
                    heard.message.get("term").and_then(Value::as_u64),
                ) {
                    self.book
                        .lock()
                        .expect("unpoisoned")
                        .released(job, term, Moment::now());
                    self.because(job, Why::LetGo);
                    self.step();
                }
                true
            }
            _ => false,
        }
    }

    /// Stops wanting `job` for `reason` and lets it go if this PC holds it, telling the others so
    /// one of them takes over at once.
    pub fn give_up(&self, job: &str, reason: &'static str) {
        self.want(job, false);
        let term = self
            .book
            .lock()
            .expect("unpoisoned")
            .held()
            .into_iter()
            .find_map(|(held, term)| (held == job).then_some(term));
        if let Some(term) = term {
            self.book
                .lock()
                .expect("unpoisoned")
                .released(job, term, Moment::now());
            self.hub
                .broadcast(&json!({ "kind": "released", "job": job, "term": term }));
            self.because(job, Why::Declined(reason));
            self.tell();
        }
    }

    /// Lets go of every job this PC holds and tells the others, so one of them takes over at once.
    pub fn release_all(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        let held = self.book.lock().expect("unpoisoned").held();
        for (job, term) in held {
            self.book
                .lock()
                .expect("unpoisoned")
                .released(&job, term, Moment::now());
            self.hub
                .broadcast(&json!({ "kind": "released", "job": job, "term": term }));
            self.because(&job, Why::Stopped);
        }
        self.tell();
    }

    async fn keep(self: Arc<Self>) {
        let mut every = time::interval(self.pace.renew);
        loop {
            every.tick().await;
            let took = Instant::now();
            {
                let book = self.book.lock().expect("unpoisoned");
                let gap = Moment::now().since(&book.awake);
                let at = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis() % 100_000;
                if gap > Duration::from_millis(900) { eprintln!("PROBE {at} tick gap {gap:?}"); }
                for (job, h) in &book.jobs { if h.holder != book.own && Moment::now().since(&h.heard) > Duration::from_millis(900) { eprintln!("PROBE {at} {job} holder unheard for {:?}", Moment::now().since(&h.heard)); } }
            }
            self.step();
            if took.elapsed() > Duration::from_millis(300) { eprintln!("PROBE step took {:?}", took.elapsed()); }
        }
    }

    fn step(&self) {
        self.step_at(Moment::now());
    }

    fn step_at(&self, now: Moment) {
        let woke = self.book.lock().expect("unpoisoned").woke(now);
        if woke {
            self.hub.hang_up_all();
        }
        let linked = self.linked();
        let everyone_told = {
            let mut told = self.told.lock().expect("unpoisoned");
            told.retain(|key| linked.contains(key));
            self.hub.approved().iter().all(|key| told.contains(key))
        };
        let alone = self.hub.approved().is_empty();
        let mut said = Vec::new();
        {
            let mut book = self.book.lock().expect("unpoisoned");
            for job in self.holders.lock().expect("unpoisoned").keys() {
                if book.silent(job, now) {
                    self.because(job, Why::Silent);
                }
            }
            let lapsed = book.lapse(now);
            if !lapsed.is_empty() || woke { eprintln!("PROBE lapsed {lapsed:?} woke {woke}"); }
            for job in &lapsed {
                self.because(job, Why::Slept);
            }
            let everyone_told = if lapsed.is_empty() && !woke {
                everyone_told
            } else {
                self.told.lock().expect("unpoisoned").clear();
                alone
            };
            if !self.stopping.load(Ordering::SeqCst) {
                for job in self.wanted.lock().expect("unpoisoned").iter() {
                    if book.claim(job, now, everyone_told).is_some() && alone {
                        book.nothing_unheard(job);
                    }
                }
            }
            for (job, term) in book.held() {
                book.renewed(&job, now);
                let confirmed = book.confirmed(&job, &linked);
                said.push(
                    json!({ "job": job, "holder": book.own, "term": term, "confirmed": confirmed }),
                );
            }
        }
        if !said.is_empty() {
            self.hub
                .broadcast(&json!({ "kind": "leases", "leases": said }));
        }
        self.tell_at(now);
    }

    fn tell(&self) {
        self.tell_at(Moment::now());
    }

    fn tell_at(&self, now: Moment) {
        let linked = self.linked();
        let mut book = self.book.lock().expect("unpoisoned");
        let mut why = std::mem::take(&mut *self.why.lock().expect("unpoisoned"));
        for (job, holders) in self.holders.lock().expect("unpoisoned").iter() {
            let holder = book.settled_holder(job, now, &linked);
            let before = holders.borrow().clone();
            if before == holder {
                continue;
            }
            let why = before.as_ref().and_then(|_| {
                why.remove(job)
                    .or_else(|| holder.is_some().then_some(Why::Outranked))
            });
            let _ = self.moved.send(Move {
                job: job.clone(),
                from: before,
                to: holder.clone(),
                why,
            });
            holders.send_replace(holder);
        }
    }
}

#[cfg(test)]
#[path = "lease.test.rs"]
mod tests;
