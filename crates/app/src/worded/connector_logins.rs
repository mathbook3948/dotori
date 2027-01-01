//! The sign-in to a connector that a window on another device takes the owner through. There is
//! one at a time on this PC, and it goes on when the window goes, so a browser that reloads finds
//! it where it was.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::OnceLock;
use std::sync::Weak;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use dotori_connectors::channel::app::AppChannel;
use dotori_core::lock::locked;
use dotori_link::form;
use dotori_link::form::Form;
use dotori_link::window::ConnectorItem;
use dotori_link::window::ConnectorList;
use dotori_link::window::ConnectorLogin;
use dotori_link::window::LoginStep;
use dotori_mcp::oauth::Credential;
use dotori_mcp::oauth::NotStarted;
use dotori_mcp::oauth::OwnClient;
use dotori_mcp::oauth::Pages as Shown;
use dotori_mcp::oauth::Snag;
use dotori_secret::Secret;
use tokio::sync::oneshot;

use crate::asked::short_url;
use crate::connector_add;
use crate::connector_add::Draft;
use crate::connector_add::Refused;
use crate::connector_sign_in;
use crate::connector_sign_in::Ask;
use crate::connector_sign_in::Opened;
use crate::connector_sign_in::Signing;
use crate::settings::Settings;
use crate::settings::pages::Pages;
use crate::words::words;

use super::connectors::ADD_ITEM;
use super::connectors::mcp_id;
use super::vault::vault_failed;

const LOOK_AGAIN: Duration = Duration::from_millis(500);
const RECONNECTS_WITHIN: Duration = Duration::from_secs(30);

enum Goal {
    Add(Box<Draft>),
    Change {
        was: String,
        draft: Box<Draft>,
    },
    Again {
        name: String,
        client: Option<OwnClient>,
    },
    Card {
        id: u64,
    },
}

impl Goal {
    fn item(&self) -> String {
        match self {
            Self::Add(_) => ADD_ITEM.to_owned(),
            Self::Change { was: name, .. } | Self::Again { name, .. } => mcp_id(name),
            Self::Card { id } => format!("form-{id}"),
        }
    }

    fn is_for(&self, connector: &str) -> bool {
        match self {
            Self::Add(_) | Self::Card { .. } => false,
            Self::Change { was: name, .. } | Self::Again { name, .. } => name == connector,
        }
    }

    fn is_form(&self) -> bool {
        matches!(self, Self::Add(_) | Self::Change { .. })
    }

    fn card(&self) -> Option<u64> {
        match self {
            Self::Card { id } => Some(*id),
            Self::Add(_) | Self::Change { .. } | Self::Again { .. } => None,
        }
    }
}

struct Going {
    goal: Goal,
    number: u64,
    page: Option<Opened>,
    unfound: bool,
    _stop: oneshot::Sender<()>,
}

#[derive(Default)]
enum Login {
    #[default]
    None,
    Going(Going),
    Ended {
        login: ConnectorLogin,
        card: Option<u64>,
    },
}

impl Login {
    fn card(&self) -> Option<u64> {
        match self {
            Self::None => None,
            Self::Going(going) => going.goal.card(),
            Self::Ended { card, .. } => *card,
        }
    }
}

#[derive(Default)]
struct State {
    login: Login,
    turn: u64,
    signed_in: BTreeMap<String, Instant>,
}

struct Shared {
    pages: Pages,
    cards: OnceLock<Weak<AppChannel>>,
    state: Mutex<State>,
    changed: Condvar,
}

/// The sign-in to a connector of one dotori home.
#[derive(Clone)]
pub(crate) struct Logins {
    shared: Arc<Shared>,
}

impl Logins {
    pub(crate) fn new(pages: &Pages) -> Self {
        Self {
            shared: Arc::new(Shared {
                pages: pages.clone(),
                cards: OnceLock::new(),
                state: Mutex::default(),
                changed: Condvar::new(),
            }),
        }
    }

    /// Signs in for the form cards that `app` shows from now on.
    pub(crate) fn answer_cards_of(&self, app: &Arc<AppChannel>) {
        let _ = self.shared.cards.set(Arc::downgrade(app));
    }

    fn cards(&self) -> Option<Arc<AppChannel>> {
        self.shared.cards.get()?.upgrade()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        locked(&self.shared.state)
    }

    /// Signs in to the new connector `draft`, which is kept once that is done.
    pub(crate) fn add(&self, draft: Draft) {
        let ask = Ask::first(&draft);
        self.begin(Goal::Add(Box::new(draft)), ask);
    }

    /// Signs in to `draft`, which replaces the kept connector `was` once that is done.
    pub(crate) fn change(&self, was: &str, draft: Draft) {
        let ask = Ask::first(&draft);
        let goal = Goal::Change {
            was: was.to_owned(),
            draft: Box::new(draft),
        };
        self.begin(goal, ask);
    }

    /// Takes the owner's next step.
    pub(crate) fn step(&self, step: LoginStep) {
        match step {
            LoginStep::Start {
                name,
                client_id,
                client_secret,
            } => self.again(name, client_id.trim(), client_secret.expose().trim()),
            LoginStep::Card { id } => self.card(id),
            LoginStep::Back { address } => {
                let mut state = self.state();
                if let Login::Going(going) = &mut state.login
                    && let Some(page) = &going.page
                {
                    going.unfound = !page.way_back.hand(address.expose());
                    self.turned(state);
                }
            }
            LoginStep::Cancel => self.leave(),
        }
    }

    /// Gives up the sign-in going on, and forgets how the last one ended.
    pub(crate) fn leave(&self) {
        let mut state = self.state();
        if !matches!(state.login, Login::None) {
            state.login = Login::None;
            self.turned(state);
        }
    }

    /// Gives up the sign-in to the connector `name`, which the owner removed.
    pub(crate) fn removed(&self, name: &str) {
        let state = self.state();
        let gone = match &state.login {
            Login::None => false,
            Login::Going(going) => going.goal.is_for(name),
            Login::Ended { login, .. } => login.item == mcp_id(name),
        };
        drop(state);
        if gone {
            self.leave();
        }
    }

    /// Which turn the sign-in is at, and whether it is still going. Waits a little while the turn
    /// is `seen` and the sign-in is going.
    pub(crate) fn turn(&self, seen: Option<u64>) -> (u64, bool) {
        let going = |state: &State| matches!(state.login, Login::Going(_));
        let mut state = self.state();
        self.leave_closed_card(&mut state);
        if seen == Some(state.turn) && going(&state) {
            (state, _) = self
                .shared
                .changed
                .wait_timeout(state, LOOK_AGAIN)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        (state.turn, going(&state))
    }

    /// Puts how far the sign-in got in `list`. A connector just signed in to asks for no login
    /// until what relays it has connected again.
    pub(crate) fn show_in(&self, list: &mut ConnectorList) {
        let mut state = self.state();
        self.leave_closed_card(&mut state);
        state
            .signed_in
            .retain(|_, at| at.elapsed() < RECONNECTS_WITHIN);
        for item in &mut list.items {
            if let ConnectorItem::Mcp { name, status, .. } = item
                && state.signed_in.contains_key(name)
            {
                *status = status.take().filter(|status| !status.needs_login);
            }
        }
        list.login = match &state.login {
            Login::None => None,
            Login::Going(going) => Some(Box::new(shown(going))),
            Login::Ended { login, .. } => Some(Box::new(login.clone())),
        };
    }

    fn again(&self, name: String, client_id: &str, client_secret: &str) {
        let pages = &self.shared.pages;
        let Some(server) = Settings::load(pages.path())
            .ok()
            .and_then(|settings| settings.mcp.into_iter().find(|kept| kept.name == name))
            .filter(|server| !server.addresses().is_empty())
        else {
            return;
        };
        let client = (!client_id.is_empty()).then(|| OwnClient {
            id: client_id.to_owned(),
            secret: (!client_secret.is_empty()).then(|| Secret::new(client_secret.to_owned())),
        });
        let ask = Ask::again(&server, pages.vault(), client.clone());
        self.begin(Goal::Again { name, client }, ask);
    }

    fn leave_closed_card(&self, state: &mut State) {
        if let Some(id) = state.login.card()
            && self.cards().and_then(|app| app.waiting_form(id)).is_none()
        {
            state.login = Login::None;
            state.turn += 1;
        }
    }

    fn card(&self, id: u64) {
        let Some((
            _,
            Form::Connector {
                address,
                token: false,
                ..
            },
        )) = self.cards().and_then(|app| app.waiting_form(id))
        else {
            return;
        };
        let ask = Ask {
            urls: vec![address],
            earlier: None,
            client: None,
            scope: None,
        };
        self.begin(Goal::Card { id }, ask);
    }

    fn begin(&self, goal: Goal, ask: Ask) {
        let Signing {
            opened,
            finished,
            stop,
        } = connector_sign_in::start(ask, browser_pages(&self.shared.pages));
        let mut state = self.state();
        let number = state.turn;
        state.login = Login::Going(Going {
            goal,
            number,
            page: None,
            unfound: false,
            _stop: stop,
        });
        self.turned(state);
        let logins = self.clone();
        thread::spawn(move || {
            if let Ok(page) = opened.blocking_recv() {
                let mut state = logins.state();
                if let Login::Going(going) = &mut state.login
                    && going.number == number
                {
                    going.page = Some(page);
                    logins.turned(state);
                }
            }
            if let Ok(done) = finished.blocking_recv() {
                logins.finish(number, done);
            }
        });
    }

    fn turned(&self, mut state: MutexGuard<'_, State>) {
        state.turn += 1;
        drop(state);
        self.shared.changed.notify_all();
    }

    fn finish(&self, number: u64, done: Result<Credential, NotStarted>) {
        let mut state = self.state();
        let login = match std::mem::take(&mut state.login) {
            Login::Going(going) if going.number == number => going,
            other => {
                state.login = other;
                return;
            }
        };
        let item = login.goal.item();
        let from_form = login.goal.is_form();
        let card = login.goal.card();
        let kept = self.keep(login.goal, done);
        match kept {
            Ok(name) => {
                state
                    .signed_in
                    .extend(name.map(|name| (name, Instant::now())));
            }
            Err(ended) => {
                state.login = Login::Ended {
                    login: ConnectorLogin {
                        item,
                        from_form,
                        ..ended
                    },
                    card,
                };
            }
        }
        self.turned(state);
    }

    fn keep(
        &self,
        goal: Goal,
        done: Result<Credential, NotStarted>,
    ) -> Result<Option<String>, ConnectorLogin> {
        let said = &words().settings;
        let (path, vault) = (self.shared.pages.path(), self.shared.pages.vault());
        let (was, draft) = match goal {
            Goal::Again { name, client } => {
                let credential = done.map_err(|why| match why {
                    NotStarted::NeedsClientId => ConnectorLogin {
                        asks_client: true,
                        ..calm(said.connector_needs_client_id)
                    },
                    NotStarted::NotNeeded => calm(said.connector_no_login),
                    NotStarted::Failed(unsigned) => {
                        eprintln!("dotori: {name} did not sign in: {unsigned}");
                        failed((said.connector_login_failed)(unsigned.snag))
                    }
                })?;
                connector_add::signed_in(path, vault, &name, client, &credential).map_err(
                    |error| {
                        eprintln!("dotori: the sign-in to {name} was not kept: {error}");
                        failed((said.connector_login_failed)(Snag::Other))
                    },
                )?;
                return Ok(Some(name));
            }
            Goal::Card { id } => return self.answer(id, done).map(|()| None),
            Goal::Add(draft) => (None, *draft),
            Goal::Change { was, draft } => (Some(was), *draft),
        };
        let login = match done {
            Ok(credential) => Some(credential),
            Err(NotStarted::NotNeeded) => None,
            Err(NotStarted::NeedsClientId) => {
                return Err(ConnectorLogin {
                    asks_client: true,
                    ..failed(said.connector_add_needs_client_id)
                });
            }
            Err(NotStarted::Failed(unsigned)) => {
                eprintln!("dotori: a connector did not sign in: {unsigned}");
                return Err(failed((said.connector_not_added)(unsigned.snag)));
            }
        };
        let name = draft.server.name.clone();
        let kept = match &was {
            Some(was) => connector_add::change(path, vault, was, draft, login),
            None => connector_add::keep(path, vault, draft, login),
        };
        match kept {
            Ok(_) | Err(Refused::Gone) => Ok(Some(name)),
            Err(Refused::Taken) => Err(failed((said.connector_name_taken)(&name))),
            Err(Refused::Vault(error)) => Err(failed(vault_failed(true, &error))),
            Err(Refused::Settings(error)) => Err(failed(error)),
        }
    }

    fn answer(&self, id: u64, done: Result<Credential, NotStarted>) -> Result<(), ConnectorLogin> {
        let values = match done {
            Ok(credential) => BTreeMap::from([(
                String::from(form::SIGNED_IN),
                Secret::new(credential.text()),
            )]),
            Err(NotStarted::NotNeeded) => BTreeMap::new(),
            Err(NotStarted::NeedsClientId) => {
                return Err(failed(words().chat.connector_needs_client_id));
            }
            Err(NotStarted::Failed(unsigned)) => {
                eprintln!("dotori: a connector on a card did not sign in: {unsigned}");
                return Err(failed((words().settings.connector_not_added)(
                    unsigned.snag,
                )));
            }
        };
        if let Some(app) = self.cards() {
            app.fill((id, Some(values)));
        }
        Ok(())
    }
}

fn calm(said: impl Into<String>) -> ConnectorLogin {
    ConnectorLogin {
        said: said.into(),
        ..ConnectorLogin::default()
    }
}

fn failed(said: impl Into<String>) -> ConnectorLogin {
    ConnectorLogin {
        alarm: true,
        ..calm(said)
    }
}

fn shown(going: &Going) -> ConnectorLogin {
    let said = &words().settings;
    let url = going.page.as_ref().map(|page| page.url.as_str());
    let line = match url {
        _ if going.unfound => said.connector_back_unfound,
        Some(_) => said.connector_logging_in,
        None if matches!(going.goal, Goal::Again { .. }) => said.connector_logging_in,
        None => said.connector_checking,
    };
    ConnectorLogin {
        item: going.goal.item(),
        from_form: going.goal.is_form(),
        going: true,
        url: url.unwrap_or_default().to_owned(),
        shown: url.map(short_url).unwrap_or_default(),
        alarm: going.unfound,
        ..calm(line)
    }
}

#[cfg(feature = "window")]
fn browser_pages(pages: &Pages) -> Option<Arc<Shown>> {
    let settings = Settings::load(pages.path()).unwrap_or_default();
    Some(crate::window::sign_in_page::pages_of(&settings))
}

#[cfg(not(feature = "window"))]
fn browser_pages(_pages: &Pages) -> Option<Arc<Shown>> {
    None
}

#[cfg(test)]
#[path = "connector_logins.test.rs"]
mod tests;
