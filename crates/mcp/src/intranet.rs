//! Which pages of the owner's own network may be opened: those of a site the owner named
//! themselves. An address only a page or another person gave stays closed, so nothing dotori
//! reads can steer it into a router or an inside tool.

use std::net::IpAddr;
use std::net::Ipv4Addr;
use std::net::Ipv6Addr;
use std::sync::Arc;
use std::time::Duration;

use dotori_core::tool::Told;
use reqwest::Url;
use tokio::time;

use crate::fetch;

const LOOKUP_WAIT: Duration = Duration::from_secs(5);
const METADATA_V4: Ipv4Addr = Ipv4Addr::new(100, 100, 100, 200);
const METADATA_V6: Ipv6Addr = Ipv6Addr::new(0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254);

/// What the owner said themselves, to tell a site they named from one they never spoke of.
pub trait OwnerNamed: Send + Sync + std::fmt::Debug {
    /// Whether the owner ever wrote `host` as an address. It may read the disk.
    fn named(&self, host: &str) -> bool;
}

/// Where a page is, once it may be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Internet,
    Intranet,
    /// A server on the PC the browser runs on.
    ThisPc,
}

/// Whether an address is on a private network the owner may have, a VPN's included. This PC, the
/// link-local addresses and those cloud machines answer their own metadata on are not.
pub(crate) fn inside(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_private() || (a == 100 && (64..128).contains(&b) && v4 != METADATA_V4)
        }
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => inside(IpAddr::V4(v4)),
            None => (v6.segments()[0] & 0xfe00) == 0xfc00 && v6 != METADATA_V6,
        },
    }
}

/// The host of `url` as an IP address, when it is written as one.
pub(crate) fn literal(url: &Url) -> Option<IpAddr> {
    let host = url.host_str()?;
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()
}

/// Finds where `url` leads and whether it may be opened: anywhere on the internet, and inside
/// the owner's network when the owner `named` the host. A name that does not resolve here, or
/// that a proxy looks up, is left to whoever connects.
pub(crate) async fn place(url: &Url, named: Option<&Arc<dyn OwnerNamed>>) -> Result<Place, String> {
    let (host, addresses) = match look(url).await? {
        Some(found) => found,
        None => return Ok(Place::Internet),
    };
    let Some(address) = addresses.iter().find(|address| !fetch::public(**address)) else {
        return Ok(Place::Internet);
    };
    let closed = format!("{host} is at {address}, which is not a public address");
    if !addresses
        .iter()
        .all(|address| fetch::public(*address) || inside(*address))
    {
        return Err(closed);
    }
    let Some(named) = named.cloned() else {
        return Err(closed);
    };
    let asked = host.clone();
    let spoken = tokio::task::spawn_blocking(move || named.named(&asked))
        .await
        .unwrap_or(false);
    if spoken {
        Ok(Place::Intranet)
    } else {
        Err(Told::happened(format!(
            "{host} is at {address}, inside the owner's network, and the owner never gave this \
             address themselves"
        ))
        .next(
            "Only sites the owner named open there. When the owner's request needs it, tell them \
             the address and why; it opens once they write it.",
        )
        .text())
    }
}

/// Whether `url` is still inside the owner's network, for a page an opened inside site sent the
/// browser on to.
pub(crate) async fn led_inside(url: &Url) -> bool {
    match look(url).await {
        Ok(Some((_, addresses))) => {
            addresses.iter().any(|address| inside(*address))
                && addresses
                    .iter()
                    .all(|address| fetch::public(*address) || inside(*address))
        }
        _ => false,
    }
}

async fn look(url: &Url) -> Result<Option<(String, Vec<IpAddr>)>, String> {
    fetch::askable(url)?;
    let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default()) else {
        return Ok(None);
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if let Some(address) = literal(url) {
        return Ok(Some((host, vec![address])));
    }
    if fetch::proxied() {
        return Ok(None);
    }
    let found = time::timeout(LOOKUP_WAIT, addresses_of(&host, port)).await;
    let Ok(Ok(addresses)) = found else {
        return Ok(None);
    };
    Ok(Some((host, addresses)))
}

async fn addresses_of(host: &str, port: u16) -> std::io::Result<Vec<IpAddr>> {
    let found = tokio::net::lookup_host((host, port)).await?;
    Ok(found.map(|address| address.ip()).collect())
}

#[cfg(test)]
#[path = "intranet.test.rs"]
mod tests;
