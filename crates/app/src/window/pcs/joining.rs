use std::thread;

use dotori_connectors::peer::Peer;
use dotori_connectors::peer::hub::JoinError;
use dotori_connectors::peer::hub::join;
use dotori_link::Code;
use gpui::App;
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

/// The link code on the clipboard, cleaned, when the clipboard holds one that reads.
pub(crate) fn copied_code(cx: &App) -> Option<String> {
    cx.read_from_clipboard()
        .and_then(|item| item.text())
        .map(|text| cleaned(&text))
        .filter(|text| Code::read(text).is_some())
}

/// `text` without what a chat app or a copy adds around a code: spaces, line breaks, quotes,
/// the angle brackets a link is wrapped in, and the brackets and marks a sentence ends it with.
pub(super) fn cleaned(text: &str) -> String {
    let kept: String = text
        .chars()
        .filter(|letter| !letter.is_whitespace() && !matches!(letter, '`' | '"' | '\'' | '<' | '>'))
        .collect();
    kept.trim_start_matches('(')
        .trim_end_matches(['.', ',', ';', ')'])
        .to_owned()
}

/// Joins the PC that handed out `code` on a thread of its own, since a window runs no async
/// runtime, and approves it in this PC's book. This PC lets the others reach it first, so its
/// hello carries its address and the other PCs can link to it directly, not only through the PC
/// it joined. If joining fails, it stops letting them again unless it already did.
pub(crate) fn join_in_background(
    home: &Home,
    code: Code,
    addresses: Vec<String>,
) -> oneshot::Receiver<Result<Peer, JoinError>> {
    let (done, result) = oneshot::channel();
    let store = PcStore::new(home);
    let prepared = store
        .identity()
        .and_then(|identity| {
            let (was, settings) = peers::let_reach(home, true)?;
            Ok((identity, peers::hello(home, &settings)?, was))
        })
        .map_err(JoinError::Here);
    let home = home.clone();
    thread::spawn(move || {
        let joined = prepared.and_then(|(identity, hello, was)| {
            let joined = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| JoinError::Here(error.to_string()))
                .and_then(|runtime| {
                    runtime.block_on(join(&identity, &hello, &code, &addresses, &store))
                });
            if joined.is_err()
                && !was
                && let Err(error) = peers::let_reach(&home, false)
            {
                eprintln!("dotori: the other PCs can still reach this one: {error}");
            }
            joined
        });
        let _ = done.send(joined);
    });
    result
}

/// What the windows call a PC: its name, or the start of its device id when it has none.
pub(super) fn shown_name(name: &str, device: &str) -> String {
    if name.trim().is_empty() {
        format!("PC {}", device.get(..6).unwrap_or(device))
    } else {
        name.to_owned()
    }
}
