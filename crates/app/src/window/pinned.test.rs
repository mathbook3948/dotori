use gpui::bounds;
use gpui::point;
use gpui::px;
use gpui::size;

use super::*;

fn rows(top: f32, height: f32) -> Bounds<Pixels> {
    bounds(point(px(0.), px(top)), size(px(100.), px(height)))
}

#[test]
fn a_pin_stays_in_its_place_until_the_view_scrolls_past_it() {
    assert_eq!(
        pinned_top(rows(200., 500.), rows(100., 400.), px(28.)),
        px(200.)
    );
}

#[test]
fn a_pin_holds_to_the_top_of_the_view_while_its_holder_is_in_sight() {
    assert_eq!(
        pinned_top(rows(200., 500.), rows(350., 400.), px(28.)),
        px(350.)
    );
}

#[test]
fn a_pin_leaves_with_the_bottom_of_its_holder() {
    assert_eq!(
        pinned_top(rows(200., 500.), rows(690., 400.), px(28.)),
        px(672.)
    );
}
