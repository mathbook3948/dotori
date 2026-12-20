//! What dotori keeps, each on a wide card over the conversation in the chat window: the facts it
//! remembers, the routines it runs and the skills it learned. They are not settings, so they have no list of sections:
//! the chat window's drawer opens each one directly, and the card closes back to the
//! conversation by its close button, a click outside it or Escape.

use std::rc::Rc;

use dotori_link::window::FromWindow;
use gpui::App;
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
use tokio::sync::mpsc;

use crate::home::Home;
use crate::window::focus::FocusExt;
use crate::window::focus::TabStopExt;
use crate::window::icons::BACK_ICON;
use crate::window::icons::CLOSE_ICON;
use crate::window::icons::TRASH_ICON;
use crate::window::memory::ForgetFact;
use crate::window::memory::LeaveGroup;
use crate::window::memory::MemoryView;
use crate::window::memory::Shown;
use crate::window::memory::SplitAlias;
use crate::window::memory::SplitFact;
use crate::window::memory::SplitGroupName;
use crate::window::modal::Modal;
use crate::window::pages::PANE_EDGE;
use crate::window::pages::PANE_TOP;
use crate::window::pages::about_line;
use crate::window::pages::back_head;
use crate::window::pages::page_head;
use crate::window::pages::searched;
use crate::window::pages::tucked;
use crate::window::parts::ICON_BUTTON_ICON;
use crate::window::parts::ICON_BUTTON_SIDE;
use crate::window::parts::icon_button;
use crate::window::parts::link_line;
use crate::window::parts::typeface;
use crate::window::routines::RoutinesView;
use crate::window::settings::BackToChat;
use crate::window::settings::Part;
use crate::window::skills::AfterEdit;
use crate::window::skills::DiscardEdit;
use crate::window::skills::ForgetSkill;
use crate::window::skills::SkillsView;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::wheel::Wheel;
use crate::window::wheel::scroller;
use crate::words::words;
use gpui::px;

const CARD_WIDTH: f32 = 960.;
const CARD_MARGIN: f32 = 32.;

/// A page of what dotori keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kept {
    Memory,
    Routines,
    Skills,
}

/// What a press asks the kept card to show: a page from its top, or the page with one thing
/// on it opened, as a row of the chat window's drawer asks for the thing it lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Opening {
    Page(Kept),
    Fact(String),
    Routine(String),
    Skill(String),
}

impl Opening {
    /// The page the opening turns to.
    pub(crate) fn page(&self) -> Kept {
        match self {
            Self::Page(page) => *page,
            Self::Fact(_) => Kept::Memory,
            Self::Routine(_) => Kept::Routines,
            Self::Skill(_) => Kept::Skills,
        }
    }
}

impl From<Kept> for Opening {
    fn from(page: Kept) -> Self {
        Self::Page(page)
    }
}

/// Asks the window to show the settings at a part, as a link on a page does.
pub(crate) struct OpenSettings(pub(crate) Part);

/// The memory, routines and skills pages, on a card that holds the window's focus while it is
/// open. One is open at a time. The memory is read only while its page is in front of the owner.
pub(crate) struct KeptView {
    home: Home,
    say: mpsc::UnboundedSender<FromWindow>,
    page: Kept,
    visible: bool,
    memory: Option<Entity<MemoryView>>,
    routines: Option<Entity<RoutinesView>>,
    skills: Option<Entity<SkillsView>>,
    ask: Option<Modal>,
    scroll: Wheel<ScrollHandle>,
    focus: FocusHandle,
}

impl gpui::EventEmitter<BackToChat> for KeptView {}
impl gpui::EventEmitter<OpenSettings> for KeptView {}

impl KeptView {
    pub(crate) fn new(
        home: Home,
        say: mpsc::UnboundedSender<FromWindow>,
        opening: Opening,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            home,
            say,
            page: opening.page(),
            visible: true,
            memory: None,
            routines: None,
            skills: None,
            ask: None,
            scroll: Wheel::new(),
            focus: cx.focus_handle(),
        };
        view.open(opening, cx);
        view
    }

    #[cfg(test)]
    pub(crate) fn page(&self) -> Kept {
        self.page
    }

    /// The one thing open on the page: the fact, the marked routine or the skill.
    #[cfg(test)]
    pub(crate) fn opened(&self, cx: &App) -> Option<String> {
        match self.page {
            Kept::Memory => self.memory.as_ref()?.read(cx).opened().map(str::to_owned),
            Kept::Routines => self.routines.as_ref()?.read(cx).sought().map(str::to_owned),
            Kept::Skills => self
                .skills
                .as_ref()?
                .read(cx)
                .open_name()
                .map(str::to_owned),
        }
    }

    /// Turns to the page `opening` names, from its top, making what it shows the first time it
    /// is opened, and opens there the one thing `opening` names, if any. A bare page shows its
    /// list, so a page left at one thing does not stand in for it.
    pub(crate) fn open(&mut self, opening: impl Into<Opening>, cx: &mut Context<Self>) {
        let opening = opening.into();
        let page = opening.page();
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
                cx.subscribe(&memory, |view, _, event: &SplitFact, _| {
                    let _ = view.say.send(FromWindow::SplitFact {
                        id: event.id.clone(),
                    });
                })
                .detach();
                cx.subscribe(&memory, |view, _, event: &SplitAlias, _| {
                    let _ = view.say.send(FromWindow::SplitAlias {
                        id: event.id.clone(),
                    });
                })
                .detach();
                cx.subscribe(&memory, |view, _, event: &SplitGroupName, _| {
                    let _ = view.say.send(FromWindow::SplitGroupName {
                        id: event.id.clone(),
                    });
                })
                .detach();
                cx.subscribe(&memory, |view, _, event: &LeaveGroup, _| {
                    let _ = view.say.send(FromWindow::LeaveGroup {
                        entity: event.entity.clone(),
                        group: event.group.clone(),
                    });
                })
                .detach();
                self.memory = Some(memory);
            }
            Kept::Routines if self.routines.is_none() => {
                let (home, page) = (self.home.clone(), ScrollHandle::clone(&self.scroll));
                self.routines = Some(cx.new(|cx| RoutinesView::new(&home, page, cx)));
            }
            Kept::Skills if self.skills.is_none() => {
                let page = ScrollHandle::clone(&self.scroll);
                let skills = cx.new(|cx| SkillsView::new(&self.home, page, cx));
                cx.observe(&skills, |_, _, cx| cx.notify()).detach();
                cx.subscribe(&skills, |view, _, event: &DiscardEdit, cx| {
                    view.ask_discard(event.then, cx);
                })
                .detach();
                cx.subscribe(&skills, |view, _, event: &ForgetSkill, cx| {
                    view.ask_remove(event.name.clone(), event.base.clone(), cx);
                })
                .detach();
                self.skills = Some(skills);
            }
            _ => {}
        }
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        match opening {
            Opening::Page(_) => {
                if let Some(routines) = &self.routines {
                    routines.update(cx, |routines, cx| routines.reveal(None, cx));
                }
                if let Some(skills) = &self.skills
                    && page == Kept::Skills
                {
                    skills.update(cx, |skills, cx| skills.go_back(cx));
                }
            }
            Opening::Fact(id) => {
                if let Some(memory) = &self.memory {
                    memory.update(cx, |memory, cx| memory.reveal(id, cx));
                }
            }
            Opening::Routine(key) => {
                if let Some(routines) = &self.routines {
                    routines.update(cx, |routines, cx| routines.reveal(Some(key), cx));
                }
            }
            Opening::Skill(name) => {
                if let Some(skills) = &self.skills {
                    skills.update(cx, |skills, cx| skills.reveal(name, cx));
                }
            }
        }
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

    fn ask_remove(&mut self, name: String, base: String, cx: &mut Context<Self>) {
        let said = &words().skills;
        let ask = Modal::new(
            SharedString::from(said.remove_title),
            (
                SharedString::from(said.remove_ask),
                Rc::new(cx.listener({
                    let name = name.clone();
                    move |view, _, _, cx| view.remove_asked(name.clone(), base.clone(), cx)
                })),
            ),
            cx,
        )
        .line(SharedString::from(name))
        .decline((
            SharedString::from(words().chat.cancel),
            Rc::new(cx.listener(|view, _, _, cx| view.decline_asked(cx))),
        ));
        self.ask = Some(ask);
        cx.notify();
    }

    fn ask_discard(&mut self, then: AfterEdit, cx: &mut Context<Self>) {
        let said = &words().skills;
        let ask = Modal::new(
            SharedString::from(said.discard_title),
            (
                SharedString::from(said.discard),
                Rc::new(cx.listener(move |view, _, _, cx| view.discard_asked(then, cx))),
            ),
            cx,
        )
        .decline((
            SharedString::from(said.keep_editing),
            Rc::new(cx.listener(|view, _, _, cx| view.keep_editing(cx))),
        ));
        self.ask = Some(ask);
        cx.notify();
    }

    fn keep_editing(&mut self, cx: &mut Context<Self>) {
        self.ask = None;
        if let Some(skills) = &self.skills {
            skills.update(cx, |skills, cx| skills.keep_editing(cx));
        }
        cx.notify();
    }

    fn discard_asked(&mut self, then: AfterEdit, cx: &mut Context<Self>) {
        self.ask = None;
        if let Some(skills) = &self.skills {
            skills.update(cx, |skills, cx| skills.discard(then, cx));
        }
        if then == AfterEdit::Chat {
            cx.emit(BackToChat);
        }
        cx.notify();
    }

    fn leave_to_chat(&mut self, cx: &mut Context<Self>) {
        let changed = self.page == Kept::Skills
            && self
                .skills
                .as_ref()
                .is_some_and(|skills| skills.read(cx).changed(cx));
        if changed {
            self.ask_discard(AfterEdit::Chat, cx);
        } else {
            cx.emit(BackToChat);
        }
    }

    fn remove_asked(&mut self, name: String, base: String, cx: &mut Context<Self>) {
        self.ask = None;
        if let Some(skills) = &self.skills {
            skills.update(cx, |skills, cx| skills.remove(&name, &base, cx));
        }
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

    fn head(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let head = self.named_head(theme, cx);
        let search = match self.page {
            Kept::Memory => self.memory.as_ref().and_then(|memory| {
                memory.update(cx, |memory, cx| memory.search_box(theme, window, cx))
            }),
            Kept::Skills => self
                .skills
                .as_ref()
                .and_then(|skills| skills.read(cx).search_box(theme, window, cx)),
            Kept::Routines => None,
        };
        match search {
            Some(search) => searched(head, search),
            None => head,
        }
    }

    fn mapped(&self, cx: &App) -> bool {
        self.page == Kept::Memory
            && self.memory.as_ref().is_some_and(|memory| {
                let memory = memory.read(cx);
                memory.shown_as() == Shown::Map && !memory.remembers_nothing()
            })
    }

    fn named_head(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let close = div()
            .mr(px(-(ICON_BUTTON_SIDE - ICON_BUTTON_ICON) / 2.))
            .child(
                icon_button("kept-close", CLOSE_ICON, words().screen.close, theme)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| view.leave_to_chat(cx))),
            );
        let about = match self.page {
            Kept::Memory => self
                .memory
                .as_ref()
                .is_some_and(|memory| !memory.read(cx).remembers_nothing())
                .then(|| about_line(theme, &(words().memory.about)())),
            Kept::Skills => Some(about_line(theme, &(words().skills.about)())),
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
            Kept::Skills => words().skills.title,
        };
        if self.page == Kept::Memory
            && let Some(memory) = &self.memory
            && let Some(switch) = memory.update(cx, |memory, cx| memory.switch(theme, cx))
        {
            return page_head(
                title,
                about,
                Some(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(switch)
                        .child(close),
                ),
            );
        }
        let open = self
            .skills
            .as_ref()
            .filter(|_| self.page == Kept::Skills)
            .and_then(|skills| skills.read(cx).open_name().map(str::to_owned));
        let Some(name) = open else {
            return page_head(title, about, Some(close));
        };
        let back = tucked(
            icon_button("skill-back", BACK_ICON, words().skills.back, theme)
                .in_tab_order(theme)
                .on_click(cx.listener(|view, _, _, cx| {
                    if let Some(skills) = &view.skills {
                        skills.update(cx, |skills, cx| skills.go_back(cx));
                    }
                })),
        );
        let remove = icon_button("skill-remove", TRASH_ICON, words().skills.remove, theme)
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                let open = view.skills.as_ref().and_then(|skills| {
                    let skills = skills.read(cx);
                    Some((
                        skills.open_name()?.to_owned(),
                        skills.open_base()?.to_owned(),
                    ))
                });
                if let Some((name, base)) = open {
                    view.ask_remove(name, base, cx);
                }
            }));
        let editing = self
            .skills
            .as_ref()
            .is_some_and(|skills| skills.read(cx).is_editing());
        back_head(
            back,
            &name,
            (!editing).then(|| div().flex().items_center().child(remove).child(close)),
        )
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
            Kept::Skills => self.skills.clone().map(|skills| skills.into_any_element()),
        };
        let page = match self.page {
            Kept::Memory => "page-memory",
            Kept::Routines => "page-routines",
            Kept::Skills => "page-skills",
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
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    view.leave_to_chat(cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, window, _| window.focus(&view.focus)),
            )
            .child(self.head(&theme, window, cx))
            .child(if self.mapped(cx) {
                div()
                    .debug_selector(move || page.to_owned())
                    .flex_1()
                    .min_h_0()
                    .px(px(PANE_EDGE))
                    .pt(px(PANE_TOP))
                    .pb(px(PANE_EDGE))
                    .children(body)
                    .into_any_element()
            } else {
                scroller("kept", &self.scroll)
                    .debug_selector(move || page.to_owned())
                    .flex_1()
                    .min_h_0()
                    .px(px(PANE_EDGE))
                    .pt(px(PANE_TOP))
                    .pb(px(PANE_EDGE))
                    .children(body)
                    .into_any_element()
            });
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
                        cx.listener(|view, _, _, cx| view.leave_to_chat(cx)),
                    ),
            )
            .child(card)
            .children(
                self.ask
                    .as_ref()
                    .map(|ask| div().absolute().inset_0().child(ask.render(window, &theme))),
            )
    }
}

#[cfg(test)]
#[path = "kept.test.rs"]
mod tests;
