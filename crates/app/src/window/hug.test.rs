use std::cell::Cell;
use std::rc::Rc;

use gpui::Context;
use gpui::Div;
use gpui::Modifiers;
use gpui::Render;
use gpui::TestAppContext;
use gpui::div;
use gpui::prelude::*;
use gpui::relative;

use super::*;

fn wrapped(words: &[f32], width: f32) -> Vec<Vec<f32>> {
    let mut lines: Vec<Vec<f32>> = Vec::new();
    for word in words {
        match lines.last_mut() {
            Some(line) if line.iter().sum::<f32>() + SPACE * line.len() as f32 + word <= width => {
                line.push(*word);
            }
            _ => lines.push(vec![*word]),
        }
    }
    lines
}

fn longest(words: &[f32], width: f32) -> f32 {
    wrapped(words, width)
        .iter()
        .map(|line| line.iter().sum::<f32>() + SPACE * (line.len() - 1) as f32)
        .fold(0., f32::max)
}

fn hugged(words: &[f32], room: f32) -> f32 {
    let wide = wrapped(words, room);
    narrowest(room, longest(words, room), |width| {
        wrapped(words, width) == wide
    })
}

#[test]
fn wrapped_words_hug_their_longest_line() {
    let words = [52., 31., 77., 64., 45., 58., 90., 33., 41., 70., 28., 66.];
    for room in [120., 200., 263.5, 300., 451.25] {
        assert_eq!(hugged(&words, room), longest(&words, room), "room {room}");
    }
}

#[test]
fn a_shorter_last_line_is_not_evened_out_with_the_first() {
    let words = [60., 70., 80., 90., 30.];
    let room = 320.;
    assert_eq!(wrapped(&words, room).len(), 2);
    assert_eq!(hugged(&words, room), 312.);
}

#[test]
fn a_padded_line_is_found_past_its_rightmost_piece() {
    let room = 300.;
    let padding = 12.;
    let words = [100., 90., 80., 70.];
    let wide = wrapped(&words, room - padding);
    let reach = longest(&words, room - padding);
    let width = narrowest(room, reach, |width| {
        wrapped(&words, width - padding) == wide
    });
    assert_eq!(width, reach + padding);
}

#[test]
fn one_line_keeps_the_width_it_was_given() {
    let words = [30., 42.5, 18.];
    let room = 98.5;
    let mut asked = 0;
    let wide = wrapped(&words, room);
    let width = narrowest(room, longest(&words, room), |width| {
        asked += 1;
        wrapped(&words, width) == wide
    });
    assert_eq!(width, room);
    assert_eq!(asked, 0);
}

#[test]
fn the_width_is_found_in_a_few_layouts() {
    let words = [52.; 200];
    let wide = wrapped(&words, 1200.);
    let mut asked = 0;
    let width = narrowest(1200., longest(&words, 1200.), |width| {
        asked += 1;
        wrapped(&words, width) == wide
    });
    assert_eq!(width, longest(&words, 1200.));
    assert!(asked <= 2, "{asked} layouts");
}

#[test]
fn nothing_to_wrap_is_never_wider_than_its_room() {
    assert_eq!(narrowest(0.5, 0.5, |_| true), 0.5);
    assert_eq!(narrowest(0., 0., |_| true), 0.);
}

#[test]
fn layouts_differ_when_any_piece_moves_or_resizes() {
    let at = [[0., 0., 40., 20.], [44., 0., 30., 20.]];
    assert!(same(&at, &at));
    assert!(!same(&at, &[[0., 0., 40., 20.], [0., 20., 30., 20.]]));
    assert!(!same(&at, &[[0., 0., 40., 20.], [44., 0., 30., 40.]]));
    assert!(!same(&at, &at[..1]));
}

struct Bubbles {
    pressed: Rc<Cell<bool>>,
}

impl Render for Bubbles {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let pressed = Rc::clone(&self.pressed);
        let piece = |width: f32| div().flex_none().w(px(width)).h(px(20.));
        div().w(px(400.)).flex().flex_col().items_end().child(
            hug(
                "bubble",
                "pieces",
                Edge::End,
                div()
                    .debug_selector(|| String::from("bubble"))
                    .px(px(10.))
                    .flex()
                    .flex_wrap()
                    .gap_x(px(SPACE))
                    .child(placed(piece(100.)))
                    .child(placed(piece(90.)))
                    .child(placed(piece(80.)))
                    .child(placed(
                        piece(70.)
                            .id("last")
                            .debug_selector(|| String::from("last"))
                            .on_click(move |_, _, _| pressed.set(true)),
                    )),
            )
            .max_w(relative(0.75)),
        )
    }
}

const SPACE: f32 = 4.;

#[gpui::test]
fn a_wrapped_bubble_ends_at_its_longest_line_and_keeps_to_its_edge(cx: &mut TestAppContext) {
    let pressed = Rc::new(Cell::new(false));
    let shared = Rc::clone(&pressed);
    let (_view, cx) = cx.add_window_view(|_, _| Bubbles { pressed: shared });
    cx.run_until_parked();
    let bubble = cx.debug_bounds("bubble").expect("the bubble is drawn");
    assert_eq!(bubble.size.width, px(10. + 278. + 10.));
    assert_eq!(bubble.size.height, px(40.));
    assert_eq!(bubble.right(), px(400.));
    let last = cx.debug_bounds("last").expect("the last piece is drawn");
    assert_eq!(last.origin.x, bubble.origin.x + px(10.));
    cx.simulate_click(last.center(), Modifiers::none());
    assert!(pressed.get());
}

struct Short;

impl Render for Short {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let piece = |width: f32| div().flex_none().w(px(width)).h(px(20.));
        div().w(px(400.)).flex().flex_col().items_end().child(
            hug(
                "short",
                "fractions",
                Edge::End,
                div()
                    .px(px(10.))
                    .flex()
                    .flex_wrap()
                    .gap_x(px(SPACE))
                    .child(placed(piece(20.2).debug_selector(|| String::from("first"))))
                    .child(placed(piece(31.2)))
                    .child(placed(piece(12.2).debug_selector(|| String::from("end")))),
            )
            .max_w(relative(0.75)),
        )
    }
}

#[gpui::test]
fn a_line_whose_width_falls_between_display_pixels_stays_one_line(cx: &mut TestAppContext) {
    let (_view, cx) = cx.add_window_view(|_, _| Short);
    cx.run_until_parked();
    let first = cx.debug_bounds("first").expect("the first piece is drawn");
    let end = cx.debug_bounds("end").expect("the last piece is drawn");
    assert_eq!(
        end.origin.y, first.origin.y,
        "the last piece stays on the line"
    );
}

struct Replies;

impl Render for Replies {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let piece = |width: f32, height: f32| div().flex_none().w(px(width)).h(px(height));
        let bubble = |name: &'static str, pieces: [Div; 2]| {
            hug(
                name,
                name,
                Edge::Start,
                div()
                    .debug_selector(move || String::from(name))
                    .px(px(10.))
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap_x(px(SPACE))
                    .children(pieces.map(placed)),
            )
            .filling_once_wrapped()
        };
        div()
            .w(px(400.))
            .flex()
            .flex_col()
            .items_start()
            .child(bubble("line", [piece(100., 20.), piece(90., 14.)]))
            .child(bubble("wrapped", [piece(200., 20.), piece(190., 14.)]))
    }
}

#[gpui::test]
fn a_filling_bubble_takes_its_room_once_it_wraps_and_hugs_one_line(cx: &mut TestAppContext) {
    let (_view, cx) = cx.add_window_view(|_, _| Replies);
    cx.run_until_parked();
    let line = cx.debug_bounds("line").expect("the line is drawn");
    assert_eq!(line.size.width, px(10. + 194. + 10.));
    let wrapped = cx.debug_bounds("wrapped").expect("the bubble is drawn");
    assert_eq!(wrapped.size.width, px(400.));
    assert_eq!(wrapped.size.height, px(34.));
}

struct Rounded;

impl Render for Rounded {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let piece = |width: f32| div().flex_none().w(px(width)).h(px(20.));
        div()
            .w(px(400.25))
            .flex()
            .flex_col()
            .items_start()
            .child(
                hug(
                    "rounded",
                    "a room between display pixels",
                    Edge::Start,
                    div()
                        .debug_selector(|| String::from("filled"))
                        .px(px(10.))
                        .flex()
                        .flex_wrap()
                        .gap_x(px(SPACE))
                        .child(placed(piece(150.)))
                        .child(placed(piece(146.1))),
                )
                .max_w(relative(0.8)),
            )
            .child(div().h(px(10.)).debug_selector(|| String::from("after")))
    }
}

#[gpui::test]
fn what_follows_a_bubble_starts_below_all_it_draws(cx: &mut TestAppContext) {
    let (_view, cx) = cx.add_window_view(|_, _| Rounded);
    cx.run_until_parked();
    let filled = cx.debug_bounds("filled").expect("the bubble is drawn");
    let after = cx.debug_bounds("after").expect("what follows is drawn");
    assert!(
        after.origin.y >= filled.bottom(),
        "the bubble ends at {:?} but what follows starts at {:?}",
        filled.bottom(),
        after.origin.y
    );
}
