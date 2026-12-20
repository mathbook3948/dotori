use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::Context;
use gpui::Div;
use gpui::Render;
use gpui::TestAppContext;
use gpui::div;

use super::*;

struct Shown {
    animation: gpui::Animation,
    at: Rc<Cell<Option<f32>>>,
}

impl Render for Shown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let at = self.at.clone();
        div().animate("shown", self.animation.clone(), move |shown: Div, t| {
            at.set(Some(t));
            shown
        })
    }
}

fn drawn(animation: gpui::Animation, cx: &mut TestAppContext) -> impl FnMut(Duration) -> f32 {
    let at = Rc::new(Cell::new(None));
    let (_, cx) = cx.add_window_view(|_, _| Shown {
        animation,
        at: at.clone(),
    });
    let cx = cx.clone();
    move |by| {
        let mut cx = cx.clone();
        cx.executor().advance_clock(by);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        at.get().unwrap_or(-1.0)
    }
}

#[gpui::test]
fn it_moves_only_as_far_as_gpuis_clock_went(cx: &mut TestAppContext) {
    let mut after = drawn(gpui::Animation::new(Duration::from_millis(200)), cx);

    assert_eq!(
        after(Duration::ZERO),
        0.0,
        "it starts where it was first drawn"
    );
    assert_eq!(after(Duration::from_millis(50)), 0.25);
    assert_eq!(after(Duration::from_millis(100)), 0.75);
    assert_eq!(
        after(Duration::from_millis(100)),
        1.0,
        "it stops at its end"
    );
    assert_eq!(after(Duration::from_millis(500)), 1.0);
}

#[gpui::test]
fn a_repeating_one_starts_over_at_its_end(cx: &mut TestAppContext) {
    let mut after = drawn(
        gpui::Animation::new(Duration::from_millis(200)).repeat(),
        cx,
    );

    assert_eq!(after(Duration::ZERO), 0.0);
    assert_eq!(after(Duration::from_millis(250)), 0.25);
    assert_eq!(after(Duration::from_millis(200)), 0.25);
}
