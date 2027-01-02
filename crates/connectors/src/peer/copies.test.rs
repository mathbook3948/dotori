use std::time::Duration;
use std::time::SystemTime;

use dotori_core::conversation::Entry;
use dotori_core::llm::Failure;
use dotori_link::Code;
use dotori_link::Identity;
use dotori_link::hex;
use dotori_link::wire::Hello;
use tokio::sync::mpsc;
use tokio::time;

use super::*;
use crate::peer::hub::HubConfig;
use crate::peer::hub::KeptInMemory;
use crate::peer::hub::join;
use crate::peer::now;

struct Pc {
    config: HubConfig,
    store: SqliteStore,
}

fn pc(name: &str, listen: bool) -> Pc {
    let folder = dotori_testing::folder(&format!("copies-{name}"));
    let config = HubConfig {
        identity: Identity::generate().expect("key"),
        device: name.to_owned(),
        name: name.to_owned(),
        address: None,
        listen: listen.then(|| "127.0.0.1:0".parse().expect("address")),
        keep: Arc::new(KeptInMemory::default()),
    };
    let store = SqliteStore::new(folder.join("record"), name);
    Pc { config, store }
}

fn failed(detail: &str) -> Record {
    Record {
        at: SystemTime::now(),
        entry: Entry::ModelFailed {
            failure: Failure::Other,
            detail: detail.to_owned(),
        },
        topic: None,
    }
}

fn hear_all(copies: Arc<Copies>, mut heard: mpsc::UnboundedReceiver<Heard>) {
    tokio::spawn(async move {
        while let Some(heard) = heard.recv().await {
            copies.hear(&heard).await;
        }
    });
}

async fn details(store: &SqliteStore) -> Vec<String> {
    store
        .load()
        .await
        .expect("loaded")
        .into_iter()
        .map(|record| match record.entry {
            Entry::ModelFailed { detail, .. } => detail,
            other => format!("{other:?}"),
        })
        .collect()
}

async fn until_holds(store: &SqliteStore, expected: &[&str]) {
    for _ in 0..200 {
        let held = details(store).await;
        let kept: Vec<String> = held
            .into_iter()
            .filter(|detail| !detail.starts_with("early "))
            .collect();
        if kept == expected {
            return;
        }
        time::sleep(Duration::from_millis(50)).await;
    }
    panic!("holds {:?}, not {expected:?}", details(store).await);
}

#[tokio::test]
async fn linked_pcs_catch_up_and_then_copy_each_new_record() {
    let a = pc("a", true);
    let b = pc("b", false);
    let many: Vec<Record> = (0..1200).map(|n| failed(&format!("early {n}"))).collect();
    a.store.append(many).await.expect("many");
    a.store.append(vec![failed("a1")]).await.expect("a1");
    time::sleep(Duration::from_millis(5)).await;
    b.store.append(vec![failed("b1")]).await.expect("b1");
    let (a_hub, a_heard) = Hub::start(a.config.clone()).await.expect("a started");
    let a_copies = Copies::start(Arc::clone(&a_hub), a.store.clone());
    hear_all(Arc::clone(&a_copies), a_heard);
    let secret = a.config.keep.open_invite(now() + 600).expect("invite");
    let code = Code {
        public_key: a.config.identity.public,
        secret,
        addresses: Vec::new(),
    };
    let hello = Hello {
        device: String::from("b"),
        name: String::from("b"),
        address: None,
        window: false,
        generation: None,
    };
    let address = a_hub.listening().expect("listening").to_string();
    join(
        &b.config.identity,
        &hello,
        &code,
        std::slice::from_ref(&address),
        b.config.keep.as_ref(),
    )
    .await
    .expect("joined");
    let (b_hub, b_heard) = Hub::start(b.config.clone()).await.expect("b started");
    let b_copies = Copies::start(Arc::clone(&b_hub), b.store.clone());
    let mut arrivals = b_copies.arrivals();
    hear_all(Arc::clone(&b_copies), b_heard);

    until_holds(&a.store, &["a1", "b1"]).await;
    until_holds(&b.store, &["a1", "b1"]).await;

    let announced = Announced {
        store: a.store.clone(),
        copies: Arc::clone(&a_copies),
    };
    announced.append(vec![failed("a2")]).await.expect("a2");
    until_holds(&b.store, &["a1", "b1", "a2"]).await;
    assert_eq!(details(&b.store).await.len(), 1203, "every batch arrives");
    let mut arrived = Vec::new();
    while arrived.last().is_none_or(|last| last != "a2") {
        let record = time::timeout(Duration::from_secs(10), arrivals.recv())
            .await
            .expect("in time")
            .expect("alive");
        if let Entry::ModelFailed { detail, .. } = record.entry {
            arrived.push(detail);
        }
    }
    assert!(!arrived.contains(&String::from("b1")), "its own is no news");
    let a_marks = a.store.marks().await.expect("marks");
    assert_eq!(b.store.marks().await.expect("marks"), a_marks);

    let a_key = hex(&a.config.identity.public);
    assert!(b_copies.holds_all_of(&a_key).await);
    assert!(!b_copies.holds_all_of("a PC that said nothing").await);
    b_copies.holds(
        &a_key,
        BTreeMap::from([(String::from("a"), String::from("zzz"))]),
        false,
    );
    assert!(!b_copies.holds_all_of(&a_key).await, "a has more");
    b_copies.holds(&a_key, a_marks.clone(), false);

    let pcs = a_hub.linked();
    assert_eq!(pcs.len(), 1);
    let (b_key, _) = &pcs[0];
    a_copies.ask(b_key, || {
        a_copies.holds(b_key, a_marks.clone(), false);
        true
    });
    announced.append(vec![failed("a3")]).await.expect("a3");
    until_holds(&b.store, &["a1", "b1", "a2", "a3"]).await;
    time::timeout(Duration::from_secs(10), a_copies.stored_by(&pcs))
        .await
        .expect("b said that it holds everything");
    a.store.append(vec![failed("unsent")]).await.expect("a4");
    let unsent = time::timeout(Duration::from_millis(300), a_copies.stored_by(&pcs)).await;
    assert!(unsent.is_err(), "b does not hold the newest record");
}

#[tokio::test]
async fn what_one_pc_forgets_the_other_forgets_too_and_never_takes_back() {
    let a = pc("forget-a", true);
    let b = pc("forget-b", false);
    a.store
        .append(vec![failed("secret"), failed("kept")])
        .await
        .expect("appended");
    let (a_hub, a_heard) = Hub::start(a.config.clone()).await.expect("a started");
    let a_copies = Copies::start(Arc::clone(&a_hub), a.store.clone());
    hear_all(Arc::clone(&a_copies), a_heard);
    let secret = a.config.keep.open_invite(now() + 600).expect("invite");
    let code = Code {
        public_key: a.config.identity.public,
        secret,
        addresses: Vec::new(),
    };
    let hello = Hello {
        device: String::from("forget-b"),
        name: String::from("forget-b"),
        address: None,
        window: false,
        generation: None,
    };
    let address = a_hub.listening().expect("listening").to_string();
    join(
        &b.config.identity,
        &hello,
        &code,
        std::slice::from_ref(&address),
        b.config.keep.as_ref(),
    )
    .await
    .expect("joined");
    let (b_hub, b_heard) = Hub::start(b.config.clone()).await.expect("b started");
    let b_copies = Copies::start(Arc::clone(&b_hub), b.store.clone());
    hear_all(Arc::clone(&b_copies), b_heard);
    until_holds(&b.store, &["secret", "kept"]).await;
    let told = {
        let b_copies = Arc::clone(&b_copies);
        tokio::spawn(async move { b_copies.forgotten_elsewhere().await })
    };

    let id = a
        .store
        .after("forget-a", "", 10, 1 << 20)
        .await
        .expect("listed")[0]
        .id
        .clone();
    let forgotten = a
        .store
        .forget(vec![id], Vec::new())
        .await
        .expect("forgot")
        .list;
    a_copies.forget(&forgotten);

    until_holds(&b.store, &["kept"]).await;
    time::timeout(Duration::from_secs(5), told)
        .await
        .expect("b says it forgot in time")
        .expect("joined");
    assert_eq!(b.store.forgotten().await.expect("listed"), forgotten);
    a_copies.made();
    time::sleep(Duration::from_millis(300)).await;
    until_holds(&b.store, &["kept"]).await;
}
