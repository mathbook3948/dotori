//! Signing in to a connector, from its form before it is saved or from the list after, and the
//! sign-in address the owner can open by hand.

use dotori_core::clock::now_ms;
use dotori_http::WebAddress;
use dotori_mcp::oauth;
use dotori_mcp::oauth::Credential;
use dotori_mcp::oauth::NotStarted;
use dotori_mcp::oauth::Snag;
use dotori_secret::Secret;
use gpui::Context;
use gpui::Div;
use gpui::SharedString;
use gpui::prelude::*;

use crate::connector_add;
use crate::connector_add::Draft;
use crate::settings::RelaySettings;
use crate::window::input::TextInput;
use crate::window::parts::Value;
use crate::window::parts::open_web;
use crate::window::parts::short_url;
use crate::window::parts::value_field;
use crate::window::sign_in;
use crate::window::theme::Theme;
use crate::words::words;

use super::super::SettingsView;
use super::ClientFields;
use super::ConnectorBad;
use super::ConnectorLogin;
use super::ConnectorSaid;
use super::FormSignIn;

impl SettingsView {
    pub(super) fn sign_in_draft(&mut self, draft: Draft, cx: &mut Context<Self>) {
        let run = (!cfg!(test)).then(|| {
            sign_in::run(
                sign_in::Ask {
                    urls: draft
                        .server
                        .addresses()
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                    earlier: None,
                    client: draft.client(),
                    scope: draft.server.scope.clone(),
                },
                cx,
                |view, url, cx| {
                    if let Some(signing) = view
                        .connector_form
                        .get_mut()
                        .and_then(|form| form.signing.as_mut())
                    {
                        open_web(&url, cx);
                        signing.url = Some(url);
                    }
                },
                |view, done, cx| view.draft_signed_in(done, cx),
            )
        });
        if let Some(form) = self.connector_form.get_mut() {
            form.signing = Some(FormSignIn {
                draft,
                url: None,
                _run: run,
            });
        }
        cx.notify();
    }

    pub(super) fn cancel_draft_sign_in(&mut self, cx: &mut Context<Self>) {
        if let Some(form) = self.connector_form.get_mut() {
            form.signing = None;
        }
        cx.notify();
    }

    pub(in crate::window::settings) fn draft_signed_in(
        &mut self,
        done: Result<Credential, NotStarted>,
        cx: &mut Context<Self>,
    ) {
        let said = &words().settings;
        let Some(signing) = self
            .connector_form
            .get_mut()
            .and_then(|form| form.signing.take())
        else {
            return;
        };
        match done {
            Ok(credential) => self.settle_connector(signing.draft, Some(credential), cx),
            Err(NotStarted::NotNeeded) => self.settle_connector(signing.draft, None, cx),
            Err(NotStarted::NeedsClientId) => {
                if let Some(form) = self.connector_form.get_mut() {
                    form.asks_client = true;
                }
                self.refuse_connector(
                    Some(ConnectorBad::Client),
                    SharedString::from(said.connector_add_needs_client_id),
                    cx,
                );
            }
            Err(NotStarted::Failed(unsigned)) => {
                eprintln!("dotori: a new connector did not sign in: {unsigned}");
                self.refuse_connector(
                    None,
                    SharedString::from((said.connector_not_added)(unsigned.snag)),
                    cx,
                );
            }
        }
    }

    pub(in crate::window::settings) fn login_connector(
        &mut self,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(server) = self.connectors.iter().find(|server| server.name == name) else {
            return;
        };
        let urls: Vec<String> = server.addresses().into_iter().map(str::to_owned).collect();
        if urls.is_empty() {
            return;
        }
        let scope = server.scope.clone();
        let typed = self
            .connector_login
            .as_ref()
            .filter(|login| login.name == name)
            .and_then(|login| login.asks_client.as_ref())
            .and_then(|fields| {
                let id = fields.id.read(cx).text().trim().to_owned();
                let secret = fields.secret.read(cx).text().trim().to_owned();
                (!id.is_empty()).then(|| oauth::OwnClient {
                    id,
                    secret: (!secret.is_empty()).then(|| Secret::new(secret)),
                })
            });
        let own = typed.clone().or_else(|| {
            let id = server.client_id.clone()?;
            let secret = server
                .client_secret_name
                .as_deref()
                .and_then(|kept| self.vault.get(kept).ok().flatten());
            Some(oauth::OwnClient { id, secret })
        });
        let earlier = server
            .login
            .as_deref()
            .and_then(|kept| self.vault.get(kept).ok().flatten())
            .and_then(|text| Credential::read(text.expose()));
        self.connector_note = None;
        self.connector_said = None;
        if cfg!(test) {
            self.connector_login = Some(ConnectorLogin {
                name: name.to_owned(),
                asks_client: None,
                url: None,
                _run: None,
            });
            cx.notify();
            return;
        }
        let opening = name.to_owned();
        let signer = name.to_owned();
        let run = sign_in::run(
            sign_in::Ask {
                urls,
                earlier,
                client: own,
                scope,
            },
            cx,
            move |view, url, cx| {
                if let Some(login) = &mut view.connector_login
                    && login.name == opening
                {
                    open_web(&url, cx);
                    login.url = Some(url);
                }
            },
            move |view, done, cx| view.signed_in(&signer, typed, done, cx),
        );
        self.connector_login = Some(ConnectorLogin {
            name: name.to_owned(),
            asks_client: None,
            url: None,
            _run: Some(run),
        });
        cx.notify();
    }

    pub(super) fn cancel_connector_login(&mut self, cx: &mut Context<Self>) {
        self.connector_login = None;
        cx.notify();
    }

    pub(in crate::window::settings) fn signed_in(
        &mut self,
        name: &str,
        client: Option<oauth::OwnClient>,
        done: Result<Credential, NotStarted>,
        cx: &mut Context<Self>,
    ) {
        let said = &words().settings;
        if self
            .connector_login
            .as_ref()
            .is_none_or(|login| login.name != name)
        {
            return;
        }
        let credential = match done {
            Ok(credential) => credential,
            Err(NotStarted::NeedsClientId) => {
                let id = cx.new(|cx| TextInput::new("", cx));
                let secret = cx.new(|cx| TextInput::masked("", cx));
                self.connector_login = Some(ConnectorLogin {
                    name: name.to_owned(),
                    asks_client: Some(ClientFields { id, secret }),
                    url: None,
                    _run: None,
                });
                self.connector_said = Some(ConnectorSaid {
                    name: name.to_owned(),
                    text: SharedString::from(said.connector_needs_client_id),
                    alarm: false,
                });
                cx.notify();
                return;
            }
            Err(NotStarted::NotNeeded) => {
                self.connector_login = None;
                self.connector_said = Some(ConnectorSaid {
                    name: name.to_owned(),
                    text: SharedString::from(said.connector_no_login),
                    alarm: false,
                });
                cx.notify();
                return;
            }
            Err(NotStarted::Failed(unsigned)) => {
                eprintln!("dotori: {name} did not sign in: {unsigned}");
                self.connector_login = None;
                self.connector_said = Some(ConnectorSaid {
                    name: name.to_owned(),
                    text: SharedString::from((said.connector_login_failed)(unsigned.snag)),
                    alarm: true,
                });
                cx.notify();
                return;
            }
        };
        let kept = connector_add::vault_name(name).and_then(|kept| {
            self.vault.set(&kept, &credential.text(), now_ms())?;
            Ok(kept)
        });
        let saved = kept.and_then(|kept| {
            let secret = match client
                .as_ref()
                .and_then(|client| client.secret.as_ref())
                .map(Secret::expose)
            {
                Some(secret) => {
                    let stored = connector_add::vault_name(name)?;
                    if let Err(error) = self.vault.set(&stored, secret, now_ms()) {
                        let _ = self.vault.remove(&kept, now_ms());
                        return Err(error.to_string());
                    }
                    Some(stored)
                }
                None => None,
            };
            let discard = |names: &[&Option<String>]| {
                for stored in names.iter().copied().flatten() {
                    let _ = self.vault.remove(stored, now_ms());
                }
            };
            let saved = connector_add::rewrite(&self.home.settings(), |connectors| {
                let Some(server) = connectors.iter_mut().find(|server| server.name == name) else {
                    return Err(String::from("the connector was removed meanwhile"));
                };
                let earlier = server.login.replace(kept.clone());
                let earlier_secret = client.map(|client| {
                    server.client_id = Some(client.id);
                    std::mem::replace(&mut server.client_secret_name, secret.clone())
                });
                Ok((connectors.clone(), earlier, earlier_secret.flatten()))
            });
            match saved {
                Ok((connectors, earlier, earlier_secret)) => {
                    discard(&[&earlier, &earlier_secret]);
                    Ok(connectors)
                }
                Err(error) => {
                    discard(&[&Some(kept), &secret]);
                    Err(error)
                }
            }
        });
        self.connector_login = None;
        match saved {
            Ok(connectors) => {
                for server in connectors.iter().filter(|server| server.name == name) {
                    self.forget_states(server);
                }
                self.connectors = connectors;
            }
            Err(error) => {
                eprintln!("dotori: the sign-in to {name} was not kept: {error}");
                self.connector_said = Some(ConnectorSaid {
                    name: name.to_owned(),
                    text: SharedString::from((said.connector_login_failed)(Snag::Other)),
                    alarm: true,
                });
            }
        }
        self.kept = self.vault.names().unwrap_or_default();
        cx.notify();
    }

    pub(super) fn login_url_box(
        &self,
        theme: &Theme,
        key: &str,
        url: &WebAddress,
        cx: &mut Context<Self>,
    ) -> Div {
        value_field(
            theme,
            Value {
                id: &format!("connector-url{key}"),
                text: url.as_str(),
                shown: Some(&short_url(url.as_str())),
                opens: Some(url),
                mono: false,
            },
            (&self.copied, |view: &mut Self| &mut view.copied),
            cx,
        )
    }

    pub(super) fn forget_states(&mut self, server: &RelaySettings) {
        for (name, _) in server.servers() {
            self.connector_states.remove(&name);
        }
    }
}
