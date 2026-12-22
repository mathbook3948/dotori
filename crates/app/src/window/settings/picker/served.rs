//! Asking the provider which models it serves off the drawing thread, and what the model picker
//! says while it asks or after it failed.

use std::thread;

use dotori_core::llm::CheckError;
use dotori_secret::Secret;
use gpui::App;
use gpui::prelude::*;
use tokio::sync::oneshot;

use crate::settings::served;
use crate::settings::served::Asked;
use crate::settings::served::Listed;
use crate::settings::served::Served;

use super::super::SettingsView;

/// Asks a provider for the models it lists.
pub(in crate::window::settings) type List = fn(Asked) -> oneshot::Receiver<Listed>;

/// How the window asks for models: over the network, or never in tests, which set their own.
pub(in crate::window::settings) const LIST: List = if cfg!(test) { unasked } else { list_models };

fn unasked(_: Asked) -> oneshot::Receiver<Listed> {
    oneshot::channel().1
}

fn list_models(asked: Asked) -> oneshot::Receiver<Listed> {
    let (tell, told) = oneshot::channel();
    thread::spawn(move || {
        let _ = tell.send(served::list(asked));
    });
    told
}

impl SettingsView {
    /// The line under the model picker of a provider whose models dotori does not know, while
    /// they are not there to pick.
    pub(in crate::window::settings) fn served_line(
        &self,
        cx: &App,
    ) -> Option<(&'static str, bool)> {
        self.served
            .line(self.provider, self.base_url.read(cx).text())
    }

    /// Asks the provider for its models, unless it was already asked with the same address and
    /// key. A Claude key that is not there yet leaves the models dotori knows.
    pub(in crate::window::settings) fn ask_served(&mut self, cx: &mut Context<Self>) {
        let typed_key = self.api_key.read(cx).text().trim().to_owned();
        let key = if typed_key.is_empty() {
            crate::vault::lookup(&self.vault)(self.api_key_name())
        } else {
            Some(Secret::new(typed_key))
        };
        let asked = match Asked::of(self.provider, self.base_url.read(cx).text(), key) {
            Ok(asked) => asked,
            Err(not_yet) => {
                self.served = not_yet;
                self.served_for = None;
                cx.notify();
                return;
            }
        };
        let settled = !matches!(self.served, Served::Unasked | Served::NoKey);
        if self.served_for.as_ref() == Some(&asked) && settled {
            return;
        }
        self.served_for = Some(asked.clone());
        self.served = Served::Asking;
        let told = (self.list)(asked.clone());
        self.asking = Some(cx.spawn(async move |view, cx| {
            let found = told.await.unwrap_or(Err(CheckError::NoAnswer));
            let _ = view.update(cx, |view, cx| {
                if view.served_for.as_ref() == Some(&asked) {
                    view.served = Served::from(found);
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    /// Asks for the server's models once the model fields are shown and nothing was asked yet.
    pub(in crate::window::settings) fn ask_served_once(&mut self, cx: &mut Context<Self>) {
        if self.served == Served::Unasked && self.can_ask_served(cx) {
            self.ask_served(cx);
        }
    }

    pub(super) fn can_ask_served(&self, cx: &App) -> bool {
        !(self.provider.needs_address() && self.base_url.read(cx).text().trim().is_empty())
    }
}
