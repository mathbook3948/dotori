//! Several test PCs joined into one group, and waiting for which of them holds the main session.

use std::path::Path;
use std::time::Duration;

use dotori_link::window::ToWindow;
use tokio::time;

use crate::support::daemon::WAIT;
use crate::support::daemon::Window;
use crate::support::home::keep;
use crate::support::home::part;
use crate::support::home::until_kept;

/// Held by each test whose PC listens for the others, since every PC listens on the same port.
pub static LISTENING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Joins the PC at `first` from the PC at `later`, as the greeting's link does: `first` hands
/// out a code, and `later` takes it and keeps `first` among its PCs.
pub async fn join_from(first: &Path, later: &Path) {
    use dotori_connectors::peer::Invite;
    use dotori_connectors::peer::hub::KeptInMemory;
    use dotori_connectors::peer::hub::join;
    use dotori_connectors::peer::now;
    use dotori_link::Code;
    use dotori_link::Identity;
    use dotori_link::PORT;
    use dotori_link::wire::Hello;

    let inviting = Identity::read(&until_kept(first, "peer_key").await).expect("a key pair");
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
    let code = Code {
        public_key: inviting.public,
        secret,
        addresses: vec![format!("127.0.0.1:{PORT}")],
    };
    let joining = Identity::read(&until_kept(later, "peer_key").await).expect("a key pair");
    let hello = Hello {
        device: until_kept(later, "device").await,
        name: String::from("later"),
        address: None,
        window: false,
    };
    let book = KeptInMemory::default();
    let peer = join(&joining, &hello, &code, &code.addresses, &book)
        .await
        .expect("joined");
    let store = rusqlite::Connection::open(later.join("pc.sqlite3")).expect("the PC's store");
    store.busy_timeout(WAIT).expect("waits");
    store
        .execute(
            "INSERT INTO peers (key, device, name, address, since_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                peer.public_key,
                peer.device,
                peer.name,
                peer.address,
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
            matches!(event, ToWindow::Live).then_some(())
        })
        .await;
}

pub async fn takes_settings_from(first: &Path, later: &Path) {
    join_from(first, later).await;
    time::timeout(WAIT, async {
        while !part(later, "model").is_some_and(|model| model.contains("fake")) {
            time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the model comes over in time");
    keep(later, "first_run", "done");
}
