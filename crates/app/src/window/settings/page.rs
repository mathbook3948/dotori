//! The page layout: the sidebar, section heads and the blocks of the shown parts.

use gpui::AnyElement;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::FontWeight;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::window::focus::TabStopExt;
use crate::window::form;
use crate::window::icons::BACK_ICON;
use crate::window::input::TextInput;
use crate::window::motion::GLIDE;
use crate::window::pages;
use crate::window::pages::PANE_TOP;
use crate::window::pages::about_line;
use crate::window::pages::back_head;
use crate::window::pages::back_to_chat;
use crate::window::pages::page_head;
use crate::window::pages::search_field;
use crate::window::pages::searched;
use crate::window::parts::add_button;
use crate::window::parts::icon_button;
use crate::window::theme::Theme;
use crate::window::tokens::PAGE;
use crate::window::tokens::SIDEBAR;
use crate::window::wheel::Scroller;
use crate::words::words;

use super::BackToChat;
use super::Glide;
use super::SettingsView;
use super::sections::Part;
use super::sections::Section;
use super::sections::group_name;

impl SettingsView {
    pub(super) fn section_head(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let head = self.named_head(theme, window, cx);
        if self.section == Section::Connectors && self.picks_connector() {
            return searched(
                head,
                search_field(theme, window, cx, &self.connector_search),
            );
        }
        if self.section == Section::Vault && self.searches_vault(cx) {
            return searched(head, search_field(theme, window, cx, &self.vault_search));
        }
        head
    }

    fn named_head(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let said = &words().settings;
        if self.section == Section::About {
            return div();
        }
        if self.section == Section::Connectors {
            let adding = self
                .connector_form
                .get()
                .filter(|form| form.editing.is_none());
            let title = match adding {
                Some(form) => Some(match form.preset() {
                    Some(preset) => (said.connector_add_named)(preset.title),
                    None => said.add_connector.to_owned(),
                }),
                None => (self.connector_picking && !self.connectors.is_empty())
                    .then(|| said.add_connector.to_owned()),
            };
            if let Some(title) = title {
                let back = pages::tucked(
                    icon_button("connector-back", BACK_ICON, said.back, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, window, cx| {
                            if view.connector_form.get().is_some() {
                                view.cancel_connector(cx);
                                view.pick_connector(window, cx);
                            } else {
                                view.stop_picking_connector(cx);
                            }
                        })),
                );
                return back_head(back, &title, None::<Div>);
            }
        }
        let (about, action) = match self.section {
            Section::Messengers => (Some(about_line(theme, &(said.elsewhere_about)())), None),
            Section::Vault => (Some(about_line(theme, said.vault_about)), None),
            Section::Connectors
                if self
                    .connector_form
                    .get()
                    .is_none_or(|form| form.editing.is_some()) =>
            {
                (
                    Some(about_line(theme, said.connectors_about)),
                    (!self.picks_connector()).then(|| {
                        add_button(theme, "connector-new", said.add_connector)
                            .in_tab_order(theme)
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.pick_connector(window, cx);
                            }))
                            .into_any_element()
                    }),
                )
            }
            Section::Usage => (
                None,
                Some(self.usage_action(theme, window, cx).into_any_element()),
            ),
            _ => (None, None),
        };
        page_head(self.section.label(), about, action)
    }

    pub(super) fn shown_parts(&self) -> Vec<Part> {
        Part::ALL
            .into_iter()
            .filter(|part| part.section() == self.section)
            .collect()
    }

    pub(super) fn section_blocks(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let parts = self.shown_parts();
        let joined =
            |n: usize| n > 0 && n < parts.len() && parts[n].is_rows() && parts[n - 1].is_rows();
        parts
            .iter()
            .copied()
            .enumerate()
            .map(|(n, part)| {
                let block = match part {
                    Part::Identity => self.identity_card(theme, window, cx).into_any_element(),
                    Part::Look => self.look_card(theme, window, cx).into_any_element(),
                    Part::Language => self.language_card(theme, window, cx).into_any_element(),
                    Part::Zone => self.zone_card(theme, window, cx).into_any_element(),
                    Part::Browser => self.browser_card(theme, window, cx).into_any_element(),
                    Part::Login => self.login_card(theme, cx).into_any_element(),
                    Part::Commands => self.commands_card(theme, cx).into_any_element(),
                    Part::Model => self.model_card(theme, window, cx).into_any_element(),
                    Part::SubSessions => {
                        self.sub_sessions_card(theme, window, cx).into_any_element()
                    }
                    Part::Slack => self.slack_card(theme, window, cx).into_any_element(),
                    Part::Telegram => self.telegram_card(theme, window, cx).into_any_element(),
                    Part::Discord => self.discord_card(theme, window, cx).into_any_element(),
                    Part::Connectors => self.connectors_card(theme, window, cx).into_any_element(),
                    Part::Search => self.search_card(theme, window, cx).into_any_element(),
                    Part::Dictation => self.dictation_card(theme, window, cx).into_any_element(),
                    Part::Instructions => {
                        self.instructions_card(theme, window, cx).into_any_element()
                    }
                    Part::Pcs => self.pcs.clone().into_any_element(),
                    Part::Apps => self.apps_card(theme, cx).into_any_element(),
                    Part::Vault => self.vault_card(theme, window, cx).into_any_element(),
                    Part::About => self.about_card(theme, cx).into_any_element(),
                    Part::Usage => self.usage_card(theme).into_any_element(),
                };
                div()
                    .debug_selector(move || part.id().to_owned())
                    .w_full()
                    .max_w(px(PAGE))
                    .mx_auto()
                    .when(!part.draws_own(), |wrap| {
                        form::group(theme, wrap, !joined(n), !joined(n + 1))
                    })
                    .child(block)
                    .into_any_element()
            })
            .collect()
    }

    /// Opens the section `part` is in and scrolls it to the top of the pane, as a link to it does.
    pub(crate) fn go_to(&mut self, part: Part, cx: &mut Context<Self>) {
        self.open_section(part.section(), cx);
        self.glide = Some(Glide { part, began: None });
        cx.notify();
    }

    pub(super) fn step_glide(&mut self, window: &mut Window, now: std::time::Instant) {
        let Some(glide) = self.glide else {
            return;
        };
        self.scroll.stop();
        window.request_animation_frame();
        let Some((began, from)) = glide.began else {
            self.glide = Some(Glide {
                began: Some((now, self.scroll.offset().y)),
                ..glide
            });
            return;
        };
        let to = self
            .shown_parts()
            .iter()
            .position(|shown| *shown == glide.part)
            .and_then(|at| self.scroll.bounds_for_item(at * 2))
            .map(|part| {
                let top = self.scroll.bounds().top() - part.top() + px(PANE_TOP);
                top.clamp(-self.scroll.max_offset().height, px(0.))
            });
        let Some(to) = to else {
            self.glide = None;
            return;
        };
        let elapsed = now.saturating_duration_since(began);
        let moving = GLIDE.moving(elapsed);
        let t = if moving { GLIDE.at(elapsed) } else { 1. };
        crate::window::motion::seen::moving(GLIDE.name, if moving { t } else { 1. });
        let offset = self.scroll.offset();
        self.scroll
            .set_offset(gpui::point(offset.x, from + (to - from) * t));
        if !moving {
            self.glide = None;
        }
    }

    pub(super) fn sidebar(&self, theme: &Theme, cx: &mut Context<Self>) -> Scroller {
        let back = back_to_chat(theme)
            .mb_2()
            .in_tab_order(theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(BackToChat)));
        let mut list = div().flex().flex_col().gap(px(2.)).child(back);
        let mut group = None;
        for section in Section::ALL {
            if group != Some(section.group()) {
                group = Some(section.group());
                list = list.child(group_name(section.group(), theme));
            }
            list = list.child(self.section_item(section, theme, cx));
        }
        self.wheels
            .scroller("sections")
            .flex_none()
            .w(px(SIDEBAR))
            .px_3()
            .pt_1()
            .pb_4()
            .child(list)
    }

    fn section_item(
        &self,
        section: Section,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let chosen = self.section == section;
        div()
            .id(section.id())
            .debug_selector(move || format!("section-{}", section.id()))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(38.))
            .px_3()
            .rounded_md()
            .cursor_pointer()
            .when(chosen, |item| {
                item.bg(theme.bubble).font_weight(FontWeight::SEMIBOLD)
            })
            .when(!chosen, |item| item.hover(|item| item.bg(theme.bubble)))
            .child(
                svg()
                    .path(section.icon())
                    .flex_none()
                    .size(px(17.))
                    .text_color(if chosen { theme.text } else { theme.muted }),
            )
            .child(section.label())
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| view.open_section(section, cx)))
    }

    pub(super) fn text_field(
        placeholder: &'static str,
        text: Option<String>,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        cx.new(|cx| {
            let mut input = TextInput::new(placeholder, cx);
            if let Some(text) = text {
                input.set_text(&text, cx);
            }
            input
        })
    }
}
