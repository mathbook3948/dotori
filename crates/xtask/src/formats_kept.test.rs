use super::*;

fn kept(path: &str, then: &str, now: Option<&str>) -> (String, String, Option<String>) {
    (path.to_owned(), then.to_owned(), now.map(str::to_owned))
}

#[test]
fn a_kept_schema_that_changed_or_went_is_named_and_one_left_alone_is_not() {
    let found = violations(&[
        kept(
            "crates/a/formats/a/1.sql",
            "CREATE TABLE a (x)",
            Some("CREATE TABLE a (x)"),
        ),
        kept(
            "crates/a/formats/a/2.sql",
            "CREATE TABLE a (x)",
            Some("CREATE TABLE a (y)"),
        ),
        kept("crates/b/formats/b/1.sql", "CREATE TABLE b (x)", None),
    ]);

    assert_eq!(
        found,
        [
            "crates/a/formats/a/2.sql changed; a shipped format keeps its schema, so add a new format with a step",
            "crates/b/formats/b/1.sql was removed; a format files on disk are in keeps its schema",
        ]
    );
}
