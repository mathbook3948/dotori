//! The side panel beside the graph for what the owner picked on it: a person, place or thing
//! with its other names and groups, or a group with its members.

use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Stateful;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::window::focus::TabStopExt;
use crate::window::line::line;
use crate::window::memory_map::GroupPicked;
use crate::window::memory_map::MapView;
use crate::window::memory_map::Named;
use crate::window::parts::CLOSE_ICON;
use crate::window::parts::UNDO_ICON;
use crate::window::parts::icon_button;
use crate::window::parts::prose;
use crate::window::theme::Theme;
use crate::words::words;

use super::LINE;
use super::LeaveGroup;
use super::MemoryView;
use super::PANEL;
use super::SplitAlias;
use super::SplitGroupName;

fn name_row(theme: &Theme, selector: String, name: SharedString) -> Stateful<Div> {
    div()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector.clone())
        .w_full()
        .flex()
        .items_center()
        .gap_2()
        .child(name_line(theme, name))
}

fn name_line(theme: &Theme, name: SharedString) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .text_xs()
        .text_color(theme.text)
        .child(line(name))
}

fn boxed(theme: &Theme, title: &'static str) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_1()
        .px_3()
        .py_2()
        .rounded_lg()
        .bg(theme.canvas)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted)
                .child(title),
        )
}

impl MemoryView {
    pub(super) fn mapped(
        &self,
        theme: &Theme,
        map: Entity<MapView>,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .gap_4()
            .size_full()
            .child(div().flex_1().min_w_0().h_full().child(map))
            .children(
                self.picked
                    .as_ref()
                    .map(|picked| self.panel(theme, picked, cx)),
            )
            .children(
                self.picked_entity
                    .as_ref()
                    .map(|named| self.entity_panel(theme, named, cx)),
            )
            .children(
                self.picked_group
                    .as_ref()
                    .map(|group| self.group_panel(theme, group, cx)),
            )
    }

    fn group_panel(&self, theme: &Theme, group: &GroupPicked, cx: &mut Context<Self>) -> Div {
        let said = &words().memory;
        let close = icon_button("memory-map-close-group", CLOSE_ICON, said.close_fact, theme)
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _, _, cx| {
                if let Some(map) = &view.map {
                    map.update(cx, |map, cx| map.choose_fact(None, cx));
                }
                view.picked_group = None;
                cx.notify();
            }));
        let mut names = boxed(theme, said.alias);
        for (id, name) in &group.names {
            let mut row = name_row(theme, format!("memory-group-name-{id}"), name.clone());
            if self.can_forget {
                let id = id.clone();
                row = row.child(
                    icon_button("memory-split-group-name", UNDO_ICON, said.split, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.split_group_name(&id, cx);
                        })),
                );
            }
            names = names.child(row);
        }
        let mut members = boxed(theme, said.members);
        for (id, name) in &group.members {
            let picked = id.clone();
            let mut row = div()
                .id(SharedString::from(format!("memory-group-member-row-{id}")))
                .w_full()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .id(SharedString::from(format!("memory-group-member-{id}")))
                        .debug_selector({
                            let selector = format!("memory-group-member-{id}");
                            move || selector.clone()
                        })
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .py_0p5()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|row| row.bg(theme.bubble))
                        .child(name_line(theme, name.clone()))
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(map) = &view.map {
                                map.update(cx, |map, cx| map.choose_entity(&picked, cx));
                            }
                        })),
                );
            if self.can_forget {
                let (entity, group) = (id.clone(), group.name.to_string());
                row = row.child(
                    icon_button("memory-group-leave", UNDO_ICON, said.leave_group, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.leave_group(&entity, &group, cx);
                        })),
                );
            }
            members = members.child(row);
        }
        div()
            .debug_selector(|| "memory-map-group-panel".to_owned())
            .flex_none()
            .w(px(PANEL))
            .h_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div().flex().flex_col().flex_1().min_w_0().pt_1().child(
                            div()
                                .text_size(px(15.))
                                .line_height(px(LINE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(prose(&group.name)),
                        ),
                    )
                    .child(close),
            )
            .when(!group.names.is_empty(), |panel| panel.child(names))
            .when(!group.members.is_empty(), |panel| panel.child(members))
    }

    fn split_group_name(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(group) = &mut self.picked_group {
            group.names.retain(|(name, _)| name != id);
        }
        cx.emit(SplitGroupName { id: id.to_owned() });
        cx.notify();
    }

    fn entity_panel(&self, theme: &Theme, named: &Named, cx: &mut Context<Self>) -> Div {
        let said = &words().memory;
        let close = icon_button(
            "memory-map-close-entity",
            CLOSE_ICON,
            said.close_fact,
            theme,
        )
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, _, cx| {
            if let Some(map) = &view.map {
                map.update(cx, |map, cx| map.choose_fact(None, cx));
            }
            view.picked_entity = None;
            cx.notify();
        }));
        let mut names = boxed(theme, said.alias);
        for (id, name) in &named.aliases {
            let mut row = name_row(theme, format!("memory-alias-{id}"), name.clone());
            if self.can_forget {
                let id = id.clone();
                row = row.child(
                    icon_button("memory-split-alias", UNDO_ICON, said.split, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.split_alias(&id, cx);
                        })),
                );
            }
            names = names.child(row);
        }
        let mut groups = boxed(theme, said.groups);
        for group in &named.groups {
            let mut row = name_row(theme, format!("memory-group-{group}"), group.clone());
            if self.can_forget {
                let (entity, group) = (named.id.clone(), group.to_string());
                row = row.child(
                    icon_button("memory-leave-group", UNDO_ICON, said.leave_group, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.leave_group(&entity, &group, cx);
                        })),
                );
            }
            groups = groups.child(row);
        }
        let mut facts = boxed(theme, said.fact_column);
        for (id, text) in &named.facts {
            let picked = id.clone();
            facts = facts.child(
                div()
                    .id(SharedString::from(format!("memory-entity-fact-{id}")))
                    .debug_selector({
                        let selector = format!("memory-entity-fact-{id}");
                        move || selector.clone()
                    })
                    .flex()
                    .py_0p5()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|row| row.bg(theme.bubble))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme.text)
                            .child(prose(text)),
                    )
                    .in_tab_order(theme)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(map) = &view.map {
                            map.update(cx, |map, cx| map.pick_fact(&picked, cx));
                        }
                    })),
            );
        }
        div()
            .debug_selector(|| "memory-map-entity-panel".to_owned())
            .flex_none()
            .w(px(PANEL))
            .h_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div().flex().flex_col().flex_1().min_w_0().pt_1().child(
                            div()
                                .text_size(px(15.))
                                .line_height(px(LINE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(prose(&named.name)),
                        ),
                    )
                    .child(close),
            )
            .when(!named.aliases.is_empty(), |panel| panel.child(names))
            .when(!named.groups.is_empty(), |panel| panel.child(groups))
            .when(!named.facts.is_empty(), |panel| {
                panel.child(
                    self.wheels
                        .scroller("memory-entity-facts")
                        .flex_1()
                        .min_h_0()
                        .child(facts),
                )
            })
    }

    fn leave_group(&mut self, entity: &str, group: &str, cx: &mut Context<Self>) {
        if let Some(named) = &mut self.picked_entity {
            named.groups.retain(|held| held.as_ref() != group);
        }
        if let Some(picked) = &mut self.picked_group
            && picked.name.as_ref() == group
        {
            picked.members.retain(|(member, _)| member != entity);
        }
        cx.emit(LeaveGroup {
            entity: entity.to_owned(),
            group: group.to_owned(),
        });
        cx.notify();
    }

    fn split_alias(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(named) = &mut self.picked_entity {
            named.aliases.retain(|(alias, _)| alias != id);
        }
        cx.emit(SplitAlias { id: id.to_owned() });
        cx.notify();
    }
}
