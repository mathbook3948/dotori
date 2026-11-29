use super::*;

fn folder(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("dotori-{name}-{}", std::process::id()))
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

#[test]
fn a_download_of_another_size_or_digest_is_refused() {
    let source = &KOREAN.tokenizer;
    let refused = checked(source, source.size, &[0; 32]).expect_err("damaged");
    assert!(refused.contains("damaged"), "{refused}");
    let digest: Vec<u8> = (0..32)
        .map(|at| u8::from_str_radix(&source.digest[at * 2..at * 2 + 2], 16).expect("hex"))
        .collect();
    assert!(checked(source, source.size, &digest).is_ok());
    assert!(checked(source, source.size - 1, &digest).is_err());
}

#[test]
fn only_drafts_left_long_ago_by_another_download_of_the_file_are_dropped() {
    let folder = folder("drafts");
    std::fs::create_dir_all(&folder).expect("made");
    let long_ago = std::time::SystemTime::now() - WAIT - Duration::from_secs(60);
    for (name, old) in [
        ("tokenizer.part.1", true),
        ("tokenizer.part.2", false),
        ("model.part.3", true),
    ] {
        let file = std::fs::File::create(folder.join(name)).expect("made");
        if old {
            file.set_modified(long_ago).expect("aged");
        }
    }
    drop_abandoned_drafts(&folder.join("tokenizer.json"));
    let mut left: Vec<String> = std::fs::read_dir(&folder)
        .expect("listed")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    left.sort();
    assert_eq!(left, ["model.part.3", "tokenizer.part.2"]);
    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn a_model_not_downloaded_yet_makes_no_vector() {
    let local = Local::new(LocalModel::Korean, &folder("no-model"));
    let refused = local
        .embed(&[String::from("치과 예약")], Use::Query)
        .await
        .expect_err("no model");
    assert!(
        refused.detail.contains("not downloaded"),
        "{}",
        refused.detail
    );
    assert!(!refused.by_text);
}

#[test]
fn each_language_has_its_own_model() {
    assert_ne!(
        Local::new(LocalModel::Korean, Path::new("m")).name(),
        Local::new(LocalModel::English, Path::new("m")).name()
    );
}

#[tokio::test]
#[ignore = "downloads both embedding models, about 76 MB, from Hugging Face"]
async fn each_question_finds_the_record_that_answers_it() {
    let models = std::env::temp_dir().join("dotori-models-test");
    let cases = [
        (
            LocalModel::Korean,
            [
                (
                    "민수형 요즘 어디서 일해?",
                    "민수형 이번에 강남에 있는 회사로 이직했대",
                ),
                (
                    "다음 주 회의 언제였지",
                    "팀 회의는 다음 주 화요일 오후 3시로 잡혔어",
                ),
                (
                    "엄마 생일 선물 뭐 사기로 했더라",
                    "엄마 생일에는 스카프를 사 드리기로 했어",
                ),
                ("치과 예약 시간", "치과는 목요일 오전 10시 반으로 예약했어"),
            ],
        ),
        (
            LocalModel::English,
            [
                (
                    "where does Minsu work now",
                    "Minsu just moved to a company in Gangnam.",
                ),
                (
                    "when is the team meeting",
                    "The team meeting is next Tuesday at 3pm.",
                ),
                (
                    "what gift for mom's birthday",
                    "We decided to get mom a scarf for her birthday.",
                ),
                (
                    "dentist appointment time",
                    "The dentist appointment is Thursday at 10:30.",
                ),
            ],
        ),
    ];
    for (model, pairs) in cases {
        let local = Local::new(model, &models);
        local.prepare().await.expect("downloaded");
        let questions: Vec<String> = pairs.iter().map(|(asked, _)| (*asked).to_owned()).collect();
        let records: Vec<String> = pairs.iter().map(|(_, said)| (*said).to_owned()).collect();
        let asked = local
            .embed(&questions, Use::Query)
            .await
            .expect("questions");
        let said = local.embed(&records, Use::Record).await.expect("records");
        for (at, question) in asked.iter().enumerate() {
            assert_eq!(question.len(), 384);
            assert!((dot(question, question) - 1.0).abs() < 1e-4);
            let nearest = said
                .iter()
                .enumerate()
                .max_by(|a, b| dot(question, a.1).total_cmp(&dot(question, b.1)))
                .map(|(found, _)| found);
            assert_eq!(nearest, Some(at), "{model:?}: {}", questions[at]);
        }
    }
}

fn output(width: usize, rows: &[&[f32]]) -> Tensor {
    let values: Vec<f32> = rows.iter().flat_map(|row| row.iter().copied()).collect();
    Tensor::from_shape(&[1, rows.len(), width], &values).expect("a tensor")
}

#[test]
fn a_text_the_model_gives_no_usable_vector_for_is_refused_by_that_text() {
    let zero = pool(&output(2, &[&[0.0, 0.0]]), Pooling::First).expect_err("zero");
    assert!(zero.by_text);
    let nan = pool(&output(2, &[&[f32::NAN, 1.0]]), Pooling::Mean).expect_err("nan");
    assert!(nan.by_text);
    let flat = Tensor::from_shape(&[2, 2], &[1.0_f32; 4]).expect("a tensor");
    assert!(pool(&flat, Pooling::First).expect_err("shape").by_text);
}

#[test]
fn pooling_takes_the_first_token_or_the_mean_of_all() {
    let hidden = output(2, &[&[0.0, 3.0], &[4.0, 3.0]]);
    let first = pool(&hidden, Pooling::First).expect("first");
    assert_eq!(first, [0.0, 1.0]);
    let mean = pool(&hidden, Pooling::Mean).expect("mean");
    assert!(
        (mean[0] - 0.5547).abs() < 1e-3 && (mean[1] - 0.8321).abs() < 1e-3,
        "{mean:?}"
    );
}

#[tokio::test]
async fn a_damaged_model_file_is_removed_so_the_next_prepare_downloads_it_again() {
    let models = folder("damaged");
    let local = Local::new(LocalModel::Korean, &models);
    for source in [&KOREAN.weights, &KOREAN.tokenizer] {
        let path = local.folder.join(source.path);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
        std::fs::File::create(&path)
            .and_then(|file| file.set_len(source.size))
            .expect("made");
    }
    assert!(local.ready());
    let refused = local
        .embed(&[String::from("치과 예약")], Use::Query)
        .await
        .expect_err("damaged");
    assert!(refused.detail.contains("damaged"), "{}", refused.detail);
    assert!(!local.ready());
    let _ = std::fs::remove_dir_all(&models);
}

#[test]
fn background_embedding_waits_while_a_query_is_asked() {
    let held = Arc::new(Mutex::new(Held::default()));
    let queries = Arc::new(AtomicUsize::new(1));
    let (done, finished) = std::sync::mpsc::channel();
    let worker = {
        let (held, queries) = (Arc::clone(&held), Arc::clone(&queries));
        std::thread::spawn(move || {
            let texts = [String::from("기록")];
            let made = run(&held, &queries, false, &KOREAN, &folder("waits"), &texts);
            done.send(made.is_err()).expect("sent");
        })
    };
    assert!(finished.recv_timeout(Duration::from_millis(300)).is_err());
    queries.store(0, Ordering::SeqCst);
    assert_eq!(finished.recv_timeout(Duration::from_secs(5)), Ok(true));
    worker.join().expect("joined");
}
