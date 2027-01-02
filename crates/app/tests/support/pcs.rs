//! Several test PCs joined into one group, and waiting for which of them holds the main session.

use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use dotori_link::window::ToWindow;
use tokio::time;

use crate::support::daemon::WAIT;
use crate::support::daemon::Window;
use crate::support::home::identity;
use crate::support::home::keep;
use crate::support::home::part;
use crate::support::home::until_kept;

/// The ports test PCs listen on: below the range every system hands out on its own to a socket
/// bound to port 0, which is what the other tests running beside this one ask for.
const PEER_PORTS: std::ops::Range<u16> = 20_000..30_000;

/// The port the PC at `home` listens on for the others: a free one of its own for each home, so
/// that tests whose PCs listen run side by side, in one test process or in several. A process
/// holds a lock on a file named for each port it hands out until it ends, so no other test
/// process takes the same port meanwhile. The port is not one the system could give away between
/// this call and the PC's own bind, as a port found by binding to port 0 is.
pub fn peer_port(home: &Path) -> u16 {
    static PORTS: Mutex<BTreeMap<PathBuf, (u16, std::fs::File)>> = Mutex::new(BTreeMap::new());
    let mut ports = PORTS.lock().expect("unpoisoned");
    if let Some((port, _)) = ports.get(home) {
        return *port;
    }
    let claims = std::env::temp_dir().join("dotori-e2e-ports");
    std::fs::create_dir_all(&claims).expect("a folder for claimed ports");
    let span = PEER_PORTS.end - PEER_PORTS.start;
    let first = u16::try_from(std::process::id() % u32::from(span)).expect("within the span");
    for step in 0..span {
        let port = PEER_PORTS.start + (first + step) % span;
        if ports.values().any(|(taken, _)| *taken == port) {
            continue;
        }
        let claim = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(claims.join(port.to_string()))
            .expect("a claim file");
        if claim.try_lock().is_ok() && std::net::TcpListener::bind(("0.0.0.0", port)).is_ok() {
            ports.insert(home.to_path_buf(), (port, claim));
            return port;
        }
    }
    panic!("no free port for a test PC in {PEER_PORTS:?}");
}

/// A code that joins the PC at `first`, as its windows hand one out.
pub async fn invite_from(first: &Path) -> dotori_link::Code {
    use dotori_connectors::peer::Invite;
    use dotori_connectors::peer::now;

    let inviting = identity(first).await;
    let (invite, secret) = Invite::new(now() + 600).expect("an invite");
    let store = rusqlite::Connection::open(first.join("pc.sqlite3")).expect("the PC's store");
    store.busy_timeout(WAIT).expect("waits");
    store
        .execute(
            "INSERT INTO invite (only, secret, until_ms) VALUES (1, ?1, ?2)",
            rusqlite::params![
                invite.secret.expose(),
                i64::try_from(invite.until * 1000).expect("a time")
            ],
        )
        .expect("an invite kept");
    dotori_link::Code {
        public_key: inviting.public,
        secret,
        addresses: vec![format!("127.0.0.1:{}", peer_port(first))],
    }
}

/// Joins the PC at `first` from the PC at `later`, as the greeting's link does: `first` hands
/// out a code, and `later` takes it and keeps `first` among its PCs.
pub async fn join_from(first: &Path, later: &Path) {
    let address = format!("127.0.0.1:{}", peer_port(first));
    join_through(&address, first, later).await;
}

/// Joins as [`join_from`] does, with `later` reaching `first` at `address`.
pub async fn join_through(address: &str, first: &Path, later: &Path) {
    use dotori_connectors::peer::hub::KeptInMemory;
    use dotori_connectors::peer::hub::join;
    use dotori_link::wire::Hello;

    let code = dotori_link::Code {
        addresses: vec![address.to_owned()],
        ..invite_from(first).await
    };
    let joining = identity(later).await;
    let hello = Hello {
        device: until_kept(later, "device").await,
        name: String::from("later"),
        address: None,
        window: false,
        generation: None,
    };
    let book = KeptInMemory::default();
    let peer = join(&joining, &hello, &code, &code.addresses, &book)
        .await
        .expect("joined");
    let store = rusqlite::Connection::open(later.join("pc.sqlite3")).expect("the PC's store");
    store.busy_timeout(WAIT).expect("waits");
    store
        .execute(
            "INSERT INTO peers (key, device, name, address, since_ms, heard_ms) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            rusqlite::params![
                peer.public_key,
                peer.device,
                peer.name,
                address,
                i64::try_from(peer.since * 1000).expect("a time")
            ],
        )
        .expect("the PC kept");
}

pub fn holds_main(home: &Path) -> bool {
    let log = std::fs::read_to_string(home.join("daemon.log")).unwrap_or_default();
    log.lines()
        .rfind(|line| line.ends_with("runs the assistant now"))
        .is_some_and(|line| line.contains("this PC"))
}

pub async fn ready(window: &mut Window) {
    window
        .until("the backlog to end", |event| {
            matches!(event, ToWindow::Live { .. }).then_some(())
        })
        .await;
}

pub async fn takes_settings_from(first: &Path, later: &Path) {
    join_from(first, later).await;
    settings_came(later).await;
}

/// Waits until the PC at `later`, which joined another, has that PC's model, and ends its first
/// run.
pub async fn settings_came(later: &Path) {
    time::timeout(WAIT, async {
        while !part(later, "model").is_some_and(|model| model.contains("fake")) {
            time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the model comes over in time");
    keep(later, "first_run", "done");
}

/// Passes bytes between whoever connects and `to` until `cut` turns true. Then the PC at `to`
/// loses its lines, and the PC that dialed keeps an open one that nothing answers, as when a
/// network goes away without telling both ends.
#[cfg(unix)]
pub async fn one_sided_proxy(to: String, cut: tokio::sync::watch::Receiver<bool>) -> String {
    use tokio::net::TcpStream;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bound");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(async move {
        while let Ok((mut from, _)) = listener.accept().await {
            let Ok(mut there) = TcpStream::connect(&to).await else {
                continue;
            };
            let mut cut = cut.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = tokio::io::copy_bidirectional(&mut from, &mut there) => return,
                    _ = cut.wait_for(|cut| *cut) => {}
                }
                drop(there);
                std::future::pending::<()>().await;
            });
        }
    });
    address
}

/// Whether the PC at `home` reaches the one with `key` now, and if so, whether by a line of its
/// own and not through another PC.
#[cfg(unix)]
pub fn reaches_directly(home: &Path, key: &str) -> Option<bool> {
    let store = rusqlite::Connection::open(home.join("pc.sqlite3")).expect("the PC's store");
    store.busy_timeout(WAIT).expect("waits");
    let count = |query: &str, key: &str| {
        store
            .query_row(query, [key], |row| row.get::<_, i64>(0))
            .expect("counted")
    };
    let linked = count(
        "SELECT count(*) FROM links WHERE key = ?1 AND state = 'linked'",
        key,
    );
    let through = count(
        "SELECT count(*) FROM kept WHERE key = ?1",
        &format!("via:{key}"),
    );
    (linked == 1).then_some(through == 0)
}
