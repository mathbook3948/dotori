use gpui::App;
use gpui::Bounds;
use gpui::Context;
use gpui::Entity;
use gpui::Focusable;
use gpui::SharedString;
use gpui::Task;
use gpui::TitlebarOptions;
use gpui::Window;
use gpui::WindowBounds;
use gpui::WindowDecorations;
use gpui::WindowHandle;
use gpui::WindowOptions;
use gpui::div;
use gpui::prelude::*;
use gpui::size;

use crate::window::Title;
use crate::window::chrome;
use crate::window::chrome::Frame;
use crate::window::focus::FocusExt;
use crate::window::parts::typeface;
use crate::window::screen::ScreenView;
use crate::window::theme::Theme;
use crate::words::words;
use gpui::px;

/// The window dotori's browser shows in when the owner has something to do there. It opens from
/// a card in the chat and closes when the owner is done.
pub(crate) struct BrowserWindow {
    screen: Entity<ScreenView>,
    title: Title,
}

impl Render for BrowserWindow {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.title.keep(window);
        let theme = Theme::of(window);
        let frame = Frame::of(window);
        frame.resizable(
            div()
                .size_full()
                .font(typeface())
                .bg(theme.canvas)
                .text_color(theme.text)
                .text_sm()
                .keyboard_root()
                .child(self.screen.clone()),
        )
    }
}

/// Where the browser window stands. An opening window comes a frame later, and dropping the
/// state while it opens cancels it.
#[derive(Default)]
pub(crate) enum Browser {
    #[default]
    Closed,
    Opening {
        _until_open: Task<()>,
    },
    Open(WindowHandle<BrowserWindow>),
}

impl Browser {
    pub(crate) fn window(&self) -> Option<WindowHandle<BrowserWindow>> {
        match self {
            Browser::Open(open) => Some(*open),
            Browser::Closed | Browser::Opening { .. } => None,
        }
    }
}

/// Brings the open browser window to the front, and hands the browser to the owner when `take`
/// is set. False when the window is gone.
pub(crate) fn raise(
    open: WindowHandle<BrowserWindow>,
    screen: &Entity<ScreenView>,
    take: bool,
    cx: &mut App,
) -> bool {
    open.update(cx, |_, window, cx| {
        window.activate_window();
        if take {
            screen.update(cx, |screen, cx| screen.take_over(window, cx));
        }
    })
    .is_ok()
}

/// Opens the browser window, and hands the browser to the owner when `take` is set. The window
/// going away, however it closes, tells dotori the owner is done.
pub(crate) fn open(
    screen: &Entity<ScreenView>,
    take: bool,
    cx: &mut App,
) -> Task<gpui::Result<WindowHandle<BrowserWindow>>> {
    let bounds = Bounds::centered(None, size(px(1040.), px(720.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(480.), px(360.))),
        titlebar: Some(TitlebarOptions {
            title: Some(SharedString::from(browser_title())),
            appears_transparent: true,
            traffic_light_position: Some(chrome::traffic_lights()),
        }),
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some(String::from("dotori")),
        ..WindowOptions::default()
    };
    let screen = screen.clone();
    cx.open_window(options, move |window, cx| {
        if take {
            screen.update(cx, |screen, cx| screen.take_over(window, cx));
        }
        window.focus(&screen.focus_handle(cx), cx);
        cx.new(|cx| {
            cx.observe_window_appearance(window, |_, _, cx| cx.notify())
                .detach();
            cx.on_release(|closed: &mut BrowserWindow, cx| {
                closed.screen.read(cx).window_closed();
            })
            .detach();
            BrowserWindow {
                screen,
                title: Title::new(browser_title),
            }
        })
    })
}

fn browser_title() -> String {
    (words().common.browser_title)()
}
