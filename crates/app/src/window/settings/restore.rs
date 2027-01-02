//! Restoring a backup from the settings: the owner picks the file, sees which PCs it replaces the
//! data of, gives its password when it has one, and dotori starts again with it. For a week after
//! that the row also offers to go back.

use std::path::PathBuf;
use std::rc::Rc;

use dotori_secret::Secret;
use gpui::AnyElement;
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
use crate::backup::Refused;
use crate::home::Home;
use crate::link;
use crate::pc_store::PcStore;
use crate::peers;
use crate::settings::Settings;
use crate::when;
use crate::window::focus::TabStopExt;
use crate::window::icons::IMPORT_ICON;
use crate::window::icons::UNDO_ICON;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::modal;
use crate::window::pick;
use crate::window::theme::Theme;
use crate::words::words;

/// What the owner may bring back.
#[derive(Clone)]
pub(super) enum From {
    Backup {
        path: PathBuf,
        made_ms: i64,
        sealed: bool,
    },
    BeforeRestore,
}

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Picking,
    Asking {
        from: From,
        pcs: SharedString,
        wrong: bool,
    },
    GoingIn,
}

/// How far the owner is with restoring a backup.
pub(super) struct Restore {
    stage: Stage,
    password: Entity<TextInput>,
    focus: FocusHandle,
    can_undo: bool,
    failed: bool,
}

impl Restore {
    pub(super) fn new(home: &Home, cx: &mut Context<SettingsView>) -> Self {
        let password = cx.new(|cx| TextInput::masked(words().settings.restore_password, cx));
        cx.observe(&password, |view: &mut SettingsView, _, cx| {
            if let Stage::Asking { wrong, .. } = &mut view.restore.stage
                && !view.restore.password.read(cx).text().is_empty()
            {
                *wrong = false;
            }
            cx.notify();
        })
        .detach();
        let store = PcStore::new(home);
        Self {
            failed: store.restore_failed(),
            stage: Stage::default(),
            password,
            focus: cx.focus_handle(),
            can_undo: store.restored_at().is_some(),
        }
    }

    pub(super) fn busy(&self) -> bool {
        matches!(self.stage, Stage::Picking | Stage::GoingIn)
    }

    pub(super) fn note(&self) -> Option<&'static str> {
        let said = &words().settings;
        match self.stage {
            Stage::GoingIn => Some(said.restoring),
            Stage::Idle if self.failed => Some(said.restore_failed),
            _ => None,
        }
    }
}

fn replaced(home: &Home) -> SharedString {
    let own = Settings::load(&home.settings()).unwrap_or_default();
    std::iter::once(peers::name(&own))
        .chain(PcStore::new(home).other_pcs())
        .collect::<Vec<_>>()
        .join(", ")
        .into()
}

impl SettingsView {
    pub(super) fn restore_buttons(
        &self,
        theme: &Theme,
        ready: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let said = &words().settings;
        let undo = self.restore.can_undo.then(|| {
            row_icon_button(theme, "restore-undo", UNDO_ICON, said.restore_undo, ready)
                .in_tab_order(theme)
                .on_click(cx.listener(|view, _, window, cx| {
                    view.ask_to_restore(From::BeforeRestore, window, cx);
                }))
                .into_any_element()
        });
        let restore = row_icon_button(theme, "backup-restore", IMPORT_ICON, said.restore, ready)
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _, window, cx| view.pick_backup(window, cx)))
            .into_any_element();
        undo.into_iter().chain([restore]).collect()
    }

    fn pick_backup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.backup.busy() || self.restore.busy() {
            return;
        }
        self.note = None;
        let picked = pick::files(
            pick::Ask {
                title: Some(words().settings.restore),
                near: None,
                many: false,
            },
            Some(window),
        );
        self.restore.failed = false;
        self.restore.stage = Stage::Picking;
        cx.spawn_in(window, async move |view, cx| {
            let found = match picked.await.into_iter().next() {
                None => None,
                Some(path) => Some(
                    cx.background_spawn(async move {
                        backup::look(&path).map(|found| From::Backup {
                            path,
                            made_ms: found.made_ms,
                            sealed: found.sealed,
                        })
                    })
                    .await,
                ),
            };
            let _ = view.update_in(cx, |view, window, cx| {
                view.restore.stage = Stage::Idle;
                match found {
                    None => cx.notify(),
                    Some(Ok(from)) => view.ask_to_restore(from, window, cx),
                    Some(Err(refused)) => view.not_restored(&refused, cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn ask_to_restore(
        &mut self,
        from: From,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.backup.busy() || self.restore.busy() {
            return;
        }
        self.note = None;
        self.forget_restore_password(cx);
        let focus = match &from {
            From::Backup { sealed: true, .. } => self.restore.password.focus_handle(cx),
            _ => self.restore.focus.clone(),
        };
        self.restore.stage = Stage::Asking {
            from,
            pcs: replaced(&self.home),
            wrong: false,
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    fn forget_restore_password(&self, cx: &mut Context<Self>) {
        self.restore
            .password
            .update(cx, |input, cx| input.set_text("", cx));
    }

    fn stop_restore(&mut self, cx: &mut Context<Self>) {
        self.forget_restore_password(cx);
        self.restore.stage = Stage::Idle;
        cx.notify();
    }

    fn not_restored(&mut self, refused: &Refused, cx: &mut Context<Self>) {
        let said = &words().settings;
        eprintln!("dotori: the backup was not restored: {refused:?}");
        self.note = Some(Note::Failed(SharedString::new_static(match refused {
            Refused::Newer => said.restore_newer,
            Refused::Password | Refused::Failed(_) => said.restore_failed,
        })));
        cx.notify();
    }

    fn start_restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Stage::Asking { from, .. } = &self.restore.stage else {
            return;
        };
        let from = from.clone();
        let typed = self.restore.password.read(cx).text().to_owned();
        let sealed = matches!(from, From::Backup { sealed: true, .. });
        if sealed && typed.is_empty() {
            window.focus(&self.restore.password.focus_handle(cx), cx);
            return;
        }
        let password = sealed.then(|| Secret::from(typed));
        self.forget_restore_password(cx);
        self.restore.stage = Stage::GoingIn;
        let home = self.home.clone();
        cx.spawn_in(window, async move |view, cx| {
            let again = from.clone();
            let done = cx
                .background_spawn(async move {
                    let ask = || link::ask_to_quit_now(&home);
                    match &from {
                        From::Backup { path, .. } => {
                            backup::restore(&home, path, password.as_ref(), ask)
                        }
                        From::BeforeRestore => backup::undo(&home, ask),
                    }
                })
                .await;
            let Err(refused) = done else {
                return;
            };
            let _ = view.update_in(cx, |view, window, cx| {
                view.restore.stage = Stage::Idle;
                if refused == Refused::Password {
                    view.ask_to_restore(again, window, cx);
                    if let Stage::Asking { wrong, .. } = &mut view.restore.stage {
                        *wrong = true;
                    }
                } else {
                    view.not_restored(&refused, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn restore_modal(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let Stage::Asking { from, pcs, wrong } = &self.restore.stage else {
            return None;
        };
        let said = &words().settings;
        let (title, sealed, submit) = match from {
            From::Backup {
                made_ms, sealed, ..
            } => {
                let zone = TimeZone::system();
                let day = when::moment(*made_ms, &zone, when::today(&zone));
                ((said.restore_ask)(&day), *sealed, said.restore)
            }
            From::BeforeRestore => (
                String::from(said.restore_undo_ask),
                false,
                said.restore_undo,
            ),
        };
        let typed = !self.restore.password.read(cx).text().is_empty();
        let body = div()
            .flex()
            .flex_col()
            .gap_3()
            .on_action(cx.listener(|view, _: &Submit, window, cx| {
                cx.stop_propagation();
                view.start_restore(window, cx);
            }))
            .child(
                div()
                    .text_color(theme.muted)
                    .child((said.restore_replaces)(pcs)),
            )
            .when(sealed, |body| {
                body.child(field_box(theme, window, cx, &self.restore.password, *wrong))
            })
            .when(*wrong, |body| {
                body.child(
                    div()
                        .text_color(theme.danger)
                        .child(said.restore_wrong_password),
                )
            });
        Some(modal::prompt(
            "restore",
            title,
            body,
            (
                words().chat.cancel,
                typed,
                Rc::new(cx.listener(|view, _, _, cx| view.stop_restore(cx))),
            ),
            (
                submit,
                !sealed || typed,
                Rc::new(cx.listener(|view, _, window, cx| view.start_restore(window, cx))),
            ),
            &self.restore.focus,
            theme,
        ))
    }
}
