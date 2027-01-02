//! Cards outlive the dotori that showed them. Each step of a card goes to the raw record, which
//! every PC holds, and the PC that takes up the main session next lets the same cards wait again
//! under the same numbers. A call the owner allowed is written down before it runs, so it never
//! runs twice: one whose end nobody wrote down is told to the model as unknown.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use std::time::SystemTime;

use dotori_connectors::channel::app::Decision;
use dotori_connectors::channel::told_about;
use dotori_connectors::record::sqlite::SqliteStore;
use dotori_connectors::tool::basic::RUN_SHELL;
use dotori_core::BoxFuture;
use dotori_core::conversation::AskedCard;
use dotori_core::conversation::CardStep;
use dotori_core::conversation::Entry;
use dotori_core::lock::locked;
use dotori_core::record::Marked;
use dotori_core::record::Record;
use dotori_core::record::RecordStore;
use dotori_core::tool::ToolCall;
use dotori_core::tool::Toolbox;
use dotori_mcp::browser::OWNER_TOOLS;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::time;

use super::Asking;
use super::COMMANDS;
use super::Card;
use super::DECISION;
use super::DECLINED;
use super::Held;
use super::Outcome;
use super::RUN_FOR;
use super::Seen;
use crate::forget;
use crate::forms;
use crate::forms::Forms;
use crate::main_session::Linked;
use crate::main_tools::ms;
use crate::pc_tools::named_in;
use crate::pc_tools::on_a_pc;
use crate::places::Known as KnownPc;
use crate::script_connectors::file::fingerprint;
use crate::worded::outcome::ran_face;

const END_ARRIVES: Duration = Duration::from_secs(30);
const LOOK_EVERY: Duration = Duration::from_secs(5);
const PASS_ARRIVES: Duration = Duration::from_secs(15);
const PASS_LOOK_EVERY: Duration = Duration::from_millis(500);
const REST_ARRIVES: Duration = Duration::from_millis(500);
const CARD_ARRIVES: Duration = Duration::from_secs(5);
const CARD_LOOK_EVERY: Duration = Duration::from_millis(50);

/// How every message about a card that closed without the owner's answer begins.
pub(crate) const CLOSED: &str = "The card for this call closed before the owner answered it";
pub(super) const UNKNOWN: &str = "The owner allowed this call, but it did not finish in time. dotori stopped \
    or moved to another PC before the call ended, so it is not known whether it was done. Do not \
    make it again unless you first check and find that it was not done. If you cannot check, tell \
    the owner what may or may not have been done.";
pub(super) const MAY_HAVE_RUN: &str = "The owner allowed this call, but it did not finish in time. This PC \
    did not run it: its card was first shown while another PC ran you, and that PC cannot be \
    reached, so the owner may have allowed it there already. Check whether it was done, and make \
    the call again only if you find that it was not. If you cannot check, tell the owner what may \
    or may not have been done.";
pub(super) const NOT_WRITTEN: &str = "The owner allowed this call, but it failed: it did not run, \
    because dotori could not write to its record first.";
/// What a call returns that came to ask the owner only after the main session it was made in left
/// this PC.
pub(super) const NOT_ASKED: &str = "it did not run, because you moved to another PC before the \
    owner was asked. Make the call again if it is still wanted.";
pub(super) const CHANGED: &str = "The owner allowed this call, but it failed: the connector it \
    goes to is not connected or has changed since the card was shown, so it did not run. Make the \
    call again if it is still wanted.";

pub(super) const RENAMED: &str = "The owner allowed this call, but it failed: the name in `pc` no \
    longer means the PC it meant when the card was shown, so it did not run. Make the call again \
    with the name that PC has now if it is still wanted.";

fn went_away() -> String {
    format!(
        "{CLOSED}, because what it was about, a page, a window or the message that asked for it, \
         went away when dotori stopped or moved to another PC, or since. As far as this PC knows, dotori did nothing for it. Look at what is there now, and make the \
         call again if it is still needed."
    )
}

fn left_behind() -> String {
    format!(
        "{CLOSED}, because it asked to work on the PC that ran you before, and another PC runs \
         you now. This PC did not run it, and heard nothing of it running there. Make the call \
         again if it is still needed on this PC."
    )
}

/// Which way an allowed call runs, by what the record can say of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum By {
    /// With the tools every card can reach.
    Tools,
    /// With the main session's own tools, as if the owner had said it in the message it names.
    Spoken(String),
    Connectors,
    Routines,
    /// A form the owner fills in.
    Form,
    /// On what a page or a window shows now, which no later dotori can act on.
    Screen,
}

impl By {
    fn kept(&self) -> (&'static str, Option<String>) {
        match self {
            Self::Tools => ("tools", None),
            Self::Spoken(message) => ("spoken", Some(message.clone())),
            Self::Connectors => ("connectors", None),
            Self::Routines => ("routines", None),
            Self::Form => ("form", None),
            Self::Screen => ("screen", None),
        }
    }

    fn read(by: &str, with: Option<&str>) -> Option<Self> {
        Some(match (by, with) {
            ("tools", _) => Self::Tools,
            ("spoken", Some(message)) => Self::Spoken(message.to_owned()),
            ("connectors", _) => Self::Connectors,
            ("routines", _) => Self::Routines,
            ("form", _) => Self::Form,
            ("screen", _) => Self::Screen,
            _ => return None,
        })
    }
}

type Runs =
    Box<dyn Fn(By, Option<String>) -> BoxFuture<'static, Option<Arc<dyn Toolbox>>> + Send + Sync>;
type Connector = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;
type PcNamed = Box<dyn Fn(&str) -> Option<KnownPc> + Send + Sync>;
type Words = Box<dyn Fn(ToolCall) -> BoxFuture<'static, ToolCall> + Send + Sync>;

type KeyOf = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Where the steps of the cards are kept, and what lets a kept card wait again.
pub(crate) struct Book {
    pub(crate) store: SqliteStore,
    pub(crate) records: Arc<dyn RecordStore>,
    /// This PC's key, once it links to others.
    pub(crate) pc: Option<String>,
    /// Whether this PC runs the main session now.
    pub(crate) main: Box<dyn Fn() -> bool + Send + Sync>,
    /// Whether the PC with this key is linked now.
    pub(crate) reached: Box<dyn Fn(&str) -> bool + Send + Sync>,
    /// The key of the PC whose records name it this.
    pub(crate) key_of: KeyOf,
    /// The PC with this name now.
    pub(crate) pc_named: PcNamed,
    pub(crate) outcomes: mpsc::UnboundedSender<Outcome>,
    pub(crate) forms: Arc<Forms>,
    /// The tools that run an allowed call in the given conversation.
    pub(crate) runs: Runs,
    /// What the connector of a tool is now, if the tool is a connector's. It may read files.
    pub(crate) connector: Connector,
    /// Puts back into a call what its card shows beside it and the record does not keep.
    pub(crate) words: Words,
}

impl Book {
    async fn known(&self) -> BTreeMap<u64, Known> {
        let steps = self.store.cards().await.unwrap_or_else(|error| {
            eprintln!("dotori: the cards that waited cannot be read: {error}");
            Vec::new()
        });
        known(steps, self.pc.as_deref())
    }
}

#[derive(Default)]
struct Known {
    asked: Option<(AskedCard, Option<String>, bool)>,
    asked_ms: i64,
    posted: Vec<CardStep>,
    answered: Option<(bool, bool)>,
    answered_on: Option<String>,
    done: Option<String>,
    told: bool,
    turns: i32,
}

impl Known {
    fn runs_here(&self) -> bool {
        self.turns > 0
    }

    fn is_open(&self) -> bool {
        self.asked.is_some() && self.answered.is_none() && self.done.is_none() && !self.told
    }
}

/// Which PC may run the call of a card, as the PC that is asked to run it sees it.
pub(super) enum Turn {
    Here,
    /// Another PC may, and cannot be reached.
    Elsewhere,
    /// The owner answered it on another PC.
    Taken,
}

fn known(steps: Vec<Marked>, own: Option<&str>) -> BTreeMap<u64, Known> {
    let mut cards = BTreeMap::<u64, Known>::new();
    for Marked {
        record,
        here,
        device,
    } in steps
    {
        let at_ms = ms(record.at);
        match record.entry {
            Entry::Card(step) => {
                let card = cards.entry(step.card()).or_default();
                match step {
                    CardStep::Asked(asked) => {
                        card.turns += i32::from(here);
                        card.asked_ms = at_ms;
                        card.asked = Some((asked, record.topic, here));
                    }
                    CardStep::Posted { .. } => card.posted.push(step),
                    CardStep::Answered { ok, .. } => {
                        card.answered = Some((ok, here));
                        card.answered_on = device;
                    }
                    CardStep::Done { text, .. } => card.done = Some(text),
                    CardStep::Passed { to, .. } => {
                        card.turns += i32::from(own == Some(to.as_str())) - i32::from(here);
                    }
                }
            }
            Entry::Heard { message, .. } if message.address.channel.as_str() == DECISION => {
                if let Some((card, _)) = told_about(&message.id) {
                    cards.entry(card).or_default().told = true;
                }
            }
            _ => {}
        }
    }
    cards
}

pub(super) fn asked_card(
    card: u64,
    call: &ToolCall,
    by: &By,
    origin: Option<dotori_core::tool::Origin>,
    runs_on: Option<String>,
) -> AskedCard {
    let (by, with) = by.kept();
    AskedCard {
        card,
        call: forget::without_words(call.clone()),
        by: String::from(by),
        with,
        to: None,
        origin,
        pc: None,
        runs_on,
    }
}

impl Asking {
    /// What the cards call the PC a call names as `pc`. The name comes from the PC the call would
    /// go to, so a card never names another.
    pub(super) fn called(&self, pc: String) -> String {
        let Some(book) = self.book.get() else {
            return pc;
        };
        match (book.pc_named)(&pc) {
            Some(found) if book.pc.as_ref() == Some(&found.public_key) => {
                self.here().unwrap_or(found.name)
            }
            Some(found) => found.name,
            None => pc,
        }
    }

    /// Keeps the cards in `book` from now on. Until [`Asking::restore`] ran, no decision is
    /// taken.
    pub(crate) fn keep_in(self: &Arc<Self>, book: Book) {
        if self.book.set(book).is_err() {
            return;
        }
        self.ready.send_replace(false);
        let mut posted = self.rooms.posted();
        let asking = Arc::clone(self);
        tokio::spawn(async move {
            while let Some(step) = posted.recv().await {
                asking.keep(None, step).await;
            }
        });
    }

    /// Whether decisions are taken here now, each time it changes.
    pub(crate) fn ready(&self) -> watch::Receiver<bool> {
        self.ready.subscribe()
    }

    /// Keeps the main session from leaving this PC while a card of it comes up. `None` once it
    /// left.
    pub(super) async fn turns_here(&self) -> Option<tokio::sync::MutexGuard<'_, ()>> {
        let turns = self.turns.lock().await;
        (self.book.get().is_none() || *self.ready.borrow()).then_some(turns)
    }

    pub(super) async fn keep(&self, topic: Option<String>, step: CardStep) -> bool {
        let Some(book) = self.book.get() else {
            return false;
        };
        let record = Record {
            at: SystemTime::now(),
            topic,
            entry: Entry::Card(step),
        };
        match book.records.append(vec![record]).await {
            Ok(()) => true,
            Err(error) => {
                eprintln!("dotori: a card could not be kept: {error}");
                false
            }
        }
    }

    /// Keeps `asked` and says what its call goes to now, or gives nothing when it is not kept.
    pub(crate) async fn keep_asked(
        &self,
        topic: Option<String>,
        mut asked: AskedCard,
    ) -> Option<Option<String>> {
        let book = self.book.get()?;
        asked.pc.clone_from(&book.pc);
        if asked.by == By::Tools.kept().0 {
            asked.to = self.goes_to(&asked.call).await;
        }
        let to = asked.to.clone();
        self.keep(topic, CardStep::Asked(asked)).await.then_some(to)
    }

    /// What `call` goes to now: the PC it names, or the connector of its tool, with its PC when it
    /// works on that one alone.
    pub(super) async fn goes_to(&self, call: &ToolCall) -> Option<String> {
        let book = self.book.get()?;
        if on_a_pc(&call.name) {
            return named_in(call)
                .map(|pc| (book.pc_named)(&pc).map_or_else(String::new, |found| found.public_key));
        }
        if let Some(pcs) = self.pcs.get()
            && let Some(bound) = pcs.bound(call).await
        {
            return Some(bound);
        }
        let connector = Arc::clone(&book.connector);
        let tool = call.name.as_str();
        let name = tool.to_owned();
        let connector = tokio::task::spawn_blocking(move || connector(&name))
            .await
            .unwrap_or_else(|_| Some(String::new()))?;
        let takes = self
            .inner
            .specs()
            .into_iter()
            .find(|spec| spec.name.as_str() == tool)
            .map(|spec| spec.input_schema);
        Some(fingerprint(&format!("{connector}\n{takes:?}")))
    }

    pub(super) fn start(&self, id: u64) {
        locked(&self.running).insert(id);
    }

    fn is_running(&self, id: u64) -> bool {
        locked(&self.running).contains(&id)
    }

    /// Hands `outcome` to the main session: the one here, or through the record to the one on
    /// another PC.
    pub(crate) async fn tell(&self, outcomes: &mpsc::UnboundedSender<Outcome>, outcome: Outcome) {
        let id = outcome.id;
        let here = || self.book.get().is_none_or(|book| (book.main)());
        if !here() {
            self.keep_outcome(&outcome).await;
        }
        if here() {
            let _ = outcomes.send(outcome);
        }
        locked(&self.running).remove(&id);
    }

    /// Writes down `outcome` for the next main session, as no main session here hears it.
    pub(crate) async fn keep_outcome(&self, outcome: &Outcome) {
        let mut text = outcome.text.clone();
        for file in &outcome.files {
            text.push_str(&format!(
                "\nYou have not seen the picture {}, because this conversation moved on without \
                 it. Do not describe it.",
                file.path
            ));
        }
        let step = CardStep::Done {
            card: outcome.id,
            text,
        };
        self.keep(outcome.topic.clone(), step).await;
    }

    /// Stops waiting for the owner here, as the main session ends here. Kept cards stay as they
    /// are in the windows and the chat rooms, for the next main session to take up. The others
    /// lapse.
    pub(crate) async fn let_go(&self) {
        if self.book.get().is_some() {
            self.ready.send_replace(false);
        }
        let _turns = self.turns.lock().await;
        let kept: Vec<u64> = {
            let mut waiting = locked(&self.waiting);
            let kept = waiting
                .iter()
                .filter(|(_, card)| card.kept)
                .map(|(id, _)| *id)
                .collect();
            waiting.clear();
            kept
        };
        locked(&self.abroad).clear();
        locked(&self.taken_up).clear();
        self.rooms.let_go(&kept);
        if let Some(book) = self.book.get() {
            book.forms.let_go();
        }
        self.rooms.lapse_calls();
    }

    /// Lets every card of an earlier main session wait again, and tells what came of the ones
    /// the owner had answered. Decisions are taken once this is done.
    pub(crate) async fn restore(self: &Arc<Self>) {
        let Some(book) = self.book.get() else {
            return;
        };
        let _turns = self.turns.lock().await;
        for (id, card) in book.known().await {
            self.take_up(book, id, card).await;
        }
        self.ready.send_replace(true);
    }

    async fn take_up_late(self: Arc<Self>, id: u64) {
        let Some(book) = self.book.get() else {
            return;
        };
        time::sleep(REST_ARRIVES).await;
        let _turns = self.turns.lock().await;
        if !*self.ready.borrow() {
            return;
        }
        if let Some(card) = book.known().await.remove(&id)
            && card.asked.as_ref().is_some_and(|(_, _, here)| !here)
        {
            self.take_up(book, id, card).await;
        }
    }

    async fn take_up(self: &Arc<Self>, book: &Book, id: u64, card: Known) {
        if card.told || self.is_running(id) {
            return;
        }
        let Some((asked, topic, here)) = card.asked else {
            return;
        };
        if !self.take_up_once(id) {
            return;
        }
        let end = |text: String| Outcome {
            id,
            call: (asked.by != By::Form.kept().0).then(|| asked.call.id.clone()),
            tool: asked.call.name.clone(),
            text,
            files: Vec::new(),
            topic: topic.clone(),
        };
        match (card.answered, card.done) {
            (_, Some(text)) => self.came(book, end(text)),
            (Some((false, _)), None) => self.came(book, end(String::from(DECLINED))),
            (Some((true, true)), None) => self.came(book, end(String::from(UNKNOWN))),
            (Some((true, false)), None) => self.await_end(end(String::from(UNKNOWN)), None),
            (None, None) => {
                let by = By::read(&asked.by, asked.with.as_deref());
                let runs = match by {
                    Some(By::Form) => {
                        self.fill_again(book, topic, asked);
                        return;
                    }
                    Some(By::Screen)
                        if !here
                            && OWNER_TOOLS.contains(&asked.call.name.as_str())
                            && asked.pc.as_deref().is_some_and(&book.reached) =>
                    {
                        self.await_end(end(went_away()), asked.pc);
                        return;
                    }
                    Some(By::Tools)
                        if !here
                            && COMMANDS.contains(&asked.call.name.as_str())
                            && named_in(&asked.call).is_none() =>
                    {
                        self.close(book, end(left_behind()));
                        return;
                    }
                    Some(By::Tools) => Some(Arc::clone(&self.inner)),
                    Some(By::Screen) | None => None,
                    Some(by) => (book.runs)(by, topic.clone()).await,
                };
                let Some(runs) = runs else {
                    self.close(book, end(went_away()));
                    return;
                };
                self.wait_again(book, topic, asked, card.asked_ms, runs, &card.posted)
                    .await;
            }
        }
    }

    fn take_up_once(&self, id: u64) -> bool {
        locked(&self.taken_up).insert(id)
    }

    /// Waits a little for the card `id` when the windows show it and its record is not here yet,
    /// as right after another PC that showed it links again.
    pub(crate) async fn comes(&self, id: u64) {
        let Some(book) = self.book.get() else {
            return;
        };
        let is_coming = || {
            if self.app.waiting_form(id).is_some() {
                return !book.forms.knows(id);
            }
            self.app.shows_card(id) && !self.has_taken_up(id) && !self.waits_on(id)
        };
        let by = time::Instant::now() + CARD_ARRIVES;
        while is_coming() && time::Instant::now() < by {
            time::sleep(CARD_LOOK_EVERY).await;
        }
    }

    fn has_taken_up(&self, id: u64) -> bool {
        locked(&self.taken_up).contains(&id)
    }

    fn waits_on(&self, id: u64) -> bool {
        locked(&self.waiting).contains_key(&id)
    }

    /// Lets the PC with the key `to` run the calls of the cards that still wait, instead of this
    /// one, unless this PC runs the main session. Says whether it did.
    pub(crate) async fn pass_on(&self, to: &str) -> bool {
        let Some(book) = self.book.get() else {
            return false;
        };
        let _turns = self.turns.lock().await;
        if *self.ready.borrow() {
            return false;
        }
        for (id, card) in book.known().await {
            if !card.is_open() || !card.runs_here() || self.is_running(id) {
                continue;
            }
            let topic = card.asked.and_then(|(_, topic, _)| topic);
            let to = to.to_owned();
            if !self.keep(topic, CardStep::Passed { card: id, to }).await {
                return false;
            }
        }
        true
    }

    /// Whose turn it is to run the call of `asked`. A PC that is reached passes it on soon after
    /// the main session left it, so this waits a little for that.
    pub(super) async fn turn(&self, asked: &AskedCard) -> Turn {
        let Some(book) = self.book.get() else {
            return Turn::Here;
        };
        let by = time::Instant::now() + PASS_ARRIVES;
        loop {
            match book.known().await.get(&asked.card) {
                Some(card) if !card.is_open() => return Turn::Taken,
                Some(card) if card.runs_here() => return Turn::Here,
                _ => {}
            }
            let reached = asked.pc.as_deref().is_some_and(&book.reached);
            if !reached || time::Instant::now() >= by {
                return Turn::Elsewhere;
            }
            time::sleep(PASS_LOOK_EVERY).await;
        }
    }

    /// Waits until another PC passed the call of a card on to this one.
    pub(crate) async fn passed_here(&self) {
        self.passed.notified().await;
    }

    async fn wait_again(
        &self,
        book: &Book,
        topic: Option<String>,
        asked: AskedCard,
        asked_ms: i64,
        runs: Arc<dyn Toolbox>,
        posted: &[CardStep],
    ) {
        let id = asked.card;
        let shown = (book.words)(asked.call.clone()).await;
        locked(&self.waiting).insert(
            id,
            Card {
                held: Held::Call(asked.call.clone(), runs),
                topic: topic.clone(),
                shown: true,
                seen: Some(Seen {
                    at_ms: asked_ms,
                    input: shown.input.clone(),
                }),
                kept: true,
                runs_on: asked.runs_on.clone(),
                asked: Some(asked.clone()),
            },
        );
        let pc = asked.runs_on.as_deref();
        self.rooms
            .ask_again(asked.origin, id, (&shown.name, &shown.input, pc), posted);
        if !self.app.shows_card(id) {
            let face = crate::asked::face(&shown.name, &shown.input, pc);
            self.app
                .ask(topic.as_deref(), id, shown.name, shown.input, face);
        }
    }

    fn fill_again(self: &Arc<Self>, book: &Book, topic: Option<String>, card: AskedCard) {
        let Ok(asked) = forms::Asked::parse(&card.call.input) else {
            return;
        };
        if book.forms.opens(&topic, &asked) {
            self.fill(&book.forms, &book.outcomes, topic, card, asked);
        }
    }

    /// Shows the form card `card` and tells what came of it.
    pub(super) fn fill(
        self: &Arc<Self>,
        forms: &Arc<Forms>,
        outcomes: &mpsc::UnboundedSender<Outcome>,
        topic: Option<String>,
        card: AskedCard,
        asked: forms::Asked,
    ) {
        let (asking, forms, outcomes) = (Arc::clone(self), Arc::clone(forms), outcomes.clone());
        tokio::spawn(async move {
            let ran =
                dotori_core::tool::in_topic(topic.clone(), forms.run(card.card, asked.clone()))
                    .await;
            forms.ended(&topic, &asked);
            let text = match ran {
                Ok(Some(text)) => text,
                Ok(None) => return,
                Err(error) => format!("The card could not be shown: {error}"),
            };
            let outcome = Outcome {
                id: card.card,
                call: None,
                tool: card.call.name,
                text,
                files: Vec::new(),
                topic,
            };
            asking.tell(&outcomes, outcome).await;
        });
    }

    fn came(&self, book: &Book, outcome: Outcome) {
        let ok = outcome.text != DECLINED;
        if self.app.shows_card(outcome.id) {
            self.app.decided(outcome.topic.as_deref(), outcome.id, ok);
        }
        self.app.ran(
            outcome.topic.as_deref(),
            outcome.id,
            outcome.text.clone(),
            ran_face(&outcome.tool, &outcome.text),
        );
        let _ = book.outcomes.send(outcome);
    }

    fn close(&self, book: &Book, outcome: Outcome) {
        self.app.lapsed(outcome.topic.as_deref(), outcome.id);
        let _ = book.outcomes.send(outcome);
    }

    fn end_abroad(&self, id: u64, text: Option<String>) {
        let unknown = locked(&self.abroad).remove(&id);
        let (Some(unknown), Some(book)) = (unknown, self.book.get()) else {
            return;
        };
        let outcome = Outcome {
            text: text.unwrap_or(unknown.text),
            ..unknown
        };
        if outcome.text.starts_with(CLOSED) || OWNER_TOOLS.contains(&outcome.tool.as_str()) {
            self.close(book, outcome);
        } else {
            self.came(book, outcome);
        }
    }

    async fn answered_on(&self, id: u64) -> Option<String> {
        let book = self.book.get()?;
        let device = book.known().await.remove(&id)?.answered_on?;
        (book.key_of)(&device)
    }

    async fn while_reached(&self, pc: &str) {
        loop {
            time::sleep(LOOK_EVERY).await;
            if !self.book.get().is_some_and(|book| (book.reached)(pc)) {
                return;
            }
        }
    }

    fn await_end(self: &Arc<Self>, unknown: Outcome, on: Option<String>) {
        let id = unknown.id;
        let runs_long = unknown.tool == RUN_SHELL;
        locked(&self.abroad).insert(id, unknown);
        let asking = Arc::clone(self);
        tokio::spawn(async move {
            match on {
                None => {
                    time::sleep(RUN_FOR + END_ARRIVES).await;
                    if runs_long && let Some(pc) = asking.answered_on(id).await {
                        asking.while_reached(&pc).await;
                    }
                }
                Some(pc) => asking.while_reached(&pc).await,
            }
            asking.end_abroad(id, None);
        });
    }

    /// Takes a step of a card that another PC wrote down and this one now holds too.
    pub(crate) fn arrived(self: &Arc<Self>, step: CardStep) {
        if matches!(step, CardStep::Passed { .. }) {
            self.passed.notify_one();
            return;
        }
        if let CardStep::Asked(asked) = step {
            tokio::spawn(Arc::clone(self).take_up_late(asked.card));
            return;
        }
        if !self.book.get().is_some_and(|book| (book.main)()) {
            return;
        }
        match step {
            CardStep::Done { card, text } => self.end_abroad(card, Some(text)),
            CardStep::Answered { card, ok, .. } => {
                let Some(Card {
                    held: Held::Call(call, _),
                    topic,
                    ..
                }) = self.take(&Decision {
                    id: card,
                    ok,
                    app_wide: false,
                })
                else {
                    return;
                };
                self.app.decided(topic.as_deref(), card, ok);
                let text = if ok { UNKNOWN } else { DECLINED };
                let unknown = Outcome {
                    id: card,
                    call: Some(call.id),
                    tool: call.name,
                    text: String::from(text),
                    files: Vec::new(),
                    topic,
                };
                self.await_end(unknown, None);
                if !ok {
                    self.end_abroad(card, None);
                }
            }
            CardStep::Asked(_) | CardStep::Posted { .. } | CardStep::Passed { .. } => {}
        }
    }
}

/// Passes the cards that still wait here on to the PC that runs the main session, each time
/// another one does and is reached. A card that was just passed here stays a while, as the PC that
/// passed it on may be quitting and still look like the one that runs the main session.
pub(crate) async fn pass_on(asking: Arc<Asking>, linked: Linked) {
    let mut passed = None;
    loop {
        let main = linked
            .main_pc()
            .filter(|main| *main != linked.own)
            .and_then(|main| linked.hub.line_of(&main).map(|line| (main, line)));
        if main != passed {
            passed = match main {
                Some((main, line)) if asking.pass_on(&main).await => Some((main, line)),
                _ => None,
            };
        }
        tokio::select! {
            () = time::sleep(PASS_LOOK_EVERY) => {}
            () = asking.passed_here() => {
                time::sleep(LOOK_EVERY).await;
                passed = None;
            }
        }
    }
}

#[cfg(test)]
#[path = "kept.test.rs"]
mod tests;
