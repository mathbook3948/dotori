use std::time::SystemTime;

use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::KeptInMemory;
use dotori_connectors::peer::hub::join;
use dotori_connectors::peer::lease::Keeper;
use dotori_connectors::peer::now;
use dotori_connectors::record::sqlite::SqliteStore;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::ThreadRef;
use dotori_core::message::Content;
use dotori_core::record::Record;
use dotori_core::record::RecordStore as _;
use dotori_core::sub_session::ResultFile;
use dotori_link::Code;
use dotori_link::Identity;
use dotori_link::wire::Hello;

use super::*;

struct Pc {
    relay: Arc<FileRelay>,
    linked: Linked,
    folder: PathBuf,
}

fn config(name: &str, listen: bool) -> HubConfig {
    HubConfig {
        identity: Identity::generate().expect("key"),
        device: name.to_owned(),
        name: name.to_owned(),
        address: None,
        listen: listen.then(|| "127.0.0.1:0".parse().expect("address")),
        keep: Arc::new(KeptInMemory::default()),
    }
}

async fn start(config: HubConfig) -> Pc {
    let folder = dotori_testing::place(&format!("files-{}", config.name));
    let work = folder.join("work");
    std::fs::create_dir_all(&work).expect("made");
    let relay = FileRelay::new(Places {
        work,
        record: folder.join("record"),
        device: config.device.clone(),
        name: config.name.clone(),
    });
    let (hub, mut heard) = Hub::start(config).await.expect("started");
    let own = hub.own().to_owned();
    let keeper = Keeper::start(Arc::clone(&hub), own.clone(), &[]);
    let linked = Linked { hub, keeper, own };
    relay.link(linked.clone());
    let hearing = Arc::clone(&relay);
    tokio::spawn(async move {
        while let Some(heard) = heard.recv().await {
            hearing.hear(&heard);
        }
    });
    Pc {
        relay,
        linked,
        folder,
    }
}

async fn pair(name: &str) -> (Pc, Pc) {
    let b_config = config(&format!("{name}-b"), true);
    let a_config = config(&format!("{name}-a"), false);
    let b = start(b_config.clone()).await;
    let code = Code {
        public_key: b_config.identity.public,
        secret: b_config.keep.open_invite(now() + 600).expect("invite"),
        addresses: Vec::new(),
    };
    let hello = Hello {
        device: a_config.device.clone(),
        name: a_config.name.clone(),
        address: None,
        window: false,
    };
    let address = b.linked.hub.listening().expect("listening").to_string();
    join(
        &a_config.identity,
        &hello,
        &code,
        std::slice::from_ref(&address),
        a_config.keep.as_ref(),
    )
    .await
    .expect("joined");
    let a = start(a_config).await;
    time::timeout(Duration::from_secs(30), async {
        while a.linked.hub.linked().is_empty() || b.linked.hub.linked().is_empty() {
            time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("linked in time");
    (a, b)
}

async fn say_with(pc: &Pc, path: &Path) {
    let content = Content::with_attachments(
        String::from("여기 있어요"),
        vec![dotori_connectors::attachment::describe(path).expect("a file")],
    )
    .expect("content");
    SqliteStore::new(pc.folder.join("record"), pc.relay.places.device.clone())
        .append(vec![Record {
            at: SystemTime::now(),
            entry: Entry::Acted {
                actions: vec![Action::Say {
                    thread: ThreadRef::new(0),
                    content,
                    privately: false,
                }],
                answered: 0,
                trace: None,
                more: false,
            },
            topic: None,
        }])
        .await
        .expect("kept");
}

fn many_bytes() -> Vec<u8> {
    (0..PIECE_MOST * 2 + 1234)
        .map(|n| u8::try_from(n % 251).expect("small"))
        .collect()
}

#[tokio::test]
async fn result_files_come_whole_and_the_ones_that_do_not_are_named() {
    let (a, b) = pair("results").await;
    let bytes = many_bytes();
    let mut partial = Partial::new(&b.relay.places.work, "job-1", "화면 1.png").expect("started");
    partial.write_all(&bytes).expect("written");
    partial.finish(None).expect("kept");
    let file = |name: &str, size: usize| ResultFile {
        name: name.to_owned(),
        size: size as u64,
    };
    let files = ResultFiles {
        kept: vec![file("gone.txt", 3), file("화면 1.png", bytes.len())],
        missed: Vec::new(),
    };

    let brought = a.relay.bring_results(&b.linked.own, "job-1", files).await;

    assert_eq!(brought.kept, [file("화면 1.png", bytes.len())]);
    assert_eq!(brought.missed.len(), 1);
    assert_eq!(brought.missed[0].name, "gone.txt");
    let kept = received::path(&a.relay.places.work, "job-1", "화면 1.png").expect("a place");
    assert_eq!(std::fs::read(kept).expect("read"), bytes);
}

#[tokio::test]
async fn a_window_gets_only_a_file_sent_in_the_conversation_and_keeps_it_when_the_pc_goes() {
    let (a, b) = pair("sent").await;
    let sent = b.folder.join("보고서.pdf");
    let other = b.folder.join("secret.txt");
    std::fs::write(&sent, b"%PDF").expect("written");
    std::fs::write(&other, b"key").expect("written");
    say_with(&b, &sent).await;
    let path = |file: &Path| file.to_string_lossy().into_owned();
    let hidden = b.folder.join("away.pdf");
    std::fs::rename(&sent, &hidden).expect("moved");
    assert_eq!(
        Arc::clone(&a.relay).seek(path(&sent), false).await,
        Sought::Gone
    );
    std::fs::rename(&hidden, &sent).expect("moved back");
    assert!(b.relay.sent_from_here(&path(&sent)).is_some());
    assert!(b.relay.sent_from_here(&path(&other)).is_none());
    let head = |wanted: String| {
        let (relay, pc) = (Arc::clone(&a.relay), b.linked.own.clone());
        async move {
            relay
                .ask_once(&pc, &Wanted::Sent(wanted), (0, 0), PROBE_WAIT)
                .await
        }
    };
    assert!(head(path(&sent)).await.is_ok());
    assert_eq!(head(path(&other)).await.err(), Some(NotGiven::Gone));

    let set = set_of(&b.linked.own, &path(&sent));
    let kept = a
        .relay
        .bring(
            &b.linked.own,
            &Wanted::Sent(path(&sent)),
            &set,
            "보고서.pdf",
            None,
        )
        .await
        .expect("brought")
        .expect("here");
    assert_eq!(std::fs::read(&kept).expect("read"), b"%PDF");

    std::fs::remove_file(&sent).expect("removed");
    assert_eq!(
        Arc::clone(&a.relay).seek(path(&sent), false).await,
        Sought::Here(path(&kept)),
        "the copy here still opens"
    );
}

#[tokio::test]
async fn a_file_shows_even_when_its_line_came_before_the_record_of_it() {
    let (a, b) = pair("early").await;
    let sent = b.folder.join("shot.pdf");
    std::fs::write(&sent, b"%PDF").expect("written");
    let path = sent.to_string_lossy().into_owned();
    let set = set_of(&b.linked.own, &path);
    let kept = received::path(&a.relay.places.work, &set, "shot.pdf").expect("a place");
    say_with(&b, &sent).await;
    let record = b.folder.join("record");
    let (away, unwritten) = (b.folder.join("away.pdf"), b.folder.join("unwritten"));
    std::fs::rename(&record, &unwritten).expect("moved");
    std::fs::rename(&sent, &away).expect("moved");

    let sought = tokio::spawn(Arc::clone(&a.relay).seek(path.clone(), false));
    time::sleep(Duration::from_millis(200)).await;
    std::fs::rename(&away, &sent).expect("moved back");
    std::fs::rename(&unwritten, &record).expect("moved back");
    let sought = sought.await.expect("sought");

    let here = [
        Sought::Here(path),
        Sought::Here(kept.to_string_lossy().into_owned()),
    ];
    assert!(here.contains(&sought), "{sought:?}");
}

#[tokio::test]
async fn a_large_file_waits_until_the_owner_asks_for_it() {
    let (a, b) = pair("large").await;
    let run = Wanted::Result {
        run: String::from("job-1"),
        name: String::from("a.bin"),
    };
    let mut partial = Partial::new(&b.relay.places.work, "job-1", "a.bin").expect("started");
    partial.write_all(&[0; 64]).expect("written");
    partial.finish(None).expect("kept");
    let bring = |most| a.relay.bring(&b.linked.own, &run, "job-1", "a.bin", most);
    assert_eq!(bring(Some(63)).await, Ok(None));
    assert!(bring(Some(64)).await.expect("brought").is_some());
}

#[test]
fn a_name_is_read_from_a_path_of_any_system() {
    assert_eq!(name_in("C:\\Users\\me\\화면.png"), "화면.png");
    assert_eq!(name_in("/home/me/a.txt"), "a.txt");
    assert_eq!(name_in("a.txt"), "a.txt");
}

#[tokio::test]
async fn a_phone_reads_a_sent_file_in_pieces_here_and_through_another_pc_and_nothing_else() {
    let (a, b) = pair("phone").await;
    let sent = b.folder.join("shot.png");
    let other = b.folder.join("secret.txt");
    std::fs::write(&sent, many_bytes()).expect("written");
    std::fs::write(&other, b"key").expect("written");
    say_with(&b, &sent).await;
    let path = sent.to_string_lossy().into_owned();

    for pc in [&b, &a] {
        let mut whole = Vec::new();
        loop {
            let at = whole.len() as u64;
            let piece = Arc::clone(&pc.relay)
                .read(path.clone(), at)
                .await
                .expect("a piece");
            assert_eq!(piece.size, many_bytes().len() as u64);
            whole.extend(piece.bytes);
            if whole.len() as u64 == piece.size {
                break;
            }
        }
        assert_eq!(whole, many_bytes());
    }
    assert_eq!(
        Arc::clone(&b.relay)
            .read(other.to_string_lossy().into_owned(), 0)
            .await,
        None,
        "a file on this PC nobody sent stays unread"
    );
}
