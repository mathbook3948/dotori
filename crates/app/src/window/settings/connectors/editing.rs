//! Picking, adding, editing and removing a connector, and settling what its form sent.

use dotori_mcp::oauth::Credential;
use dotori_secret::Secret;
use gpui::Context;
use gpui::Entity;
use gpui::Focusable;
use gpui::SharedString;
use gpui::Window;
use gpui::prelude::*;
use gpui::px;

use crate::connector_add;
use crate::connector_add::Draft;
use crate::connector_add::Refused;
use crate::settings::Ask;
use crate::settings::RelaySettings;
use crate::settings::Settings;
use crate::window::input::TextInput;
use crate::words::connectors::PRESETS;
use crate::words::connectors::SignIn;
use crate::words::words;

use super::super::SettingsView;
use super::super::fields::masked_field;
use super::CONNECTOR_KIND;
use super::ConnectorBad;
use super::ConnectorForm;
use crate::worded::vault::vault_failed;

impl SettingsView {
    pub(in crate::window::settings) fn picks_connector(&self) -> bool {
        self.connector_form.get().is_none()
            && (self.connector_picking
                || (self.connectors.is_empty()
                    && self.script_listing.connectors.is_empty()
                    && self.script_listing.broken.is_empty()))
    }

    pub(in crate::window::settings) fn pick_connector(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.connector_picking = true;
        self.connector_search
            .update(cx, |input, cx| input.set_text("", cx));
        window.focus(&self.connector_search.focus_handle(cx), cx);
        cx.notify();
    }

    pub(in crate::window::settings) fn stop_picking_connector(&mut self, cx: &mut Context<Self>) {
        self.connector_picking = false;
        cx.notify();
    }

    pub(in crate::window::settings) fn begin_connector(
        &mut self,
        at: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.open_connector_form(at, None, cx);
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
    }

    pub(super) fn edit_connector(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(server) = self.connectors.iter().find(|server| server.name == name) else {
            return;
        };
        let server = server.clone();
        let at = PRESETS.iter().position(|preset| preset.name == server.name);
        self.open_connector_form(at, Some(server), cx);
    }

    fn open_connector_form(
        &mut self,
        at: Option<usize>,
        editing: Option<RelaySettings>,
        cx: &mut Context<Self>,
    ) {
        self.connector_picking = false;
        let preset = at.map(|at| &PRESETS[at]);
        let field = |cx: &mut Context<Self>, placeholder: &'static str, text: Option<&str>| {
            cx.new(|cx| {
                let mut input = TextInput::new(placeholder, cx);
                if let Some(text) = text {
                    input.set_text(text, cx);
                }
                input
            })
        };
        let address = match &editing {
            Some(server) => server.url.as_deref(),
            None => preset.map(|preset| preset.address),
        };
        let name = match &editing {
            Some(server) => Some(server.name.as_str()),
            None => preset.map(|preset| preset.name),
        };
        let program = editing
            .as_ref()
            .and_then(|server| server.command.as_deref());
        let args = editing
            .as_ref()
            .map(|server| server.args.join(" "))
            .filter(|args| !args.is_empty());
        let client_id = editing
            .as_ref()
            .and_then(|server| server.client_id.as_deref());
        let token = masked_field(cx);
        let client_secret = masked_field(cx);
        let key = match &editing {
            Some(server) => format!("connector-{}", server.name),
            None => String::from("connector-adding"),
        };
        let form = ConnectorForm {
            preset: at,
            name: field(cx, "", name),
            address: field(cx, "https://example.com", address),
            program: field(cx, "", program),
            args: field(cx, "", args.as_deref()),
            token,
            client_id: field(cx, "", client_id),
            client_secret,
            by_program: program.is_some(),
            ask: match &editing {
                Some(server) => server.ask,
                None if preset.is_some_and(|preset| preset.asks) => Ask::Auto,
                None => Ask::Never,
            },
            asks_client: client_id.is_some(),
            signing: None,
            editing,
        };
        self.script_fold.close_all(cx);
        self.connector_form.open_only(key, form, cx);
        self.connector_note = None;
        self.connector_bad = None;
        self.slides.remove(CONNECTOR_KIND);
        cx.notify();
    }

    pub(in crate::window::settings) fn cancel_connector(&mut self, cx: &mut Context<Self>) {
        self.connector_form.close_all(cx);
        self.connector_note = None;
        self.connector_bad = None;
        self.slides.remove(CONNECTOR_KIND);
        cx.notify();
    }

    pub(super) fn refuse_connector(
        &mut self,
        bad: Option<ConnectorBad>,
        said: SharedString,
        cx: &mut Context<Self>,
    ) {
        self.connector_note = Some(said);
        self.connector_bad = bad;
        cx.notify();
    }

    pub(in crate::window::settings) fn submit_connector(&mut self, cx: &mut Context<Self>) {
        let said = &words().settings;
        let Some(form) = self
            .connector_form
            .get()
            .filter(|form| form.signing.is_none())
        else {
            return;
        };
        let read = |input: &Entity<TextInput>| input.read(cx).text().trim().to_owned();
        let name = read(&form.name).to_lowercase();
        let address = read(&form.address);
        let program = read(&form.program);
        let args = read(&form.args);
        let token = read(&form.token);
        let client_id = read(&form.client_id);
        let client_secret = read(&form.client_secret);
        let by_program = form.by_program;
        let ask = form.ask;
        let asks_client = form.asks_client;
        let sign_in = form.sign_in();
        let was = form.editing.clone();
        let needs_token = matches!(sign_in, Some(SignIn::Token { .. })) && !form.keeps_token(cx);
        let parts = was.as_ref().is_some_and(|server| !server.parts.is_empty());
        if name.is_empty() {
            return self.refuse_connector(
                Some(ConnectorBad::Name),
                SharedString::from(said.connector_needs_name),
                cx,
            );
        }
        if !connector_add::name_fits(&name) {
            return self.refuse_connector(
                Some(ConnectorBad::Name),
                SharedString::from(said.connector_name_shape),
                cx,
            );
        }
        let same = was.as_ref().is_some_and(|server| server.name == name);
        match connector_add::taken(&self.home.settings(), &name) {
            Ok(false) => {}
            Ok(true) if same => {}
            Ok(true) => {
                return self.refuse_connector(
                    Some(ConnectorBad::Name),
                    SharedString::from((said.connector_name_taken)(&name)),
                    cx,
                );
            }
            Err(error) => return self.refuse_connector(None, SharedString::from(error), cx),
        }
        if !parts && by_program && program.is_empty() {
            return self.refuse_connector(
                Some(ConnectorBad::Where),
                SharedString::from(said.connector_needs_where),
                cx,
            );
        }
        if !parts && !by_program && !connector_add::address_fits(&address) {
            return self.refuse_connector(
                Some(ConnectorBad::Where),
                SharedString::from(said.connector_bad_address),
                cx,
            );
        }
        if needs_token && token.is_empty() {
            return self.refuse_connector(
                Some(ConnectorBad::Token),
                SharedString::from(said.connector_needs_token),
                cx,
            );
        }
        if asks_client && client_id.is_empty() {
            return self.refuse_connector(
                Some(ConnectorBad::Client),
                SharedString::from(said.connector_add_needs_client_id),
                cx,
            );
        }
        let draft = Draft {
            server: RelaySettings {
                name,
                url: (!parts && !by_program).then_some(address),
                command: (!parts && by_program).then_some(program),
                args: if !parts && by_program {
                    args.split_whitespace().map(str::to_owned).collect()
                } else {
                    Vec::new()
                },
                ask,
                client_id: (!client_id.is_empty()).then_some(client_id),
                ..RelaySettings::default()
            },
            token: (!token.is_empty()).then(|| Secret::new(token)),
            client_secret: (!client_secret.is_empty()).then(|| Secret::new(client_secret)),
        };
        self.connector_note = None;
        self.connector_bad = None;
        let signs_in = match &was {
            Some(was) => connector_add::signs_in_again(was, &draft),
            None => draft.signs_in(),
        };
        if signs_in {
            self.sign_in_draft(draft, cx);
        } else {
            self.settle_connector(draft, None, cx);
        }
    }

    pub(super) fn settle_connector(
        &mut self,
        draft: Draft,
        login: Option<Credential>,
        cx: &mut Context<Self>,
    ) {
        let said = &words().settings;
        let name = draft.server.name.clone();
        let was = self
            .connector_form
            .get()
            .and_then(|form| form.editing.clone());
        let kept = match &was {
            Some(was) => {
                connector_add::change(&self.home.settings(), &self.vault, &was.name, draft, login)
            }
            None => connector_add::keep(&self.home.settings(), &self.vault, draft, login),
        };
        self.kept = self.vault.names().unwrap_or_default();
        let connectors = match kept {
            Ok(connectors) => connectors,
            Err(Refused::Gone) => {
                self.connectors = Settings::load(&self.home.settings())
                    .map(|fresh| fresh.mcp)
                    .unwrap_or_default();
                return self.cancel_connector(cx);
            }
            Err(Refused::Taken) => {
                return self.refuse_connector(
                    Some(ConnectorBad::Name),
                    SharedString::from((said.connector_name_taken)(&name)),
                    cx,
                );
            }
            Err(Refused::Vault(error)) => {
                return self.refuse_connector(
                    None,
                    SharedString::from(vault_failed(true, &error)),
                    cx,
                );
            }
            Err(Refused::Settings(error)) => {
                return self.refuse_connector(None, SharedString::from(error), cx);
            }
        };
        if let Some(was) = &was {
            self.forget_states(was);
            if self
                .connector_said
                .as_ref()
                .is_some_and(|said| said.name == was.name)
            {
                self.connector_said = None;
            }
        }
        self.connectors = connectors;
        self.cancel_connector(cx);
    }

    pub(in crate::window::settings) fn remove_connector(
        &mut self,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        self.connector_note = match connector_add::remove(&self.home.settings(), &self.vault, name)
        {
            Ok(removed) => {
                self.connectors = removed.connectors;
                self.forget_states(&removed.gone);
                if self
                    .connector_said
                    .as_ref()
                    .is_some_and(|said| said.name == name)
                {
                    self.connector_said = None;
                }
                if self
                    .connector_login
                    .as_ref()
                    .is_some_and(|login| login.name == name)
                {
                    self.connector_login = None;
                }
                removed
                    .vault_error
                    .map(|error| SharedString::from(vault_failed(false, &error)))
            }
            Err(connector_add::Refused::Gone) => {
                if let Ok(fresh) = Settings::load(&self.home.settings()) {
                    self.connectors = fresh.mcp;
                }
                None
            }
            Err(connector_add::Refused::Vault(error)) => {
                Some(SharedString::from(vault_failed(false, &error)))
            }
            Err(connector_add::Refused::Settings(error)) => Some(SharedString::from(error)),
            Err(connector_add::Refused::Taken) => None,
        };
        self.kept = self.vault.names().unwrap_or_default();
        cx.notify();
    }
}
