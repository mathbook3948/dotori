//! Joining a PC the owner already uses with the link code it handed out, from the onboarding window
//! or `dotori join`.

use std::thread;

use dotori_connectors::peer::Peer;
use dotori_connectors::peer::hub::JoinError;
use dotori_connectors::peer::hub::join;
use dotori_link::Code;
use tokio::sync::oneshot;

use crate::home::Home;
use crate::pc_store::PcStore;
use crate::peers;

/// Joins another PC from a window.
pub(crate) type Joiner = fn(&Home, Code, Vec<String>) -> oneshot::Receiver<Result<Peer, JoinError>>;

/// Why typed words cannot join another PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unjoinable {
    UnreadableCode,
    NoAddress,
}

/// The code typed to join another PC and the addresses to try, or what is wrong with them. An
/// address typed wins over those in the code. A code still reads when a chat app broke it across
/// lines or put it in quotes.
pub(crate) fn join_target(code: &str, address: &str) -> Result<(Code, Vec<String>), Unjoinable> {
    let code = Code::read(&cleaned(code)).ok_or(Unjoinable::UnreadableCode)?;
    let address = address.trim();
    let addresses = if address.is_empty() {
        code.addresses.clone()
    } else {
        vec![address.to_owned()]
    };
    if addresses.is_empty() {
        return Err(Unjoinable::NoAddress);
    }
    Ok((code, addresses))
}

/// `text` without what a chat app or a copy adds around a code: spaces, line breaks, quotes,
/// the angle brackets a link is wrapped in, and the brackets and marks a sentence ends it with.
pub(crate) fn cleaned(text: &str) -> String {
    let kept: String = text
        .chars()
        .filter(|letter| !letter.is_whitespace() && !matches!(letter, '`' | '"' | '\'' | '<' | '>'))
        .collect();
    kept.trim_start_matches('(')
        .trim_end_matches(['.', ',', ';', ')'])
        .to_owned()
}

/// Joins the PC that handed out `code` and approves it in this PC's book. This PC lets the others
/// reach it first, so its hello carries its address and the other PCs can link to it directly, not
/// only through the PC it joined. If joining fails, it stops letting them again unless it already
/// did.
pub(crate) async fn join_pc(
    home: &Home,
    code: &Code,
    addresses: &[String],
) -> Result<Peer, JoinError> {
    let store = PcStore::new(home);
    let identity = store.identity().map_err(JoinError::Here)?;
    let (was, settings) = peers::let_reach(home, true).map_err(JoinError::Here)?;
    let joined = match peers::hello(home, &settings) {
        Ok(hello) => join(&identity, &hello, code, addresses, &store).await,
        Err(error) => Err(JoinError::Here(error)),
    };
    if joined.is_err()
        && !was
        && let Err(error) = peers::let_reach(home, false)
    {
        eprintln!("dotori: the other PCs can still reach this one: {error}");
    }
    joined
}

/// Joins like [`join_pc`] on a thread of its own, since a window runs no async runtime.
pub(crate) fn join_in_background(
    home: &Home,
    code: Code,
    addresses: Vec<String>,
) -> oneshot::Receiver<Result<Peer, JoinError>> {
    let (done, result) = oneshot::channel();
    let home = home.clone();
    thread::spawn(move || {
        let joined = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| JoinError::Here(error.to_string()))
            .and_then(|runtime| runtime.block_on(join_pc(&home, &code, &addresses)));
        let _ = done.send(joined);
    });
    result
}

/// What the windows call a PC: its name, or the start of its device id when it has none.
pub(crate) fn shown_name(name: &str, device: &str) -> String {
    if name.trim().is_empty() {
        format!("PC {}", device.get(..6).unwrap_or(device))
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
#[path = "joining.test.rs"]
mod tests;
