//! This PC's place among the owner's PCs: its key, how the others reach it, and what the
//! windows call it.

use std::net::IpAddr;
use std::net::SocketAddr;
use std::net::UdpSocket;
use std::sync::Arc;
use std::time::Duration;

use dotori_connectors::peer::Peer;
use dotori_connectors::peer::hub::Door;
use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::lease::Pace;
use dotori_link::PORT;
use dotori_link::page::PAGE_DEVICE;
use dotori_link::wire::Hello;
use tokio::runtime::Handle;
use tokio::runtime::Runtime;
use tokio::sync::mpsc;

use crate::home::Home;
use crate::owner_visit;
use crate::page::Page;
use crate::pc_store::PcStore;
use crate::pc_store::Web;
use crate::settings::PeerSettings;
use crate::settings::Settings;

const PORT_VARIABLE: &str = "DOTORI_PEER_PORT";
const LEASE_RENEW_VARIABLE: &str = "DOTORI_LEASE_RENEW_MS";
const DEFAULT_PORT: u16 = if cfg!(debug_assertions) {
    PORT + 1
} else {
    PORT
};

/// What this PC's port lets in: the other PCs and browsers, each only while the settings let
/// them. A build that has no page lets no browser in.
pub(crate) fn door(settings: &Settings) -> Door {
    Door {
        lines: settings.reachable().is_some(),
        page: settings
            .opens_to_browsers()
            .then(|| Page::of_this_build().folder())
            .flatten(),
    }
}

/// Keeps for the settings window whether browsers can open the page, given whether this PC
/// `serves` one and how listening for them went.
pub(crate) fn keep_web<T>(home: &Home, serves: bool, listened: &Result<T, String>) {
    let web = match listened {
        _ if !serves => Web::Waiting,
        Ok(_) => Web::Open,
        Err(_) => Web::Failed,
    };
    if let Err(error) = PcStore::new(home).keep_web(web) {
        eprintln!("dotori: cannot keep whether browsers can open the page: {error}");
    }
}

/// Where this PC listens: nowhere while `door` lets nothing in, else every address at its port.
pub(crate) fn listen(door: &Door) -> Option<SocketAddr> {
    if !door.lines && door.page.is_none() {
        return None;
    }
    Some(SocketAddr::from(([0, 0, 0, 0], port())))
}

/// The port this PC listens on for the others: the one `DOTORI_PEER_PORT` names, else the usual
/// one (one higher in a debug build, so a dev build does not collide with an installed dotori),
/// so that several PCs can run on one machine without taking each other's port.
pub(crate) fn port() -> u16 {
    std::env::var(PORT_VARIABLE)
        .ok()
        .and_then(|port| port.parse().ok())
        .unwrap_or(DEFAULT_PORT)
}

/// How fast this PC's leases move: the usual pace, or in a debug build every
/// `DOTORI_LEASE_RENEW_MS` milliseconds up to a minute, so that tests of several PCs on one
/// machine need not wait as long as real PCs do. A release build never reads it, since PCs at
/// different paces would each take the other's job.
pub(crate) fn lease_pace() -> Pace {
    std::env::var(LEASE_RENEW_VARIABLE)
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|renew| renew.parse().ok())
        .filter(|renew| (1..=60_000).contains(renew))
        .map_or(Pace::USUAL, |renew| {
            Pace::renewing_every(Duration::from_millis(renew))
        })
}

/// Lets the other PCs reach this one, or stops them, in the settings of `home`. Gives whether
/// they could before, and the settings as they are now.
pub(crate) fn let_reach(home: &Home, on: bool) -> Result<(bool, Settings), String> {
    Settings::change_part(&home.settings(), "peers", |settings| {
        let was = settings.reachable().is_some();
        let mut peers = settings.peers.take().unwrap_or_default();
        peers.off = !on;
        settings.peers = Some(peers);
        (was, settings.clone())
    })
}

/// Lets browsers open dotori's page on this PC, or stops them, in the settings of `home`, and gives
/// the settings as they are now. Whether the other PCs may reach this one stays as it was.
pub(crate) fn let_browsers(home: &Home, on: bool) -> Result<Settings, String> {
    Settings::change_part(&home.settings(), "peers", |settings| {
        let off = settings.reachable().is_none();
        settings.peers = Some(PeerSettings { off, web: on });
        settings.clone()
    })
}

/// Whether `peer` is a page in a browser.
pub(crate) fn is_browser(peer: &Peer) -> bool {
    peer.window && peer.device.starts_with(PAGE_DEVICE)
}

/// Stops the other PCs from reaching this one again when only an invite let them and that invite
/// is past `now` or taken back, and gives the settings as they are then. An owner who turned
/// reaching on themselves is left alone, since nothing notes an invite for them, and so is an
/// invite a device joined with, since a phone has no other way back in.
pub(crate) fn close_opened_reach(home: &Home, now: u64) -> Result<Option<Settings>, String> {
    if !PcStore::new(home).take_reach_over(now)? {
        return Ok(None);
    }
    let (_, settings) = let_reach(home, false)?;
    Ok(Some(settings))
}

pub(crate) fn config(home: &Home, settings: &Settings) -> Result<HubConfig, String> {
    let store = PcStore::new(home);
    Ok(HubConfig {
        identity: store.identity()?,
        device: store.device()?,
        name: name(settings),
        address: advertised(settings),
        listen: listen(&door(settings)),
        keep: Arc::new(store),
    })
}

/// The address this PC gives the others to reach it at: none unless the settings let them, else
/// the first it has, Tailscale before the local network.
pub(crate) fn advertised(settings: &Settings) -> Option<String> {
    settings.reachable()?;
    reaches().into_iter().next().map(|reach| reach.address)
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
        window: false,
        generation: Some(PcStore::new(home).held_generation()?),
    })
}

/// Where the links to the other PCs run, apart from everything else dotori does, so work that
/// holds up its threads, such as waiting for a slow disk, never makes this PC look silent.
pub(crate) struct Links(Option<Runtime>);

impl Links {
    pub(crate) fn new() -> Result<Self, String> {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("dotori-links")
            .enable_all()
            .build()
            .map(|runtime| Self(Some(runtime)))
            .map_err(|error| format!("cannot start the links to the other PCs: {error}"))
    }

    pub(crate) fn handle(&self) -> Handle {
        self.0
            .as_ref()
            .map_or_else(Handle::current, |runtime| runtime.handle().clone())
    }
}

impl Drop for Links {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}

/// Links this PC with the others on `links`. Without a working setup the PC runs alone.
pub(crate) async fn start(
    home: &Home,
    settings: &Settings,
    links: &Handle,
) -> Option<(Arc<Hub>, mpsc::UnboundedReceiver<Heard>)> {
    let door = door(settings);
    let started = start_at(home, settings, links, listen(&door)).await;
    keep_web(home, door.page.is_some(), &started);
    started
        .inspect_err(|error| eprintln!("dotori: this PC runs alone: {error}"))
        .ok()
}

async fn start_at(
    home: &Home,
    settings: &Settings,
    links: &Handle,
    address: Option<SocketAddr>,
) -> Result<(Arc<Hub>, mpsc::UnboundedReceiver<Heard>), String> {
    let listener = match address {
        Some(address) => Some(
            links
                .spawn(Hub::bind(address))
                .await
                .map_err(|error| error.to_string())??,
        ),
        None => None,
    };
    let config = HubConfig {
        listen: address,
        ..config(home, settings)?
    };
    let door = door(settings);
    let (hub, heard) = links
        .spawn(async move { Hub::start_with_listener(config, door, listener) })
        .await
        .map_err(|error| error.to_string())??;
    hub.know_owner_by(owner_visit::is_owner);
    Ok((hub, heard))
}

/// What the windows call this PC: the name the owner gave it, or else `unnamed`.
pub(crate) fn name(settings: &Settings) -> String {
    settings
        .pc
        .as_ref()
        .and_then(|pc| pc.name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(unnamed)
}

/// What this PC is called when the owner gave it no name: the computer's own name.
pub(crate) fn unnamed() -> String {
    computer_name().unwrap_or_else(|| String::from("이 PC"))
}

/// Which way another PC reaches this one at an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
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

/// The addresses an invite code from this PC carries, the likeliest to work first: the PC's
/// Tailscale address and its address on the local network, at the port it listens on. Each is
/// the address the system would send from toward Tailscale or the internet, which a UDP socket
/// learns by connecting, without sending anything.
pub(crate) fn reaches() -> Vec<Reach> {
    chosen(
        port(),
        [TAILSCALE_ANSWERS_AT, ANYWHERE_ONLINE].map(address_routed_toward),
    )
}

/// The reachable ones of `found` at `port`, Tailscale first and each once.
pub(crate) fn chosen(port: u16, found: impl IntoIterator<Item = Option<IpAddr>>) -> Vec<Reach> {
    let mut reaches: Vec<Reach> = Vec::new();
    for ip in found.into_iter().flatten() {
        let route = match ip {
            IpAddr::V4(ip) if ip.is_loopback() || ip.is_unspecified() || ip.is_link_local() => {
                continue;
            }
            IpAddr::V4(_) if owner_visit::is_tailscale(ip) => Route::Tailscale,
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
            dotori_native::output(
                dotori_native::command("hostname").stdin(std::process::Stdio::null()),
            )
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
            .filter(|name| !name.is_empty())
        })
}

#[cfg(test)]
#[path = "peers.test.rs"]
mod tests;
