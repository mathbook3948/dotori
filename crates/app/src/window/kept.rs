//! What dotori keeps, each on a page of its own in the chat window: the facts it remembers and
//! the routines it runs. They are not settings, so they have no list of sections: the side panel
//! and the strip open each page directly, and the page leads back to the conversation.

use std::rc::Rc;

use gpui::Context;
use gpui::Entity;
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
use crate::window::chrome::TOP_HEIGHT;
use crate::window::focus::FocusExt;
use crate::window::focus::TabStopExt;
use crate::window::memory::ForgetFact;
use crate::window::memory::MemoryView;
use crate::window::modal::Modal;
use crate::window::pages::PANE_EDGE;
use crate::window::pages::PANE_TOP;
use crate::window::pages::about_line;
use crate::window::pages::back_to_chat;
use crate::window::pages::page_head;
use crate::window::parts::link_line;
use crate::window::parts::typeface;
use crate::window::routines::RoutinesView;
use crate::window::settings::BackToChat;
use crate::window::settings::Part;
use crate::window::theme::Theme;
use crate::window::tokens::COLUMN;
use crate::words::words;

/// A page of what dotori keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kept {
    Memory,
    Routines,
}

/// Asks the window to show the settings at a part, as a link on a page does.
pub(crate) struct OpenSettings(pub(crate) Part);

/// The memory page and the routines page. One is open at a time. The memory is read only while
/// its page is in front of the owner.
pub(crate) struct KeptView {
    home: Home,
    say: mpsc::UnboundedSender<FromWindow>,
    page: Kept,
    visible: bool,
    memory: Option<Entity<MemoryView>>,
    routines: Option<Entity<RoutinesView>>,
    ask: Option<Modal>,
    scroll: ScrollHandle,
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
        match self.page {
            Kept::Memory => {
                let about = self
                    .memory
                    .as_ref()
                    .is_some_and(|memory| !memory.read(cx).remembers_nothing())
                    .then(|| about_line(theme, &(words().memory.about)()));
                page_head(words().memory.title, about, None::<gpui::Div>)
            }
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
                page_head(
                    said.title,
                    Some(about_line(theme, &(said.caption)()).child(zone)),
                    None::<gpui::Div>,
                )
            }
        }
    }
}

impl Render for KeptView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(ask) = &self.ask
            && !ask.focus_handle().contains_focused(window, cx)
        {
            window.focus(&ask.focus_handle());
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
        div()
            .on_mouse_down(MouseButton::Left, |_, window, _| window.blur())
            .keyboard_root()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .font(typeface())
            .bg(theme.canvas)
            .text_color(theme.text)
            .text_sm()
            .line_height(px(21.))
            .child(
                div().flex_none().px_3().pt_1().pb_2().child(
                    back_to_chat(&theme)
                        .in_tab_order(&theme)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(BackToChat))),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .rounded_t(px(16.))
                    .bg(theme.surface)
                    .child(
                        div().flex().justify_center().child(
                            div()
                                .w_full()
                                .max_w(px(COLUMN + 2. * PANE_EDGE))
                                .child(self.head(&theme, cx)),
                        ),
                    )
                    .child(
                        div()
                            .id("kept")
                            .debug_selector(move || page.to_owned())
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .w_full()
                                    .max_w(px(COLUMN + 2. * PANE_EDGE))
                                    .px(px(PANE_EDGE))
                                    .pt(px(PANE_TOP))
                                    .pb(px(PANE_EDGE))
                                    .children(body),
                            ),
                    ),
            )
            .children(self.ask.as_ref().map(|ask| {
                div()
                    .absolute()
                    .top(px(-TOP_HEIGHT))
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .child(ask.render(&theme))
            }))
    }
}

#[cfg(test)]
#[path = "kept.test.rs"]
mod tests;
