use super::*;

const WIDE: f32 = 744.;
const TALL: f32 = 340.;

fn sample() -> (Vec<Piece>, Vec<(usize, usize)>) {
    let names = [
        150., 80., 60., 90., 110., 120., 70., 85., 95., 100., 65., 120., 75., 105., 90., 60., 130.,
        80.,
    ];
    let mut pieces = vec![Piece::Owner];
    pieces.extend(names.iter().map(|&name| Piece::Subject { name }));
    let facts = [
        0, 0, 0, 0, 0, 1, 1, 2, 2, 3, 4, 4, 5, 6, 7, 8, 9, 9, 10, 11, 12, 12, 13, 14,
    ];
    pieces.extend(facts.iter().map(|&home| Piece::Fact { home }));
    let ties = vec![
        (0, 1),
        (0, 2),
        (1, 3),
        (1, 4),
        (3, 4),
        (3, 5),
        (5, 6),
        (2, 7),
        (9, 10),
        (11, 12),
        (12, 13),
    ];
    (pieces, ties)
}

fn segments_cross(a: (Spot, Spot), b: (Spot, Spot)) -> bool {
    let turn = |p: Spot, q: Spot, r: Spot| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    let shares = [a.0, a.1]
        .iter()
        .any(|p| [b.0, b.1].iter().any(|q| p.distance(*q) < 0.01));
    if shares {
        return false;
    }
    let d1 = turn(b.0, b.1, a.0);
    let d2 = turn(b.0, b.1, a.1);
    let d3 = turn(a.0, a.1, b.0);
    let d4 = turn(a.0, a.1, b.1);
    d1 * d2 < 0. && d3 * d4 < 0.
}

#[test]
fn the_owner_holds_the_middle() {
    let (pieces, ties) = sample();
    let layout = Layout::arrange(&pieces, &ties, WIDE, TALL);
    assert_eq!(layout.len(), pieces.len());
    assert_eq!(layout.at(0), Spot::default());
}

#[test]
fn no_two_lines_drawn_at_first_cross() {
    let (pieces, ties) = sample();
    let layout = Layout::arrange(&pieces, &ties, WIDE, TALL);
    let mut lines: Vec<(Spot, Spot)> = ties
        .iter()
        .filter(|(a, b)| layout.shows_line(*a, *b))
        .map(|&(a, b)| (layout.at(a), layout.at(b)))
        .collect();
    for (n, piece) in pieces.iter().enumerate() {
        if let Piece::Fact { home } = piece {
            lines.push((layout.at(n), layout.at(*home)));
        }
    }
    for a in 0..lines.len() {
        for b in a + 1..lines.len() {
            assert!(
                !segments_cross(lines[a], lines[b]),
                "{:?} crosses {:?}",
                lines[a],
                lines[b]
            );
        }
    }
}

#[test]
fn every_link_of_a_branch_is_drawn_once_as_a_tree() {
    let (pieces, ties) = sample();
    let layout = Layout::arrange(&pieces, &ties, WIDE, TALL);
    let drawn = ties
        .iter()
        .filter(|(a, b)| layout.shows_line(*a, *b))
        .count();
    let subjects = pieces
        .iter()
        .filter(|piece| matches!(piece, Piece::Subject { .. }))
        .count();
    assert!(drawn < ties.len(), "a link that closes a loop waits");
    assert!(drawn <= subjects);
    assert!(layout.shows_line(0, 1));
    assert!(
        layout.shows_line(9, 10),
        "linked subjects away from the owner keep their line"
    );
}

#[test]
fn no_subject_or_name_covers_another() {
    let (pieces, ties) = sample();
    let layout = Layout::arrange(&pieces, &ties, WIDE, TALL);
    let shown: Vec<usize> = (0..pieces.len())
        .filter(|n| !matches!(pieces[*n], Piece::Fact { .. }))
        .collect();
    for (i, &a) in shown.iter().enumerate() {
        for &b in &shown[i + 1..] {
            assert!(
                !boxes_meet(layout.name_box(a), layout.name_box(b), 0.),
                "{a} and {b} overlap"
            );
        }
    }
}

#[test]
fn what_nothing_links_to_the_owner_waits_further_out_and_fainter() {
    let (pieces, ties) = sample();
    let layout = Layout::arrange(&pieces, &ties, WIDE, TALL);
    let (sx, sy) = stretch(WIDE, TALL);
    let polar = |n: usize| {
        let at = layout.at(n);
        let (x, y) = (at.x / sx, at.y / sy);
        (y.atan2(x), x.hypot(y))
    };
    let linked = [1, 2, 3, 4, 5, 6, 7];
    let alone = [8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18];
    let innermost = alone.iter().map(|n| polar(*n).1).fold(f32::MAX, f32::min);
    assert!(innermost > linked.iter().map(|n| polar(*n).1).sum::<f32>() / 7.);
    for n in alone {
        assert!(layout.is_far(n));
        let (angle, ring) = polar(n);
        for m in linked {
            let (other, beside) = polar(m);
            let turn = (other - angle).rem_euclid(TAU);
            if turn.min(TAU - turn) < 0.5 {
                assert!(ring > beside, "{n} sits inside {m}");
            }
        }
        assert!(layout.radius(n) < layout.radius(1));
    }
    for n in linked {
        assert!(!layout.is_far(n));
    }
}

#[test]
fn each_fact_sits_close_beside_what_it_is_about() {
    let (pieces, ties) = sample();
    let layout = Layout::arrange(&pieces, &ties, WIDE, TALL);
    for (n, piece) in pieces.iter().enumerate() {
        if let Piece::Fact { home } = piece {
            let gap = layout.at(n).distance(layout.at(*home));
            assert!(gap < layout.radius(*home) + 40., "fact {n} is {gap} away");
        }
    }
}

#[test]
fn many_facts_around_one_subject_take_more_rings_without_covering_each_other() {
    let mut pieces = vec![Piece::Owner, Piece::Subject { name: 60. }];
    pieces.extend((0..40).map(|_| Piece::Fact { home: 1 }));
    pieces.extend((0..40).map(|_| Piece::Fact { home: 0 }));
    let layout = Layout::arrange(&pieces, &[(0, 1)], WIDE, TALL);
    for a in 2..pieces.len() {
        for b in a + 1..pieces.len() {
            assert!(
                layout.at(a).distance(layout.at(b)) >= layout.radius(a) + layout.radius(b),
                "{a} and {b} overlap"
            );
        }
    }
}

#[test]
fn the_same_memory_is_laid_out_the_same_way() {
    let (pieces, ties) = sample();
    let one = Layout::arrange(&pieces, &ties, WIDE, TALL);
    let two = Layout::arrange(&pieces, &ties, WIDE, TALL);
    for n in 0..pieces.len() {
        assert_eq!(one.at(n), two.at(n));
    }
}

#[test]
fn a_wide_view_gets_a_wide_map() {
    let (pieces, ties) = sample();
    let layout = Layout::arrange(&pieces, &ties, WIDE, TALL);
    let (low, high) = layout.extent().expect("bodies");
    assert!(high.x - low.x > high.y - low.y);
}

#[test]
fn a_subject_moved_by_hand_brings_its_facts() {
    let (pieces, ties) = sample();
    let mut layout = Layout::arrange(&pieces, &ties, WIDE, TALL);
    let facts: Vec<usize> = (0..pieces.len())
        .filter(|n| pieces[*n] == Piece::Fact { home: 1 })
        .collect();
    let before: Vec<Spot> = facts.iter().map(|n| layout.at(*n)).collect();
    let at = layout.at(1);
    layout.shift(1, 30., -10., &facts);
    assert_eq!(layout.at(1), Spot::new(at.x + 30., at.y - 10.));
    for (n, spot) in facts.iter().zip(before) {
        assert_eq!(layout.at(*n), Spot::new(spot.x + 30., spot.y - 10.));
    }
}

#[test]
fn the_body_under_a_point_is_found() {
    let layout = Layout::arrange(&[Piece::Owner], &[], WIDE, TALL);
    let r = layout.radius(0);
    assert_eq!(layout.body_at(Spot::new(r - 1., 0.), 0., 1.), Some(0));
    assert_eq!(layout.body_at(Spot::new(r + 4., 0.), 0., 1.), None);
    assert_eq!(layout.body_at(Spot::new(r + 4., 0.), 5., 1.), Some(0));
}

#[test]
fn an_empty_memory_is_only_the_owner() {
    let layout = Layout::arrange(&[Piece::Owner], &[], WIDE, TALL);
    assert_eq!(layout.len(), 1);
    assert!(layout.extent().is_some());
}

#[test]
fn a_long_chain_still_does_not_cross_itself_or_cover_names() {
    let mut pieces = vec![Piece::Owner];
    let mut ties = Vec::new();
    for n in 1..=12_usize {
        pieces.push(Piece::Subject { name: 90. });
        ties.push((n.saturating_sub(3), n));
    }
    let layout = Layout::arrange(&pieces, &ties, WIDE, TALL);
    let lines: Vec<(Spot, Spot)> = ties
        .iter()
        .map(|&(a, b)| (layout.at(a), layout.at(b)))
        .collect();
    for a in 0..lines.len() {
        for b in a + 1..lines.len() {
            assert!(!segments_cross(lines[a], lines[b]));
        }
    }
    for a in 0..pieces.len() {
        for b in a + 1..pieces.len() {
            assert!(!boxes_meet(layout.name_box(a), layout.name_box(b), 0.));
        }
    }
}

#[test]
fn what_is_linked_away_from_the_owner_stays_together() {
    let mut pieces = vec![Piece::Owner];
    pieces.extend((1..=8).map(|_| Piece::Subject { name: 90. }));
    pieces.extend([1, 1, 2, 5, 5].map(|home| Piece::Fact { home }));
    let ties = vec![(0, 1), (0, 2), (0, 3), (0, 4), (5, 6), (5, 7), (5, 8)];
    let layout = Layout::arrange(&pieces, &ties, WIDE, TALL);
    let hub = layout.at(5);
    let reach = [6, 7, 8]
        .iter()
        .map(|n| layout.at(*n).distance(hub))
        .fold(0., f32::max);
    let span = [1, 2, 3, 4]
        .iter()
        .map(|n| layout.at(*n).distance(layout.at(0)))
        .fold(0., f32::max);
    assert!(reach < span, "{reach} against {span}");
    for n in 5..=8 {
        assert!(layout.is_far(n));
    }
    let lines: Vec<(Spot, Spot)> = ties
        .iter()
        .map(|&(a, b)| (layout.at(a), layout.at(b)))
        .collect();
    for a in 0..lines.len() {
        for b in a + 1..lines.len() {
            assert!(!segments_cross(lines[a], lines[b]));
        }
    }
    for a in 0..pieces.len() {
        for b in a + 1..pieces.len() {
            if matches!(pieces[a], Piece::Subject { .. } | Piece::Owner)
                && matches!(pieces[b], Piece::Subject { .. })
            {
                assert!(!boxes_meet(layout.name_box(a), layout.name_box(b), 0.));
            }
        }
    }
}
