use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use crate::home::Home;

use super::*;

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn screen(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

fn window(x: f32, y: f32, width: f32, height: f32) -> WindowPlace {
    WindowPlace {
        x,
        y,
        width,
        height,
        maximized: false,
    }
}

struct Scratch(Home);

impl Scratch {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("dotori-place-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        Self(Home { root })
    }

    fn store(&self) -> PcStore {
        PcStore::new(&self.0)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0.root);
    }
}

#[test]
fn a_window_any_screen_still_shows_stays_where_it_was() {
    let screens = [
        screen(0., 0., 1920., 1080.),
        screen(1920., 0., 1280., 1024.),
    ];

    for kept in [
        window(100., 80., 900., 640.),
        window(1800., 300., 900., 640.),
        window(2900., 900., 900., 640.),
        window(-700., 20., 900., 640.),
    ] {
        assert_eq!(fit(kept, &screens), kept, "{kept:?}");
    }
}

#[test]
fn a_window_left_on_a_screen_that_is_gone_comes_back_whole_onto_the_nearest() {
    let screens = [screen(0., 0., 1920., 1080.)];

    assert_eq!(
        fit(window(2400., 200., 900., 640.), &screens),
        window(1020., 200., 900., 640.)
    );
    assert_eq!(
        fit(window(-3000., -900., 900., 640.), &screens),
        window(0., 0., 900., 640.)
    );
}

#[test]
fn a_window_whose_top_edge_cannot_be_grabbed_is_moved_down_onto_the_screen() {
    let screens = [screen(0., 0., 1920., 1080.)];

    assert_eq!(
        fit(window(300., -200., 900., 640.), &screens),
        window(300., 0., 900., 640.)
    );
    assert_eq!(
        fit(window(1850., 100., 900., 640.), &screens),
        window(1020., 100., 900., 640.)
    );
}

#[test]
fn a_window_larger_than_the_screen_it_comes_back_to_is_made_to_fit_it() {
    let screens = [screen(0., 0., 1366., 768.)];

    assert_eq!(
        fit(window(3000., 0., 2400., 1400.), &screens),
        window(0., 0., 1366., 768.)
    );
}

#[test]
fn a_window_is_kept_as_left_when_no_screen_is_known() {
    let kept = window(5000., 5000., 900., 640.);

    assert_eq!(fit(kept, &[]), kept);
}

#[test]
fn a_maximized_window_keeps_the_bounds_it_had_before_and_whether_it_is_maximized() {
    let scratch = Scratch::new();
    let mut places = Places::new(scratch.store());
    let before = screen(200., 100., 1000., 700.);
    let full = screen(0., 0., 1920., 1080.);

    places.opened(Which::Chat, WindowBounds::Windowed(before));
    assert!(places.moved(Which::Chat, WindowBounds::Maximized(full)));
    places.closed(Which::Chat);

    assert_eq!(
        places.opening(Which::Chat, &[full]),
        Some(WindowBounds::Maximized(before))
    );
}

#[test]
fn a_full_screen_window_keeps_what_it_had_before() {
    let scratch = Scratch::new();
    let mut places = Places::new(scratch.store());
    let before = screen(200., 100., 1000., 700.);
    let full = screen(0., 0., 1920., 1080.);

    places.opened(Which::Chat, WindowBounds::Windowed(before));
    assert!(places.moved(Which::Chat, WindowBounds::Windowed(before.dilate(px(10.)))));
    assert!(!places.moved(Which::Chat, WindowBounds::Fullscreen(full)));
    places.closed(Which::Chat);

    assert_eq!(
        places.opening(Which::Chat, &[full]),
        Some(WindowBounds::Windowed(before.dilate(px(10.))))
    );
}

#[test]
fn only_a_window_that_moved_is_written_and_each_under_its_own_name() {
    let scratch = Scratch::new();
    let mut places = Places::new(scratch.store());
    let full = screen(0., 0., 1920., 1080.);
    let chat = screen(40., 40., 900., 640.);

    places.opened(Which::Chat, WindowBounds::Windowed(full));
    places.opened(Which::Settings, WindowBounds::Windowed(full));
    assert!(places.moved(Which::Chat, WindowBounds::Windowed(chat)));
    assert!(
        !places.moved(Which::Chat, WindowBounds::Windowed(chat)),
        "the same place again"
    );
    places.save_all();

    let store = scratch.store();
    assert_eq!(
        store.window_place("chat").expect("read"),
        Some(place_of(chat, false))
    );
    assert_eq!(store.window_place("settings").expect("read"), None);
    assert_eq!(store.window_place("onboarding").expect("read"), None);
}

#[test]
fn a_window_opens_where_it_was_left_even_when_a_screen_since_moved() {
    let scratch = Scratch::new();
    scratch
        .store()
        .keep_window_place("settings", window(2500., 300., 900., 640.))
        .expect("kept");
    let mut places = Places::new(scratch.store());

    assert_eq!(
        places.opening(Which::Settings, &[screen(0., 0., 1920., 1080.)]),
        Some(WindowBounds::Windowed(screen(1020., 300., 900., 640.)))
    );
    assert_eq!(
        places.opening(Which::Chat, &[]),
        None,
        "never left anywhere"
    );
}
