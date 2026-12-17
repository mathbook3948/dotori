use gpui::AnyElement;
use gpui::Context;
use gpui::Render;
use gpui::TestAppContext;
use gpui::div;
use gpui::px;

use super::*;
use crate::window::hug::placed;

const ROOM: f32 = 300.;
const WORDS: usize = 12;

fn row(tag: [&'static str; 3]) -> Spaced {
    words().children((0..WORDS).map(move |n| {
        let word = div()
            .min_w_0()
            .child(SharedString::from(format!("wordnumber{n}")));
        placed(match n {
            0 => word.debug_selector(move || tag[0].to_owned()),
            1 => word.debug_selector(move || tag[1].to_owned()),
            n if n == WORDS - 1 => word.debug_selector(move || tag[2].to_owned()),
            _ => word,
        })
    }))
}

const BARE: [&str; 3] = ["bare-0", "bare-1", "bare-last"];
const COLUMN: [&str; 3] = ["column-0", "column-1", "column-last"];
const GROWN: [&str; 3] = ["grown-0", "grown-1", "grown-last"];

fn in_a_card(inner: impl IntoElement) -> AnyElement {
    div()
        .w(px(ROOM))
        .flex()
        .child(
            div()
                .flex()
                .flex_col()
                .w_full()
                .child(div().flex().flex_col().min_w_0().child(inner)),
        )
        .into_any_element()
}

struct Rows;

impl Render for Rows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .child(in_a_card(row(BARE)))
            .child(in_a_card(div().flex().flex_col().child(row(COLUMN))))
            .child(
                div()
                    .w(px(ROOM))
                    .flex()
                    .child(row(GROWN).flex_1())
                    .child(div().w(px(40.)).debug_selector(|| "beside".to_owned())),
            )
    }
}

#[gpui::test]
fn words_wrap_across_the_whole_width_wherever_the_row_stands(cx: &mut TestAppContext) {
    let (_view, cx) = cx.add_window_view(|_, _| Rows);
    cx.run_until_parked();

    for [first, second, last] in [BARE, COLUMN, GROWN] {
        let first = cx.debug_bounds(first).expect("a word is drawn");
        let second = cx.debug_bounds(second).expect("a word is drawn");
        let last = cx.debug_bounds(last).expect("a word is drawn");
        assert!(
            first.size.width > px(40.),
            "a word keeps its width: {first:?}"
        );
        assert_eq!(first.origin.y, second.origin.y, "words share a line");
        assert!(last.origin.y > first.origin.y, "a long row wraps");
        assert!(last.origin.x + last.size.width <= px(ROOM));
    }
    let beside = cx.debug_bounds("beside").expect("drawn");
    let grown = cx.debug_bounds(GROWN[1]).expect("drawn");
    assert_eq!(
        beside.size.width,
        px(40.),
        "a growing row leaves its sibling's room"
    );
    assert!(grown.origin.x + grown.size.width <= beside.origin.x);
}
