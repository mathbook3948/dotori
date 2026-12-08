//! What dotori keeps, each on a wide card over the conversation in the chat window: the facts it
//! remembers and the routines it runs. They are not settings, so they have no list of sections:
//! the side panel and the strip open each one directly, and the card closes back to the
//! conversation by its close button, a click outside it or Escape.

use std::rc::Rc;

use gpui::Context;
use gpui::Entity;
use gpui::FocusHandle;
use gpui::KeyDownEvent;
use gpui::MouseButton;
use gpui::Render;
use gpui::ScrollHandle;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use tokio::sync::mpsc;

use dotori_connectors::channel::app::FromWindow;

use crate::home::Home;
use crate::window::focus::FocusExt;
use crate::window::focus::TabStopExt;
use crate::window::memory::ForgetFact;
use crate::window::memory::MemoryView;
use crate::window::modal::Modal;
use crate::window::pages::PANE_EDGE;
use crate::window::pages::PANE_TOP;
use crate::window::pages::about_line;
use crate::window::pages::page_head;
use crate::window::parts::CLOSE_ICON;
use crate::window::parts::ICON_BUTTON_ICON;
use crate::window::parts::ICON_BUTTON_SIDE;
use crate::window::parts::icon_button;
use crate::window::parts::link_line;
use crate::window::parts::typeface;
use crate::window::routines::RoutinesView;
use crate::window::settings::BackToChat;
use crate::window::settings::Part;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::words::words;

const CARD_WIDTH: f32 = 960.;
const CARD_MARGIN: f32 = 32.;

/// A page of what dotori keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kept {
    Memory,
    Routines,
}

/// Asks the window to show the settings at a part, as a link on a page does.
pub(crate) struct OpenSettings(pub(crate) Part);

/// The memory page and the routines page, on a card that holds the window's focus while it is
/// open. One is open at a time. The memory is read only while its page is in front of the owner.
pub(crate) struct KeptView {
    home: Home,
    say: mpsc::UnboundedSender<FromWindow>,
    page: Kept,
    visible: bool,
    memory: Option<Entity<MemoryView>>,
    routines: Option<Entity<RoutinesView>>,
    ask: Option<Modal>,
    scroll: ScrollHandle,
    focus: FocusHandle,
}

impl gpui::EventEmitter<BackToChat> for KeptView {}
impl gpui::EventEmitter<OpenSettings> for KeptView {}

impl KeptView {
    pub(crate) fn new(
        home: Home,
        say: mpsc::UnboundedSender<FromWindow>,
        page: Kept,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            home,
            say,
            page,
            visible: true,
            memory: None,
            routines: None,
            ask: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
        };
        view.open(page, cx);
        view
    }

    #[cfg(test)]
    pub(crate) fn page(&self) -> Kept {
        self.page
    }

    /// Turns to `page` from its top, making what it shows the first time it is opened.
    pub(crate) fn open(&mut self, page: Kept, cx: &mut Context<Self>) {
        self.page = page;
        self.ask = None;
        match page {
            Kept::Memory if self.memory.is_none() => {
                let memory = cx.new(|cx| MemoryView::new(self.home.clone(), true, cx));
                cx.observe(&memory, |_, _, cx| cx.notify()).detach();
                cx.subscribe(&memory, |view, _, event: &ForgetFact, cx| {
                    view.ask_erase(event.id.clone(), event.text.clone(), cx);
                })
                .detach();
                self.memory = Some(memory);
            }
            Kept::Routines if self.routines.is_none() => {
                let home = self.home.clone();
                self.routines = Some(cx.new(|cx| RoutinesView::new(&home, cx)));
            }
            _ => {}
        }
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        self.show_memory(cx);
        cx.notify();
    }

    /// Whether the page is in front of the owner, which the memory reads only while it is.
    pub(crate) fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        self.show_memory(cx);
        cx.notify();
    }

    fn show_memory(&self, cx: &mut Context<Self>) {
        if let Some(memory) = &self.memory {
            let shown = self.visible && self.page == Kept::Memory;
            memory.update(cx, |memory, cx| memory.set_shown(shown, cx));
        }
    }

    pub(crate) fn ask_erase(&mut self, id: String, text: String, cx: &mut Context<Self>) {
        let said = &words().memory;
        let ask = Modal::new(
            SharedString::from(said.erase_title),
            (
                SharedString::from(said.erase),
                Rc::new(cx.listener(move |view, _, _, cx| view.erase_asked(id.clone(), cx))),
            ),
            cx,
        )
        .line(SharedString::from(text.replace('\n', " ")))
        .decline((
            SharedString::from(words().chat.cancel),
            Rc::new(cx.listener(|view, _, _, cx| view.decline_asked(cx))),
        ));
        self.ask = Some(ask);
        cx.notify();
    }

    fn erase_asked(&mut self, id: String, cx: &mut Context<Self>) {
        self.ask = None;
        let _ = self.say.send(FromWindow::ForgetFact { id });
        self.show_memory(cx);
        cx.notify();
    }

    fn decline_asked(&mut self, cx: &mut Context<Self>) {
        self.ask = None;
        cx.notify();
    }

    fn head(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let close = div()
            .mr(px(-(ICON_BUTTON_SIDE - ICON_BUTTON_ICON) / 2.))
            .child(
                icon_button("kept-close", CLOSE_ICON, words().screen.close, theme)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(BackToChat))),
            );
        let about = match self.page {
            Kept::Memory => self
                .memory
                .as_ref()
                .is_some_and(|memory| !memory.read(cx).remembers_nothing())
                .then(|| about_line(theme, &(words().memory.about)())),
            Kept::Routines => {
                let said = &words().routines;
                let zone = link_line(
                    theme,
                    "zone-general",
                    said.zone_moved,
                    cx.listener(|_, _, _, cx| cx.emit(OpenSettings(Part::Zone))),
                )
                .text_size(px(13.))
                .line_height(px(18.));
                Some(about_line(theme, &(said.caption)()).child(zone))
            }
        };
        let title = match self.page {
            Kept::Memory => words().memory.title,
            Kept::Routines => words().routines.title,
        };
        page_head(title, about, Some(close))
    }
}

impl Render for KeptView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.ask {
            Some(ask) if !ask.focus_handle().contains_focused(window, cx) => {
                window.focus(&ask.focus_handle())
            }
            None if !self.focus.contains_focused(window, cx) => window.focus(&self.focus),
            _ => {}
        }
        let theme = Theme::of(window);
        let body = match self.page {
            Kept::Memory => self.memory.clone().map(|memory| memory.into_any_element()),
            Kept::Routines => self
                .routines
                .clone()
                .map(|routines| routines.into_any_element()),
        };
        let page = match self.page {
            Kept::Memory => "page-memory",
            Kept::Routines => "page-routines",
        };
        let card = div()
            .id("kept-card")
            .debug_selector(|| "kept-card".to_owned())
            .occlude()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(CARD_WIDTH))
            .m(px(CARD_MARGIN))
            .rounded_xl()
            .card(&theme)
            .overflow_hidden()
            .track_focus(&self.focus)
            .holds_tabs(&self.focus)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(BackToChat);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, window, _| window.focus(&view.focus)),
            )
            .child(self.head(&theme, cx))
            .child(
                div()
                    .id("kept")
                    .debug_selector(move || page.to_owned())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(px(PANE_EDGE))
                    .pt(px(PANE_TOP))
                    .pb(px(PANE_EDGE))
                    .children(body),
            );
        div()
            .keyboard_root()
            .relative()
            .size_full()
            .flex()
            .justify_center()
            .font(typeface())
            .text_color(theme.text)
            .text_sm()
            .line_height(px(21.))
            .child(
                div()
                    .id("kept-scrim")
                    .debug_selector(|| "kept-scrim".to_owned())
                    .occlude()
                    .absolute()
                    .inset_0()
                    .bg(theme.scrim)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| cx.emit(BackToChat)),
                    ),
            )
            .child(card)
            .children(
                self.ask
                    .as_ref()
                    .map(|ask| div().absolute().inset_0().child(ask.render(&theme))),
            )
    }
}

#[cfg(test)]
#[path = "kept.test.rs"]
mod tests;
