//! How a chat channel's connection is doing, and how long it waits before it tries again. A
//! channel never gives up by itself: a lost connection comes back as soon as it can, and one the
//! service turns away is tried again now and then, so a fix the owner makes outside dotori, such
//! as in the service's developer page, takes without starting anything again.

use std::time::Duration;

use tokio::sync::watch;

/// How a chat channel's connection is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// It has not connected since it started.
    Starting,
    Up,
    /// The connection was lost or not reached, and it is being tried again.
    Retrying,
    /// The service turns the connection away until the owner changes something.
    Blocked(Block),
}

/// What the owner has to change before a service lets the channel in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    /// The service does not accept the token.
    Token,
    /// The token works but lacks a permission the channel needs.
    Permission,
    /// Discord's Message Content Intent is off for the bot.
    ContentIntent,
    /// Something else already reads the bot's messages, such as another dotori.
    Elsewhere,
    /// The service refused for another reason.
    Refused,
}

/// How long a channel waits between tries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pace {
    /// The first wait after a lost connection, which doubles with each failed try.
    pub first: Duration,
    /// The longest wait after a lost connection.
    pub most: Duration,
    /// The first wait after the service turned the channel away.
    pub blocked_first: Duration,
    /// The longest wait after the service turned the channel away.
    pub blocked_most: Duration,
    /// How often a channel asks whether a setting it was turned away for is on now, when the
    /// service can say so without a connection.
    pub look: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            first: Duration::from_secs(1),
            most: Duration::from_secs(60),
            blocked_first: Duration::from_secs(60),
            blocked_most: Duration::from_secs(15 * 60),
            look: Duration::from_secs(20),
        }
    }
}

/// Says `link` unless it is already said, so a watcher wakes only for a change.
pub fn say(link: &watch::Sender<Link>, now: Link) {
    link.send_if_modified(|was| {
        let changed = *was != now;
        *was = now;
        changed
    });
}

#[cfg(test)]
pub(crate) fn quick() -> Pace {
    Pace {
        first: Duration::from_millis(10),
        most: Duration::from_millis(50),
        blocked_first: Duration::from_millis(50),
        blocked_most: Duration::from_millis(100),
        look: Duration::from_millis(20),
    }
}

#[cfg(test)]
pub(crate) async fn reaches(link: &mut watch::Receiver<Link>, wanted: Link) {
    let reached = tokio::time::timeout(Duration::from_secs(5), link.wait_for(|now| *now == wanted))
        .await
        .map(|seen| seen.map(drop));
    assert!(
        matches!(reached, Ok(Ok(()))),
        "the link never became {wanted:?}, it is {:?}",
        *link.borrow()
    );
}

#[cfg(test)]
#[path = "link.test.rs"]
mod tests;
