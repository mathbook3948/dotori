//! The backup row of the settings: it asks for a password the backup may have and where to put
//! it, and makes it in the background.

use std::path::PathBuf;
use std::rc::Rc;

use dotori_secret::Secret;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use jiff::tz::TimeZone;

use super::Note;
use super::SettingsView;
use super::fields::field_box;
use super::fields::row_icon_button;
use crate::backup;
use crate::when;
use crate::window::focus::TabStopExt;
use crate::window::form;
use crate::window::icons::EXPORT_ICON;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::memory;
use crate::window::modal;
use crate::window::pick;
use crate::window::theme::Theme;
use crate::words::words;

/// How far the owner is with a backup.
#[derive(Default)]
pub(super) enum Stage {
    #[default]
    Idle,
    /// They are choosing its password.
    Locking,
    /// They are choosing where it goes.
    Placing,
    /// It is being made.
    Making,
    /// It is at this path.
    Made(PathBuf),
}

/// The backup row and the modal it opens.
pub(super) struct Backup {
    pub(super) stage: Stage,
    pub(super) password: Entity<TextInput>,
    pub(super) again: Entity<TextInput>,
    focus: FocusHandle,
}

impl Backup {
    pub(super) fn new(cx: &mut Context<SettingsView>) -> Self {
        let said = &words().settings;
        let masked = |placeholder: &'static str, cx: &mut Context<SettingsView>| {
            let input = cx.new(|cx| TextInput::masked(placeholder, cx));
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            input
        };
        Self {
            stage: Stage::default(),
            password: masked(said.backup_password_why, cx),
            again: masked(said.backup_password_again, cx),
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn busy(&self) -> bool {
        matches!(self.stage, Stage::Placing | Stage::Making)
    }

    fn password(&self, cx: &Context<SettingsView>) -> Typed {
        let typed = self.password.read(cx).text();
        let again = self.again.read(cx).text();
        if typed.is_empty() {
            Typed::Nothing
        } else if typed == again {
            Typed::Twice(Secret::from(typed))
        } else {
            Typed::Apart {
                wrong: !typed.starts_with(again),
            }
        }
    }

    fn forget_password(&self, cx: &mut Context<SettingsView>) {
        for input in [&self.password, &self.again] {
            input.update(cx, |input, cx| input.set_text("", cx));
        }
    }
}

enum Typed {
    Nothing,
    Twice(Secret<String>),
    Apart { wrong: bool },
}

impl SettingsView {
    pub(super) fn backup_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let said = &words().settings;
        let busy = self.backup.busy() || self.restore.busy();
        let note = match &self.backup.stage {
            Stage::Making => Some(SharedString::new_static(said.backup_making)),
            Stage::Made(path) => Some((said.backup_made)(&path.display().to_string()).into()),
            Stage::Idle | Stage::Locking | Stage::Placing => {
                self.restore.note().map(SharedString::new_static)
            }
        };
        let button = row_icon_button(
            theme,
            "backup-export",
            EXPORT_ICON,
            said.backup_export,
            !busy,
        )
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, window, cx| view.start_backup(window, cx)));
        let buttons = div()
            .flex()
            .items_center()
            .gap_2()
            .children(self.restore_buttons(theme, !busy, cx))
            .child(button);
        form::row_beside(theme, said.backup, buttons, note.map(form::about))
    }

    fn start_backup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.backup.busy() || self.restore.busy() {
            return;
        }
        self.note = None;
        self.backup.forget_password(cx);
        self.backup.stage = Stage::Locking;
        window.focus(&self.backup.password.focus_handle(cx), cx);
        cx.notify();
    }

    fn stop_backup(&mut self, cx: &mut Context<Self>) {
        self.backup.forget_password(cx);
        self.backup.stage = Stage::Idle;
        cx.notify();
    }

    fn lock_backup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let password = match self.backup.password(cx) {
            Typed::Nothing => None,
            Typed::Twice(password) => Some(password),
            Typed::Apart { .. } => {
                window.focus(&self.backup.again.focus_handle(cx), cx);
                return;
            }
        };
        self.backup.forget_password(cx);
        let name = format!("dotori-{}.zip", when::today(&TimeZone::system()));
        let placed = pick::save(words().settings.backup_export, &name, Some(window));
        self.backup.stage = Stage::Placing;
        cx.spawn(async move |view, cx| {
            let to = placed.await;
            let _ = view.update(cx, |view, cx| match to {
                Some(to) => view.make_backup(password, to, cx),
                None => view.stop_backup(cx),
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn make_backup(
        &mut self,
        password: Option<Secret<String>>,
        to: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let home = self.home.clone();
        let memory = memory::shared(&self.home, cx);
        self.backup.stage = Stage::Making;
        cx.spawn(async move |view, cx| {
            let made = cx
                .background_spawn(async move {
                    backup::export(&home, &memory, password.as_ref(), &to).map(|()| to)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.backup.stage = match made {
                    Ok(path) => Stage::Made(path),
                    Err(error) => {
                        eprintln!("dotori: no backup was made: {error}");
                        view.note = Some(Note::Failed(SharedString::new_static(
                            words().settings.backup_failed,
                        )));
                        Stage::Idle
                    }
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn backup_modal(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !matches!(self.backup.stage, Stage::Locking) {
            return None;
        }
        let said = &words().settings;
        let typed = self.backup.password(cx);
        let (again, wrong) = match typed {
            Typed::Nothing => (false, false),
            Typed::Twice(_) => (true, false),
            Typed::Apart { wrong } => (true, wrong),
        };
        let ready = !matches!(typed, Typed::Apart { .. });
        let fields = div()
            .flex()
            .flex_col()
            .gap_3()
            .on_action(cx.listener(|view, _: &Submit, window, cx| {
                cx.stop_propagation();
                view.lock_backup(window, cx);
            }))
            .child(field_box(theme, window, cx, &self.backup.password, false))
            .when(again, |fields| {
                fields.child(field_box(theme, window, cx, &self.backup.again, wrong))
            });
        Some(modal::prompt(
            "backup",
            said.backup_password,
            fields,
            (
                words().chat.cancel,
                again,
                Rc::new(cx.listener(|view, _, _, cx| view.stop_backup(cx))),
            ),
            (
                said.backup_export,
                ready,
                Rc::new(cx.listener(|view, _, window, cx| view.lock_backup(window, cx))),
            ),
            &self.backup.focus,
            theme,
        ))
    }
}
