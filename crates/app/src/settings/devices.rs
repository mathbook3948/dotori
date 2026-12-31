//! The owner's linked devices as the settings change them: an invite to hand out, the devices
//! linked so far, and who may reach this PC. The settings window and the page in a browser both
//! work through it.

use dotori_connectors::peer::Book;
use dotori_connectors::peer::Peer;
use dotori_connectors::peer::hub::Keep;
use dotori_connectors::peer::hub::LinkState;
use dotori_connectors::peer::hub::Seen;
use dotori_connectors::peer::now;
use dotori_link::Code;
use dotori_secret::Secret;

use crate::home::Home;
use crate::joining::shown_name;
use crate::page::Page;
use crate::pc_store::PcStore;
use crate::pc_store::Web;
use crate::peers;
use crate::peers::Reach;
use crate::peers::Route;
use crate::settings::Settings;
use crate::words::words;

const INVITE_OPEN: u64 = 10 * 60;

/// What an invite is for: another PC or the phone app, or a browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Guest {
    App,
    Browser,
}

/// How well a device is linked, for the color its state reads in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Linked {
    Now,
    Away,
    OtherVersion,
}

pub(crate) struct Devices {
    pub(crate) home: Home,
    pub(crate) settings: Settings,
    pub(crate) book: Book,
    seen: Seen,
    pub(crate) reaches: Vec<Reach>,
    via: Option<Route>,
    pub(crate) invite: Option<(Secret<String>, u64)>,
    invited_at: Option<u64>,
    guest: Option<Guest>,
    pub(crate) has_page: fn() -> bool,
    pub(crate) web: Web,
    pub(crate) note: Option<Result<String, String>>,
}

impl Devices {
    pub(crate) fn new(home: Home, settings: Settings) -> Self {
        let mut devices = Self {
            reaches: peers::reaches(),
            via: None,
            home,
            settings,
            book: Book::default(),
            seen: Seen::default(),
            invite: None,
            invited_at: None,
            guest: None,
            has_page: || Page::of_this_build() != Page::Never,
            web: Web::Waiting,
            note: None,
        };
        devices.reload();
        devices
    }

    pub(crate) fn reload(&mut self) {
        let store = PcStore::new(&self.home);
        let book = store.book().unwrap_or_default();
        let seen = store.seen();
        if let Some((_, until)) = &self.invite
            && (*until <= now() || store.invite().is_none())
        {
            self.invite = None;
        }
        self.web = store.web();
        if let Ok(settings) = Settings::load(&self.home.settings()) {
            self.settings.peers = settings.peers;
        }
        match peers::close_opened_reach(&self.home, now()) {
            Ok(Some(settings)) => {
                self.settings.peers = settings.peers;
                self.reaches = peers::reaches();
            }
            Ok(None) => {}
            Err(error) => self.note = Some(Err(error)),
        }
        if let Some(at) = self.invited_at
            && let Some(joined) = book.peers.iter().find(|peer| {
                peer.since >= at
                    && !self
                        .book
                        .peers
                        .iter()
                        .any(|known| known.public_key == peer.public_key)
            })
        {
            self.invited_at = None;
            self.note = Some(Ok((words().pcs.joined)(&shown_name(
                &joined.name,
                &joined.device,
            ))));
        }
        self.book = book;
        self.seen = seen;
    }

    /// Opens an invite and says its code, or leaves why it did not open in `note`.
    pub(crate) fn make_invite(&mut self) -> Option<String> {
        match self.issue() {
            Ok(invite) => {
                let code = invite.0.expose().clone();
                self.invite = Some(invite);
                self.note = None;
                Some(code)
            }
            Err(error) => {
                self.note = Some(Err(error));
                None
            }
        }
    }

    fn issue(&mut self) -> Result<(Secret<String>, u64), String> {
        let store = PcStore::new(&self.home);
        let identity = store.identity()?;
        self.reaches = peers::reaches();
        let made = now();
        let until = made + INVITE_OPEN;
        let secret = store.open_invite(until)?;
        let code = Code {
            public_key: identity.public,
            secret,
            addresses: peers::offered(self.via, &self.reaches),
        };
        if self.guest() == Guest::Browser {
            let link = code.link().ok_or(words().pcs.invite_without_address)?;
            self.invited_at = Some(made);
            return Ok((link, until));
        }
        let opened = !self.reachable() || store.reach_opened_until().is_some();
        let reached = self.reach(true).and_then(|()| {
            if opened {
                store.keep_reach_opened(Some(until))?;
            }
            Ok(())
        });
        if let Err(error) = reached {
            store.close_invite();
            return Err(error);
        }
        self.invited_at = Some(made);
        Ok((code.write(), until))
    }

    fn close_invite(&mut self) {
        self.invite = None;
        match peers::close_opened_reach(&self.home, now()) {
            Ok(Some(settings)) => {
                self.settings.peers = settings.peers;
                self.reaches = peers::reaches();
            }
            Ok(None) => {}
            Err(error) => self.note = Some(Err(error)),
        }
    }

    pub(crate) fn reachable(&self) -> bool {
        self.settings.reachable().is_some()
    }

    fn reach(&mut self, on: bool) -> Result<(), String> {
        let (_, now) = peers::let_reach(&self.home, on)?;
        self.settings.peers = now.peers;
        self.reaches = peers::reaches();
        Ok(())
    }

    /// Chooses the way an invite leads in by, and makes an open one anew.
    pub(crate) fn choose_via(&mut self, route: Route) -> Option<String> {
        self.via = Some(route);
        self.invite.as_ref()?;
        self.make_invite()
    }

    /// The way an invite leads in by.
    pub(crate) fn picked(&self) -> Option<Route> {
        peers::picked(self.via, &self.reaches)
    }

    pub(crate) fn set_reachable(&mut self, on: bool) {
        let kept = PcStore::new(&self.home).keep_reach_opened(None);
        self.note = kept.and_then(|()| self.reach(on)).err().map(Err);
    }

    pub(crate) fn opens_to_browsers(&self) -> bool {
        self.settings.opens_to_browsers()
    }

    pub(crate) fn offers_web(&self) -> bool {
        self.opens_to_browsers() || (self.has_page)()
    }

    pub(crate) fn web_reach(&self) -> Option<&Reach> {
        if !self.opens_to_browsers() || self.web != Web::Open {
            return None;
        }
        let route = self.picked()?;
        self.reaches.iter().find(|reach| reach.route == route)
    }

    pub(crate) fn picks_guest(&self) -> bool {
        self.web_reach().is_some()
    }

    pub(crate) fn guest(&self) -> Guest {
        if !self.picks_guest() {
            return Guest::App;
        }
        self.guest.unwrap_or(if self.reachable() {
            Guest::App
        } else {
            Guest::Browser
        })
    }

    /// Changes what an open invite is for, and makes it anew.
    pub(crate) fn choose_guest(&mut self, guest: Guest) -> Option<String> {
        self.guest = Some(guest);
        self.revoke();
        self.make_invite()
    }

    pub(crate) fn set_browsers(&mut self, on: bool) {
        if self.invite.is_some() && self.guest() == Guest::Browser {
            self.revoke();
        }
        match peers::let_browsers(&self.home, on) {
            Ok(now) => {
                self.settings.peers = now.peers;
                self.reaches = peers::reaches();
                self.note = None;
            }
            Err(error) => self.note = Some(Err(error)),
        }
    }

    fn name_of(&self, key: &str) -> String {
        self.book.find(key).map_or_else(
            || shown_name("", key),
            |peer| shown_name(&peer.name, &peer.device),
        )
    }

    pub(crate) fn revoke(&mut self) {
        PcStore::new(&self.home).close_invite();
        self.close_invite();
    }

    pub(crate) fn remove(&mut self, key: &str) {
        let removed = PcStore::new(&self.home).edit_book(&mut |book| {
            book.peers.iter().any(|peer| peer.public_key == key) && book.remove(key)
        });
        if let Err(error) = removed {
            self.note = Some(Err(error));
        }
        self.reload();
    }

    /// What the open invite says under its code.
    pub(crate) fn invite_left(&self, until: u64) -> String {
        let words = &words().pcs;
        let minutes = until.saturating_sub(now()).div_ceil(60);
        match self.guest() {
            Guest::App if self.reaches.is_empty() => String::from(words.invite_without_address),
            Guest::App => (words.invite_left)(minutes),
            Guest::Browser => (words.link_left)(minutes),
        }
    }

    /// How `peer` is linked, in the owner's words.
    pub(crate) fn state_of(&self, peer: &Peer) -> (String, Linked) {
        let words = &words().pcs;
        let Some(seen) = self.seen.peers.get(&peer.public_key) else {
            return (String::from(words.never_connected), Linked::Away);
        };
        match seen.state {
            LinkState::Linked => {
                let said = match &seen.via {
                    Some(via) => (words.connected_through)(&self.name_of(via)),
                    None => String::from(words.connected),
                };
                (said, Linked::Now)
            }
            LinkState::Dropped => {
                let ago = now().saturating_sub(seen.at);
                ((words.dropped)(ago), Linked::Away)
            }
            LinkState::OtherVersion => (String::from(words.other_version), Linked::OtherVersion),
        }
    }
}
