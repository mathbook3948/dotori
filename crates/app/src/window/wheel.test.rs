use gpui::Context;
use gpui::ListAlignment;
use gpui::Modifiers;
use gpui::MouseButton;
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

struct Covered {
    wheel: Wheel<ScrollHandle>,
}

impl Render for Covered {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(scroller("rows", &self.wheel).size_full().children(
                (0..100).map(|n| div().id(("row", n as usize)).w_full().h(px(ROW)).occlude()),
            ))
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
            .child(self.wheel.bar(Track::Own))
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

fn settle<S: Scrolled>(wheel: &Wheel<S>, cx: &mut VisualTestContext) {
    for _ in 0..200 {
        cx.executor().advance_clock(WHEEL.duration / 8);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        if !wheel.gliding() {
            return;
        }
    }
    panic!("the glide never ended");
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

    settle(&wheel, cx);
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
    settle(&one, cx_one);
    let after_one = one.offset().y;

    let two = Wheel::new();
    let cx_two = opened(cx, Rows { wheel: two.clone() });
    turn(cx_two, ScrollDelta::Lines(point(0., -3.)));
    turn(cx_two, ScrollDelta::Lines(point(0., -3.)));
    settle(&two, cx_two);

    let went = two.offset().y;
    assert!(
        (went - after_one * 2.).abs() < px(0.5),
        "two notches land on the pixel twice as far as one: {went:?}"
    );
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
    settle(&wheel, cx);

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

    settle(&wheel, cx);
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
            cx.executor().advance_clock(WHEEL.duration / 10);
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            let now = read_at(&state);
            if now - last >= px(0.5) {
                down.push(now - last);
            }
            last = now;
        }
    }
    settle(&wheel, cx);

    assert!(down.is_empty(), "the list went back down by {down:?}");
    let line = cx.update(|window, _| window.line_height());
    let went = start - read_at(&state);
    assert!(
        (went - line * 36.).abs() < px(0.5),
        "it lands on the pixel 36 lines up: {went:?}"
    );
}

fn press(cx: &mut VisualTestContext, y: f32) {
    cx.simulate_mouse_down(point(px(395.), px(y)), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn drag(cx: &mut VisualTestContext, y: f32) {
    cx.simulate_mouse_move(point(px(395.), px(y)), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn release(cx: &mut VisualTestContext, y: f32) {
    cx.simulate_mouse_up(point(px(395.), px(y)), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn a_bar_takes_a_part_from_end_to_end_where_the_pointer_drags_it(cx: &mut TestAppContext) {
    let wheel = Wheel::new();
    let cx = opened(
        cx,
        Rows {
            wheel: wheel.clone(),
        },
    );
    assert!(
        wheel.span().is_some(),
        "the rows are taller than the window"
    );

    press(cx, 398.);
    assert!(wheel.held());
    assert_eq!(wheel.offset().y, -wheel.max_offset().height);

    drag(cx, 2.);
    assert_eq!(wheel.offset().y, px(0.));

    release(cx, 2.);
    assert!(!wheel.held());
    drag(cx, 398.);
    assert_eq!(wheel.offset().y, px(0.), "a bar let go moves nothing");
}

#[gpui::test]
fn a_press_beside_the_bar_leaves_the_part(cx: &mut TestAppContext) {
    let wheel = Wheel::new();
    let cx = opened(
        cx,
        Rows {
            wheel: wheel.clone(),
        },
    );

    cx.simulate_mouse_down(
        point(px(200.), px(398.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();

    assert!(!wheel.held());
    assert_eq!(wheel.offset().y, px(0.));
}

#[gpui::test]
fn a_bar_moves_a_list_by_its_items_measured_or_not(cx: &mut TestAppContext) {
    let state = ListState::new(400, ListAlignment::Top, px(200.));
    let wheel = Wheel::over(state.clone());
    let cx = opened(
        cx,
        Listed {
            wheel: wheel.clone(),
        },
    );

    press(cx, 200.);
    release(cx, 200.);
    let middle = state.logical_scroll_top().item_ix;
    assert!(
        (180..=220).contains(&middle),
        "the middle of the bar is the middle of the items: {middle}"
    );

    press(cx, 398.);
    drag(cx, 2.);
    release(cx, 2.);
    assert_eq!(state.logical_scroll_top().item_ix, 0);
    assert_eq!(wheel.offset().y, px(0.));
}

#[gpui::test]
fn a_bar_lies_over_children_that_reach_the_edge(cx: &mut TestAppContext) {
    let wheel = Wheel::new();
    let cx = opened(
        cx,
        Covered {
            wheel: wheel.clone(),
        },
    );

    press(cx, 398.);

    assert!(wheel.held(), "the rows under the bar do not take the press");
    assert_eq!(wheel.offset().y, -wheel.max_offset().height);
}

struct Fitting {
    wheels: Vec<Wheel<ScrollHandle>>,
}

impl Render for Fitting {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .children(self.wheels.iter().enumerate().map(|(n, wheel)| {
                let tall = 10. + n as f32 * 0.13;
                scroller(("fitting", n), wheel)
                    .max_h(px(100.))
                    .when(n % 2 == 1, |part| part.py(px(tall / 7.)))
                    .child(div().h(px(tall)))
            }))
    }
}

#[gpui::test]
fn a_part_whose_children_fit_does_not_scroll_and_shows_no_bar(cx: &mut TestAppContext) {
    let wheels: Vec<_> = (0..24).map(|_| Wheel::new()).collect();
    let _ = opened(
        cx,
        Fitting {
            wheels: wheels.clone(),
        },
    );

    for (n, wheel) in wheels.iter().enumerate() {
        if n % 2 == 0 {
            assert_eq!(
                wheel.max_offset().height,
                px(0.),
                "part {n} without padding at {:?} reaches past its children",
                wheel.bounds()
            );
        }
        assert_eq!(wheel.span(), None, "part {n} shows a bar");
        assert_eq!(wheel.scroll_by(px(-50.)), px(0.), "part {n} scrolls");
    }
}

struct Wide {
    wheel: Wheel<Sideways>,
    needs: f32,
}

impl Render for Wide {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(sideways("wide", &self.wheel).child(div().min_w(px(self.needs)).h(px(150.))))
            .child(self.wheel.bar_below(px(self.needs)))
            .child(div().debug_selector(|| "under".into()).h(px(10.)))
    }
}

fn wide(needs: f32, cx: &mut TestAppContext) -> (Wheel<Sideways>, &mut VisualTestContext) {
    let wheel = Wheel::sideways();
    let view = Wide {
        wheel: wheel.clone(),
        needs,
    };
    (wheel, opened(cx, view))
}

fn room_under(wheel: &Wheel<Sideways>, cx: &mut VisualTestContext) -> Pixels {
    cx.debug_bounds("under").expect("drawn").top() - wheel.bounds().bottom()
}

#[gpui::test]
fn a_part_that_goes_sideways_moves_with_the_bar_under_it(cx: &mut TestAppContext) {
    let (wheel, cx) = wide(1000., cx);
    assert_eq!(
        room_under(&wheel, cx),
        px(BAR_TRACK),
        "the bar has room of its own, so it covers nothing"
    );
    let farthest = px(1000. - 400.);
    let y = wheel.bounds().bottom() + px(BAR_TRACK / 2.);
    let left = MouseButton::Left;

    cx.simulate_mouse_down(point(px(398.), y), left, Modifiers::none());
    cx.run_until_parked();
    assert!(wheel.held());
    assert_eq!(wheel.offset(), point(-farthest, px(0.)));

    cx.simulate_mouse_move(point(px(2.), px(20.)), left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(wheel.offset().x, px(0.));

    cx.simulate_mouse_up(point(px(2.), y), left, Modifiers::none());
    cx.run_until_parked();
    assert!(!wheel.held());
}

#[gpui::test]
fn a_part_that_fits_across_has_no_bar_and_no_gap_under_it(cx: &mut TestAppContext) {
    for needs in [200., 400., 400.7] {
        let (wheel, cx) = wide(needs, cx);
        assert_eq!(wheel.span(), None);
        assert_eq!(room_under(&wheel, cx), px(0.), "needs {needs}");
    }
}

#[gpui::test]
fn a_part_that_goes_sideways_glides_with_a_sideways_turn_only(cx: &mut TestAppContext) {
    let (wheel, cx) = wide(1000., cx);

    turn(cx, ScrollDelta::Lines(point(0., -3.)));
    assert!(!wheel.gliding());
    assert_eq!(wheel.offset().x, px(0.));

    turn(cx, ScrollDelta::Lines(point(-3., 0.)));
    assert!(wheel.gliding(), "the notch starts a glide");
    settle(&wheel, cx);
    assert!(wheel.offset().x < px(-40.), "{:?}", wheel.offset());
}
