//! A card that waits for the owner also goes to Slack, Discord or Telegram when the owner asked
//! there, with a button for each answer. The window's card stays. Whichever answer comes first
//! decides, through the same path a window's answer takes, and the card in the chat then says who
//! decided or that it can no longer be done. A card that takes typed values never goes to a chat:
//! the room only hears that the window shows it. A card also tells the room when the model could
//! not answer there, with a button to try again, which settles when the model is called again or
//! when anything comes after the failure.

use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::card;
use dotori_connectors::channel::card::Button;
use dotori_connectors::channel::card::Card;
use dotori_connectors::channel::card::Cards;
use dotori_connectors::channel::card::Posted;
use dotori_connectors::channel::card::Press;
use dotori_core::conversation::CardStep;
use dotori_core::llm::Failure;
use dotori_core::message::Audience;
use dotori_core::message::Place;
use dotori_core::tool::Origin;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;

use crate::asked;
use crate::confirm::Status;
use crate::words::words;

const CLOSED_KEPT: usize = 256;
/// The most accounts a chat card offers as buttons; the window offers the rest.
pub(crate) const MOST_ACCOUNTS: usize = 8;

/// The cards posted in chats that still wait, and the chats they can go to.
pub(crate) struct RoomCards {
    app: Arc<AppChannel>,
    rooms: Mutex<HashMap<String, Arc<dyn Cards>>>,
    desk: Mutex<Desk>,
    next: AtomicU64,
    posted: Mutex<Option<mpsc::UnboundedSender<CardStep>>>,
    screen: mpsc::UnboundedSender<Value>,
}

#[derive(Default)]
struct Desk {
    cards: HashMap<String, Open>,
    closed: VecDeque<String>,
    calls: HashMap<u64, BrowserCall>,
    showing: bool,
}

struct BrowserCall {
    origin: Origin,
    shown: Option<u64>,
}

struct Open {
    key: Key,
    channel: String,
    card: Card,
    owner: String,
    answers: Vec<Answer>,
    posted: Option<Posted>,
    settled: Option<String>,
    answered: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Call(u64),
    LogIn(u64),
    /// The model's last failure, the only one that can be tried again.
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Retry,
    Call {
        id: u64,
        ok: bool,
    },
    LogIn {
        card: u64,
        allow: bool,
        account: usize,
        trust: bool,
    },
}

/// A call as its card shows it: its tool, its input and the PC it acts on, if it acts on one.
pub(crate) type Call<'a> = (&'a str, &'a str, Option<&'a str>);

type Face = (String, Vec<(String, String)>, Vec<String>);

fn call_face(id: u64, (tool, input, pc): Call<'_>) -> (Face, Vec<(Button, Answer)>) {
    let face = asked::short_face(tool, input, pc);
    let (notes, choices) = if face.answerable {
        (
            Vec::new(),
            [(words().chat.decline, false), (words().chat.allow, true)]
                .into_iter()
                .map(|(label, ok)| (button(label, ok), Answer::Call { id, ok }))
                .collect(),
        )
    } else {
        (vec![String::from(words().chat.spot_in_window)], Vec::new())
    };
    let notes = face
        .cut
        .then(|| String::from(words().chat.whole_on_pc))
        .into_iter()
        .chain(notes)
        .collect();
    let rows = face
        .rows
        .into_iter()
        .map(|row| (row.label, row.value))
        .collect();
    let title = match face.pc {
        Some(pc) => format!("{} ({pc})", face.title),
        None => face.title,
    };
    ((title, rows, notes), choices)
}

impl RoomCards {
    /// The cards, which name the assistant as the settings call it now, and where the lines for
    /// the browser's screen come out.
    pub(crate) fn new(app: Arc<AppChannel>) -> (Arc<Self>, mpsc::UnboundedReceiver<Value>) {
        let (screen, lines) = mpsc::unbounded_channel();
        let cards = Arc::new(Self {
            app,
            rooms: Mutex::new(HashMap::new()),
            desk: Mutex::new(Desk::default()),
            next: AtomicU64::new(1),
            posted: Mutex::new(None),
            screen,
        });
        (cards, lines)
    }

    /// Posts cards through `chats` from now on, and takes the owner's presses there.
    pub(crate) fn connect(self: &Arc<Self>, chats: &[Arc<dyn Cards>]) {
        let mut rooms = self.rooms.lock().expect("unpoisoned");
        rooms.clear();
        for chat in chats {
            let channel = chat.id().as_str().to_owned();
            rooms.insert(channel.clone(), Arc::clone(chat));
            let mut presses = chat.presses();
            let cards = Arc::clone(self);
            tokio::spawn(async move {
                while let Some(press) = presses.recv().await {
                    cards.press(&channel, press).await;
                }
            });
        }
    }

    fn room(&self, origin: &Origin) -> Option<Arc<dyn Cards>> {
        self.rooms
            .lock()
            .expect("unpoisoned")
            .get(origin.address.channel.as_str())
            .cloned()
    }

    /// Every post of a call's card from now on, as the step the record keeps.
    pub(crate) fn posted(&self) -> mpsc::UnboundedReceiver<CardStep> {
        let (tell, posted) = mpsc::unbounded_channel();
        *self.posted.lock().expect("unpoisoned") = Some(tell);
        posted
    }

    /// Posts the call `id` that waits for the owner where `origin` says they asked, if it was a
    /// chat. A room only the owner reads gets the card. Any other room gets only a pointer, and
    /// the card goes to the place in that chat only the owner reads, or nowhere if it has none.
    pub(crate) fn ask(self: &Arc<Self>, origin: Option<Origin>, id: u64, call: Call<'_>) {
        self.ask_again(origin, id, call, &[]);
    }

    /// Like [`RoomCards::ask`], but a card that is in the chat already, as `posted` says, waits
    /// there again instead of going out once more.
    pub(crate) fn ask_again(
        self: &Arc<Self>,
        origin: Option<Origin>,
        id: u64,
        call: Call<'_>,
        posted: &[CardStep],
    ) {
        let Some(origin) = origin else {
            return;
        };
        let in_chat = |with_answers: bool| {
            posted.iter().find_map(|step| match step {
                CardStep::Posted {
                    channel,
                    room,
                    message,
                    tag,
                    answers,
                    ..
                } if *channel == origin.address.channel && *answers == with_answers => Some((
                    tag.clone(),
                    Posted {
                        room: room.clone(),
                        message: message.clone(),
                    },
                )),
                _ => None,
            })
        };
        let (face, choices) = call_face(id, call);
        let key = Key::Call(id);
        let room = self.room(&origin);
        let owner_only = origin.audience == Some(Audience::Owner);
        let direct = if owner_only {
            Some(origin.address.place.clone())
        } else {
            room.as_ref().and_then(|room| room.direct_place())
        };
        let channel = origin.address.channel.as_str();
        match (in_chat(true), &room, direct) {
            (Some(at), ..) => self.wait_at(key, channel, at, &origin.owner, face, choices),
            (None, Some(room), Some(direct)) => self.post(
                key,
                Arc::clone(room),
                (direct, origin.owner.clone()),
                face,
                choices,
                Some(true),
            ),
            _ => return,
        }
        if owner_only {
            return;
        }
        let pointer = (
            String::from(words().chat.sent_by_dm),
            Vec::new(),
            Vec::new(),
        );
        match (in_chat(false), room) {
            (Some(at), _) => self.wait_at(key, channel, at, &origin.owner, pointer, Vec::new()),
            (None, Some(room)) => self.post(
                key,
                room,
                (origin.address.place, origin.owner),
                pointer,
                Vec::new(),
                Some(false),
            ),
            (None, None) => {}
        }
    }

    fn wait_at(
        &self,
        key: Key,
        channel: &str,
        (tag, posted): (String, Posted),
        owner: &str,
        (title, rows, notes): Face,
        choices: Vec<(Button, Answer)>,
    ) {
        let (buttons, answers) = choices.into_iter().unzip();
        let card = Card {
            tag: tag.clone(),
            title,
            rows,
            notes,
            buttons,
        };
        self.desk.lock().expect("unpoisoned").cards.insert(
            tag,
            Open {
                key,
                channel: channel.to_owned(),
                card,
                owner: owner.to_owned(),
                answers,
                posted: Some(posted),
                settled: None,
                answered: false,
            },
        );
    }

    /// Leaves the cards of the calls `ids` in the chats as they are, for the next main session.
    pub(crate) fn let_go(&self, ids: &[u64]) {
        self.desk
            .lock()
            .expect("unpoisoned")
            .cards
            .retain(|_, open| !matches!(open.key, Key::Call(id) if ids.contains(&id)));
    }

    /// Posts where `origin` says the owner last spoke, if it was a chat room, that the model could
    /// not answer. The card goes to the room itself, whoever else reads it, since it holds no
    /// one's private matters.
    pub(crate) fn failed(self: &Arc<Self>, origin: Option<Origin>, failure: Failure) {
        let Some(origin) = origin else {
            return;
        };
        let Some(room) = self.room(&origin) else {
            return;
        };
        self.settle(Key::Failed, |_| String::new());
        let chat = &words().chat;
        let face = (
            String::from(chat.no_answer),
            Vec::new(),
            vec![String::from(
                (chat.failure_reason_away)(failure).unwrap_or((chat.failure_reason)(failure)),
            )],
        );
        let choices = match failure {
            Failure::Key => Vec::new(),
            _ => vec![(button(chat.retry, true), Answer::Retry)],
        };
        self.open(
            Key::Failed,
            room,
            origin.address.place,
            origin.owner,
            face,
            choices,
        );
    }

    fn retried(&self) {
        self.settle(Key::Failed, |owner| (words().chat.retried_by)(owner));
    }

    fn failure_passed(&self) {
        self.settle(Key::Failed, |_| String::new());
    }

    /// Says in every chat that the call `id` was decided, or with `None` that it no longer
    /// waits.
    pub(crate) fn decided(&self, id: u64, ok: Option<bool>) {
        self.settle(Key::Call(id), |owner| said(owner, ok));
    }

    /// Says in every chat that no call waits any more, as when this PC takes up the main session
    /// again or gives it up.
    pub(crate) fn lapse_calls(&self) {
        self.resync(|_| Status::Lapsed);
    }

    /// Settles the cards of every call `status` no longer counts as waiting.
    pub(crate) fn resync(&self, status: impl Fn(u64) -> Status) {
        let ids: Vec<u64> = self
            .desk
            .lock()
            .expect("unpoisoned")
            .cards
            .values()
            .filter_map(|open| match open.key {
                Key::Call(id) => Some(id),
                Key::LogIn(_) | Key::Failed => None,
            })
            .collect();
        for id in ids {
            match status(id) {
                Status::Waiting => {}
                Status::Decided(ok) => self.decided(id, Some(ok)),
                Status::Lapsed => self.decided(id, None),
            }
        }
    }

    fn open(
        self: &Arc<Self>,
        key: Key,
        room: Arc<dyn Cards>,
        place: Place,
        owner: String,
        face: Face,
        choices: Vec<(Button, Answer)>,
    ) {
        self.post(key, room, (place, owner), face, choices, None);
    }

    fn post(
        self: &Arc<Self>,
        key: Key,
        room: Arc<dyn Cards>,
        (place, owner): (Place, String),
        (title, rows, notes): Face,
        choices: Vec<(Button, Answer)>,
        answers_here: Option<bool>,
    ) {
        let Ok(tag) = card::tag() else {
            eprintln!("dotori: no card goes to the chat, as no tag could be made");
            return;
        };
        let (buttons, answers) = choices.into_iter().unzip();
        let card = Card {
            tag: tag.clone(),
            title,
            rows,
            notes,
            buttons,
        };
        {
            let mut desk = self.desk.lock().expect("unpoisoned");
            if let Key::LogIn(ticket) = key
                && !desk.calls.contains_key(&ticket)
            {
                return;
            }
            desk.cards.insert(
                tag.clone(),
                Open {
                    key,
                    channel: room.id().as_str().to_owned(),
                    card: card.clone(),
                    owner,
                    answers,
                    posted: None,
                    settled: None,
                    answered: false,
                },
            );
        }
        let cards = Arc::clone(self);
        tokio::spawn(async move {
            let posted = room.post(place, card.clone()).await;
            let settled = {
                let mut desk = cards.desk.lock().expect("unpoisoned");
                match (&posted, desk.cards.get_mut(&tag)) {
                    (Ok(posted), Some(waiting)) => match waiting.settled.take() {
                        Some(said) => {
                            desk.close(&tag);
                            Some((posted.clone(), said))
                        }
                        None => {
                            waiting.posted = Some(posted.clone());
                            None
                        }
                    },
                    _ => {
                        desk.cards.remove(&tag);
                        None
                    }
                }
            };
            if let (Ok(posted), Key::Call(id)) = (&posted, key)
                && settled.is_none()
                && let Some(answers) = answers_here
                && let Some(tell) = &*cards.posted.lock().expect("unpoisoned")
            {
                let _ = tell.send(CardStep::Posted {
                    card: id,
                    channel: room.id().clone(),
                    room: posted.room.clone(),
                    message: posted.message.clone(),
                    tag: tag.clone(),
                    answers,
                });
            }
            if let Err(error) = &posted {
                eprintln!(
                    "dotori: a card did not go to {}: {}",
                    room.id().as_str(),
                    error.detail
                );
            }
            if let Some((posted, said)) = settled {
                edit(room, posted, Some(card), said).await;
            }
        });
    }

    fn settle(&self, key: Key, said: impl Fn(&str) -> String) {
        let mut edits = Vec::new();
        {
            let mut desk = self.desk.lock().expect("unpoisoned");
            let tokens: Vec<String> = desk
                .cards
                .iter()
                .filter(|(_, open)| open.key == key)
                .map(|(token, _)| token.clone())
                .collect();
            for token in tokens {
                let Some(waiting) = desk.cards.get_mut(&token) else {
                    continue;
                };
                let told = said(&waiting.owner);
                if waiting.posted.is_none() {
                    waiting.settled = Some(told);
                    continue;
                }
                if let Some(done) = desk.close(&token)
                    && let Some(posted) = done.posted
                {
                    edits.push((done.channel, posted, done.card, told));
                }
            }
        }
        for (channel, posted, card, told) in edits {
            let room = self
                .rooms
                .lock()
                .expect("unpoisoned")
                .get(&channel)
                .cloned();
            if let Some(room) = room {
                tokio::spawn(edit(room, posted, Some(card), told));
            }
        }
    }

    /// Takes the owner's press of a card's button in `channel`. The first answer decides, as a
    /// window's would; a card that no longer waits says so.
    pub(crate) async fn press(&self, channel: &str, press: Press) {
        let answer = {
            let mut desk = self.desk.lock().expect("unpoisoned");
            let closed = desk.closed.contains(&press.tag);
            match desk.cards.get_mut(&press.tag) {
                Some(waiting) if waiting.channel == channel => {
                    if waiting.answered {
                        return;
                    }
                    let Some(answer) = waiting.answers.get(press.button).copied() else {
                        return;
                    };
                    waiting.answered = true;
                    Some(answer)
                }
                _ if closed => return,
                _ => None,
            }
        };
        match answer {
            Some(Answer::Retry) => self.app.retry(None),
            Some(Answer::Call { id, ok }) => self.app.decide(id, ok),
            Some(Answer::LogIn {
                card,
                allow,
                account,
                trust,
            }) => {
                let _ = self.screen.send(json!({
                    "kind": "fill",
                    "id": card,
                    "allow": allow,
                    "trust": allow && trust,
                    "account": account,
                }));
            }
            None => {
                let room = self.rooms.lock().expect("unpoisoned").get(channel).cloned();
                if let Some(room) = room {
                    edit(room, press.posted, None, String::from(asked::lapsed())).await;
                }
            }
        }
    }
}

impl Desk {
    fn close(&mut self, token: &str) -> Option<Open> {
        if self.closed.len() == CLOSED_KEPT {
            self.closed.pop_front();
        }
        self.closed.push_back(token.to_owned());
        self.cards.remove(token)
    }
}

fn note_in(room: Arc<dyn Cards>, place: Place, note: String) {
    let Ok(tag) = card::tag() else {
        return;
    };
    let card = Card {
        tag,
        title: note,
        rows: Vec::new(),
        notes: Vec::new(),
        buttons: Vec::new(),
    };
    tokio::spawn(async move {
        if let Err(error) = room.post(place, card).await {
            eprintln!("dotori: a note did not go to the chat: {}", error.detail);
        }
    });
}

fn button(label: &str, primary: bool) -> Button {
    Button {
        label: label.to_owned(),
        primary,
    }
}

fn said(owner: &str, ok: Option<bool>) -> String {
    match ok {
        Some(allowed) => (words().chat.decided_by)(owner, allowed),
        None => String::from(asked::lapsed()),
    }
}

async fn edit(room: Arc<dyn Cards>, posted: Posted, card: Option<Card>, said: String) {
    if let Err(error) = room.settle(posted, card, said).await {
        eprintln!(
            "dotori: a card in {} could not be updated: {}",
            room.id().as_str(),
            error.detail
        );
    }
}

mod linking;
mod logins;

pub(crate) use linking::follow;
pub(crate) use linking::tap;

#[cfg(test)]
#[path = "room_cards.test.rs"]
mod tests;
