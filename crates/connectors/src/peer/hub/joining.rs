//! Joining the owner's PCs with an invite code: dialing the PC that handed it out and approving
//! it in the book.

use dotori_link::Code;
use dotori_link::Identity;
use dotori_link::hex;
use dotori_link::wire;
use dotori_link::wire::Hello;
use dotori_link::wire::Refused;
use dotori_link::wire::Start;
use tokio::net::TcpStream;
use tokio::time;

use crate::peer::Peer;
use crate::peer::now;

use super::DIAL_WAIT;
use super::keep::Keep;

/// Why joining another PC failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JoinError {
    /// The other PC was not reached or refused the code.
    There(String),
    /// The other PC runs another version of dotori.
    OtherVersion,
    /// This PC could not prepare or keep the join.
    Here(String),
}

impl std::fmt::Display for JoinError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::There(error) | Self::Here(error) => formatter.write_str(error),
            Self::OtherVersion => {
                formatter.write_str("the other PC runs another version of dotori")
            }
        }
    }
}

/// Joins the PC that handed out `code`, reached at one of `addresses`, and approves it in `book`.
/// The inviting PC approves this one in turn. A code carries the addresses of one way only, and
/// the owner may type another. Every address given is dialed at once, and the first in the list
/// that answers is kept, without waiting out the ones that do not.
pub async fn join(
    identity: &Identity,
    hello: &Hello,
    code: &Code,
    addresses: &[String],
    keep: &dyn Keep,
) -> Result<Peer, JoinError> {
    let (stream, address) = first_answer(addresses).await?;
    let line = wire::dial(
        stream,
        identity,
        &code.public_key,
        Start::Join(code.secret),
        hello,
    )
    .await
    .map_err(|refused| match refused {
        Refused::OtherVersion { .. } => JoinError::OtherVersion,
        Refused::Failed(error) if error.contains("broke") => JoinError::There(String::from(
            "the other PC refused the code; make a new one there",
        )),
        Refused::Removed => JoinError::There(refused.to_string()),
        Refused::Failed(error) => JoinError::There(error),
    })?;
    let peer = Peer {
        device: line.hello.device.clone(),
        name: line.hello.name.clone(),
        public_key: hex(&line.public_key),
        address: Some(address),
        since: now(),
        heard: now(),
        window: false,
    };
    keep.adopt(&line.hello.generation.clone().unwrap_or_default())
        .and_then(|()| keep.edit_book(&mut |book| book.approve(peer.clone())))
        .map_err(JoinError::Here)?;
    Ok(peer)
}

async fn first_answer(addresses: &[String]) -> Result<(TcpStream, String), JoinError> {
    let mut dials = tokio::task::JoinSet::new();
    for (at, address) in addresses.iter().enumerate() {
        let address = address.clone();
        dials.spawn(async move {
            let dialed = match time::timeout(DIAL_WAIT, TcpStream::connect(&address)).await {
                Err(_) => Err(format!("{address} did not answer in time")),
                Ok(Err(error)) => Err(format!("cannot reach {address}: {error}")),
                Ok(Ok(stream)) => Ok(stream),
            };
            (at, address, dialed)
        });
    }
    let mut answers: Vec<Option<Result<(TcpStream, String), String>>> =
        (0..addresses.len()).map(|_| None).collect();
    while let Some(Ok((at, address, dialed))) = dials.join_next().await {
        answers[at] = Some(dialed.map(|stream| (stream, address)));
        let settled = answers.iter().take_while(|answer| answer.is_some()).count();
        if let Some(index) = answers[..settled]
            .iter()
            .position(|answer| matches!(answer, Some(Ok(_))))
            && let Some(Ok(found)) = answers[index].take()
        {
            return Ok(found);
        }
    }
    let failures: Vec<String> = answers
        .into_iter()
        .filter_map(|answer| match answer {
            Some(Err(error)) => Some(error),
            _ => None,
        })
        .collect();
    Err(JoinError::There(if failures.is_empty() {
        String::from("the code names no address")
    } else {
        failures.join("; ")
    }))
}
