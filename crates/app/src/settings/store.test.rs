use super::*;

#[test]
fn every_older_format_moves_to_this_one() {
    let formats = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("formats/settings/store");

    dotori_connectors::versioned::frozen(&formats, SCHEMA, &[]).expect("every format moves");
}
