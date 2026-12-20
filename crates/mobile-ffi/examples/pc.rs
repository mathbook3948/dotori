//! A PC for the phone app's tests to join: it listens on this machine, prints one JSON line
//! with an invite code for it, and answers every message a window sends with the same words
//! after `re: `. It runs until its input closes.

use std::sync::Arc;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::MAIN;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::Keep;
use dotori_connectors::peer::hub::KeptInMemory;
use dotori_core::BoxFuture;
use dotori_core::channel::Channel;
use dotori_core::channel::Inbox;
use dotori_core::channel::InboxClosedError;
use dotori_core::clock::now_ms;
use dotori_core::message::Content;
use dotori_core::message::Incoming;
use dotori_core::message::Place;
use dotori_link::Code;
use dotori_link::Identity;
use dotori_secret::Secret;
use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;

struct Collect(mpsc::UnboundedSender<Incoming>);

impl Inbox for Collect {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        let _ = self.0.send(incoming);
        Box::pin(async { Ok(()) })
    }
}

#[tokio::main]
async fn main() -> Result<(), String> {
    dotori_connectors::attachment::attachments_in(
        std::env::temp_dir()
            .join(format!("dotori-test-pc-{}", std::process::id()))
            .join("attachments"),
    );
    let (channel, _) =
        AppChannel::bind(Secret::new(String::from("unused"))).map_err(|error| error.to_string())?;
    let keep = Arc::new(KeptInMemory::default());
    let identity = Identity::generate()?;
    let (hub, _heard) = Hub::start(HubConfig {
        identity: identity.clone(),
        device: String::from("test-pc"),
        name: String::from("Test PC"),
        address: None,
        listen: Some("127.0.0.1:0".parse().map_err(|_| "an address")?),
        keep: Arc::clone(&keep) as Arc<dyn Keep>,
    })
    .await?;
    let windows = hub.windows().ok_or("windows were taken")?;
    channel.serve_windows(windows);
    let channel = Arc::new(channel);
    let (tx, mut inbox) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    tokio::spawn(async move {
        let _ = running.run(Arc::new(Collect(tx))).await;
    });
    let until = u64::try_from(now_ms() / 1000).map_err(|_| "a clock before 1970")? + 600;
    let address = hub.listening().ok_or("not listening")?.to_string();
    let code = Code {
        public_key: identity.public,
        secret: keep.open_invite(until)?,
        addresses: vec![address],
    };
    println!("{}", json!({ "code": code.write().expose() }));
    let answering = tokio::spawn(async move {
        while let Some(incoming) = inbox.recv().await {
            let reply = format!("re: {}", incoming.content.as_str());
            if let Ok(reply) = Content::parse(&reply) {
                let _ = channel.deliver(Place::new(MAIN), reply).await;
            }
        }
    });
    let mut rest = Vec::new();
    let _ = tokio::io::stdin().read_to_end(&mut rest).await;
    answering.abort();
    Ok(())
}
