use std::cell::Cell;
use std::rc::Rc;

use gpui::DispatchPhase;
#[cfg(target_os = "windows")]
use gpui::Modifiers;
use gpui::TestAppContext;
use gpui::VisualTestContext;
use gpui::canvas;
use gpui::point;
use gpui::px;

use super::*;
use crate::window::theme::Theme;

struct Strip {
    heard: Rc<Cell<usize>>,
    frame: Option<Frame>,
}

impl Render for Strip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let heard = self.heard.clone();
        div()
            .size_full()
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let heard = heard.clone();
                        window.on_mouse_event(move |_: &MouseDownEvent, phase, _, _| {
                            if phase == DispatchPhase::Bubble {
                                heard.set(heard.get() + 1);
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(self.frame.unwrap_or_else(|| Frame::of(window)).strip(
                &Theme::of(window),
                div(),
                div(),
            ))
    }
}

#[cfg(target_os = "windows")]
#[gpui::test]
fn on_windows_every_press_on_the_strip_is_left_to_the_system(cx: &mut TestAppContext) {
    let heard = Rc::new(Cell::new(0));
    let (_, cx) = cx.add_window_view(|_, _| Strip {
        heard: heard.clone(),
        frame: None,
    });
    let on_strip = point(px(200.), px(TOP_HEIGHT / 2.));

    for click_count in [1, 2] {
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: on_strip,
            modifiers: Modifiers::none(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_mouse_up(on_strip, MouseButton::Left, Modifiers::none());
    }

    assert_eq!(
        heard.get(),
        2,
        "the system moves the window on one press and fills the screen on two only if they pass"
    );
}

fn framed(maximized: bool, cx: &mut TestAppContext) -> &mut VisualTestContext {
    let frame = Frame {
        drawn: true,
        tiling: Tiling::default(),
        maximized,
        bare: false,
        leading: false,
    };
    let (_, cx) = cx.add_window_view(|_, _| Strip {
        heard: Rc::new(Cell::new(0)),
        frame: Some(frame),
    });
    cx.run_until_parked();
    cx
}

#[gpui::test]
fn a_press_thrown_into_the_top_right_corner_of_a_full_screen_window_lands_on_close(
    cx: &mut TestAppContext,
) {
    let cx = framed(true, cx);
    let width = cx.update(|window, _| window.viewport_size().width);
    let close = cx.debug_bounds("close-reach").expect("drawn");

    assert!(
        close.contains(&point(width - px(0.5), px(0.5))),
        "the screen's very corner pixel is the close button's, not {close:?} in a window {width:?} wide"
    );
}

#[gpui::test]
fn the_window_buttons_take_presses_on_the_strip_with_no_gap_between_them(cx: &mut TestAppContext) {
    let cx = framed(true, cx);
    let bounds = ["minimize", "maximize", "close"].map(|id| {
        cx.debug_bounds(format!("{id}-reach").leak())
            .expect("drawn")
    });

    for pair in bounds.windows(2) {
        assert_eq!(pair[0].right(), pair[1].left(), "{pair:?}");
    }
    for reach in bounds {
        assert_eq!(reach.top(), px(0.), "{reach:?} reaches the top edge");
        assert_eq!(reach.size.height, px(TOP_HEIGHT), "{reach:?}");
    }
}

#[gpui::test]
fn the_window_buttons_draw_where_they_did_whatever_they_reach(cx: &mut TestAppContext) {
    let cx = framed(true, cx);
    let width = cx.update(|window, _| window.viewport_size().width);
    let close = cx.debug_bounds("close").expect("drawn");
    let maximize = cx.debug_bounds("maximize").expect("drawn");

    assert_eq!(close.top(), px(BUTTON_INSET));
    assert_eq!(width - close.right(), px(BUTTON_INSET));
    assert_eq!(close.left() - maximize.right(), px(BUTTON_GAP));
}

#[cfg(target_os = "windows")]
#[gpui::test]
fn on_windows_the_top_edge_of_a_window_that_does_not_fill_the_screen_stays_for_resizing(
    cx: &mut TestAppContext,
) {
    let cx = framed(false, cx);
    let close = cx.debug_bounds("close-reach").expect("drawn");

    assert_eq!(close.top(), px(RESIZE_MARGIN));
}
