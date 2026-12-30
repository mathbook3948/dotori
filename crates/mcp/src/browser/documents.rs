//! Which documents may come into a page, by the address space Chrome gave the connection each one
//! came over. One from the owner's network or from this PC comes in only for a request let out as
//! such. An older Chrome named this PC `Local`; none of those starts here, as they cannot be denied the
//! `loopback-network` permission. It holds no connection of its own, so every order of Chrome's
//! events can be tried.

use std::collections::HashMap;
use std::collections::VecDeque;

use crate::intranet::Place;

/// The most documents followed at once; past it the oldest is dropped, and its response is
/// refused when it comes.
pub(crate) const MOST_UNDER_WAY: usize = 256;

/// A document response Chrome holds paused: the Fetch request to answer, in the session it paused
/// in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pause {
    pub(crate) request: String,
    pub(crate) session: Option<String>,
}

/// What to tell Chrome about a paused document response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Let the response into the page.
    Let(Pause),
    /// Fail the request, so nothing of the response reaches the page.
    Refuse(Pause),
}

/// The document requests on their way, each by its network id, with what Chrome said about the
/// address its response came from. A response is let in only once Chrome has named a public
/// address space for it, the one of the place inside a request was let out to, or, behind a proxy,
/// an unknown one.
pub(crate) struct Documents {
    proxied: bool,
    under_way: VecDeque<Request>,
    from_inside: VecDeque<(String, Place)>,
    plain: HashMap<String, Place>,
}

struct Request {
    network: String,
    plain: Option<String>,
    to: Place,
    leg: Leg,
}

enum Leg {
    Sent,
    Reached(Option<Place>),
    Held(Pause),
}

/// What became of telling [`Documents`] about a request that leaves.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Left {
    /// The answer to a held response this request pushed out.
    pub(crate) pushed_out: Option<Verdict>,
    /// Where the page inside that redirected here is, if one did.
    pub(crate) led: Option<Place>,
}

impl Documents {
    /// Documents for a browser that goes through a proxy when `proxied`, where Chrome cannot know
    /// the address a response came from.
    pub(crate) fn new(proxied: bool) -> Self {
        Self {
            proxied,
            under_way: VecDeque::new(),
            from_inside: VecDeque::new(),
            plain: HashMap::new(),
        }
    }

    /// The document request `network` leaves, on its first address or after a redirect. When that
    /// drops the oldest request held for its address space, that one is refused. `plain` is the
    /// host's name when the request goes over http, where no certificate ties the name to one
    /// server: such a name keeps to the side it was first reached on, so a site on the internet
    /// cannot turn its name to the owner's network and read what is there as its own page.
    pub(crate) fn sent(&mut self, network: &str, plain: Option<&str>) -> Left {
        self.take(network);
        let led = self
            .from_inside
            .iter()
            .position(|(led, _)| led == network)
            .and_then(|at| self.from_inside.remove(at))
            .map(|(_, place)| place);
        self.under_way.push_back(Request {
            network: network.to_owned(),
            plain: plain.map(str::to_owned),
            to: Place::Internet,
            leg: Leg::Sent,
        });
        let pushed_out = if self.under_way.len() <= MOST_UNDER_WAY {
            None
        } else {
            match self.under_way.pop_front().map(|request| request.leg) {
                Some(Leg::Held(pause)) => Some(Verdict::Refuse(pause)),
                _ => None,
            }
        };
        Left { pushed_out, led }
    }

    /// The request `network` may be answered from `place`.
    pub(crate) fn let_out(&mut self, network: &str, place: Place) {
        if let Some(request) = self
            .under_way
            .iter_mut()
            .find(|request| request.network == network)
        {
            request.to = place;
        }
    }

    /// Chrome named `space` as the address space of the connection the response to `network` came
    /// over. A response already held for it is decided now.
    pub(crate) fn reached(&mut self, network: &str, space: Option<&str>) -> Option<Verdict> {
        let at = self
            .under_way
            .iter()
            .position(|request| request.network == network)?;
        let side = self.side(&self.under_way[at], space);
        if let (Some(side), Some(name)) = (side, &self.under_way[at].plain) {
            self.plain.entry(name.clone()).or_insert(side);
        }
        match std::mem::replace(&mut self.under_way[at].leg, Leg::Reached(side)) {
            Leg::Held(pause) => {
                self.take(network);
                Some(self.decided(network, side, pause))
            }
            _ => None,
        }
    }

    /// The response to `network` paused as `pause`, or with no network id at all. A response that
    /// is itself a network error holds no document and goes on. Without word yet of its address
    /// space it is held, and `None` comes back until [`Self::reached`] or [`Self::lapsed`].
    pub(crate) fn answered(
        &mut self,
        network: Option<&str>,
        pause: Pause,
        error: bool,
    ) -> Option<Verdict> {
        let request = network.and_then(|network| self.take(network));
        if error {
            return Some(Verdict::Let(pause));
        }
        match (network, request) {
            (
                Some(network),
                Some(Request {
                    leg: Leg::Reached(side),
                    ..
                }),
            ) => Some(self.decided(network, side, pause)),
            (Some(_), Some(request)) if matches!(request.leg, Leg::Sent) => {
                self.under_way.push_back(Request {
                    leg: Leg::Held(pause),
                    ..request
                });
                None
            }
            _ => Some(Verdict::Refuse(pause)),
        }
    }

    /// The wait for the address space of the response held as `request` for `network` is over.
    pub(crate) fn lapsed(&mut self, network: &str, request: &str) -> Option<Verdict> {
        let at = self.under_way.iter().position(|held| {
            held.network == network
                && matches!(&held.leg, Leg::Held(pause) if pause.request == request)
        })?;
        match self.under_way.remove(at).map(|held| held.leg) {
            Some(Leg::Held(pause)) => Some(Verdict::Refuse(pause)),
            _ => None,
        }
    }

    /// Chrome finished or failed the request `network`, so nothing more comes for it.
    pub(crate) fn ended(&mut self, network: &str) {
        self.take(network);
        self.from_inside.retain(|(led, _)| led != network);
    }

    fn take(&mut self, network: &str) -> Option<Request> {
        let at = self
            .under_way
            .iter()
            .position(|request| request.network == network)?;
        self.under_way.remove(at)
    }

    fn side(&self, request: &Request, space: Option<&str>) -> Option<Place> {
        let side = match space {
            Some("Public") => Place::Internet,
            Some("Local") if request.to == Place::Intranet => Place::Intranet,
            Some("Loopback") if request.to == Place::ThisPc => Place::ThisPc,
            Some("Unknown") | None if self.proxied => return Some(Place::Internet),
            _ => return None,
        };
        let kept = request.plain.as_ref().and_then(|name| self.plain.get(name));
        kept.is_none_or(|kept| *kept == side).then_some(side)
    }

    fn decided(&mut self, network: &str, side: Option<Place>, pause: Pause) -> Verdict {
        match side {
            Some(Place::Internet) => Verdict::Let(pause),
            Some(place) => {
                self.from_inside.push_back((network.to_owned(), place));
                if self.from_inside.len() > MOST_UNDER_WAY {
                    self.from_inside.pop_front();
                }
                Verdict::Let(pause)
            }
            None => Verdict::Refuse(pause),
        }
    }
}

#[cfg(test)]
#[path = "documents.test.rs"]
mod tests;
