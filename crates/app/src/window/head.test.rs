use super::*;
use crate::character::Kind;
use crate::window::tokens::PICTURE;

fn apart(a: Pose, b: Pose) -> f32 {
    [
        a.lift - b.lift,
        a.dx - b.dx,
        a.tilt - b.tilt,
        (a.pivot - b.pivot) / 20.,
        (a.sx - b.sx) * 100.,
        (a.sy - b.sy) * 100.,
        a.cap_lift - b.cap_lift,
        a.cap_tilt - b.cap_tilt,
        a.look - b.look,
        a.look_down - b.look_down,
        (a.open - b.open) * 50.,
        (a.ground - b.ground) * 100.,
    ]
    .into_iter()
    .map(f32::abs)
    .fold(0., f32::max)
}

fn never_jumps(motion: fn(f32) -> Pose, rounds: f32, length: Duration) {
    let step = 1. / 120.;
    let mut last = motion(0.);
    let mut t = step;
    while t < rounds * length.as_secs_f32() {
        let now = motion(t);
        assert!(
            apart(last, now) < 12.,
            "a jump at {t:.3}s: {last:?} to {now:?}"
        );
        last = now;
        t += step;
    }
}

#[test]
fn at_rest_it_starts_and_ends_each_round_standing_still() {
    let round = IDLE.duration.as_secs_f32();
    assert_eq!(idle(0.), REST);
    assert_eq!(idle(round - 0.01), REST);
    assert_eq!(idle(round + 0.5), REST);
}

#[test]
fn at_rest_it_blinks_and_looks_to_each_side() {
    assert!(idle(BLINKS[0] + BLINK / 2.).open < 0.2, "the eyes close");
    let left = idle(3.4);
    let right = idle(8.2);
    assert!(left.look > 10. && left.tilt < 0., "{left:?}");
    assert!(right.look < -10. && right.tilt > 0., "{right:?}");
}

#[test]
fn at_rest_it_moves_without_a_jump() {
    never_jumps(idle, 2., IDLE.duration);
}

#[test]
fn at_rest_it_sleeps_until_its_next_movement() {
    assert_eq!(idle_still_for(0.), Some(BLINKS[0]));
    assert_eq!(idle_still_for(BLINKS[0] + 0.05), None);
    assert_eq!(idle_still_for(2.8), None, "a look aside is under way");
    let (look, back) = LOOKS[0];
    let held = idle_still_for(look + TURN + 0.1).expect("it holds the look");
    assert!((held - (back - look - TURN - 0.1)).abs() < 1e-3, "{held}");
    let after_last = BLINKS[3] + BLINK + 0.1;
    let round = IDLE.duration.as_secs_f32();
    let wait = idle_still_for(after_last).expect("standing still");
    assert!((wait - (round - after_last + BLINKS[0])).abs() < 1e-3);
}

#[test]
fn at_work_it_hops_sways_and_rocks_in_turn() {
    let hopping = busy(HOP * 1.3);
    assert!(hopping.lift > 20., "{hopping:?}");
    let swaying = busy(HOPS + SWAY * 1.25);
    assert!(
        swaying.tilt.abs() > 3. && swaying.look_down > 5.,
        "{swaying:?}"
    );
    let rocking = busy(HOPS + SWAYS + ROCK * 1.25);
    assert!(rocking.tilt > 6. && rocking.dx > 12., "{rocking:?}");
    assert_eq!(busy(0.).ground, 1., "it works over its shadow");
}

#[test]
fn at_work_it_moves_from_one_motion_to_the_next_without_a_jump() {
    never_jumps(busy, 2., BUSY.duration);
    for seam in [0., HOPS, HOPS + SWAYS] {
        let mut standing = busy(seam);
        standing.ground = 0.;
        assert!(apart(standing, REST) < 1e-3, "{seam}s: {standing:?}");
    }
}

#[test]
fn starting_or_stopping_work_moves_on_from_where_it_is() {
    let start = Instant::now();
    let mut head = Head::new(PICTURE, |theme| theme.canvas);
    head.since = start;
    head.work(true, start);
    let mid_hop = start + Duration::from_millis(1400);
    let before = head.pose(mid_hop);
    assert!(before.lift > 10.);

    head.work(false, mid_hop);

    assert!(apart(head.pose(mid_hop), before) < 1e-3, "no jump");
    assert_eq!(head.next(mid_hop, true), Next::Now, "it settles first");
    let settled = mid_hop + SETTLE.duration;
    assert!(apart(head.pose(settled), idle(SETTLE.duration.as_secs_f32())) < 1e-3);
    assert!(
        matches!(head.next(settled, true), Next::After(_)),
        "then rests"
    );
}

#[test]
fn a_pieces_movement_lands_where_its_pose_puts_it() {
    let mut pose = rock(0.4);
    pose.sy = 0.9;
    let moved = pose.body().then(pose.eyes(figure::shape(Kind::Acorn)));
    let turn = moved.b.atan2(moved.a);
    let sx = moved.a.hypot(moved.b);
    let sy = (moved.a * moved.d - moved.b * moved.c) / sx;
    for (x, y) in [(209., 300.), (309., 330.), (256., 256.)] {
        let (dx, dy) = (x - 256., y - 256.);
        let (cos, sin) = (turn.cos(), turn.sin());
        let (tx, ty) = moved.apply(256., 256.);
        let drawn = (
            tx + cos * sx * dx - sin * sy * dy,
            ty + sin * sx * dx + cos * sy * dy,
        );
        let wanted = moved.apply(x, y);
        assert!(
            (drawn.0 - wanted.0).abs() < 0.5 && (drawn.1 - wanted.1).abs() < 0.5,
            "{drawn:?} vs {wanted:?}"
        );
    }
}

#[test]
fn a_window_not_in_front_never_wakes_the_resting_character() {
    let start = Instant::now();
    let mut head = Head::new(PICTURE, |theme| theme.canvas);
    head.since = start;
    let blinking = start + Duration::from_secs_f32(BLINKS[0] + 0.05);
    let still = start + Duration::from_secs(2);

    assert_eq!(
        head.next(blinking, false),
        Next::Now,
        "it finishes the blink"
    );
    assert_eq!(head.next(still, false), Next::Never);
    assert!(matches!(head.next(still, true), Next::After(_)));

    head.work(true, still);
    assert_eq!(head.next(still, false), Next::Now, "work shows anyway");
}

#[test]
fn coming_back_to_the_front_moves_on_from_where_it_stood() {
    let start = Instant::now();
    let mut head = Head::new(PICTURE, |theme| theme.canvas);
    head.since = start;
    let aside = start + Duration::from_secs(3);
    let shown = head.pose(aside);
    assert!(shown.look > 10.);
    let back = start + Duration::from_secs(8);

    head.wake_up(aside);

    assert!(apart(head.pose(aside), shown) < 1e-3, "no jump");
    assert!(apart(head.pose(back), REST) < 1e-3, "then rests again");
}

fn poses() -> impl Iterator<Item = Pose> {
    let step = 1. / 60.;
    let steps = |length: Duration| 0..(length.as_secs_f32() / step) as usize;
    let rest = steps(IDLE.duration).map(move |at| idle(at as f32 * step));
    let work = steps(BUSY.duration).map(move |at| busy(at as f32 * step));
    rest.chain(work)
}

#[test]
fn no_piece_shows_the_edge_of_its_canvas() {
    let far = 512. + figure::MARGIN;
    let canvas = [
        (-figure::MARGIN, -figure::MARGIN),
        (far, -figure::MARGIN),
        (far, far),
        (-figure::MARGIN, far),
    ];
    for kind in Kind::ALL {
        let shape = figure::shape(kind);
        for pose in poses() {
            let pieces = [
                ("body", pose.body()),
                ("top", pose.body().then(pose.top(shape))),
                ("eyes", pose.body().then(pose.eyes(shape))),
            ];
            for (piece, moved) in pieces {
                let (left, top, right, bottom) = figure::covers(moved);
                let shown = [(left, top), (right, top), (right, bottom), (left, bottom)];
                let corners = canvas.map(|(x, y)| moved.apply(x, y));
                for (at, from) in corners.iter().enumerate() {
                    let to = corners[(at + 1) % 4];
                    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                    let length = dx.hypot(dy);
                    for (x, y) in shown {
                        let inside = (dx * (y - from.1) - dy * (x - from.0)) / length;
                        assert!(
                            inside > CLEARANCE,
                            "{kind:?}'s {piece} shows its canvas edge {inside:.0} away in {pose:?}"
                        );
                    }
                }
            }
        }
    }
}

const CLEARANCE: f32 = 16.;
