//! The headings over the facts: a day, or what the facts are about. A heading that holds more
//! than its name opens in place to its other names, its groups and its members, where the owner
//! takes back what tidying joined.

use gpui::AnyElement;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Stateful;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::memory_book::Heading;
use crate::memory_book::Kind;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folded;
use crate::window::icons::BOX_ICON;
use crate::window::icons::BUILDING_ICON;
use crate::window::icons::CHEVRON_ICON;
use crate::window::icons::CHEVRON_UP_ICON;
use crate::window::icons::PEOPLE_ICON;
use crate::window::icons::PERSON_ICON;
use crate::window::icons::PIN_ICON;
use crate::window::icons::SCREEN_ICON;
use crate::window::icons::UNDO_ICON;
use crate::window::line::line;
use crate::window::parts::icon_button;
use crate::window::spaced;
use crate::window::spaced::Spaced;
use crate::window::theme::Theme;
use crate::words::words;

use super::LeaveGroup;
use super::MemoryView;
use super::ROW_ROOM;
use super::SplitAlias;
use super::SplitGroupName;

const ICON: f32 = 16.;

/// The name of a day over the facts dotori learned on it.
pub(super) fn day(theme: &Theme, name: String) -> Div {
    div()
        .debug_selector(|| String::from("memory-day"))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.muted)
        .child(name)
}

/// The heading of the facts that share none.
pub(super) fn rest(theme: &Theme) -> AnyElement {
    div()
        .py_1()
        .text_size(px(16.))
        .line_height(px(24.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.muted)
        .child(words().memory.other)
        .into_any_element()
}

fn icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Person => PERSON_ICON,
        Kind::Organization => BUILDING_ICON,
        Kind::Place => PIN_ICON,
        Kind::Thing => BOX_ICON,
        Kind::Pc => SCREEN_ICON,
        Kind::Group => PEOPLE_ICON,
    }
}

fn boxed(theme: &Theme, title: &'static str) -> Div {
    div().flex().flex_col().child(
        div()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.muted)
            .child(title),
    )
}

fn name_row(selector: String, name: &str) -> Stateful<Div> {
    div()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector.clone())
        .flex()
        .items_center()
        .gap_1()
        .h(px(28.))
        .child(
            div()
                .flex()
                .min_w_0()
                .text_size(px(13.))
                .child(line(name.to_owned())),
        )
}

impl MemoryView {
    pub(super) fn heading(
        &self,
        theme: &Theme,
        heading: &Heading,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = format!("memory-heading-{}", heading.id);
        let more = heading.holds_more();
        let open = self.headings.find(&key, cx);
        let opens = open.as_ref().is_some_and(Folded::opens);
        let name = div()
            .id(SharedString::from(key.clone()))
            .debug_selector({
                let key = key.clone();
                move || key.clone()
            })
            .flex()
            .items_center()
            .gap_2()
            .mx(px(-ROW_ROOM))
            .px(px(ROW_ROOM))
            .py_1()
            .rounded_lg()
            .child(
                svg()
                    .path(icon(heading.kind))
                    .flex_none()
                    .size(px(ICON))
                    .text_color(theme.muted),
            )
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .text_size(px(16.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(line(heading.name.clone())),
            )
            .children(heading.caption.as_ref().map(|caption| {
                div()
                    .flex()
                    .min_w_0()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(line(caption.clone()))
            }))
            .when(more, |name| {
                name.child(
                    svg()
                        .path(if opens { CHEVRON_UP_ICON } else { CHEVRON_ICON })
                        .flex_none()
                        .size(px(ICON))
                        .text_color(theme.muted),
                )
                .cursor_pointer()
                .hover(|name| name.bg(theme.bubble))
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _, _, cx| {
                    if view.headings.opens(&key) {
                        view.headings.close(&key, cx);
                    } else {
                        view.headings.open(key.clone(), (), cx);
                    }
                    cx.notify();
                }))
            });
        div()
            .flex()
            .flex_col()
            .child(name)
            .children(
                open.filter(|_| more)
                    .map(|open| open.body(div().child(self.more(theme, heading, cx)))),
            )
            .into_any_element()
    }

    fn more(&self, theme: &Theme, heading: &Heading, cx: &mut Context<Self>) -> Spaced {
        let said = &words().memory;
        let mut names = boxed(theme, said.alias);
        for (id, name) in &heading.names {
            names = names.child(if heading.kind == Kind::Group {
                self.group_name_row(theme, id, name, cx)
            } else {
                let row = name_row(format!("memory-alias-{id}"), name);
                let id = id.clone();
                row.children(self.can_forget.then(|| {
                    icon_button("memory-split-alias", UNDO_ICON, said.split, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.split_alias(&id, cx);
                        }))
                }))
            });
        }
        let mut groups = boxed(theme, said.groups);
        for (group, others) in &heading.groups {
            groups = groups.child(self.leave_row(
                theme,
                format!("memory-group-{group}"),
                group,
                (&heading.id, group),
                cx,
            ));
            for (id, name) in others {
                groups = groups.child(self.group_name_row(theme, id, name, cx).pl_3());
            }
        }
        let mut members = boxed(theme, said.members);
        for (id, name) in &heading.members {
            members = members.child(self.leave_row(
                theme,
                format!("memory-group-member-{id}"),
                name,
                (id, &heading.name),
                cx,
            ));
        }
        spaced::wrapping()
            .gap_x_8()
            .gap_y_3()
            .pl(px(ICON + 8.))
            .pt_1()
            .pb_3()
            .when(!heading.names.is_empty(), |more| more.child(names))
            .when(!heading.groups.is_empty(), |more| more.child(groups))
            .when(!heading.members.is_empty(), |more| more.child(members))
    }

    fn leave_row(
        &self,
        theme: &Theme,
        selector: String,
        name: &str,
        (entity, group): (&str, &str),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (entity, group) = (entity.to_owned(), group.to_owned());
        name_row(selector, name).children(self.can_forget.then(|| {
            icon_button(
                "memory-leave-group",
                UNDO_ICON,
                words().memory.leave_group,
                theme,
            )
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.leave_group(&entity, &group, cx);
            }))
        }))
    }

    fn group_name_row(
        &self,
        theme: &Theme,
        id: &str,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let row = name_row(format!("memory-group-name-{id}"), name);
        let id = id.to_owned();
        row.children(self.can_forget.then(|| {
            icon_button(
                "memory-split-group-name",
                UNDO_ICON,
                words().memory.split,
                theme,
            )
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.split_group_name(&id, cx);
            }))
        }))
    }

    fn split_group_name(&mut self, id: &str, cx: &mut Context<Self>) {
        for heading in self.book.headings_mut() {
            if heading.kind == Kind::Group {
                heading.names.retain(|(name, _)| name != id);
            }
            for (_, names) in &mut heading.groups {
                names.retain(|(name, _)| name != id);
            }
        }
        cx.emit(SplitGroupName { id: id.to_owned() });
        cx.notify();
    }

    fn leave_group(&mut self, entity: &str, group: &str, cx: &mut Context<Self>) {
        for heading in self.book.headings_mut() {
            if heading.id == entity {
                heading.groups.retain(|(name, _)| name != group);
            }
            if heading.kind == Kind::Group && heading.name == group {
                heading.members.retain(|(member, _)| member != entity);
            }
        }
        cx.emit(LeaveGroup {
            entity: entity.to_owned(),
            group: group.to_owned(),
        });
        cx.notify();
    }

    fn split_alias(&mut self, id: &str, cx: &mut Context<Self>) {
        for heading in self.book.headings_mut() {
            if heading.kind != Kind::Group {
                heading.names.retain(|(alias, _)| alias != id);
            }
        }
        cx.emit(SplitAlias { id: id.to_owned() });
        cx.notify();
    }
}
