//! Which documents may come into a page, by the address space Chrome gave the connection each one
//! came over. It holds no connection of its own, so every order of Chrome's events can be tried.

use std::collections::VecDeque;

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
/// address space for it, or, behind a proxy, an unknown one.
pub(crate) struct Documents {
    proxied: bool,
    under_way: VecDeque<(String, Leg)>,
}

enum Leg {
    Sent,
    Reached(bool),
    Held(Pause),
}

impl Documents {
    /// Documents for a browser that goes through a proxy when `proxied`, where Chrome cannot know
    /// the address a response came from.
    pub(crate) fn new(proxied: bool) -> Self {
        Self {
            proxied,
            under_way: VecDeque::new(),
        }
    }

    /// The document request `network` leaves, on its first address or after a redirect. When that
    /// drops the oldest request held for its address space, that one is refused.
    pub(crate) fn sent(&mut self, network: &str) -> Option<Verdict> {
        self.take(network);
        self.under_way.push_back((network.to_owned(), Leg::Sent));
        if self.under_way.len() <= MOST_UNDER_WAY {
            return None;
        }
        match self.under_way.pop_front() {
            Some((_, Leg::Held(pause))) => Some(Verdict::Refuse(pause)),
            _ => None,
        }
    }

    /// Chrome named `space` as the address space of the connection the response to `network` came
    /// over. A response already held for it is decided now.
    pub(crate) fn reached(&mut self, network: &str, space: Option<&str>) -> Option<Verdict> {
        let admitted = self.admits(space);
        let (_, leg) = self.under_way.iter_mut().find(|(id, _)| id == network)?;
        match std::mem::replace(leg, Leg::Reached(admitted)) {
            Leg::Held(pause) => {
                self.take(network);
                Some(decided(admitted, pause))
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
        let leg = network.and_then(|network| self.take(network));
        if error {
            return Some(Verdict::Let(pause));
        }
        match (network, leg) {
            (_, Some(Leg::Reached(admitted))) => Some(decided(admitted, pause)),
            (Some(network), Some(Leg::Sent)) => {
                self.under_way
                    .push_back((network.to_owned(), Leg::Held(pause)));
                None
            }
            _ => Some(Verdict::Refuse(pause)),
        }
    }

    /// The wait for the address space of the response held as `request` for `network` is over.
    pub(crate) fn lapsed(&mut self, network: &str, request: &str) -> Option<Verdict> {
        let at = self.under_way.iter().position(|(id, leg)| {
            id == network && matches!(leg, Leg::Held(pause) if pause.request == request)
        })?;
        match self.under_way.remove(at) {
            Some((_, Leg::Held(pause))) => Some(Verdict::Refuse(pause)),
            _ => None,
        }
    }

    /// Chrome finished or failed the request `network`, so nothing more comes for it.
    pub(crate) fn ended(&mut self, network: &str) {
        self.take(network);
    }

    fn take(&mut self, network: &str) -> Option<Leg> {
        let at = self.under_way.iter().position(|(id, _)| id == network)?;
        self.under_way.remove(at).map(|(_, leg)| leg)
    }

    fn admits(&self, space: Option<&str>) -> bool {
        match space {
            Some("Public") => true,
            Some("Unknown") | None => self.proxied,
            _ => false,
        }
    }
}

fn decided(admitted: bool, pause: Pause) -> Verdict {
    if admitted {
        Verdict::Let(pause)
    } else {
        Verdict::Refuse(pause)
    }
}

#[cfg(test)]
#[path = "documents.test.rs"]
mod tests;
