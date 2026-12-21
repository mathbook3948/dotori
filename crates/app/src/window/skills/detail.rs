//! An opened skill: its details, its files, a file's text, and copying its instructions.

use dotori_mcp::skills;
use dotori_mcp::skills::Entry;
use gpui::ClipboardItem;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::accounts;
use crate::window::focus::TabStopExt;
use crate::window::icons::CHECK_ICON;
use crate::window::icons::CLOSE_ICON;
use crate::window::icons::COPY_ICON;
use crate::window::icons::PENCIL_ICON;
use crate::window::line::Elide;
use crate::window::line::line;
use crate::window::parts::COPIED_FOR;
use crate::window::parts::MONO;
use crate::window::parts::icon_button;
use crate::window::parts::prose_in;
use crate::window::pinned::pinned;
use crate::window::rich::rich;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Mark;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::words::words;

use super::AfterEdit;
use super::Detail;
use super::SkillsView;
use super::body_box;

const BODY_HEAD: f32 = 28.;
const SECTION_GAP: f32 = 32.;
const DETAIL_LABEL: f32 = 72.;

fn site_cell(theme: &Theme, mark: &Mark, host: &str) -> gpui::AnyElement {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap_3()
        .child(table::mark_tile(theme, mark))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.))
                .child(line(host.to_owned())),
        )
        .into_any_element()
}

impl SkillsView {
    fn view_file(&mut self, path: &str, cx: &mut Context<Self>) {
        if let Some(detail) = &mut self.open {
            if detail.viewing.opens(path) {
                detail.viewing.close(path, cx);
            } else {
                detail.viewing.open(path.to_owned(), (), cx);
            }
        }
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = &mut self.open else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(detail.skill.body.clone()));
        detail.copied = true;
        detail._uncopy = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = view.update(cx, |view, cx| {
                if let Some(detail) = &mut view.open {
                    detail.copied = false;
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn detail(
        &self,
        detail: &Detail,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let said = &words().skills;
        self.selection.begin(theme.selection.into());
        let site = detail.skill.origin.as_deref().map(|origin| {
            let mark = self
                .shelf
                .as_ref()
                .and_then(|shelf| shelf.mark(&detail.skill))
                .unwrap_or_else(|| Mark::picture_or_letter(None, &accounts::host(origin)));
            div()
                .debug_selector(|| "skill-site".to_owned())
                .flex()
                .items_center()
                .gap_4()
                .child(
                    div()
                        .flex_none()
                        .w(px(DETAIL_LABEL))
                        .text_xs()
                        .text_color(theme.muted)
                        .child(said.site),
                )
                .child(site_cell(theme, &mark, &accounts::host(origin)))
        });
        let description = prose_in(&detail.skill.description, Some(&self.selection.pen(0)));
        let body = match &detail.edit {
            Some(edit) => self.editor(edit, theme, window, cx),
            None => body_box(
                theme,
                None,
                window,
                div()
                    .debug_selector(|| "skill-body".to_owned())
                    .w_full()
                    .child(rich(&detail.skill.body, theme, &self.selection.pen(1))),
            ),
        };
        let tools = match &detail.edit {
            None => div()
                .when(!detail.skill.confirmed, |tools| {
                    tools.child(
                        icon_button("skill-confirm", CHECK_ICON, said.confirm, theme)
                            .in_tab_order(theme)
                            .on_click(cx.listener(|view, _, _, cx| view.confirm(cx))),
                    )
                })
                .child(
                    icon_button(
                        "skill-copy",
                        if detail.copied { CHECK_ICON } else { COPY_ICON },
                        said.copy,
                        theme,
                    )
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| view.copy(cx))),
                )
                .child(
                    icon_button("skill-edit", PENCIL_ICON, said.edit, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| view.begin_edit(cx))),
                ),
            Some(_) => div()
                .child(
                    icon_button("skill-save", CHECK_ICON, said.save, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| view.save(cx))),
                )
                .child(
                    icon_button("skill-cancel", CLOSE_ICON, said.cancel, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| view.leave(AfterEdit::Read, cx))),
                ),
        };
        let tools = pinned(
            &self.page,
            div().flex().justify_end().pr_0p5().child(
                tools
                    .debug_selector(|| "skill-tools".to_owned())
                    .block_mouse_except_scroll()
                    .flex()
                    .items_center()
                    .gap_1()
                    .h(px(BODY_HEAD))
                    .pl_1()
                    .rounded_md()
                    .bg(theme.surface),
            ),
        )
        .absolute()
        .inset_0();
        let label = |text: &'static str| {
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted)
                .child(text)
        };
        let files = self.files(detail, theme, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(SECTION_GAP))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(21.))
                            .child(description),
                    )
                    .children(site),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .h(px(BODY_HEAD))
                            .child(label(said.body_title)),
                    )
                    .child(body)
                    .child(tools),
            )
            .children(files)
    }

    fn files(&self, detail: &Detail, theme: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let others: Vec<(usize, &Entry)> = detail
            .skill
            .files
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.path != skills::MAIN)
            .collect();
        if others.is_empty() {
            return None;
        }
        let rows = others
            .into_iter()
            .map(|(n, entry)| {
                let path = entry.path.clone();
                let viewed = detail.viewing.find(&path, cx);
                let text = |_: &()| {
                    div().child(
                        div()
                            .debug_selector(move || format!("skill-file-text-{n}"))
                            .rounded_lg()
                            .bg(theme.canvas)
                            .px_4()
                            .py_3()
                            .font_family(MONO)
                            .text_size(px(12.5))
                            .line_height(px(19.))
                            .child(prose_in(&entry.text, Some(&self.selection.pen(2 + n)))),
                    )
                };
                Row::new(
                    format!("skill-file-{n}"),
                    vec![
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(MONO)
                            .text_size(px(12.5))
                            .child(line(SharedString::from(path.clone())).elide(Elide::Path))
                            .into_any_element(),
                    ],
                )
                .opens(cx.listener(move |view, _, _, cx| view.view_file(&path, cx)))
                .folds(viewed, text)
            })
            .collect();
        Some(div().child(table(
            theme,
            &[Column {
                name: words().skills.files_title,
                width: Width::Rest,
            }],
            rows,
        )))
    }
}
