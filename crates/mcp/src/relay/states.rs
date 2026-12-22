//! How each relayed server is doing, and why one did not connect, as the owner is told.

use std::sync::Arc;

use tokio::sync::watch;

/// How a relayed server is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// `icon` is where the server's own icon is, as the server named it when it connected, if
    /// it named one that can be shown: an `https` address or an inline `data:image`.
    Connected {
        tools: usize,
        icon: Option<String>,
    },
    /// The server wants the owner to sign in, or to sign in again with more permission.
    NeedsLogin,
    Failed(Trouble),
}

/// What kept a server from connecting, in the kinds the owner is told about. What exactly went
/// wrong goes to the log, not to the owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Its address could not be reached, or its program could not start or stopped.
    Unreached,
    /// It turned dotori away with this HTTP status, not asking for a login.
    Refused(u16),
    /// It did not answer in time.
    Late,
    /// It speaks only versions of MCP dotori does not.
    Unspoken,
    /// It answered, but not as MCP asks.
    Other,
}

impl Trouble {
    /// Whether trying again later may connect with nothing changed, as when the server was down
    /// or busy.
    pub fn may_pass(self) -> bool {
        match self {
            Self::Unreached | Self::Late | Self::Other => true,
            Self::Refused(status) => status == 408 || status == 429 || status >= 500,
            Self::Unspoken => false,
        }
    }
}

/// Why a server did not connect: what the owner is told, and the details for the log.
#[derive(Clone, Debug)]
pub struct Unconnected {
    pub trouble: Option<Trouble>,
    pub why: String,
}

impl Unconnected {
    pub(super) fn because(trouble: Trouble, why: impl Into<String>) -> Self {
        Self {
            trouble: Some(trouble),
            why: why.into(),
        }
    }

    pub(super) fn needs_login(why: impl Into<String>) -> Self {
        Self {
            trouble: None,
            why: why.into(),
        }
    }
}

impl From<String> for Unconnected {
    fn from(why: String) -> Self {
        Self::because(Trouble::Other, why)
    }
}

impl From<&str> for Unconnected {
    fn from(why: &str) -> Self {
        Self::because(Trouble::Other, why)
    }
}

/// How each relayed server is doing, shared by the set that connects them and by every
/// connection, so a login a server turns away while a tool runs is seen by whoever keeps the
/// states in a file.
#[derive(Clone, Debug, Default)]
pub struct States(Arc<Board>);

#[derive(Debug)]
struct Board {
    kept: std::sync::Mutex<Kept>,
    changed: watch::Sender<()>,
}

#[derive(Debug, Default)]
struct Kept {
    list: Vec<(String, State)>,
    turned: Vec<(String, State)>,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            kept: std::sync::Mutex::default(),
            changed: watch::channel(()).0,
        }
    }
}

impl States {
    /// How each server is doing, in no set order.
    pub fn get(&self) -> Vec<(String, State)> {
        self.0
            .kept
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .list
            .clone()
    }

    /// A receiver that is told whenever a state changes.
    pub fn subscribe(&self) -> watch::Receiver<()> {
        self.0.changed.subscribe()
    }

    fn change(&self, edit: impl FnOnce(&mut Kept) -> bool) {
        let changed = edit(
            &mut self
                .0
                .kept
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        if changed {
            self.0.changed.send_replace(());
        }
    }

    pub(super) fn keep_only(&self, names: &[String]) {
        self.change(|kept| {
            let before = kept.list.len();
            kept.list.retain(|(name, _)| names.contains(name));
            kept.turned.retain(|(name, _)| names.contains(name));
            kept.list.len() != before
        });
    }

    pub(super) fn set(&self, name: &str, state: State) {
        self.change(|kept| {
            kept.turned.retain(|(turned, _)| turned != name);
            let list = &mut kept.list;
            if let Some(at) = list.iter().position(|(kept, _)| kept == name) {
                if list[at].1 == state {
                    return false;
                }
                list[at].1 = state;
            } else {
                list.push((name.to_owned(), state));
            }
            true
        });
    }

    /// A call was turned away for a login. `passing` says the server refused the token itself,
    /// which a later call may pass with a refreshed one; a server that wants more permission
    /// stays as needing a login until the owner signs in again.
    pub(super) fn turn_away(&self, name: &str, passing: bool) {
        self.change(|kept| {
            match kept
                .list
                .iter_mut()
                .find(|(kept, state)| kept == name && matches!(state, State::Connected { .. }))
            {
                Some((_, state)) => {
                    let connected = std::mem::replace(state, State::NeedsLogin);
                    if passing {
                        kept.turned.push((name.to_owned(), connected));
                    }
                    true
                }
                None => false,
            }
        });
    }

    /// A server that refused a call's token answered a later call, so it is connected as it was.
    pub(super) fn let_in(&self, name: &str) {
        self.change(|kept| {
            let Some(at) = kept.turned.iter().position(|(turned, _)| turned == name) else {
                return false;
            };
            let (_, connected) = kept.turned.swap_remove(at);
            match kept.list.iter_mut().find(|(kept, _)| kept == name) {
                Some((_, state)) => {
                    *state = connected;
                    true
                }
                None => false,
            }
        });
    }
}
