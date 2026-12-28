//! Desktop notifications for what happens while the owner is not looking at the chat window: a
//! reply, a failure, a card that waits for them, a routine's result. The daemon shows them,
//! since it runs with no window open, and a click brings the owner to the thing in the chat
//! window.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::thread;

use dotori_connectors::channel::PASSED_FROM_DEFAULT;
use dotori_connectors::channel::app::AppChannel;
use dotori_link::window::Spot;
use dotori_link::window::ToWindow;
use dotori_native::notice::Notifier;
use tokio::sync::broadcast::error::RecvError;
use unicode_segmentation::UnicodeSegmentation;

pub(crate) mod phones;
pub(crate) mod seats;

use crate::asked;
use crate::identity;
use crate::launch;
use crate::routines;
use crate::routines::ROUTINE;
#[cfg(target_os = "windows")]
use crate::shell_name;
use crate::words::words;

const BODY_LIMIT: usize = 200;
const ELLIPSIS: char = '…';
#[cfg(target_os = "windows")]
const APP_ID: &str = shell_name::APP_ID;
#[cfg(not(target_os = "windows"))]
const APP_ID: &str = "dotori";

/// What a notification is about. The same topic replaces the notification before it, so a burst of
/// replies is one notification.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Topic {
    Reply,
    Ask(u64),
    Form(u64),
    Routine(String),
}

impl Topic {
    /// The tag the platform knows the notification by, which [`Topic::parse`] reads back.
    pub(crate) fn tag(&self) -> String {
        match self {
            Self::Reply => String::from("reply"),
            Self::Ask(id) => format!("ask:{id}"),
            Self::Form(id) => format!("form:{id}"),
            Self::Routine(place) => format!("routine:{place}"),
        }
    }

    pub(crate) fn parse(tag: &str) -> Option<Self> {
        if tag == "reply" {
            return Some(Self::Reply);
        }
        let (kind, rest) = tag.split_once(':')?;
        match kind {
            "ask" => rest.parse().ok().map(Self::Ask),
            "form" => rest.parse().ok().map(Self::Form),
            "routine" => Some(Self::Routine(rest.to_owned())),
            _ => None,
        }
    }

    fn in_main(&self) -> bool {
        matches!(self, Self::Ask(_) | Self::Form(_))
    }

    fn spot(&self) -> Spot {
        match self {
            Self::Ask(id) => Spot::Ask { id: *id },
            Self::Form(id) => Spot::Form { id: *id },
            Self::Reply | Self::Routine(_) => Spot::End,
        }
    }
}

/// The platform notification tag for `topic` inside `chat_topic` (`None` for the default
/// conversation), which [`parse_tag`] reads back. A card the default conversation shows whichever
/// topic it is of names no topic, so pressing its notification opens it there.
pub(crate) fn tag_for(chat_topic: Option<&str>, topic: &Topic) -> String {
    match chat_topic {
        Some(chat_topic) if !chat_topic.is_empty() && !topic.in_main() => {
            format!("topic:{chat_topic}:{}", topic.tag())
        }
        _ => topic.tag(),
    }
}

/// Reads back the conversation topic and notification topic from a platform tag.
pub(crate) fn parse_tag(tag: &str) -> Option<(Option<String>, Topic)> {
    if let Some(rest) = tag.strip_prefix("topic:") {
        let (chat_topic, inner) = rest.split_once(':')?;
        if chat_topic.is_empty() {
            return None;
        }
        return Topic::parse(inner).map(|topic| (Some(chat_topic.to_owned()), topic));
    }
    Topic::parse(tag).map(|topic| (None, topic))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Notice {
    pub(crate) topic: Topic,
    pub(crate) title: String,
    pub(crate) body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Show(Notice),
    Withdraw(Topic),
}

/// What a line of the conversation does to the notifications, in the words its card shows.
pub(crate) fn read(line: &ToWindow) -> Option<Change> {
    let notice = |topic, title, body| Some(Change::Show(Notice { topic, title, body }));
    match line {
        ToWindow::Reply { text, files, .. } => {
            notice(Topic::Reply, identity::name(), said(text, files))
        }
        ToWindow::ModelFailed { failure, .. } => notice(
            Topic::Reply,
            identity::name(),
            (words().chat.failure_reason)(*failure).to_owned(),
        ),
        ToWindow::Ask {
            id, tool, input, ..
        } => {
            let (fields, _) = asked::asked_fields(tool, input, false);
            let purpose = fields
                .into_iter()
                .find(|(key, _)| key == dotori_connectors::tool::basic::PURPOSE)
                .map_or_else(String::new, |(_, purpose)| plain(&purpose));
            notice(Topic::Ask(*id), String::from(asked::title(tool)), purpose)
        }
        ToWindow::Form { id, form, .. } => {
            notice(Topic::Form(*id), asked::form_title(form), String::new())
        }
        ToWindow::Traffic {
            channel,
            place,
            who,
            text,
            ..
        } if channel == ROUTINE && who == "dotori" => {
            let result = routines::delivery(text).map_or(text.as_str(), |(_, rest)| rest);
            notice(Topic::Routine(place.clone()), place.clone(), plain(result))
        }
        ToWindow::Traffic {
            channel,
            place,
            who,
            text,
            files,
            ..
        } if channel == crate::topics::TOPIC
            && (crate::topics::is_reply_place(place) || place.starts_with(PASSED_FROM_DEFAULT))
            && who == "dotori" =>
        {
            notice(Topic::Reply, identity::name(), said(text, files))
        }
        ToWindow::Decided { id, .. } | ToWindow::Lapsed { id } => {
            Some(Change::Withdraw(Topic::Ask(*id)))
        }
        ToWindow::FormClosed { id, .. } => Some(Change::Withdraw(Topic::Form(*id))),
        _ => None,
    }
}

fn said(text: &str, files: &[String]) -> String {
    if !text.trim().is_empty() {
        return plain(text);
    }
    let names: Vec<&str> = files
        .iter()
        .filter_map(|file| file.rsplit(['/', '\\']).next())
        .collect();
    names.join(", ")
}

fn answers(line: &ToWindow) -> bool {
    matches!(
        line,
        ToWindow::Traffic { channel, place, who, .. }
            if channel == crate::topics::TOPIC
                && place.starts_with(PASSED_FROM_DEFAULT)
                && who == "dotori"
    )
}

fn retells(line: &ToWindow) -> bool {
    matches!(
        line,
        ToWindow::Traffic { channel, place, .. }
            if channel == crate::topics::TOPIC && crate::topics::is_reply_place(place)
    )
}

/// `markdown` as plain words on one line, cut to a length a notification holds.
pub(crate) fn plain(markdown: &str) -> String {
    let joined = flat(markdown);
    let mut graphemes = joined.graphemes(true);
    let mut kept: String = graphemes.by_ref().take(BODY_LIMIT).collect();
    if graphemes.next().is_some() {
        kept.push(ELLIPSIS);
    }
    kept
}

/// `markdown` as plain words on one line, whole.
pub(crate) fn flat(markdown: &str) -> String {
    let lines: Vec<String> = markdown
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("```") && !line.starts_with("~~~"))
        .filter(|line| !is_rule(line))
        .map(|line| inline(block(line)))
        .collect();
    lines
        .iter()
        .flat_map(|line| line.split_whitespace())
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_rule(line: &str) -> bool {
    let marks = line.chars().filter(|mark| !mark.is_whitespace());
    let mut marks = marks.peekable();
    marks.peek().is_some_and(|first| "-*_|:".contains(*first))
        && marks.all(|mark| "-*_|:".contains(mark))
        && line.chars().filter(|mark| "-*_".contains(*mark)).count() >= 3
}

fn block(line: &str) -> &str {
    let line = line.trim_start_matches(['>', ' ']);
    let hashes = line.len() - line.trim_start_matches('#').len();
    if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
        return line[hashes..].trim_start();
    }
    for marker in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(marker) {
            return task(rest);
        }
    }
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if (1..=9).contains(&digits)
        && let Some(rest) = line[digits..]
            .strip_prefix(". ")
            .or_else(|| line[digits..].strip_prefix(") "))
    {
        return rest;
    }
    line
}

fn task(item: &str) -> &str {
    ["[ ] ", "[x] ", "[X] "]
        .iter()
        .find_map(|box_| item.strip_prefix(box_))
        .unwrap_or(item)
}

fn inline(line: &str) -> String {
    let mut shown = String::new();
    let mut rest = line;
    while let Some(next) = rest.chars().next() {
        if let Some((label, after)) = link(rest) {
            shown.push_str(&inline(label));
            rest = after;
        } else if ["**", "__", "~~"].iter().any(|mark| rest.starts_with(mark)) {
            rest = &rest[2..];
        } else if next == '*' || next == '`' {
            rest = &rest[1..];
        } else {
            shown.push(next);
            rest = &rest[next.len_utf8()..];
        }
    }
    shown
}

fn link(text: &str) -> Option<(&str, &str)> {
    let text = text.strip_prefix('!').unwrap_or(text).strip_prefix('[')?;
    let (label, after) = text.split_once("](")?;
    let (_, after) = after.split_once(')')?;
    Some((label, after))
}

/// Where notifications go: the desktop's, or a fake that records them.
pub(crate) trait Platform: Send + Sync {
    fn show(&self, tag: &str, title: &str, body: &str);
    fn withdraw(&self, tag: &str);
    fn withdraw_all(&self);
}

/// Every place in `places` at once, as the desktop and the owner's phones.
pub(crate) struct Everywhere(pub(crate) Vec<Arc<dyn Platform>>);

impl Platform for Everywhere {
    fn show(&self, tag: &str, title: &str, body: &str) {
        for place in &self.0 {
            place.show(tag, title, body);
        }
    }

    fn withdraw(&self, tag: &str) {
        for place in &self.0 {
            place.withdraw(tag);
        }
    }

    fn withdraw_all(&self) {
        for place in &self.0 {
            place.withdraw_all();
        }
    }
}

/// Which notifications are currently shown so resolved prompts and watched topics can withdraw
/// them cleanly.
pub(crate) struct Notices {
    platform: Arc<dyn Platform>,
    shown: HashSet<(Option<String>, Topic)>,
    #[cfg(test)]
    watched: bool,
}

impl Notices {
    pub(crate) fn new(platform: Arc<dyn Platform>) -> Self {
        Self {
            platform,
            shown: HashSet::new(),
            #[cfg(test)]
            watched: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn line(&mut self, line: &ToWindow) {
        self.line_in(None, line);
    }

    #[cfg(test)]
    pub(crate) fn line_in(&mut self, chat_topic: Option<&str>, line: &ToWindow) {
        self.line_if_unwatched(chat_topic, line, self.watched);
    }

    pub(crate) fn line_if_unwatched(
        &mut self,
        chat_topic: Option<&str>,
        line: &ToWindow,
        topic_watched: bool,
    ) {
        let key_topic = chat_topic
            .filter(|topic| !topic.is_empty() && !answers(line))
            .map(str::to_owned);
        if key_topic.is_none() && retells(line) {
            return;
        }
        match read(line) {
            Some(Change::Show(notice)) if !topic_watched => {
                self.platform.show(
                    &tag_for(key_topic.as_deref(), &notice.topic),
                    &notice.title,
                    &notice.body,
                );
                self.shown.insert((key_topic, notice.topic));
            }
            Some(Change::Withdraw(topic))
                if self.shown.remove(&(key_topic.clone(), topic.clone())) =>
            {
                self.platform
                    .withdraw(&tag_for(key_topic.as_deref(), &topic));
            }
            _ => {}
        }
    }

    #[cfg(test)]
    pub(crate) fn watched(&mut self, watched: bool) {
        self.watched = watched;
        if watched && !self.shown.is_empty() {
            self.shown.clear();
            self.platform.withdraw_all();
        }
    }

    pub(crate) fn withdraw_watched(
        &mut self,
        mut is_watched: impl FnMut(Option<&str>, &Topic) -> bool,
    ) {
        if self.shown.is_empty() {
            return;
        }
        let drop: Vec<(Option<String>, Topic)> = self
            .shown
            .iter()
            .filter(|(chat_topic, topic)| is_watched(chat_topic.as_deref(), topic))
            .cloned()
            .collect();
        if drop.is_empty() {
            return;
        }
        if drop.len() == self.shown.len() {
            self.shown.clear();
            self.platform.withdraw_all();
            return;
        }
        for (chat_topic, topic) in drop {
            if self.shown.remove(&(chat_topic.clone(), topic.clone())) {
                self.platform
                    .withdraw(&tag_for(chat_topic.as_deref(), &topic));
            }
        }
    }
}

/// Brings the owner to what the notification tagged `tag` was about: the chat window comes to
/// the front, or opens, and shows it.
pub(crate) fn click(app: &AppChannel, tag: &str) {
    let Some((chat_topic, topic)) = parse_tag(tag) else {
        return;
    };
    launch::open("window");
    app.reveal(topic.spot(), chat_topic);
}

/// Shows a notification for what windows are shown while no window shows that topic to the owner,
/// until the channel ends.
pub(crate) async fn follow(app: Arc<AppChannel>, platform: Arc<dyn Platform>) {
    let mut published = app.published();
    let mut watched = app.watched();
    let _ = *watched.borrow_and_update();
    let mut notices = Notices::new(platform);
    loop {
        tokio::select! {
            got = published.recv() => match got {
                Ok(published) => {
                    if let Ok(line) = serde_json::from_str::<ToWindow>(&published.line) {
                        let topic = published.topic.as_deref();
                        notices.line_if_unwatched(topic, &line, app.sees(topic, &line));
                    }
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
            changed = watched.changed() => {
                if changed.is_err() {
                    return;
                }
                let _ = *watched.borrow_and_update();
                notices.withdraw_watched(|chat_topic, topic| {
                    app.watched_topic(chat_topic) || (topic.in_main() && app.watched_topic(None))
                });
            }
        }
    }
}

enum Job {
    Show {
        tag: String,
        title: String,
        body: String,
    },
    Withdraw(String),
    WithdrawAll,
}

/// The desktop's notifications. Nothing is made until the first one is shown, so a daemon that
/// never notifies holds no connection to the desktop and no thread.
pub(crate) struct Desktop {
    app: Arc<AppChannel>,
    worker: OnceLock<mpsc::Sender<Job>>,
    logged: Arc<AtomicBool>,
}

impl Desktop {
    pub(crate) fn new(app: Arc<AppChannel>) -> Self {
        Self {
            app,
            worker: OnceLock::new(),
            logged: Arc::new(AtomicBool::new(false)),
        }
    }

    fn start(&self) -> mpsc::Sender<Job> {
        let (jobs, heard) = mpsc::channel();
        let app = Arc::clone(&self.app);
        let logged = Arc::clone(&self.logged);
        let started = thread::Builder::new()
            .name(String::from("dotori-notices"))
            .spawn(move || run(&app, &heard, &logged));
        if let Err(error) = started {
            eprintln!("dotori: desktop notifications are off: {error}");
        }
        jobs
    }

    fn send(&self, job: Job) {
        if let Some(worker) = self.worker.get() {
            let _ = worker.send(job);
        }
    }
}

impl Platform for Desktop {
    fn show(&self, tag: &str, title: &str, body: &str) {
        let worker = self.worker.get_or_init(|| self.start());
        let _ = worker.send(Job::Show {
            tag: tag.to_owned(),
            title: title.to_owned(),
            body: body.to_owned(),
        });
    }

    fn withdraw(&self, tag: &str) {
        self.send(Job::Withdraw(tag.to_owned()));
    }

    fn withdraw_all(&self) {
        self.send(Job::WithdrawAll);
    }
}

fn run(app: &Arc<AppChannel>, jobs: &mpsc::Receiver<Job>, logged: &AtomicBool) {
    let mut notifier: Option<Notifier> = None;
    while let Ok(job) = jobs.recv() {
        if notifier.is_none() && matches!(job, Job::Show { .. }) {
            let clicking = Arc::clone(app);
            notifier = Notifier::new(APP_ID, move |tag| {
                click(&clicking, &tag);
            })
            .inspect_err(|error| failed(logged, error))
            .ok();
        }
        let Some(connected) = &notifier else {
            continue;
        };
        let done = match job {
            Job::Show { tag, title, body } => {
                connected.show(&identity::name(), &tag, &title, &body)
            }
            Job::Withdraw(tag) => connected.withdraw(&tag),
            Job::WithdrawAll => connected.withdraw_all(),
        };
        if let Err(error) = done {
            failed(logged, &error);
            notifier = None;
        }
    }
}

fn failed(logged: &AtomicBool, error: &str) {
    if !logged.swap(true, Ordering::Relaxed) {
        eprintln!("dotori: desktop notifications fail, and later ones may too: {error}");
    }
}

#[cfg(test)]
#[path = "notices.test.rs"]
mod tests;
