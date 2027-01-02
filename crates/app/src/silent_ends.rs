//! Requests the default conversation passed on to a channel that the channel ended without a
//! word. The channel's answer is what the default conversation shows, so without one the owner
//! would not learn that the work is over. A line in the answer's place says only that.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::Mutex;

use dotori_connectors::channel::DECISION;
use dotori_connectors::channel::PASSED_FROM_DEFAULT;
use dotori_connectors::channel::TOPIC;
use dotori_connectors::channel::app::AppChannel;
use dotori_core::channel::AppWindow;
use dotori_core::channel::Traffic;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::ThreadRef;
use dotori_core::lock::locked;
use dotori_core::message::Address;
use tokio::sync::watch;

use crate::confirm::ASKS_THE_OWNER;
use crate::confirm::waited;
use crate::words::words;

struct Request<'a> {
    thread: ThreadRef,
    address: &'a Address,
    open: bool,
}

#[derive(Default)]
struct Pending<'a> {
    cards: usize,
    jobs: usize,
    commands: Vec<&'a str>,
    owner_calls: Vec<&'a str>,
}

impl Pending<'_> {
    fn nothing(&self) -> bool {
        self.cards == 0 && self.jobs == 0 && self.commands.is_empty()
    }
}

/// Which entry of `entries`, a channel's conversation, ended a request of the default
/// conversation without a word, and where the answer would have gone. Work that still waits for a
/// job or for the owner has not ended, and words beside a job handed off are not its answer.
pub(crate) fn ends<'a>(entries: &[&'a Entry]) -> Vec<(usize, &'a Address)> {
    let mut requests: Vec<Request<'a>> = Vec::new();
    let mut pending = Pending::default();
    let mut ends = Vec::new();
    for (n, entry) in entries.iter().enumerate() {
        match entry {
            Entry::Heard { thread, message } => match message.address.channel.as_str() {
                DECISION => pending.cards = pending.cards.saturating_sub(1),
                TOPIC
                    if message
                        .address
                        .place
                        .as_str()
                        .starts_with(PASSED_FROM_DEFAULT) =>
                {
                    requests.retain(|request| request.thread != *thread);
                    requests.push(Request {
                        thread: *thread,
                        address: &message.address,
                        open: true,
                    });
                }
                _ => {}
            },
            Entry::ToolReturned { call, result } => {
                pending.commands.retain(|left| *left != call.as_str());
                if result.as_ref().is_ok_and(|output| output.running.is_some()) {
                    pending.commands.push(call.as_str());
                }
                let asked = pending.owner_calls.contains(&call.as_str());
                if result.as_ref().is_ok_and(|output| asked || waited(output)) {
                    pending.cards += 1;
                }
            }
            Entry::SubSessionReturned { .. } => pending.jobs = pending.jobs.saturating_sub(1),
            Entry::DeliveryFailed { thread, .. } => reopen(&mut requests, *thread, true),
            Entry::Acted { actions, more, .. } => {
                let mut calls = *more;
                let hands_off = actions
                    .iter()
                    .any(|action| matches!(action, Action::Delegate(_)));
                for action in actions {
                    match action {
                        Action::Say { .. } if hands_off => {}
                        Action::Say { thread, .. } => reopen(&mut requests, *thread, false),
                        Action::Delegate(_) => pending.jobs += 1,
                        Action::UseTool(call) => {
                            calls = true;
                            if ASKS_THE_OWNER.contains(&call.name.as_str()) {
                                pending.owner_calls.push(call.id.as_str());
                            }
                        }
                    }
                }
                let over = !calls && pending.nothing();
                if over && !goes_on(&entries[n + 1..]) {
                    ends.extend(
                        requests
                            .drain(..)
                            .filter(|request| request.open)
                            .map(|request| (n, request.address)),
                    );
                }
            }
            _ => {}
        }
    }
    ends
}

fn reopen(requests: &mut [Request<'_>], thread: ThreadRef, open: bool) {
    for request in requests {
        if request.thread == thread {
            request.open = open;
        }
    }
}

fn goes_on(after: &[&Entry]) -> bool {
    after.iter().find_map(|entry| match entry {
        Entry::Heard { .. } | Entry::SubSessionReturned { .. } | Entry::SubSessionAway { .. } => {
            Some(false)
        }
        Entry::Acted { .. } | Entry::Unsent { .. } | Entry::ModelFailed { .. } => Some(true),
        _ => None,
    }) == Some(true)
}

/// Where the answers would have gone to the requests that the reply `actions` to `conversation`
/// ends without a word, if it is the turn's last.
pub(crate) fn left(conversation: &[Entry], actions: &[Action]) -> Vec<Address> {
    let reply = Entry::Acted {
        actions: actions.to_vec(),
        answered: conversation.len(),
        trace: None,
        more: false,
    };
    let entries: Vec<&Entry> = conversation.iter().chain([&reply]).collect();
    ends(&entries)
        .into_iter()
        .filter(|(n, _)| *n == conversation.len())
        .map(|(_, address)| address.clone())
        .collect()
}

/// The line that stands where the answer would have been.
pub(crate) fn line(topic: Option<&str>, address: &Address) -> Traffic {
    Traffic {
        topic: topic.map(str::to_owned),
        address: address.clone(),
        who: String::from("dotori"),
        text: String::from(words().chat.ended_without_words),
        files: Vec::new(),
        before_card: false,
    }
}

/// The requests whose work ends without a word once the turn under way is over.
#[derive(Default)]
pub(crate) struct SilentEnds(Mutex<BTreeMap<String, Vec<Address>>>);

impl SilentEnds {
    /// Takes the reply `actions` to `conversation` in `topic`, which may be the turn's last.
    pub(crate) fn acted(&self, topic: Option<&str>, conversation: &[Entry], actions: &[Action]) {
        let Some(topic) = topic else {
            return;
        };
        self.held()
            .entry(topic.to_owned())
            .or_default()
            .extend(left(conversation, actions));
    }

    /// Forgets what the last reply in `topic` left when the model is called again in the same
    /// turn, so that reply was not the last one.
    pub(crate) fn called(&self, topic: Option<&str>, conversation: &[Entry]) {
        let same_turn = matches!(
            conversation.last(),
            Some(Entry::Acted { .. } | Entry::Unsent { .. })
        );
        if let Some(topic) = topic.filter(|_| same_turn) {
            self.held().remove(topic);
        }
    }

    #[cfg(test)]
    pub(crate) fn any(&self) -> bool {
        self.held().values().any(|left| !left.is_empty())
    }

    fn held(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Vec<Address>>> {
        locked(&self.0)
    }

    fn over(&self, working: &BTreeMap<Option<String>, bool>) -> Vec<Traffic> {
        let mut held = self.held();
        let over: Vec<String> = held
            .keys()
            .filter(|topic| working.get(&Some((*topic).clone())) != Some(&true))
            .cloned()
            .collect();
        over.into_iter()
            .filter_map(|topic| Some((held.remove(&topic)?, topic)))
            .flat_map(|(addresses, topic)| {
                addresses
                    .into_iter()
                    .map(move |address| line(Some(&topic), &address))
            })
            .collect()
    }

    /// Shows a line for each request that ended without a word, once its channel stops working.
    pub(crate) async fn show(
        self: Arc<Self>,
        mut working: watch::Receiver<BTreeMap<Option<String>, bool>>,
        app: Arc<AppChannel>,
    ) {
        while working.changed().await.is_ok() {
            let over = self.over(&working.borrow_and_update());
            for line in over {
                let _ = app.show(line).await;
            }
        }
    }
}

#[cfg(test)]
#[path = "silent_ends.test.rs"]
mod tests;
