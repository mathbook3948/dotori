use super::*;

const DESIGN: &str = include_str!("../../../../DESIGN.md");

fn token(name: &str) -> (String, String) {
    let mut lines = DESIGN.lines().skip_while(|line| *line != "motion:");
    let start = format!("  {name}:");
    let _ = lines.find(|line| *line == start);
    let mut field = |key: &str| {
        let line = lines.next().unwrap_or_default();
        let value = line
            .trim()
            .strip_prefix(key)
            .unwrap_or_else(|| panic!("motion.{name} has {key} next in DESIGN.md, found `{line}`"));
        value.trim().to_owned()
    };
    let duration = field("duration:");
    let curve = field("timingFunction:");
    (duration, curve)
}

fn named(curve: Curve) -> &'static str {
    match curve {
        Curve::EaseOut => "ease-out",
        Curve::EaseInOut => "ease-in-out",
        Curve::Linear => "linear",
    }
}

#[test]
fn the_motion_tokens_match_design_md() {
    for (name, motion) in [
        ("hover", HOVER),
        ("message-enter", MESSAGE_ENTER),
        ("expand", EXPAND),
        ("follow", FOLLOW),
        ("cross-fade", CROSS_FADE),
        ("working", WORKING),
        ("spin", SPIN),
        ("skeleton", SKELETON),
        ("idle", IDLE),
        ("busy", BUSY),
        ("settle", SETTLE),
        ("greet", GREET),
        ("step", STEP),
        ("switch", SWITCH),
        ("glide", GLIDE),
        ("wheel", WHEEL),
    ] {
        assert_eq!(
            token(name),
            (
                format!("{}ms", motion.duration.as_millis()),
                named(motion.curve).to_owned()
            ),
            "motion.{name}"
        );
        assert_eq!(motion.name, name, "a token goes by its name in DESIGN.md");
    }
    assert!(DESIGN.contains(&format!("  rise: {}px\n", RISE as u32)));
    assert!(DESIGN.contains(&format!("  slide: {}px\n", SLIDE as u32)));
}

#[test]
fn a_movement_starts_at_zero_ends_at_one_and_never_overshoots() {
    for curve in [Curve::EaseOut, Curve::EaseInOut, Curve::Linear] {
        assert_eq!(curve.ease(0.0), 0.0);
        assert_eq!(curve.ease(1.0), 1.0);
        assert_eq!(curve.ease(2.0), 1.0);
        let mut last = 0.0;
        for step in 1..=100 {
            let now = curve.ease(step as f32 / 100.0);
            assert!(now >= last && now <= 1.0, "{curve:?} at {step}");
            last = now;
        }
    }
    assert!(
        Curve::EaseOut.ease(0.5) > 0.5,
        "what arrives slows at the end"
    );
}

#[test]
fn a_movement_is_done_once_its_time_is_up() {
    assert_eq!(MESSAGE_ENTER.at(Duration::ZERO), 0.0);
    assert_eq!(MESSAGE_ENTER.at(Duration::from_millis(180)), 1.0);
    assert!(MESSAGE_ENTER.moving(Duration::from_millis(179)));
    assert!(!MESSAGE_ENTER.moving(Duration::from_millis(180)));
}

#[test]
fn a_breath_runs_into_the_next_without_a_jump() {
    assert_eq!(breath(0.0), 1.0);
    assert_eq!(breath(1.0), 1.0);
    assert!((breath(0.5) - 0.45).abs() < 1e-6);
    assert!((breath(0.25) - breath(0.75)).abs() < 1e-6);
}

#[test]
fn a_fold_turning_back_partway_starts_from_where_it_is() {
    let start = Instant::now();
    let mut fold = Fold {
        from: 0.0,
        to: 1.0,
        since: start,
    };
    let halfway = start + EXPAND.duration / 2;
    let there = fold.shown_at(halfway);
    assert!(there > 0.0 && there < 1.0, "{there}");

    fold.from = fold.shown_at(halfway);
    fold.to = 0.0;
    fold.since = halfway;
    assert!((fold.shown_at(halfway) - there).abs() < 1e-6);
    assert!(fold.shown_at(halfway + EXPAND.duration / 4) < there);
    let back = EXPAND.duration.mul_f32(there);
    assert!(fold.shown_at(halfway + back.mul_f32(0.9)) > 0.0);
    assert_eq!(
        fold.shown_at(halfway + back),
        0.0,
        "the shorter way back takes as much shorter a time"
    );
}

#[test]
fn a_fold_closes_as_evenly_as_it_opens() {
    let start = Instant::now();
    let opening = Fold {
        from: 0.0,
        to: 1.0,
        since: start,
    };
    let closing = Fold {
        from: 1.0,
        to: 0.0,
        since: start,
    };
    let steps = 18;
    for step in 0..=steps {
        let at = start + EXPAND.duration * step / steps;
        let open = opening.shown_at(at);
        let shut = closing.shown_at(at);
        assert!((open + shut - 1.0).abs() < 1e-5, "{step}: {open} {shut}");
        let gone = 1.0 - shut;
        assert!(
            gone <= 0.5 || step * 2 >= steps,
            "half of it is gone only halfway through: {step} {gone}"
        );
    }
}
