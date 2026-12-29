use super::*;

fn lines(pc: &str, seq: u64, keys: &[&str]) -> Lines {
    Lines {
        pc: pc.to_owned(),
        seq,
        linked: keys.iter().map(|key| (*key).to_owned()).collect(),
    }
}

fn own(keys: &[&str]) -> BTreeSet<String> {
    keys.iter().map(|key| (*key).to_owned()).collect()
}

fn by(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(pc, line)| ((*pc).to_owned(), (*line).to_owned()))
        .collect()
}

#[test]
fn a_pc_reaches_the_far_end_of_a_chain_through_its_one_line() {
    let mut routes = Routes::default();
    routes.heard(lines("middle", 1, &["one", "two"]));
    routes.heard(lines("two", 1, &["middle", "three"]));
    routes.heard(lines("three", 1, &["two"]));

    assert_eq!(
        routes.reached("one", &own(&["middle"])),
        by(&[("middle", "middle"), ("two", "middle"), ("three", "middle")])
    );
}

#[test]
fn a_pc_counts_as_linked_to_another_only_once_both_say_so() {
    let mut routes = Routes::default();
    routes.heard(lines("middle", 1, &["one", "gone"]));
    routes.heard(lines("gone", 1, &["somewhere"]));

    assert_eq!(
        routes.reached("one", &own(&["middle"])),
        by(&[("middle", "middle")])
    );
}

#[test]
fn a_pc_that_went_away_stops_counting_once_the_pc_between_says_it_lost_it() {
    let mut routes = Routes::default();
    routes.heard(lines("middle", 1, &["one", "two"]));
    routes.heard(lines("two", 1, &["middle"]));
    assert!(routes.reached("one", &own(&["middle"])).contains_key("two"));

    assert!(routes.heard(lines("middle", 2, &["one"])));

    assert_eq!(
        routes.reached("one", &own(&["middle"])),
        by(&[("middle", "middle")])
    );
}

#[test]
fn an_earlier_word_never_overrides_a_later_one() {
    let mut routes = Routes::default();
    assert!(routes.heard(lines("middle", 5, &["one"])));

    assert!(!routes.heard(lines("middle", 4, &["one", "two"])));
    assert!(!routes.heard(lines("middle", 5, &["one", "two"])));

    assert!(!routes.links("middle", "two"));
}

#[test]
fn a_direct_line_wins_over_a_way_through_another_pc() {
    let mut routes = Routes::default();
    routes.heard(lines("a", 1, &["one", "b"]));
    routes.heard(lines("b", 1, &["one", "a"]));

    assert_eq!(
        routes.reached("one", &own(&["a", "b"])),
        by(&[("a", "a"), ("b", "b")])
    );
}

#[test]
fn a_line_whose_pc_says_it_has_none_leads_only_where_no_other_line_does() {
    let mut routes = Routes::default();
    routes.heard(lines("a", 1, &["one", "b"]));
    routes.heard(lines("b", 1, &["a"]));
    assert_eq!(
        routes.reached("one", &own(&["a", "b"])),
        by(&[("a", "a"), ("b", "a")])
    );

    routes.heard(lines("a", 2, &["one"]));
    assert_eq!(
        routes.reached("one", &own(&["a", "b"])),
        by(&[("a", "a"), ("b", "b")])
    );
}

#[test]
fn a_message_is_taken_once_and_forgotten_only_after_many_others() {
    let mut routes = Routes::default();

    assert!(routes.first_time("a", 1));
    assert!(!routes.first_time("a", 1));
    assert!(routes.first_time("b", 1));
    for id in 2..=(REMEMBERED as u64) {
        routes.first_time("a", id);
    }

    assert!(!routes.first_time("b", 1), "still remembered");
    assert!(routes.first_time("a", 1), "the oldest is forgotten first");
}
