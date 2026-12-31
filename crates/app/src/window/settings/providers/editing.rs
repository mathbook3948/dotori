//! Opening, saving and removing an AI provider.

use gpui::Context;

use crate::provider_status;
use crate::provider_status::Account as ProviderAccount;
use crate::provider_status::Seen as LoginSeen;
use crate::provider_status::Status as ProviderStatus;
use crate::settings::RunnerKind;
use crate::settings::new_provider_id;
use crate::words::words;

use super::super::SettingsView;
use super::ProviderDraft;
use super::ProviderForm;
use super::provider_key;
use super::rows::provider_model_placeholder;
use super::rows::provider_placeholder;

impl SettingsView {
    pub(super) fn begin_provider(
        &mut self,
        kind: RunnerKind,
        at: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let status = at
            .and_then(|at| self.provider_status.get(at).cloned())
            .unwrap_or_default();
        let (label, command, model, account, skip_permissions) =
            match at.and_then(|at| self.providers.get(at)) {
                Some(provider) => (
                    provider.label.clone(),
                    provider.command.clone(),
                    provider.model.clone(),
                    provider.account.clone(),
                    provider.skip_permissions,
                ),
                None => (
                    self.free_label(kind.default_label()),
                    String::new(),
                    String::new(),
                    None,
                    false,
                ),
            };
        let mut accounts = provider_status::accounts(&self.home, kind);
        if let Some(account) = &account
            && !accounts.iter().any(|kept| &kept.id == account)
        {
            let (email, plan) = match &status {
                ProviderStatus::Ready {
                    account: email,
                    plan,
                    ..
                } => (email.clone(), plan.clone()),
                _ => (None, None),
            };
            accounts.insert(
                0,
                ProviderAccount {
                    id: account.clone(),
                    kind,
                    email,
                    plan,
                },
            );
        }
        let words = &words().settings;
        let form = ProviderForm {
            at,
            kind,
            label: Self::text_field(words.provider_name_example, Some(label), cx),
            command: Self::text_field(provider_placeholder(kind), Some(command), cx),
            model: Self::text_field(provider_model_placeholder(kind), Some(model), cx),
            account,
            skip_permissions,
            accounts,
            status,
            card_status: Vec::new(),
            seen: LoginSeen::default(),
            login: None,
            code: None,
            note: None,
            bad_label: false,
            signing: None,
        };
        let key = provider_key(at.and_then(|at| self.providers.get(at)));
        self.provider_form.open_only(key, form, cx);
        self.open_picker = None;
        self.note = None;
        self.refresh_form_status(cx);
        self.refresh_card_statuses(cx);
        self.read_models(cx);
        cx.notify();
    }

    pub(super) fn close_provider(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.provider_form.get_mut() else {
            return;
        };
        form.give_up_login(&self.home);
        self.provider_form.close_all(cx);
        self.provider_login_task = None;
        self.provider_form_task = None;
        self.note = None;
        cx.notify();
    }

    pub(super) fn save_provider(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.provider_form.get() else {
            return;
        };
        if form.login.is_some() {
            return;
        }
        let label = form.label.read(cx).text().trim().to_owned();
        let at = form.at;
        let kind = form.kind;
        let duplicate = self.providers.iter().enumerate().any(|(n, provider)| {
            Some(n) != at && provider.label.to_lowercase() == label.to_lowercase()
        });
        if label.is_empty() || duplicate {
            if let Some(form) = self.provider_form.get_mut() {
                form.note = Some(words().settings.provider_label_problem);
                form.bad_label = true;
            }
            cx.notify();
            return;
        }
        let command = form.command.read(cx).text().trim().to_owned();
        let model = form.model.read(cx).text().trim().to_owned();
        let account = form.account.clone();
        let skip_permissions = kind.asks_permissions() && form.skip_permissions;
        let id = at
            .and_then(|at| self.providers.get(at))
            .map_or_else(new_provider_id, |provider| provider.id.clone());
        let provider = ProviderDraft {
            id,
            label,
            kind,
            command,
            model,
            account,
            skip_permissions,
        };
        match at {
            Some(at) if at < self.providers.len() => self.providers[at] = provider,
            _ => self.providers.push(provider),
        }
        self.note = None;
        self.save_part("sub_sessions", false, cx);
        let unsaved = self.note.take();
        self.refresh_provider_status(cx);
        self.close_provider(cx);
        self.note = unsaved;
        cx.notify();
    }

    fn free_label(&self, base: String) -> String {
        let taken = |label: &str| {
            self.providers
                .iter()
                .any(|provider| provider.label.eq_ignore_ascii_case(label))
        };
        if !taken(&base) {
            return base;
        }
        let mut n = 2;
        loop {
            let label = format!("{base} {n}");
            if !taken(&label) {
                return label;
            }
            n += 1;
        }
    }

    pub(super) fn remove_provider(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(at) = self.providers.iter().position(|kept| kept.id == id) else {
            return;
        };
        let edited = self.provider_form.get().and_then(|form| form.at);
        if edited == Some(at) {
            if let Some(form) = self.provider_form.get_mut() {
                form.give_up_login(&self.home);
            }
            self.provider_form.clear();
            self.provider_login_task = None;
            self.provider_form_task = None;
            self.open_picker = None;
        }
        self.providers.remove(at);
        if let (Some(form), Some(edited)) = (self.provider_form.get_mut(), edited)
            && at < edited
        {
            form.at = Some(edited - 1);
        }
        self.note = None;
        self.save_part("sub_sessions", false, cx);
        self.refresh_provider_status(cx);
        cx.notify();
    }
}
