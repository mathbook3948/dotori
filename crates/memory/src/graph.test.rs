use super::*;

fn raw(id: &str, kind: &str, text: Option<&str>) -> RawRecord {
    RawRecord {
        id: id.to_owned(),
        at_ms: 1,
        kind: kind.to_owned(),
        sender_name: Some(String::from("민지")),
        text: text.map(str::to_owned),
        ..RawRecord::default()
    }
}

#[test]
fn records_go_in_once_and_the_cursor_of_each_year_moves() {
    let graph = Graph::in_memory();
    let analyzer = Analyzer::Plain;
    graph.use_analyzer(&analyzer).expect("analyzer");

    graph
        .add_records(
            "2023",
            2,
            &[
                raw("r1", "heard", Some("회의")),
                raw("r2", "summarized", None),
            ],
            &analyzer,
        )
        .expect("added");
    graph
        .add_records(
            "2024",
            5,
            &[raw("r1", "heard", Some("다른 회의"))],
            &analyzer,
        )
        .expect("added again");

    let meta = graph.meta().expect("meta");
    assert_eq!(meta.arrived, ["2023:2", "2024:5"]);
    assert_eq!(cursor(&meta.arrived, "2024"), 5);
    assert_eq!(cursor(&meta.arrived, "2025"), 0);
    assert_eq!(
        graph
            .by_words("record_words", "\"회의\"", 10)
            .expect("found"),
        ["r1"]
    );
    let hits = graph.hits(&[String::from("r1")]).expect("hits");
    assert_eq!(hits[0].text.as_deref(), Some("회의"));
}

#[test]
fn a_keyword_query_reads_every_term_as_it_is() {
    let terms = [String::from("a\"b"), String::from("or"), String::from("c*")];

    assert_eq!(any_of(&terms), "\"a b\" \"or\" \"c*\"");
}

#[test]
fn a_keyword_query_is_never_query_syntax() {
    let graph = Graph::in_memory();
    let analyzer = Analyzer::Plain;
    graph.use_analyzer(&analyzer).expect("analyzer");
    graph
        .add_records(
            "2023",
            2,
            &[
                raw("r1", "heard", Some("graphs everywhere")),
                raw("r2", "heard", Some("graph or")),
            ],
            &analyzer,
        )
        .expect("added");

    let found = graph
        .by_words("record_words", &any_of(&[String::from("graph*")]), 10)
        .expect("searched");

    assert_eq!(found, ["r2"]);
}

#[test]
fn vectors_are_kept_only_for_the_current_model_and_length() {
    let graph = Graph::in_memory();
    let analyzer = Analyzer::Plain;
    graph.use_analyzer(&analyzer).expect("analyzer");
    graph
        .add_records("2023", 1, &[raw("r1", "heard", Some("회의"))], &analyzer)
        .expect("added");
    graph.use_model("a").expect("model");

    let (texts, last) = graph.waiting_for_vectors("a", 10).expect("waiting");
    assert_eq!(texts, [(String::from("r1"), String::from("민지: 회의"))]);
    graph
        .store_vectors(
            "a",
            &[(String::from("r1"), vec![vec![1.0, 0.0]])],
            last.expect("a last"),
        )
        .expect("stored");
    let longer = graph.store_vectors("a", &[(String::from("r1"), vec![vec![1.0, 0.0, 0.0]])], 1);
    assert!(longer.expect_err("another length").contains("length"));
    assert_eq!(
        graph
            .nearest_in("record_vectors", "a", &[0.9, 0.1], 5)
            .expect("nearest"),
        ["r1"]
    );
    assert!(
        graph
            .nearest_in("record_vectors", "a", &[1.0, 0.0, 0.0], 5)
            .is_err()
    );
    assert!(
        graph
            .waiting_for_vectors("a", 10)
            .expect("waiting")
            .0
            .is_empty()
    );

    graph.use_model("b").expect("another model");
    assert!(!graph.any_vector("a").expect("checked"));
    let late = graph.store_vectors("a", &[(String::from("r1"), vec![vec![1.0, 0.0]])], 1);
    assert!(
        late.expect_err("the model changed")
            .contains("another model")
    );
    assert_eq!(graph.meta().expect("meta").vector_done, 0);
    graph
        .store_vectors("b", &[(String::from("r1"), vec![vec![1.0, 0.0, 0.0]])], 1)
        .expect("a new length for a new model");
    assert_eq!(
        graph
            .nearest_in("record_vectors", "b", &[1.0, 0.0, 0.0], 5)
            .expect("nearest"),
        ["r1"]
    );
}

fn pieced(records: &[(&str, &str)]) -> Graph {
    let graph = Graph::in_memory();
    let analyzer = Analyzer::Plain;
    graph.use_analyzer(&analyzer).expect("analyzer");
    let raws: Vec<RawRecord> = records
        .iter()
        .map(|(id, text)| raw(id, "heard", Some(text)))
        .collect();
    graph
        .add_records("2023", 1, &raws, &analyzer)
        .expect("added");
    graph.use_model("a").expect("model");
    graph
}

fn chunks(graph: &Graph) -> Vec<(String, i64)> {
    let found = graph
        .execute(
            "MATCH (c:Chunk) RETURN c.record, c.n ORDER BY c.record, c.n",
            &Parameters::new(),
        )
        .expect("chunks");
    found
        .rows()
        .iter()
        .map(|row| (text(&row[0]).expect("record"), int(&row[1]).expect("n")))
        .collect()
}

#[test]
fn a_record_is_found_by_whichever_of_its_pieces_is_nearest_and_counts_once() {
    let graph = pieced(&[("long", "긴 기록"), ("short", "짧은 기록")]);
    graph
        .store_vectors(
            "a",
            &[
                (
                    String::from("long"),
                    vec![
                        vec![1.0, 0.0, 0.0],
                        vec![0.0, 1.0, 0.0],
                        vec![0.0, 0.9, 0.1],
                    ],
                ),
                (String::from("short"), vec![vec![0.6, 0.8, 0.0]]),
            ],
            1,
        )
        .expect("stored");

    assert_eq!(
        chunks(&graph),
        [(String::from("long"), 1), (String::from("long"), 2)]
    );
    assert_eq!(
        graph
            .nearest_records("a", &[0.0, 1.0, 0.0], 5)
            .expect("nearest"),
        ["long", "short"]
    );
    assert_eq!(
        graph
            .nearest_records("a", &[1.0, 0.0, 0.0], 5)
            .expect("nearest"),
        ["long", "short"]
    );
    assert_eq!(
        graph
            .nearest_records("a", &[0.0, 1.0, 0.0], 1)
            .expect("nearest"),
        ["long"]
    );
    assert!(
        graph
            .nearest_records("b", &[0.0, 1.0, 0.0], 5)
            .expect("nearest")
            .is_empty()
    );
}

#[test]
fn new_vectors_of_a_record_replace_all_its_pieces() {
    let graph = pieced(&[("r1", "기록")]);
    let store = |pieces: usize| {
        graph
            .store_vectors(
                "a",
                &[(String::from("r1"), vec![vec![1.0, 0.0]; pieces])],
                1,
            )
            .expect("stored");
    };

    store(3);
    store(2);

    assert_eq!(chunks(&graph), [(String::from("r1"), 1)]);
}

#[test]
fn erasing_a_record_or_changing_the_model_drops_its_pieces() {
    let graph = pieced(&[("r1", "하나"), ("r2", "둘")]);
    graph
        .store_vectors(
            "a",
            &[
                (String::from("r1"), vec![vec![1.0, 0.0]; 2]),
                (String::from("r2"), vec![vec![0.0, 1.0]; 2]),
            ],
            1,
        )
        .expect("stored");

    let mut tx = graph.begin_write().expect("write");
    erase_records(&mut tx, &[String::from("r1")]).expect("erased");
    tx.commit().expect("committed");
    assert_eq!(chunks(&graph), [(String::from("r2"), 1)]);

    graph.use_model("b").expect("another model");
    assert!(chunks(&graph).is_empty());
    assert_eq!(graph.meta().expect("meta").chunking, CHUNKING);
}

#[test]
fn records_vectored_before_pieces_wait_again_only_when_they_may_be_long() {
    let long = "가".repeat(chunks::ALWAYS_ONE);
    let graph = pieced(&[("short", "짧은 기록"), ("long", &long)]);
    graph
        .store_vectors(
            "a",
            &[
                (String::from("short"), vec![vec![1.0, 0.0]]),
                (String::from("long"), vec![vec![0.0, 1.0]]),
            ],
            1,
        )
        .expect("stored");
    graph
        .execute("MATCH (m:Meta) SET m.chunking = 0", &Parameters::new())
        .expect("an older graph");

    graph.use_chunking().expect("cut");

    let (waiting, _) = graph.waiting_for_vectors("a", 10).expect("waiting");
    assert_eq!(waiting, [(String::from("long"), format!("민지: {long}"))]);
    assert_eq!(graph.meta().expect("meta").chunking, CHUNKING);
    graph
        .store_vectors("a", &[(String::from("long"), vec![vec![0.0, 1.0]; 2])], 2)
        .expect("stored again");
    graph.use_chunking().expect("nothing to cut");
    assert!(
        graph
            .waiting_for_vectors("a", 10)
            .expect("waiting")
            .0
            .is_empty()
    );
}

#[test]
fn a_graph_made_before_pieces_is_still_searched_by_meaning() {
    let graph = pieced(&[("r1", "기록")]);
    graph
        .store_vectors("a", &[(String::from("r1"), vec![vec![1.0, 0.0]])], 1)
        .expect("stored");
    graph
        .db
        .drop_index("chunk_vectors")
        .expect("an older graph");

    assert_eq!(
        graph.nearest_records("a", &[1.0, 0.0], 5).expect("nearest"),
        ["r1"]
    );
}

#[test]
fn zz_measure_graph_creation() {
    let mut lines = Vec::new();
    for threads in [1usize, 8] {
        let runs: Vec<_> = (0..threads)
            .map(|t| {
                std::thread::spawn(move || {
                    let mut out = Vec::new();
                    for round in 0..3 {
                        let folder = std::env::temp_dir().join(format!(
                            "dotori-zz-{}-{threads}-{t}-{round}",
                            std::process::id()
                        ));
                        let _ = std::fs::remove_dir_all(&folder);
                        std::fs::create_dir_all(&folder).expect("made");
                        let path = folder.join("g.rhizodb");
                        let at = std::time::Instant::now();
                        let db = OpenOptions::new()
                            .multi_process(true)
                            .open(&path)
                            .expect("opened");
                        let open = at.elapsed();
                        let graph = Graph { db };
                        let at = std::time::Instant::now();
                        graph.settle().expect("settled");
                        let settle = at.elapsed();
                        let mut commits = Vec::new();
                        for n in 0..5 {
                            let at = std::time::Instant::now();
                            graph
                                .execute(
                                    "INSERT (:Record {id: $id})",
                                    &Parameters::from([("id", Value::from(n))]),
                                )
                                .expect("inserted");
                            commits.push(at.elapsed().as_millis());
                        }
                        out.push(format!(
                            "threads {threads} t{t} r{round}: open {open:?}, settle {settle:?}, commits ms {commits:?}"
                        ));
                        drop(graph);
                        let _ = std::fs::remove_dir_all(&folder);
                    }
                    out
                })
            })
            .collect();
        for run in runs {
            lines.extend(run.join().expect("joined"));
        }
    }
    panic!("MEASURE\n{}", lines.join("\n"));
}
