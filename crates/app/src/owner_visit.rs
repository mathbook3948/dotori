//! Whether the owner opened the page in a browser, told from the connection alone: a program of
//! the owner's own account on this PC, or a device signed in to the Tailscale account this PC is
//! signed in to. On a Linux PC dotori cannot keep the commands it runs from connecting here, so a
//! page from one that runs dotori does not count. On macOS they cannot reach this port, and on
//! Windows they could read that PC's own key anyway. Nothing tells who a device on the local network belongs to, so one never counts.

use std::net::IpAddr;
use std::net::SocketAddr;
use std::process::Stdio;
use std::time::Duration;
use std::time::Instant;

use dotori_connectors::peer::hub::Visit;
use serde::Deserialize;

const PROGRAMS: &[&str] = if cfg!(target_os = "macos") {
    &[
        "tailscale",
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
    ]
} else if cfg!(target_os = "windows") {
    &["tailscale", r"C:\Program Files\Tailscale\tailscale.exe"]
} else {
    &["tailscale"]
};
const KEPT_FROM_COMMANDS: [&str; 2] = ["macOS", "windows"];
const ANSWERS_WITHIN: Duration = Duration::from_secs(3);
const LOOK_AGAIN: Duration = Duration::from_millis(10);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Said {
    Device(Device),
    Nobody,
    Unclear,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Device {
    id: String,
    account: Option<u64>,
    system: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WhoIs {
    node: Node,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Node {
    #[serde(rename = "StableID")]
    stable_id: String,
    user: u64,
    #[serde(default)]
    tags: Option<Vec<String>>,
    #[serde(default)]
    hostinfo: Host,
}

#[derive(Default, Deserialize)]
struct Host {
    #[serde(rename = "OS", default)]
    system: String,
}

pub(crate) fn is_owner(visit: Visit) -> bool {
    owns(visit, who_is, |visit| {
        dotori_native::opened_by_this_user(visit.from, visit.to)
    })
}

fn owns(
    visit: Visit,
    who_is: impl Fn(SocketAddr) -> Said,
    opened_here: impl Fn(Visit) -> bool,
) -> bool {
    let from = visit.from.ip();
    let here = from == visit.to.ip() && !from.is_loopback();
    if !here && !is_tailscale(from) {
        return false;
    }
    match who_is(visit.from) {
        Said::Unclear => false,
        Said::Nobody => here && opened_here(visit),
        Said::Device(visitor) => match who_is(SocketAddr::new(visit.to.ip(), 0)) {
            Said::Device(own) if own.id == visitor.id => here && opened_here(visit),
            Said::Device(own) => {
                own.account.is_some()
                    && own.account == visitor.account
                    && (!visit.from_pc || KEPT_FROM_COMMANDS.contains(&visitor.system.as_str()))
            }
            Said::Nobody | Said::Unclear => false,
        },
    }
}

/// Whether `ip` is one Tailscale gives the devices of its networks.
pub(crate) fn is_tailscale(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64,
        IpAddr::V6(ip) => ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

fn who_is(address: SocketAddr) -> Said {
    let asked = match address.port() {
        0 => address.ip().to_string(),
        _ => address.to_string(),
    };
    for program in PROGRAMS {
        let mut asking = dotori_native::command(program);
        asking
            .args(["whois", "--json", &asked])
            .env("TAILSCALE_BE_CLI", "1");
        match answer(&mut asking) {
            Answer::Said(said) => return read(&said),
            Answer::Refused => return Said::Nobody,
            Answer::Late => return Said::Unclear,
            Answer::NotThere => {}
        }
    }
    Said::Nobody
}

fn read(said: &str) -> Said {
    match serde_json::from_str::<WhoIs>(said) {
        Ok(WhoIs { node }) => Said::Device(Device {
            id: node.stable_id,
            account: node
                .tags
                .is_none_or(|tags| tags.is_empty())
                .then_some(node.user),
            system: node.hostinfo.system,
        }),
        Err(_) => Said::Unclear,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Said(String),
    Refused,
    Late,
    NotThere,
}

fn answer(asking: &mut std::process::Command) -> Answer {
    asking
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(mut child) = dotori_native::spawn(asking) else {
        return Answer::NotThere;
    };
    let saying = child
        .stdout
        .take()
        .map(|out| std::thread::spawn(move || std::io::read_to_string(out)));
    let asked = Instant::now();
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if asked.elapsed() < ANSWERS_WITHIN => std::thread::sleep(LOOK_AGAIN),
            Ok(None) | Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Answer::Late;
            }
        }
    };
    let said = saying.and_then(|saying| saying.join().ok()?.ok());
    match said {
        Some(said) if ended.success() => Answer::Said(said),
        Some(_) => Answer::Refused,
        None => Answer::Late,
    }
}

#[cfg(test)]
#[path = "owner_visit.test.rs"]
mod tests;
