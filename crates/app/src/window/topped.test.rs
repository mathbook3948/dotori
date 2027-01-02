use gpui::Context;
use gpui::Render;
use gpui::TestAppContext;
use gpui::div;
use gpui::prelude::*;

use super::*;
use crate::window::hug::Edge;
use crate::window::hug::hug;
use crate::window::hug::placed;

const LEAST: f32 = 160.;
const GAP: f32 = 8.;

struct Answer {
    words: Vec<f32>,
}

impl Render for Answer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let widest = Widest::default();
        let bubble = hug(
            "bubble",
            "words",
            Edge::End,
            div()
                .debug_selector(|| String::from("bubble"))
                .flex()
                .flex_wrap()
                .children(
                    self.words
                        .iter()
                        .map(|width| placed(div().flex_none().w(px(*width)).h(px(20.)))),
                ),
        )
        .telling(&widest)
        .max_w(relative(0.8));
        div().w(px(400.)).child(topped(
            div()
                .w_full()
                .h(px(30.))
                .flex()
                .debug_selector(|| String::from("head"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .debug_selector(|| String::from("words")),
                ),
            px(GAP),
            px(LEAST),
            &widest,
            div().flex().flex_col().items_end().child(bubble),
        ))
    }
}

fn drawn(words: &[f32], cx: &mut TestAppContext) -> [Bounds<Pixels>; 3] {
    let words = words.to_vec();
    let (_view, cx) = cx.add_window_view(|_, _| Answer { words });
    cx.run_until_parked();
    ["head", "words", "bubble"].map(|name| cx.debug_bounds(name).expect("it is drawn"))
}

#[gpui::test]
fn the_head_is_as_wide_as_what_it_belongs_to(cx: &mut TestAppContext) {
    for (words, width) in [
        (&[100., 90.][..], 190.),
        (&[200., 90., 150.][..], 290.),
        (&[320.][..], 320.),
    ] {
        let [head, inside, bubble] = drawn(words, cx);
        assert_eq!(bubble.size.width, px(width), "{words:?}");
        assert_eq!(head.size.width, px(width), "{words:?}");
        assert_eq!(head.right(), px(400.), "{words:?}");
        assert_eq!(inside, head, "what is in the head follows it: {words:?}");
        assert_eq!(bubble.origin.y, head.bottom() + px(GAP), "{words:?}");
    }
}

#[gpui::test]
fn the_head_over_a_very_narrow_body_keeps_its_least_width(cx: &mut TestAppContext) {
    let [head, _, bubble] = drawn(&[30.], cx);
    assert_eq!(bubble.size.width, px(30.));
    assert_eq!(head.size.width, px(LEAST));
    assert_eq!(head.right(), bubble.right());
}
