//! Checking whether each AI provider can be used and keeping its status shown.

use std::path::PathBuf;

use gpui::Context;
use gpui::prelude::*;

use crate::provider_status;
use crate::provider_status::Status as ProviderStatus;

use super::super::SettingsView;
use super::models::ModelsOf;

impl SettingsView {
    pub(in crate::window::settings) fn refresh_provider_status(&mut self, cx: &mut Context<Self>) {
        self.provider_status_seq = self.provider_status_seq.wrapping_add(1);
        let seq = self.provider_status_seq;
        self.provider_status = vec![ProviderStatus::Checking; self.providers.len()];
        if cfg!(test) {
            return;
        }
        let hidden = self.earlier.secret_names();
        let snapshot: Vec<(ModelsOf, bool)> = self
            .providers
            .iter()
            .map(|provider| {
                (
                    self.models_of(
                        provider.kind,
                        &provider.command,
                        provider.account.as_deref(),
                    ),
                    !provider.model.trim().is_empty(),
                )
            })
            .collect();
        self.provider_status_tasks = snapshot
            .into_iter()
            .enumerate()
            .map(|(at, (of, named))| {
                let hidden = hidden.clone();
                cx.spawn(async move |view, cx| {
                    let asked = of.clone();
                    let status = cx
                        .background_spawn(async move {
                            provider_status::read(
                                asked.kind,
                                asked.program.as_deref(),
                                asked.account.as_deref(),
                                &hidden,
                            )
                        })
                        .await;
                    let _ = view.update(cx, |view, cx| {
                        if view.provider_status_seq == seq {
                            view.provider_checked(at, of, named, status, cx);
                        }
                    });
                })
            })
            .collect();
    }

    pub(in crate::window::settings) fn provider_checked(
        &mut self,
        at: usize,
        of: ModelsOf,
        named: bool,
        status: ProviderStatus,
        cx: &mut Context<Self>,
    ) {
        let runs = matches!(
            status,
            ProviderStatus::Ready { .. } | ProviderStatus::Present { .. }
        );
        if let Some(slot) = self.provider_status.get_mut(at) {
            *slot = status;
            cx.notify();
        }
        if named && runs && !self.runner_models.read.contains_key(&of) {
            self.read_models_of(of, cx);
        }
    }

    pub(super) fn refresh_form_status(&mut self, cx: &mut Context<Self>) {
        let (kind, program, account_id, account) = {
            let Some(form) = self.provider_form.get() else {
                return;
            };
            let typed = form.command.read(cx).text().trim().to_owned();
            let account_id = form.account.clone();
            (
                form.kind,
                (!typed.is_empty()).then(|| PathBuf::from(typed)),
                account_id.clone(),
                account_id.as_deref().map(|id| self.home.account(id)),
            )
        };
        if cfg!(test) {
            return;
        }
        let hidden = self.earlier.secret_names();
        self.provider_form_task = Some(cx.spawn(async move |view, cx| {
            let status = cx
                .background_spawn(async move {
                    provider_status::read(kind, program.as_deref(), account.as_deref(), &hidden)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if let Some(form) = view.provider_form.get_mut()
                    && form.kind == kind
                    && form.account == account_id
                    && form.login.is_none()
                {
                    form.status = status;
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn refresh_card_statuses(&mut self, cx: &mut Context<Self>) {
        self.provider_card_seq = self.provider_card_seq.wrapping_add(1);
        let seq = self.provider_card_seq;
        let (kind, program, ids) = {
            let Some(form) = self.provider_form.get() else {
                return;
            };
            let typed = form.command.read(cx).text().trim().to_owned();
            let ids: Vec<Option<String>> = std::iter::once(None)
                .chain(form.accounts.iter().map(|account| Some(account.id.clone())))
                .filter(|id| *id != form.account)
                .collect();
            (
                form.kind,
                (!typed.is_empty()).then(|| PathBuf::from(typed)),
                ids,
            )
        };
        if let Some(form) = self.provider_form.get_mut() {
            form.card_status = ids
                .iter()
                .map(|id| (id.clone(), ProviderStatus::Checking))
                .collect();
        }
        if cfg!(test) {
            return;
        }
        let home = self.home.clone();
        let hidden = self.earlier.secret_names();
        self.provider_card_tasks = ids
            .into_iter()
            .map(|id| {
                let home = home.clone();
                let hidden = hidden.clone();
                let program = program.clone();
                cx.spawn(async move |view, cx| {
                    let folder = id.as_deref().map(|id| home.account(id));
                    let status = cx
                        .background_spawn(async move {
                            provider_status::read(
                                kind,
                                program.as_deref(),
                                folder.as_deref(),
                                &hidden,
                            )
                        })
                        .await;
                    let _ = view.update(cx, |view, cx| {
                        if view.provider_card_seq == seq
                            && let Some(form) = view.provider_form.get_mut()
                            && let Some((_, slot)) = form
                                .card_status
                                .iter_mut()
                                .find(|(account, _)| *account == id)
                        {
                            *slot = status;
                            cx.notify();
                        }
                    });
                })
            })
            .collect();
    }
}
