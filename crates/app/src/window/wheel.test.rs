use gpui::Context;
use gpui::ListAlignment;
use gpui::Modifiers;
use gpui::Render;
use gpui::TestAppContext;
use gpui::VisualTestContext;
use gpui::list;
use gpui::size;

use gpui::px;

use super::*;

const ROW: f32 = 40.;

struct Rows {
    wheel: Wheel<ScrollHandle>,
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            scroller("rows", &self.wheel)
                .size_full()
                .children((0..100).map(|n| div().id(("row", n as usize)).h(px(ROW)))),
        )
    }
}

struct Listed {
    wheel: Wheel<ListState>,
}

impl Render for Listed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .child(self.wheel.watch())
            .child(
                list(self.wheel.clone().scroll, |n, _, _| {
                    div().id(("item", n)).h(px(ROW)).into_any_element()
                })
                .size_full(),
            )
    }
}

fn turn(cx: &mut VisualTestContext, delta: ScrollDelta) {
    cx.simulate_event(ScrollWheelEvent {
        position: point(px(100.), px(100.)),
        delta,
        modifiers: Modifiers::none(),
        ..Default::default()
    });
    cx.run_until_parked();
}

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..40 {
        std::thread::sleep(WHEEL.duration / 8);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn opened<V: Render>(cx: &mut TestAppContext, view: V) -> &mut VisualTestContext {
    let (_, cx) = cx.add_window_view(|_, _| view);
    cx.simulate_resize(size(px(400.), px(400.)));
    cx.run_until_parked();
    cx
}

#[gpui::test]
fn a_wheel_notch_glides_to_where_it_sends_the_part(cx: &mut TestAppContext) {
    let wheel = Wheel::new();
    let cx = opened(
        cx,
        Rows {
            wheel: wheel.clone(),
        },
    );
    let _ = seen::take();

    turn(cx, ScrollDelta::Lines(point(0., -3.)));
    let started = wheel.offset().y;
    assert!(wheel.gliding(), "the notch starts a glide");
    assert!(
        started > px(-20.),
        "the part does not jump the notch's lines at once: {started:?}"
    );

    settle(cx);
    let landed = wheel.offset().y;
    assert!(!wheel.gliding());
    assert!(
        landed < px(-40.),
        "the part lands where the notch sent it: {landed:?}"
    );
    assert!(
        seen::take().contains(&WHEEL.name),
        "it glides with motion.wheel"
    );
}

#[gpui::test]
fn a_notch_while_gliding_adds_to_where_it_goes(cx: &mut TestAppContext) {
    let one = Wheel::new();
    let cx_one = opened(cx, Rows { wheel: one.clone() });
    turn(cx_one, ScrollDelta::Lines(point(0., -3.)));
    settle(cx_one);
    let after_one = one.offset().y;

    let two = Wheel::new();
    let cx_two = opened(cx, Rows { wheel: two.clone() });
    turn(cx_two, ScrollDelta::Lines(point(0., -3.)));
    turn(cx_two, ScrollDelta::Lines(point(0., -3.)));
    settle(cx_two);

    assert_eq!(two.offset().y, after_one * 2.);
}

#[gpui::test]
fn a_glide_stops_at_the_end_of_the_part(cx: &mut TestAppContext) {
    let wheel = Wheel::new();
    let cx = opened(
        cx,
        Rows {
            wheel: wheel.clone(),
        },
    );
    for _ in 0..80 {
        turn(cx, ScrollDelta::Lines(point(0., -3.)));
    }
    settle(cx);

    assert_eq!(wheel.offset().y, -wheel.max_offset().height);
    assert!(wheel.max_offset().height > px(0.));
}

#[gpui::test]
fn a_trackpad_moves_the_part_with_the_fingers(cx: &mut TestAppContext) {
    let wheel = Wheel::new();
    let cx = opened(
        cx,
        Rows {
            wheel: wheel.clone(),
        },
    );

    turn(cx, ScrollDelta::Pixels(point(px(0.), px(-30.))));

    assert!(!wheel.gliding());
    assert_eq!(wheel.offset().y, px(-30.));
}

#[gpui::test]
fn a_list_glides_too(cx: &mut TestAppContext) {
    let wheel = Wheel::over(ListState::new(100, ListAlignment::Top, px(200.)));
    let cx = opened(
        cx,
        Listed {
            wheel: wheel.clone(),
        },
    );

    turn(cx, ScrollDelta::Lines(point(0., -3.)));
    assert!(wheel.gliding(), "the notch starts a glide");
    assert!(wheel.offset().y > px(-20.));

    settle(cx);
    assert!(!wheel.gliding());
    assert!(wheel.offset().y < px(-40.), "{:?}", wheel.offset());
}

fn read_at(list: &ListState) -> Pixels {
    let top = list.logical_scroll_top();
    px(ROW) * top.item_ix as f32 + top.offset_in_item
}

#[gpui::test]
fn a_list_glides_up_over_items_it_measures_on_the_way_as_far_as_the_wheel_turned(
    cx: &mut TestAppContext,
) {
    let state = ListState::new(400, ListAlignment::Top, px(200.));
    state.scroll_to(gpui::ListOffset {
        item_ix: 400,
        offset_in_item: px(0.),
    });
    let wheel = Wheel::over(state.clone());
    let cx = opened(
        cx,
        Listed {
            wheel: wheel.clone(),
        },
    );
    let start = read_at(&state);
    let mut last = start;
    let mut down = Vec::new();
    for _ in 0..12 {
        turn(cx, ScrollDelta::Lines(point(0., 3.)));
        for _ in 0..3 {
            std::thread::sleep(WHEEL.duration / 10);
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            let now = read_at(&state);
            if now > last {
                down.push(now - last);
            }
            last = now;
        }
    }
    settle(cx);

    assert!(down.is_empty(), "the list went back down by {down:?}");
    let line = cx.update(|window, _| window.line_height());
    assert_eq!(start - read_at(&state), line * 36.);
}
