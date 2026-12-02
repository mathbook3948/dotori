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
            &[(String::from("r1"), vec![1.0, 0.0])],
            last.expect("a last"),
        )
        .expect("stored");
    let longer = graph.store_vectors("a", &[(String::from("r1"), vec![1.0, 0.0, 0.0])], 1);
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
    let late = graph.store_vectors("a", &[(String::from("r1"), vec![1.0, 0.0])], 1);
    assert!(
        late.expect_err("the model changed")
            .contains("another model")
    );
    assert_eq!(graph.meta().expect("meta").vector_done, 0);
    graph
        .store_vectors("b", &[(String::from("r1"), vec![1.0, 0.0, 0.0])], 1)
        .expect("a new length for a new model");
    assert_eq!(
        graph
            .nearest_in("record_vectors", "b", &[1.0, 0.0, 0.0], 5)
            .expect("nearest"),
        ["r1"]
    );
}
