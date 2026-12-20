use std::rc::Rc;

use gpui::Context;
use gpui::SharedString;

use crate::provider_status;
use crate::provider_status::Seen as LoginSeen;
use crate::window::modal::Modal;
use crate::words::words;

use super::super::super::SettingsView;

impl SettingsView {
    pub(super) fn ask_remove_account(&mut self, id: String, named: String, cx: &mut Context<Self>) {
        let said = &words().settings;
        let ask = Modal::new(
            SharedString::new_static(said.account_remove_ask),
            (
                SharedString::new_static(said.account_remove),
                Rc::new(cx.listener(move |view, _, _, cx| view.remove_account(id.clone(), cx))),
            ),
            cx,
        )
        .line(SharedString::from(named))
        .decline((
            SharedString::new_static(said.account_cancel),
            Rc::new(cx.listener(|view, _, _, cx| view.cancel_remove_account(cx))),
        ));
        self.ask = Some(ask);
        cx.notify();
    }

    fn cancel_remove_account(&mut self, cx: &mut Context<Self>) {
        self.ask = None;
        cx.notify();
    }

    fn remove_account(&mut self, id: String, cx: &mut Context<Self>) {
        self.ask = None;
        provider_status::forget(&self.home, &id);
        let mut used = false;
        for provider in &mut self.providers {
            if provider.account.as_deref() == Some(id.as_str()) {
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
            let selected = form.account.as_deref() == Some(id.as_str());
            if selected {
                form.choose(None);
            }
            form.forget(&id);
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
