use std::collections::HashMap;
use std::io::BufRead;
use std::io::BufReader;
use std::process::Child;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::Duration;

use zbus::blocking::Connection;
use zbus::zvariant::OwnedValue;

use super::PATH;
use super::SERVICE;
use crate::notice::Notifier;

const WAIT: Duration = Duration::from_secs(10);

struct PrivateBus {
    daemon: Child,
    address: String,
}

impl PrivateBus {
    fn start() -> Self {
        let mut daemon = crate::spawn(
            crate::command("dbus-daemon")
                .args(["--session", "--print-address", "--nofork"])
                .stdout(Stdio::piped()),
        )
        .expect("these tests need the `dbus-daemon` program (the `dbus` package) to start a private bus");
        let stdout = daemon.stdout.take().expect("piped");
        let mut address = String::new();
        BufReader::new(stdout)
            .read_line(&mut address)
            .expect("the bus prints its address");
        let address = address.trim().to_owned();
        assert!(!address.is_empty(), "dbus-daemon printed no address");
        Self { daemon, address }
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Notify {
    app_name: String,
    replaces_id: u32,
    summary: String,
    body: String,
    actions: Vec<String>,
    urgency: Option<u8>,
    desktop_entry: Option<String>,
}

#[derive(Default)]
struct Record {
    notifies: Vec<Notify>,
    closed: Vec<u32>,
    capability_calls: u32,
}

struct Server {
    record: Arc<Mutex<Record>>,
    capabilities: Vec<String>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    fn get_capabilities(&self) -> Vec<String> {
        self.record.lock().expect("record").capability_calls += 1;
        self.capabilities.clone()
    }

    fn get_server_information(&self) -> (String, String, String, String) {
        (
            String::from("fake"),
            String::from("dotori"),
            String::from("1"),
            String::from("1.2"),
        )
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "the argument list of Notify is fixed by the freedesktop specification"
    )]
    fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        _icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        _timeout: i32,
    ) -> u32 {
        let mut record = self.record.lock().expect("record");
        record.notifies.push(Notify {
            app_name,
            replaces_id,
            summary,
            body,
            actions,
            urgency: hints
                .get("urgency")
                .and_then(|value| u8::try_from(value).ok()),
            desktop_entry: hints
                .get("desktop-entry")
                .and_then(|value| <&str>::try_from(value).ok().map(str::to_owned)),
        });
        if replaces_id == 0 {
            u32::try_from(record.notifies.len()).expect("few") + 100
        } else {
            replaces_id
        }
    }

    fn close_notification(&self, id: u32) {
        self.record.lock().expect("record").closed.push(id);
    }
}

struct Fake {
    _bus: PrivateBus,
    server: Connection,
    record: Arc<Mutex<Record>>,
    address: String,
}

impl Fake {
    fn start(capabilities: &[&str]) -> Self {
        let bus = PrivateBus::start();
        let address = bus.address.clone();
        let record = Arc::new(Mutex::new(Record::default()));
        let server = zbus::blocking::connection::Builder::address(address.as_str())
            .and_then(|builder| {
                builder.serve_at(
                    PATH,
                    Server {
                        record: Arc::clone(&record),
                        capabilities: capabilities.iter().map(|name| (*name).to_owned()).collect(),
                    },
                )
            })
            .and_then(|builder| builder.name(SERVICE))
            .and_then(zbus::blocking::connection::Builder::build)
            .expect("the fake notification server starts");
        Self {
            _bus: bus,
            server,
            record,
            address,
        }
    }

    fn notifier(&self) -> (Notifier, mpsc::Receiver<String>) {
        let (clicked, hears) = mpsc::channel();
        let clicked = Mutex::new(clicked);
        let notifier = Notifier::on_bus(&self.address, move |tag| {
            let _ = clicked.lock().expect("sender").send(tag);
        })
        .expect("connects to the fake server");
        (notifier, hears)
    }

    fn notifies(&self) -> Vec<Notify> {
        self.record.lock().expect("record").notifies.clone()
    }

    fn closed(&self) -> Vec<u32> {
        self.record.lock().expect("record").closed.clone()
    }

    fn invoke(&self, id: u32, action: &str) {
        self.server
            .emit_signal(None::<&str>, PATH, SERVICE, "ActionInvoked", &(id, action))
            .expect("signal");
    }
}

#[test]
fn a_notification_names_the_app_asks_for_a_click_action_and_is_replaced_by_its_tag() {
    let fake = Fake::start(&["actions", "body"]);
    let (notifier, _) = fake.notifier();

    notifier
        .show("Dotori", "reply", "Dotori", "first")
        .expect("shown");
    notifier
        .show("Dotori", "ask:7", "Ask", "may I")
        .expect("shown");
    notifier
        .show("Acorn", "reply", "Acorn", "second")
        .expect("shown");

    let notifies = fake.notifies();
    assert_eq!(notifies.len(), 3);
    assert_eq!(notifies[0].app_name, "Dotori");
    assert_eq!(notifies[0].summary, "Dotori");
    assert_eq!(notifies[0].actions, ["default", ""]);
    assert_eq!(notifies[0].urgency, Some(1));
    assert_eq!(notifies[0].desktop_entry.as_deref(), Some("dotori"));
    assert_eq!(notifies[0].replaces_id, 0);
    assert_eq!(notifies[1].replaces_id, 0);
    assert_eq!(notifies[2].replaces_id, 101);
    assert_eq!(notifies[2].body, "second");
    assert_eq!(notifies[2].app_name, "Acorn");
}

#[test]
fn a_body_is_escaped_only_when_the_server_reads_markup() {
    let body = "a & <b>bold</b> > c";
    let plain = Fake::start(&["actions", "body"]);
    let (notifier, _) = plain.notifier();
    notifier.show("Dotori", "t", "title", body).expect("shown");
    assert_eq!(plain.notifies()[0].body, body);
    drop(notifier);

    let markup = Fake::start(&["actions", "body", "body-markup"]);
    let (notifier, _) = markup.notifier();
    notifier.show("Dotori", "t", "title", body).expect("shown");
    assert_eq!(
        markup.notifies()[0].body,
        "a &amp; &lt;b&gt;bold&lt;/b&gt; &gt; c"
    );
}

#[test]
fn the_capabilities_are_asked_once_for_a_connection() {
    let fake = Fake::start(&["body-markup"]);
    let (notifier, _) = fake.notifier();

    notifier.show("Dotori", "a", "t", "b").expect("shown");
    notifier.show("Dotori", "b", "t", "b").expect("shown");

    assert_eq!(fake.record.lock().expect("record").capability_calls, 1);
}

#[test]
fn withdrawing_closes_the_notification_and_withdrawing_all_closes_every_one() {
    let fake = Fake::start(&["actions"]);
    let (notifier, _) = fake.notifier();
    notifier.show("Dotori", "a", "t", "b").expect("shown");
    notifier.show("Dotori", "b", "t", "b").expect("shown");
    notifier.show("Dotori", "c", "t", "b").expect("shown");

    notifier.withdraw("b").expect("withdrawn");
    assert_eq!(fake.closed(), [102]);
    notifier.withdraw("b").expect("nothing to take back");
    assert_eq!(fake.closed(), [102]);

    notifier.withdraw_all().expect("withdrawn");
    let mut closed = fake.closed();
    closed.sort_unstable();
    assert_eq!(closed, [101, 102, 103]);
}

#[test]
fn clicking_a_notification_tells_the_caller_its_tag() {
    let fake = Fake::start(&["actions"]);
    let (notifier, hears) = fake.notifier();
    notifier.show("Dotori", "ask:7", "t", "b").expect("shown");
    notifier.show("Dotori", "reply", "t", "b").expect("shown");

    fake.invoke(102, "default");
    assert_eq!(hears.recv_timeout(WAIT).as_deref(), Ok("reply"));

    fake.invoke(101, "other");
    fake.invoke(999, "default");
    fake.invoke(101, "default");
    assert_eq!(hears.recv_timeout(WAIT).as_deref(), Ok("ask:7"));
}
