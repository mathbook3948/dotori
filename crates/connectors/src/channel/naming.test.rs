use super::*;

#[test]
fn a_kept_name_is_given_back_only_while_fresh() {
    let mut fresh = Kept::new(Duration::from_secs(60));
    fresh.put("C1", String::from("#general"));
    assert_eq!(fresh.get(&"C1"), Some(String::from("#general")));
    assert_eq!(fresh.get(&"C2"), None);

    let mut stale = Kept::new(Duration::ZERO);
    stale.put("C1", String::from("#general"));
    assert_eq!(stale.get(&"C1"), None);
}

#[test]
fn a_full_store_makes_room_for_a_new_name() {
    let mut kept = Kept::new(Duration::from_secs(60));
    for n in 0..=KEPT {
        kept.put(n, n);
    }
    assert_eq!(kept.get(&KEPT), Some(KEPT));
    assert!(kept.entries.len() <= KEPT);
}
