use std::path::Path;

use super::*;
use crate::record::samples::every_entry;
use crate::record::samples::record;

const WRITTEN: &str = "formats/record/lines.jsonl";

fn kept() -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(WRITTEN))
        .expect("every line dotori ever wrote")
}

#[test]
fn every_line_dotori_ever_wrote_still_reads() {
    for line in kept().lines() {
        let read = serde_json::from_str::<Line>(line)
            .map_err(|error| error.to_string())
            .and_then(Line::into_record);
        assert!(read.is_ok(), "{line}: {read:?}");
    }
}

#[test]
fn every_line_this_dotori_writes_is_one_dotori_wrote_before() {
    let kept = kept();
    let new: Vec<String> = every_entry()
        .into_iter()
        .map(|entry| serde_json::to_string(&Line::of(&record(entry))).expect("written"))
        .filter(|line| !kept.lines().any(|kept| kept == line))
        .collect();

    assert!(
        new.is_empty(),
        "a record line goes out in a new shape. Other PCs may run an older dotori, which loads \
         only the lines it reads: before 0.1.8 one line it cannot read stops it loading the whole \
         record, and from 0.1.8 it leaves that line unread. Keep the new shape readable by the \
         older ones, such as a new optional field beside a value they know, then add these lines \
         to {WRITTEN} and keep the old ones:\n{}",
        new.join("\n")
    );
}
