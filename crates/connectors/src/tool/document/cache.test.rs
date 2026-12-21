use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use super::*;

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn path() -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let folder = std::env::temp_dir().join(format!("dotori-documents-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder.join("documents.sqlite3")
}

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[test]
fn a_page_kept_is_found_again_after_reopening() {
    let path = path();
    let cache = Cache::open(&path).expect("opened");
    assert_eq!(cache.pages("h"), None);
    cache.opened("h", "PDF", 3, 1);
    cache.keep("h", 2, "second");
    drop(cache);
    let cache = Cache::open(&path).expect("opened");
    assert_eq!(cache.pages("h"), Some(3));
    assert_eq!(cache.page("h", 2).as_deref(), Some("second"));
    assert_eq!(cache.page("h", 1), None);
}

#[test]
fn keeping_a_page_twice_counts_its_size_once() {
    let cache = Cache::open(&path()).expect("opened");
    cache.opened("h", "PDF", 1, 1);
    cache.keep("h", 1, "1234");
    cache.keep("h", 1, "1234");
    cache.tidy(1, 4);
    assert_eq!(cache.page("h", 1).as_deref(), Some("1234"));
    cache.tidy(1, 3);
    assert_eq!(cache.pages("h"), None);
    assert_eq!(cache.page("h", 1), None);
}

#[test]
fn documents_not_read_for_a_month_are_dropped() {
    let cache = Cache::open(&path()).expect("opened");
    cache.opened("old", "PDF", 1, 0);
    cache.keep("old", 1, "old");
    cache.opened("new", "PDF", 1, 20 * DAY_MS);
    cache.keep("new", 1, "new");
    cache.tidy(31 * DAY_MS, MOST);
    assert_eq!(cache.pages("old"), None);
    assert_eq!(cache.page("old", 1), None);
    assert_eq!(cache.page("new", 1).as_deref(), Some("new"));
}

#[test]
fn past_the_size_the_documents_read_longest_ago_go_first() {
    let cache = Cache::open(&path()).expect("opened");
    for (n, hash) in ["a", "b", "c"].iter().enumerate() {
        cache.opened(hash, "DOCX", 1, i64::try_from(n).expect("small") + 1);
        cache.keep(hash, 1, "12345");
    }
    cache.opened("a", "DOCX", 1, 10);
    cache.tidy(10, 10);
    assert_eq!(cache.pages("a"), Some(1));
    assert_eq!(cache.pages("b"), None);
    assert_eq!(cache.pages("c"), Some(1));
}

#[test]
fn every_older_format_moves_to_this_one() {
    let formats =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("formats/tool/document/cache");

    crate::versioned::frozen(&formats, SCHEMA, UPGRADES).expect("every format moves");
}
