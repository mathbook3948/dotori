use std::path::PathBuf;

use dotori_memory::MemoryConfig;

use super::*;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("dotori-vectors-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("folder");
    folder
}

fn memory(name: &str) -> Arc<Memory> {
    let folder = folder(name);
    Memory::new(MemoryConfig {
        record: folder.join("record"),
        graph: folder.join("graph.rhizodb"),
        dictionaries: folder.join("dictionaries"),
        embedding: None,
        jobs: None,
        read_only: false,
    })
}

fn sent(record: &str, numbers: &[f32]) -> Sent {
    Sent::of(SharedVector {
        record: record.to_owned(),
        model: String::from("m"),
        vector: numbers.to_vec(),
    })
}

#[test]
fn a_vector_travels_as_the_bytes_of_its_numbers() {
    let one = sent("r1", &[1.0, 2.0]);

    assert_eq!(one.vector, base64url(&[0, 0, 0x80, 0x3f, 0, 0, 0, 0x40]));
    assert_eq!(one.shared().expect("read").vector, [1.0, 2.0]);
}

#[test]
fn kept_vectors_move_the_mark_and_a_vector_that_does_not_read_keeps_it_where_it_was() {
    let other = memory("other");
    assert_eq!(mark(&other, "maker-key"), (0, String::new()));
    let bad = Sent {
        vector: String::from("!!"),
        ..sent("r1", &[1.0])
    };

    assert!(keep(&other, "maker-key", &[bad], "first", 9).is_err());
    assert_eq!(mark(&other, "maker-key").0, 0);
    keep(&other, "maker-key", &[sent("r1", &[1.0, 0.0])], "first", 2).expect("kept");
    assert_eq!(mark(&other, "maker-key"), (2, String::from("first")));
}

#[test]
fn a_graph_without_vectors_has_nothing_to_give_but_its_name() {
    let empty = memory("empty");

    let (sent, upto, name) = made_after(&empty, "", 0).expect("read");

    assert!(sent.is_empty());
    assert_eq!(upto, 0);
    assert!(!name.is_empty());
    assert_eq!(made_after(&empty, &name, 7).expect("read").1, 7);
}

#[test]
fn jobs_are_written_whole() {
    let jobs = folder("jobs").join("jobs.json");
    write_job(&jobs, "vectors", false);
    write_job(&jobs, "browser", true);
    let written: Value =
        serde_json::from_str(&std::fs::read_to_string(&jobs).expect("read")).expect("json");
    assert_eq!(written, json!({ "browser": true, "vectors": false }));
    assert!(!jobs.with_extension("json.new").exists());
}
