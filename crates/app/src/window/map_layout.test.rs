use super::*;

fn star(leaves: usize) -> Layout {
    let mut layout = Layout::default();
    let hub = layout.add(20., None);
    for _ in 0..leaves {
        let leaf = layout.add(6., Some(hub));
        layout.link(hub, leaf, 80.);
    }
    layout.warm(1.);
    layout
}

#[test]
fn a_layout_comes_to_rest_and_then_does_no_work() {
    let mut layout = star(30);
    layout.settle(2_000);
    assert!(layout.is_still());
    let before: Vec<Spot> = (0..layout.len()).map(|n| layout.at(n)).collect();
    assert!(!layout.step());
    let after: Vec<Spot> = (0..layout.len()).map(|n| layout.at(n)).collect();
    assert_eq!(before, after);
}

#[test]
fn no_two_bodies_overlap_once_still() {
    let mut layout = Layout::default();
    let a = layout.add(24., None);
    let b = layout.add(24., None);
    for n in 0..40 {
        let fact = layout.add(6., Some(if n % 2 == 0 { a } else { b }));
        layout.link(fact, a, 80.);
        layout.link(fact, b, 80.);
    }
    layout.warm(1.);
    layout.settle(2_000);
    for p in 0..layout.len() {
        for q in p + 1..layout.len() {
            let room = layout.radius(p) + layout.radius(q);
            assert!(
                layout.at(p).distance(layout.at(q)) >= room,
                "{p} and {q} overlap"
            );
        }
    }
}

#[test]
fn linked_bodies_end_closer_than_unlinked_ones() {
    let mut layout = Layout::default();
    let a = layout.add(20., None);
    let b = layout.add(20., None);
    let near_a: Vec<usize> = (0..6).map(|_| layout.add(6., Some(a))).collect();
    let near_b: Vec<usize> = (0..6).map(|_| layout.add(6., Some(b))).collect();
    for &n in &near_a {
        layout.link(a, n, 70.);
    }
    for &n in &near_b {
        layout.link(b, n, 70.);
    }
    layout.warm(1.);
    layout.settle(2_000);
    for &n in &near_a {
        assert!(layout.at(n).distance(layout.at(a)) < layout.at(n).distance(layout.at(b)));
    }
}

#[test]
fn a_held_body_stays_where_it_was_put() {
    let mut layout = star(10);
    let spot = Spot::new(300., -120.);
    layout.hold(3, spot);
    layout.warm(1.);
    layout.settle(2_000);
    assert_eq!(layout.at(3), spot);
}

#[test]
fn the_body_under_a_point_is_found() {
    let mut layout = Layout::default();
    let only = layout.add(10., None);
    let at = layout.at(only);
    assert_eq!(layout.body_at(Spot::new(at.x + 9., at.y), 0.), Some(only));
    assert_eq!(layout.body_at(Spot::new(at.x + 14., at.y), 0.), None);
    assert_eq!(layout.body_at(Spot::new(at.x + 14., at.y), 5.), Some(only));
}

#[test]
fn keeping_some_bodies_leaves_them_where_they_were_with_their_springs() {
    let mut layout = star(4);
    layout.settle(2_000);
    let before: Vec<Spot> = (0..layout.len()).map(|n| layout.at(n)).collect();
    let numbers = layout.keep(&[true, false, true, true, false]);
    assert_eq!(numbers, [Some(0), None, Some(1), Some(2), None]);
    assert_eq!(layout.len(), 3);
    assert_eq!(layout.at(1), before[2]);
    assert_eq!(layout.at(2), before[3]);
    assert_eq!(layout.springs.len(), 2);
}
