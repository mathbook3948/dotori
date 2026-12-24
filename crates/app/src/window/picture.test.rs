use gpui::bounds;

use super::*;

fn room() -> Bounds<Pixels> {
    bounds(point(px(0.), px(0.)), size(px(880.), px(640.)))
}

fn near(a: Pixels, b: Pixels) -> bool {
    (a - b).abs() < px(0.01)
}

#[test]
fn a_large_picture_fits_clear_of_the_strip_and_the_buttons_and_a_small_one_keeps_its_size() {
    let room = room();
    let frame = frame(room);
    for natural in [
        size(px(4000.), px(1000.)),
        size(px(1000.), px(4000.)),
        size(px(3000.), px(3000.)),
    ] {
        let placed = Look::FITTED.placed(natural, room);
        assert!(placed.left() >= frame.left() - px(0.01), "{natural:?}");
        assert!(placed.right() <= frame.right() + px(0.01), "{natural:?}");
        assert!(placed.top() >= frame.top() - px(0.01), "{natural:?}");
        assert!(placed.bottom() <= frame.bottom() + px(0.01), "{natural:?}");
        assert!(
            near(placed.size.width, frame.size.width)
                || near(placed.size.height, frame.size.height),
            "it takes all the room one way: {natural:?}"
        );
        assert!(
            near(
                placed.size.width * (natural.height / natural.width),
                placed.size.height
            ),
            "it keeps its shape: {natural:?}"
        );
    }
    let small = size(px(120.), px(80.));
    assert_eq!(Look::FITTED.placed(small, room).size, small);
}

#[test]
fn zooming_keeps_what_is_under_the_pointer_there() {
    let room = room();
    let natural = size(px(3000.), px(2000.));
    let fitted = Look::FITTED.placed(natural, room);
    let around = fitted.origin + point(fitted.size.width * 0.25, fitted.size.height * 0.75);

    let closer = Look::FITTED.zoomed(2., around, natural, room);

    let placed = closer.placed(natural, room);
    assert!(near(placed.size.width, fitted.size.width * 2.));
    assert!(near(placed.left() + placed.size.width * 0.25, around.x));
    assert!(near(placed.top() + placed.size.height * 0.75, around.y));
}

#[test]
fn a_picture_gets_no_smaller_than_it_fits_and_no_larger_than_a_few_times_its_pixels() {
    let room = room();
    let natural = size(px(3000.), px(2000.));
    let middle = frame(room).center();

    assert_eq!(
        Look::FITTED.zoomed(0.5, middle, natural, room),
        Look::FITTED
    );
    let closest = Look::FITTED.zoomed(1000., middle, natural, room);
    assert!(near(
        closest.placed(natural, room).size.width,
        natural.width * MOST
    ));
    let back = closest.zoomed(0.0001, point(px(10.), px(10.)), natural, room);
    assert_eq!(back, Look::FITTED, "fitting puts it back in the middle");
}

#[test]
fn a_picture_is_dragged_only_as_far_as_it_has_more_to_show() {
    let room = room();
    let frame = frame(room);
    let natural = size(px(3000.), px(2000.));
    assert_eq!(
        Look::FITTED.moved(point(px(50.), px(50.)), natural, room),
        Look::FITTED,
        "a picture that fits stays where it is"
    );

    let closer = Look::FITTED.zoomed(2., frame.center(), natural, room);
    let far = closer.moved(point(px(5000.), px(-5000.)), natural, room);

    let placed = far.placed(natural, room);
    assert!(near(placed.left(), frame.left()), "its left edge shows");
    assert!(near(placed.bottom(), frame.bottom()), "and its bottom edge");
}

#[test]
fn a_press_goes_closer_to_the_pictures_own_pixels_and_the_next_one_back() {
    let room = room();
    let natural = size(px(3000.), px(2000.));
    let at = frame(room).center();

    let closer = Look::FITTED.pressed(at, natural, room);

    assert!(closer.close());
    assert!(near(closer.placed(natural, room).size.width, natural.width));
    assert_eq!(closer.pressed(at, natural, room), Look::FITTED);

    let small = size(px(120.), px(80.));
    let closer = Look::FITTED.pressed(at, small, room);
    assert!(near(closer.placed(small, room).size.width, px(240.)));
}
