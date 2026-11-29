//! This PC's place among the owner's PCs: its key, how the others reach it, and what the
//! windows call it.

use std::net::IpAddr;
use std::net::SocketAddr;
use std::net::UdpSocket;
use std::process::Command;
use std::sync::Arc;

use dotori_connectors::peer::Identity;
use dotori_connectors::peer::PORT;
use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::wire::Hello;
use tokio::sync::mpsc;

use crate::device;
use crate::home::Home;
use crate::settings::Settings;

/// Where this PC listens for the others: nowhere unless `[peers]` lets them, else its `listen`,
/// or every address at the usual port.
pub(crate) fn listen(settings: &Settings) -> Result<Option<SocketAddr>, String> {
    if settings.reachable().is_none() {
        return Ok(None);
    }
    wanted(settings).map(Some)
}

fn wanted(settings: &Settings) -> Result<SocketAddr, String> {
    let text = settings
        .peers
        .as_ref()
        .and_then(|peers| peers.listen.clone())
        .unwrap_or_else(|| format!("0.0.0.0:{PORT}"));
    text.parse::<SocketAddr>()
        .map_err(|_| format!("[peers] listen is not an address and port: {text}"))
}

pub(crate) fn config(home: &Home, settings: &Settings) -> Result<HubConfig, String> {
    let listen = listen(settings)?;
    Ok(HubConfig {
        identity: Identity::load_or_make(&home.peer_key())?,
        device: device::name(&home.device())?,
        name: name(settings),
        address: advertised(settings),
        listen,
        book: home.peers(),
        invite: home.invite(),
        seen: home.peers_seen(),
    })
}

/// The address this PC gives the others to reach it at: none unless `[peers]` lets them, else
/// the first it has, Tailscale before the local network.
pub(crate) fn advertised(settings: &Settings) -> Option<String> {
    settings.reachable()?;
    reaches(settings)
        .into_iter()
        .next()
        .map(|reach| reach.address)
}

/// The way a code goes by: `chosen` while this PC has an address on it, else the first it has.
pub(crate) fn picked(chosen: Option<Route>, reaches: &[Reach]) -> Option<Route> {
    chosen
        .filter(|route| reaches.iter().any(|reach| reach.route == *route))
        .or_else(|| reaches.first().map(|reach| reach.route))
}

/// The addresses a code carries, those of the way [`picked`] gives.
pub(crate) fn offered(chosen: Option<Route>, reaches: &[Reach]) -> Vec<String> {
    let route = picked(chosen, reaches);
    reaches
        .iter()
        .filter(|reach| Some(reach.route) == route)
        .map(|reach| reach.address.clone())
        .collect()
}

/// What this PC says about itself to the others.
pub(crate) fn hello(home: &Home, settings: &Settings) -> Result<Hello, String> {
    let config = config(home, settings)?;
    Ok(Hello {
        device: config.device,
        name: config.name,
        address: config.address,
    })
}

/// Links this PC with the others. Without a working setup the PC runs alone.
pub(crate) async fn start(
    home: &Home,
    settings: &Settings,
) -> Option<(Arc<Hub>, mpsc::UnboundedReceiver<Heard>)> {
    let started = match config(home, settings) {
        Ok(config) => Hub::start(config).await,
        Err(error) => Err(error),
    };
    started
        .inspect_err(|error| eprintln!("dotori: this PC runs alone: {error}"))
        .ok()
}

/// What the windows call this PC: the name the owner gave it, or else `unnamed`.
pub(crate) fn name(settings: &Settings) -> String {
    settings
        .pc
        .as_ref()
        .and_then(|pc| pc.name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| unnamed(settings))
}

/// What this PC is called when the owner gave it no name: the name `[peers]` kept before `[pc]`,
/// or else the computer's own name.
pub(crate) fn unnamed(settings: &Settings) -> String {
    settings
        .peers
        .as_ref()
        .and_then(|peers| peers.name.clone())
        .filter(|name| !name.trim().is_empty())
        .or_else(computer_name)
        .unwrap_or_else(|| String::from("이 PC"))
}

/// Which way another PC reaches this one at an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// The owner wrote the address in `[peers]`.
    Set,
    /// A Tailscale address, which works from wherever the other PC is.
    Tailscale,
    /// An address on the network this PC is on.
    Local,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reach {
    pub(crate) route: Route,
    pub(crate) address: String,
}

const TAILSCALE_ANSWERS_AT: &str = "100.100.100.100:53";
const ANYWHERE_ONLINE: &str = "1.1.1.1:53";

/// The addresses an invite code from this PC carries, the likeliest to work first. The address
/// the owner wrote in `[peers]` is the only one; else the PC's Tailscale address and its address
/// on the local network, at the port it listens on. Each is the address the system would send
/// from toward Tailscale or the internet, which a UDP socket learns by connecting, without
/// sending anything.
pub(crate) fn reaches(settings: &Settings) -> Vec<Reach> {
    if let Some(address) = settings
        .peers
        .as_ref()
        .and_then(|peers| peers.address.clone())
        .filter(|address| !address.trim().is_empty())
    {
        return vec![Reach {
            route: Route::Set,
            address,
        }];
    }
    let Ok(listen) = wanted(settings) else {
        return Vec::new();
    };
    if listen.ip().is_unspecified() {
        chosen(
            listen.port(),
            [TAILSCALE_ANSWERS_AT, ANYWHERE_ONLINE].map(address_routed_toward),
        )
    } else {
        chosen(listen.port(), [Some(listen.ip())])
    }
}

/// The reachable ones of `found` at `port`, Tailscale first and each once.
pub(crate) fn chosen(port: u16, found: impl IntoIterator<Item = Option<IpAddr>>) -> Vec<Reach> {
    let mut reaches: Vec<Reach> = Vec::new();
    for ip in found.into_iter().flatten() {
        let route = match ip {
            IpAddr::V4(ip) if ip.is_loopback() || ip.is_unspecified() || ip.is_link_local() => {
                continue;
            }
            IpAddr::V4(ip) if ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64 => {
                Route::Tailscale
            }
            IpAddr::V4(_) => Route::Local,
            IpAddr::V6(_) => continue,
        };
        let address = SocketAddr::new(ip, port).to_string();
        if !reaches.iter().any(|reach| reach.address == address) {
            reaches.push(Reach { route, address });
        }
    }
    reaches.sort_by_key(|reach| reach.route != Route::Tailscale);
    reaches
}

fn address_routed_toward(target: &str) -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect(target).ok()?;
    socket.local_addr().ok().map(|address| address.ip())
}

fn computer_name() -> Option<String> {
    let from = |name: &str| {
        std::env::var(name)
            .ok()
            .filter(|name| !name.trim().is_empty())
    };
    from("COMPUTERNAME")
        .or_else(|| from("HOSTNAME"))
        .or_else(|| {
            Command::new("hostname")
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
                .filter(|name| !name.is_empty())
        })
}

#[cfg(test)]
#[path = "peers.test.rs"]
mod tests;
