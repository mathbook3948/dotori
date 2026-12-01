//! The instructions card of the memory section: the rules the assistant keeps in every reply,
//! one per line, which the owner adds, changes and removes here. It is part of the settings view
//! and saves the way its fields do, when the owner presses Enter or leaves the field. The main
//! session and other PCs change the instructions too, so the card reads them again whenever the
//! settings change.

use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::Focusable;
use gpui::SharedString;
use gpui::Subscription;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use super::SettingsView;
use super::inline_field;
use crate::instructions;
use crate::instructions::MAX_LENGTH;
use crate::instructions::MAX_LINES;
use crate::instructions::Refused;
use crate::settings;
use crate::settings::Settings;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::parts::PENCIL_ICON;
use crate::window::parts::PLUS_ICON;
use crate::window::parts::TRASH_ICON;
use crate::window::parts::prose;
use crate::window::theme::Theme;
use crate::words::words;

const LOOK_EVERY: Duration = Duration::from_secs(1);

/// The field a refusal belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    Adding,
    Editing,
}

/// Why the last change did not go through, and the field it belongs to, if any.
pub(super) struct Refusal {
    pub(super) field: Option<Field>,
    pub(super) words: SharedString,
}

/// The line the owner is changing: what it read, and the field it is changed in.
pub(super) struct Editing {
    pub(super) was: String,
    pub(super) input: Entity<TextInput>,
    _left: Subscription,
}

/// What the instructions card holds.
pub(super) struct Instructions {
    pub(super) shown: Vec<String>,
    seen: Option<i64>,
    pub(super) adding: Entity<TextInput>,
    pub(super) editing: Option<Editing>,
    pub(super) refused: Option<Refusal>,
    _reread: Task<()>,
}

impl Instructions {
    pub(super) fn of(settings: &Settings, path: PathBuf, cx: &mut Context<SettingsView>) -> Self {
        let adding = cx.new(|cx| TextInput::new(words().settings.instruction_example, cx));
        let reread = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(LOOK_EVERY).await;
                let looked = {
                    let path = path.clone();
                    cx.background_executor()
                        .spawn(async move { settings::changes(&path) })
                        .await
                };
                let Ok(seen) = view.update(cx, |view, _| view.instructions.seen) else {
                    return;
                };
                if looked.is_none() || looked == seen {
                    continue;
                }
                let read = {
                    let path = path.clone();
                    cx.background_executor()
                        .spawn(async move { instructions::read(&path) })
                        .await
                };
                let took = view.update(cx, |view, cx| {
                    view.instructions.seen = looked;
                    if let Ok(lines) = read
                        && lines != view.instructions.shown
                    {
                        view.instructions.shown = lines;
                        cx.notify();
                    }
                });
                if took.is_err() {
                    return;
                }
            }
        });
        Self {
            shown: settings.instructions.clone(),
            seen: None,
            adding,
            editing: None,
            refused: None,
            _reread: reread,
        }
    }
}

fn refusal_words(refused: &Refused) -> SharedString {
    let said = &words().settings;
    match refused {
        Refused::Empty => SharedString::default(),
        Refused::TooLong => (said.instruction_too_long)(MAX_LENGTH).into(),
        Refused::Full => (said.instructions_full)(MAX_LINES).into(),
        Refused::Unsaved(error) => SharedString::from(error.clone()),
    }
}

impl SettingsView {
    fn change_instructions(
        &mut self,
        field: Option<Field>,
        work: impl FnOnce(&Path) -> Result<(), Refused>,
    ) -> bool {
        let path = self.home.settings();
        let done = work(&path).and_then(|()| instructions::read(&path).map_err(Refused::Unsaved));
        match done {
            Ok(lines) => {
                self.instructions.shown = lines;
                self.instructions.refused = None;
                true
            }
            Err(refused) => {
                self.instructions.refused = Some(Refusal {
                    field,
                    words: refusal_words(&refused),
                });
                false
            }
        }
    }

    /// Adds what the owner typed in the field under the instructions, and empties the field.
    pub(super) fn add_instruction(&mut self, cx: &mut Context<Self>) {
        let typed = self.instructions.adding.read(cx).text().to_owned();
        if instructions::one_line(&typed).is_empty() {
            return;
        }
        if self.change_instructions(Some(Field::Adding), |path| instructions::add(path, &typed)) {
            self.instructions
                .adding
                .update(cx, |input, cx| input.set_text("", cx));
        }
        cx.notify();
    }

    fn edit_instruction(&mut self, line: String, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        let input = cx.new(|cx| {
            let mut input = TextInput::new("", cx);
            input.set_text(&line, cx);
            input
        });
        let handle = input.focus_handle(cx);
        let left = cx.on_blur(&handle, window, |view, _, cx| view.finish_editing(cx));
        window.focus(&handle);
        self.instructions.editing = Some(Editing {
            was: line,
            input,
            _left: left,
        });
        cx.notify();
    }

    /// Keeps the line the owner was changing, as it reads now. An emptied line goes away.
    pub(super) fn finish_editing(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = self.instructions.editing.take() else {
            return;
        };
        let typed = editing.input.read(cx).text().to_owned();
        if instructions::one_line(&typed) != editing.was
            && !self.change_instructions(Some(Field::Editing), |path| {
                instructions::replace(path, &editing.was, &typed)
            })
        {
            self.instructions.editing = Some(editing);
        }
        cx.notify();
    }

    fn remove_instruction(&mut self, line: &str, cx: &mut Context<Self>) {
        self.change_instructions(None, |path| instructions::remove(path, line).map(|_| ()));
        cx.notify();
    }

    pub(super) fn instructions_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let said = &words().settings;
        let state = &self.instructions;
        let ringed = |field: Field| {
            state
                .refused
                .as_ref()
                .is_some_and(|refused| refused.field == Some(field))
        };
        let action = |id: SharedString, icon: &'static str| {
            let selector = id.to_string();
            div()
                .id(id)
                .debug_selector(move || selector.clone())
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(30.))
                .rounded_md()
                .cursor_pointer()
                .hover(|action| action.bg(theme.bubble))
                .child(svg().path(icon).size(px(16.)).text_color(theme.muted))
        };
        let row = |mark: Div| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_3()
                .py_1()
                .child(mark.flex().flex_none().justify_center().w(px(16.)))
        };
        let refusal = |field: Option<Field>| {
            state
                .refused
                .as_ref()
                .filter(|refused| refused.field == field)
                .map(|refused| {
                    row(div()).py_0().child(
                        div()
                            .flex_1()
                            .px_3()
                            .text_xs()
                            .text_color(theme.danger)
                            .child(prose(&refused.words)),
                    )
                })
        };
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        if state.shown.is_empty() {
            rows.push(
                div()
                    .px_3()
                    .py_1p5()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(said.no_instructions)
                    .into_any_element(),
            );
        }
        for (at, line) in state.shown.iter().enumerate() {
            let bullet = div().text_color(theme.primary).child("•");
            let editing = state
                .editing
                .as_ref()
                .filter(|editing| editing.was == *line);
            if let Some(editing) = editing {
                rows.push(
                    row(bullet)
                        .debug_selector(move || format!("instruction-editing-{at}"))
                        .child(
                            inline_field(theme, window, cx, &editing.input, ringed(Field::Editing))
                                .flex_1()
                                .on_action(cx.listener(|view, _: &Submit, _, cx| {
                                    view.finish_editing(cx);
                                })),
                        )
                        .into_any_element(),
                );
                rows.extend(refusal(Some(Field::Editing)).map(IntoElement::into_any_element));
                continue;
            }
            let (edited, removed) = (line.clone(), line.clone());
            rows.push(
                div()
                    .debug_selector(move || format!("instruction-{at}"))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_1()
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_start()
                            .gap_3()
                            .child(bullet.flex().flex_none().justify_center().w(px(16.)))
                            .child(div().flex_1().min_w_0().child(prose(line))),
                    )
                    .child(
                        action(
                            SharedString::from(format!("instruction-edit-{at}")),
                            PENCIL_ICON,
                        )
                        .on_click(cx.listener(
                            move |view, _, window, cx| {
                                view.edit_instruction(edited.clone(), window, cx);
                            },
                        )),
                    )
                    .child(
                        action(
                            SharedString::from(format!("instruction-remove-{at}")),
                            TRASH_ICON,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.remove_instruction(&removed, cx);
                        })),
                    )
                    .into_any_element(),
            );
        }
        rows.push(
            row(div().child(svg().path(PLUS_ICON).size(px(14.)).text_color(theme.muted)))
                .debug_selector(|| String::from("instruction-add"))
                .child(
                    inline_field(theme, window, cx, &state.adding, ringed(Field::Adding))
                        .flex_1()
                        .on_action(cx.listener(|view, _: &Submit, _, cx| {
                            view.add_instruction(cx);
                        })),
                )
                .into_any_element(),
        );
        rows.extend(
            [Some(Field::Adding), None]
                .into_iter()
                .filter_map(refusal)
                .map(IntoElement::into_any_element),
        );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_base()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(said.instructions_title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(prose(&(said.instructions_about)())),
                    ),
            )
            .child(div().flex().flex_col().gap_0p5().children(rows))
    }
}
