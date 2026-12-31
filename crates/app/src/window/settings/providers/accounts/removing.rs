use gpui::Context;

use crate::provider_status;
use crate::provider_status::Seen as LoginSeen;

use super::super::super::SettingsView;

impl SettingsView {
    pub(super) fn remove_account(&mut self, id: &str, cx: &mut Context<Self>) {
        provider_status::forget(&self.home, id);
        let mut used = false;
        for provider in &mut self.providers {
            if provider.account.as_deref() == Some(id) {
                provider.account = None;
                used = true;
            }
        }
        if used {
            self.save_part("sub_sessions", false, cx);
            self.refresh_provider_status(cx);
        }
        let selected = {
            let Some(form) = self.provider_form.get_mut() else {
                return;
            };
            let selected = form.account.as_deref() == Some(id);
            if selected {
                form.choose(None);
            }
            form.forget(id);
            if selected {
                form.login = None;
                form.code = None;
                form.seen = LoginSeen::default();
            }
            selected
        };
        if selected {
            self.refresh_form_status(cx);
            self.read_models(cx);
        }
        cx.notify();
    }
}
