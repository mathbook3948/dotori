use std::path::PathBuf;
use std::time::Duration;

use dotori_core::clock::now_ms;
use gpui::Context;
use gpui::prelude::*;

use crate::provider_status;
use crate::provider_status::Account as ProviderAccount;
use crate::provider_status::LoginTrouble;
use crate::provider_status::Seen as LoginSeen;
use crate::provider_status::Status as ProviderStatus;
use crate::settings::RunnerKind;
use crate::words::words;

use super::super::super::SettingsView;
use super::Signing;
use super::account_slug;

impl SettingsView {
    pub(super) fn login_account_for(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.set_account(id, cx);
        self.login_account(false, cx);
    }

    pub(in crate::window::settings) fn set_account(
        &mut self,
        account: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let changed = {
            let Some(form) = self.provider_form.get_mut() else {
                return;
            };
            if form.account == account {
                return;
            }
            form.give_up_login(&self.home);
            form.choose(account);
            form.login = None;
            form.code = None;
            form.seen = LoginSeen::default();
            form.note = None;
            true
        };
        if changed {
            self.refresh_form_status(cx);
            self.read_models(cx);
            cx.notify();
        }
    }

    pub(in crate::window::settings::providers) fn login_account(
        &mut self,
        fresh: bool,
        cx: &mut Context<Self>,
    ) {
        if cfg!(test) {
            return;
        }
        let (kind, program, id) = {
            let Some(form) = self.provider_form.get() else {
                return;
            };
            if !form.kind.has_accounts() {
                return;
            }
            let kind = form.kind;
            let typed = form.command.read(cx).text().trim().to_owned();
            let program = (!typed.is_empty()).then(|| PathBuf::from(typed));
            let id = if fresh {
                Some(format!("{}-{}", account_slug(kind), now_ms()))
            } else {
                form.account.clone()
            };
            (kind, program, id)
        };
        let folder = id.as_deref().map(|id| self.home.account(id));
        let hidden = self.earlier.secret_names();
        match provider_status::start(kind, program.as_deref(), folder.as_deref(), &hidden) {
            Ok(login) => {
                let words = &words().settings;
                let code = (kind == RunnerKind::ClaudeCode)
                    .then(|| Self::text_field(words.account_code_hint, None, cx));
                if let Some(form) = self.provider_form.get_mut() {
                    form.signing = Some(Signing {
                        previous: form.account.clone(),
                        id: id.clone(),
                    });
                    form.choose(id.clone());
                    form.seen = LoginSeen::default();
                    form.login = Some(login);
                    form.code = code;
                    form.note = None;
                    if let Some(id) = &id
                        && !form.accounts.iter().any(|kept| &kept.id == id)
                    {
                        form.accounts.insert(
                            0,
                            ProviderAccount {
                                id: id.clone(),
                                kind,
                                email: None,
                                plan: None,
                            },
                        );
                    }
                }
                self.poll_login(kind, program, id, cx);
            }
            Err(trouble) => {
                if let Some(id) = &id {
                    provider_status::abandon(&self.home, id);
                }
                if let Some(form) = self.provider_form.get_mut() {
                    let words = &words().settings;
                    form.note = Some(match trouble {
                        LoginTrouble::Missing => words.account_login_missing,
                        LoginTrouble::Failed => words.account_login_unstarted,
                    });
                }
            }
        }
        cx.notify();
    }

    pub(super) fn cancel_login(&mut self, cx: &mut Context<Self>) {
        let cancelled = {
            let Some(form) = self.provider_form.get_mut() else {
                return;
            };
            if form.login.is_none() {
                false
            } else {
                form.give_up_login(&self.home);
                form.status = ProviderStatus::Checking;
                true
            }
        };
        if cancelled {
            self.provider_login_task = None;
            self.refresh_form_status(cx);
            cx.notify();
        }
    }

    pub(super) fn enter_code(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.provider_form.get_mut() else {
            return;
        };
        let Some(input) = form.code.clone() else {
            return;
        };
        let code = input.read(cx).text().trim().to_owned();
        if code.is_empty() {
            return;
        }
        let Some(login) = form.login.as_mut() else {
            return;
        };
        match login.enter(&code) {
            Ok(()) => {
                input.update(cx, |input, cx| input.set_text("", cx));
                form.note = None;
            }
            Err(_) => form.note = Some(words().settings.account_code_failed),
        }
        cx.notify();
    }

    fn poll_login(
        &mut self,
        kind: RunnerKind,
        program: Option<PathBuf>,
        id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if cfg!(test) {
            return;
        }
        let folder = id.as_deref().map(|id| self.home.account(id));
        let hidden = self.earlier.secret_names();
        self.provider_login_task = Some(cx.spawn(async move |view, cx| {
            let mut exited = false;
            for _ in 0..1800 {
                let alive = view
                    .update(cx, |view, cx| {
                        let Some(form) = view.provider_form.get_mut() else {
                            return false;
                        };
                        if form.account != id {
                            return false;
                        }
                        let Some(login) = form.login.as_mut() else {
                            return false;
                        };
                        form.seen = login.seen();
                        exited = login.finished().is_some();
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !alive || exited {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
            }
            let read = program.clone();
            let at = folder.clone();
            let status = cx
                .background_spawn(async move {
                    provider_status::read(kind, read.as_deref(), at.as_deref(), &hidden)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                let Some(form) = view.provider_form.get_mut() else {
                    return;
                };
                if form.account != id || form.login.is_none() {
                    return;
                }
                if matches!(status, ProviderStatus::Ready { .. }) {
                    form.status = status.clone();
                    if let Some(id) = &id {
                        provider_status::remember(&view.home, kind, id, &status);
                    }
                    form.accounts = provider_status::accounts(&view.home, kind);
                    form.note = None;
                    form.signing = None;
                    form.login = None;
                    form.code = None;
                    form.seen = LoginSeen::default();
                } else {
                    form.give_up_login(&view.home);
                    form.status = ProviderStatus::Checking;
                    form.note = Some(words().settings.account_login_failed);
                }
                cx.notify();
                if matches!(status, ProviderStatus::Ready { .. }) {
                    view.refresh_provider_status(cx);
                    view.read_models(cx);
                } else {
                    view.refresh_form_status(cx);
                }
            });
        }));
    }
}
