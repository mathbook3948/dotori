//! The connectors section of the settings: the connector list with each one's state and site icon,
//! the form that adds or edits one, and signing in to it.

use std::collections::HashMap;
use std::path::PathBuf;

use dotori_mcp::oauth;
use dotori_mcp::oauth::Credential;
use dotori_mcp::oauth::NotStarted;
use dotori_mcp::oauth::Snag;
use dotori_mcp::relay::State;
use dotori_secret::Secret;
use gpui::Animation;
use gpui::AnimationExt;
use gpui::App;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Transformation;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::radians;
use gpui::svg;

use super::Section;
use super::SettingsView;
use super::edit_actions;
use super::field;
use super::field_ringed;
use super::masked_field;
use super::save_button;
use super::segment;
use super::switch;
use super::text_button;
use super::vault_section::vault_failed;
use crate::connector_add;
use crate::connector_add::Draft;
use crate::connector_add::Refused;
use crate::settings::RelaySettings;
use crate::settings::Settings;
use crate::site_icons;
use crate::site_icons::Kept;
use crate::site_icons::Source;
use crate::vault::now_ms;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folded;
use crate::window::form;
use crate::window::input::TextInput;
use crate::window::motion::SPIN;
use crate::window::parts::PLUS_ICON;
use crate::window::parts::SPINNER_ICON;
use crate::window::parts::Value;
use crate::window::parts::link;
use crate::window::parts::short_url;
use crate::window::parts::value_field;
use crate::window::sign_in;
use crate::window::skeleton::Awaited;
use crate::window::surface::SurfaceExt;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Mark;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::named;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::words::connectors::PRESETS;
use crate::words::connectors::Preset;
use crate::words::connectors::SignIn;
use crate::words::words;

impl SettingsView {
    pub(super) fn connector_icon_sources(&self, server: &RelaySettings) -> Vec<Source> {
        if PRESETS.iter().any(|preset| preset.name == server.name) {
            return Vec::new();
        }
        let named = server.servers().into_iter().find_map(|(part, _)| {
            match self.connector_states.get(&part) {
                Some(State::Connected {
                    icon: Some(icon), ..
                }) => Some(Source::Picture(icon.clone())),
                _ => None,
            }
        });
        let site = server.url.as_deref().and_then(origin_of).map(Source::Site);
        named.into_iter().chain(site).collect()
    }

    pub(super) fn connector_mark(&self, server: &RelaySettings) -> Mark {
        if let Some(preset) = PRESETS.iter().find(|preset| preset.name == server.name) {
            return Mark::Icon(preset.icon);
        }
        let mut shown = Awaited::Known(None);
        for source in self.connector_icon_sources(server) {
            match self.site_icon(&source) {
                Awaited::Known(Some(icon)) => {
                    shown = Awaited::Known(Some(icon));
                    break;
                }
                Awaited::Reading => shown = Awaited::Reading,
                Awaited::Known(None) => {}
            }
        }
        Mark::looked_up(shown, &server.name)
    }

    pub(super) fn site_icon(&self, source: &Source) -> Awaited<Option<PathBuf>> {
        match self.site_icons.get(source) {
            Some(icon) => Awaited::Known(icon.clone()),
            None if self.site_icons_task.is_some() => Awaited::Reading,
            None => Awaited::Known(None),
        }
    }

    pub(super) fn look_up_site_icons(&mut self, cx: &mut Context<Self>) {
        let mut sources: Vec<Source> = match self.section {
            Section::Vault => self
                .sites
                .iter()
                .map(|site| Source::Site(site.origin.clone()))
                .collect(),
            Section::Connectors => self
                .connectors
                .iter()
                .flat_map(|server| self.connector_icon_sources(server))
                .collect(),
            _ => return,
        };
        if self.site_icons_task.is_some() {
            self.site_icons_stale = true;
            return;
        }
        self.site_icons_stale = false;
        let folder = match self.section {
            Section::Connectors => self.home.connector_icons(),
            _ => self.home.site_icons(),
        };
        let read = self.read_site_icons;
        sources.sort();
        sources.dedup();
        self.site_icons_task = Some(cx.spawn(async move |view, cx| {
            let (at, asked) = (folder.clone(), sources.clone());
            let kept = cx
                .background_spawn(async move {
                    asked
                        .into_iter()
                        .filter_map(|source| match site_icons::kept(&at, &source) {
                            Kept::Icon(icon) => Some((source, Some(icon))),
                            Kept::Nothing => Some((source, None)),
                            Kept::Due => None,
                        })
                        .collect::<HashMap<Source, Option<PathBuf>>>()
                })
                .await;
            let _ = view.update(cx, |view, cx| view.keep_site_icons(kept, cx));
            let looked = cx
                .background_spawn(async move {
                    read(&folder, &sources);
                    sources
                        .into_iter()
                        .map(|source| {
                            let icon = site_icons::shown(&folder, &source);
                            (source, icon)
                        })
                        .collect::<HashMap<Source, Option<PathBuf>>>()
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.site_icons_task = None;
                view.show_site_icons(looked, cx);
                if view.site_icons_stale {
                    view.look_up_site_icons(cx);
                }
            });
        }));
    }

    pub(super) fn keep_site_icons(
        &mut self,
        kept: HashMap<Source, Option<PathBuf>>,
        cx: &mut Context<Self>,
    ) {
        let mut icons = self.site_icons.clone();
        icons.extend(kept);
        self.show_site_icons(icons, cx);
    }

    pub(super) fn show_site_icons(
        &mut self,
        icons: HashMap<Source, Option<PathBuf>>,
        cx: &mut Context<Self>,
    ) {
        if self.site_icons != icons {
            self.site_icons = icons;
            cx.notify();
        }
    }

    pub(super) fn picks_connector(&self) -> bool {
        self.connector_form.get().is_none()
            && (self.connector_picking || self.connectors.is_empty())
    }

    pub(super) fn pick_connector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.connector_picking = true;
        self.connector_search
            .update(cx, |input, cx| input.set_text("", cx));
        window.focus(&self.connector_search.focus_handle(cx));
        cx.notify();
    }

    pub(super) fn stop_picking_connector(&mut self, cx: &mut Context<Self>) {
        self.connector_picking = false;
        cx.notify();
    }

    pub(super) fn begin_connector(&mut self, at: Option<usize>, cx: &mut Context<Self>) {
        self.open_connector_form(at, None, cx);
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
    }

    fn edit_connector(&mut self, name: &str, cx: &mut Context<Self>) {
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
                None => preset.is_some_and(|preset| preset.asks),
            },
            asks_client: client_id.is_some(),
            signing: None,
            editing,
        };
        self.connector_form.open_only(key, form, cx);
        self.connector_note = None;
        self.connector_bad = None;
        self.slides.remove(CONNECTOR_KIND);
        cx.notify();
    }

    pub(super) fn cancel_connector(&mut self, cx: &mut Context<Self>) {
        self.connector_form.close_all(cx);
        self.connector_note = None;
        self.connector_bad = None;
        self.slides.remove(CONNECTOR_KIND);
        cx.notify();
    }

    fn refuse_connector(
        &mut self,
        bad: Option<ConnectorBad>,
        said: SharedString,
        cx: &mut Context<Self>,
    ) {
        self.connector_note = Some(said);
        self.connector_bad = bad;
        cx.notify();
    }

    pub(super) fn submit_connector(&mut self, cx: &mut Context<Self>) {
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

    fn sign_in_draft(&mut self, draft: Draft, cx: &mut Context<Self>) {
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
                        cx.open_url(&url);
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

    fn cancel_draft_sign_in(&mut self, cx: &mut Context<Self>) {
        if let Some(form) = self.connector_form.get_mut() {
            form.signing = None;
        }
        cx.notify();
    }

    pub(super) fn draft_signed_in(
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

    fn settle_connector(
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

    pub(super) fn remove_connector(&mut self, name: &str, cx: &mut Context<Self>) {
        let gone = Settings::load(&self.home.settings()).and_then(|mut fresh| {
            let gone = fresh.mcp.iter().find(|server| server.name == name).cloned();
            fresh.mcp.retain(|server| server.name != name);
            connector_add::save(&self.home.settings(), &fresh.mcp)?;
            Ok((fresh, gone))
        });
        self.connector_note = match gone {
            Ok((fresh, gone)) => {
                self.connectors = fresh.mcp;
                if let Some(server) = &gone {
                    self.forget_states(server);
                }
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
                gone.iter()
                    .flat_map(RelaySettings::vault_names)
                    .find_map(|kept| self.vault.remove(kept, now_ms()).err())
                    .map(|error| SharedString::from(vault_failed(false, &error)))
            }
            Err(error) => Some(SharedString::from(error)),
        };
        self.kept = self.vault.names().unwrap_or_default();
        cx.notify();
    }

    pub(super) fn login_connector(&mut self, name: &str, cx: &mut Context<Self>) {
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
                    cx.open_url(&url);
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

    fn cancel_connector_login(&mut self, cx: &mut Context<Self>) {
        self.connector_login = None;
        cx.notify();
    }

    pub(super) fn signed_in(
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
            let mut fresh = Settings::load(&self.home.settings())?;
            let Some(server) = fresh.mcp.iter_mut().find(|server| server.name == name) else {
                discard(&[&Some(kept), &secret]);
                return Err(String::from("the connector was removed meanwhile"));
            };
            let earlier = server.login.replace(kept.clone());
            let earlier_secret = client.map(|client| {
                server.client_id = Some(client.id);
                std::mem::replace(&mut server.client_secret_name, secret.clone())
            });
            if let Err(error) = connector_add::save(&self.home.settings(), &fresh.mcp) {
                discard(&[&Some(kept), &secret]);
                return Err(error);
            }
            discard(&[&earlier, &earlier_secret.flatten()]);
            Ok(fresh)
        });
        self.connector_login = None;
        match saved {
            Ok(fresh) => {
                for server in fresh.mcp.iter().filter(|server| server.name == name) {
                    self.forget_states(server);
                }
                self.connectors = fresh.mcp;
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

    fn login_url_box(&self, theme: &Theme, key: &str, url: &str, cx: &mut Context<Self>) -> Div {
        value_field(
            theme,
            Value {
                id: &format!("connector-url{key}"),
                text: url,
                shown: Some(&short_url(url)),
                opens: true,
                mono: false,
            },
            (&self.copied, |view: &mut Self| &mut view.copied),
            cx,
        )
    }

    fn forget_states(&mut self, server: &RelaySettings) {
        for (name, _) in server.servers() {
            self.connector_states.remove(&name);
        }
    }

    pub(super) fn connectors_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let said = &words().settings;
        let mine_rows: Vec<Row> = self
            .connectors
            .iter()
            .map(|server| {
                let name = server.name.clone();
                let key = format!("connector-{name}");
                let editing = self.connector_form.find(&key, cx);
                let under = match (&server.command, &server.url) {
                    (Some(program), _) if !server.args.is_empty() => {
                        format!("{program} {}", server.args.join(" "))
                    }
                    (Some(program), _) => program.clone(),
                    (None, Some(url)) => url.clone(),
                    (None, None) => server
                        .parts
                        .iter()
                        .map(|part| part.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                };
                let mark = self.connector_mark(server);
                let login = self
                    .connector_login
                    .as_ref()
                    .filter(|login| login.name == server.name);
                let waiting = login.is_some_and(|login| login.asks_client.is_none());
                let state = worst_state(
                    server
                        .servers()
                        .iter()
                        .filter_map(|(part, _)| self.connector_states.get(part)),
                );
                let state_line = if waiting {
                    Some(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .debug_selector({
                                let name = name.clone();
                                move || format!("connector-logging-in-{name}")
                            })
                            .child(spinner(
                                theme,
                                SharedString::from(format!("connector-spin-{name}")),
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted)
                                    .child(said.connector_logging_in),
                            ),
                    )
                } else {
                    match state {
                        Some(State::NeedsLogin) => Some(
                            div()
                                .text_xs()
                                .text_color(theme.warn)
                                .child(said.connector_needs_login),
                        ),
                        Some(State::Failed(why)) => Some(
                            div()
                                .text_xs()
                                .text_color(theme.danger)
                                .child((said.connector_failed)(*why)),
                        ),
                        _ => None,
                    }
                };
                let can_login = !server.addresses().is_empty()
                    && login.is_none()
                    && matches!(state, Some(State::NeedsLogin));
                let button = if waiting {
                    Some(
                        text_button(
                            theme,
                            format!("connector-login-cancel-{name}"),
                            said.connector_cancel,
                        )
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| view.cancel_connector_login(cx))),
                    )
                } else if can_login {
                    let signing = name.clone();
                    Some(
                        text_button(
                            theme,
                            format!("connector-login-{name}"),
                            said.connector_login,
                        )
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.login_connector(&signing, cx);
                        })),
                    )
                } else {
                    None
                };
                let mut has_below = state_line.is_some() || button.is_some();
                let mut below = div().flex().flex_col().gap_2().when(has_below, |below| {
                    below.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .children(state_line)
                            .children(button),
                    )
                });
                if let Some(url) = login.and_then(|login| login.url.as_deref()) {
                    has_below = true;
                    below = below.child(self.login_url_box(theme, &format!("-{name}"), url, cx));
                }
                if let Some(fields) = login.and_then(|login| login.asks_client.as_ref()) {
                    has_below = true;
                    let signing = name.clone();
                    below = below
                        .child(field_ringed(
                            theme,
                            window,
                            cx,
                            said.connector_client_id,
                            [],
                            &fields.id,
                            false,
                        ))
                        .child(field_ringed(
                            theme,
                            window,
                            cx,
                            said.connector_client_secret,
                            [form::about(said.connector_client_secret_optional)],
                            &fields.secret,
                            false,
                        ))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap_2()
                                .child(
                                    text_button(
                                        theme,
                                        format!("connector-client-id-cancel-{name}"),
                                        said.connector_cancel,
                                    )
                                    .in_tab_order(theme)
                                    .on_click(cx.listener(
                                        |view, _, _, cx| {
                                            view.cancel_connector_login(cx);
                                        },
                                    )),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "connector-client-id-login-{name}"
                                        )))
                                        .debug_selector({
                                            let name = name.clone();
                                            move || format!("connector-client-id-login-{name}")
                                        })
                                        .px_3()
                                        .py_1p5()
                                        .rounded_md()
                                        .main_button(theme)
                                        .cursor_pointer()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .hover(|button| button.opacity(0.9))
                                        .child(said.connector_login)
                                        .in_tab_order(theme)
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.login_connector(&signing, cx);
                                        })),
                                ),
                        );
                }
                if let Some(note) = self
                    .connector_said
                    .as_ref()
                    .filter(|note| note.name == server.name)
                {
                    has_below = true;
                    below = below.child(
                        div()
                            .text_xs()
                            .text_color(if note.alarm {
                                theme.danger
                            } else {
                                theme.muted
                            })
                            .child(note.text.clone()),
                    );
                }
                let forget = table::remove(
                    theme,
                    SharedString::from(format!("forget-connector-{name}")),
                    said.connector_remove,
                )
                .in_tab_order(theme)
                .on_click(cx.listener({
                    let name = name.clone();
                    move |view, _, _, cx| {
                        view.remove_connector(&name, cx);
                        cx.stop_propagation();
                    }
                }));
                let open = editing.as_ref().is_some_and(Folded::opens);
                Row::new(
                    key,
                    vec![
                        table::named(theme, &mark, &server.name, ""),
                        table::said(under, theme.muted),
                    ],
                )
                .removed_by(forget)
                .opens(cx.listener(move |view, _, _, cx| {
                    if open {
                        view.cancel_connector(cx);
                    } else {
                        view.edit_connector(&name, cx);
                    }
                }))
                .below(has_below.then(|| below.into_any_element()))
                .folds(editing, |form| self.connector_form(theme, window, cx, form))
            })
            .collect();
        let mine = (!self.connectors.is_empty()).then(|| {
            table(
                theme,
                &[
                    Column {
                        name: said.connector_column,
                        width: Width::Share(0.4),
                    },
                    Column {
                        name: said.connector_where_column,
                        width: Width::Rest,
                    },
                ],
                mine_rows,
            )
        });
        if let Some(form) = self
            .connector_form
            .get()
            .filter(|form| form.editing.is_none())
        {
            return form::filled(theme, self.connector_form(theme, window, cx, form));
        }
        if self.picks_connector() {
            return self.connector_picker(theme, cx);
        }
        div().flex().flex_col().gap_2().children(mine).children(
            self.connector_note
                .clone()
                .map(|note| div().text_xs().text_color(theme.danger).child(note)),
        )
    }

    fn connector_form(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        form: &ConnectorForm,
    ) -> Div {
        let said = &words().settings;
        let parts = form
            .editing
            .as_ref()
            .is_some_and(|server| !server.parts.is_empty());
        let kind = usize::from(form.by_program);
        let address = segment(
            theme,
            String::from("connector-kind-address"),
            said.connector_address.into(),
            !form.by_program,
        )
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, _, cx| {
            if let Some(form) = view.connector_form.get_mut() {
                form.by_program = false;
            }
            view.slid(CONNECTOR_KIND, 1);
            cx.notify();
        }));
        let program = segment(
            theme,
            String::from("connector-kind-program"),
            said.connector_program.into(),
            form.by_program,
        )
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, _, cx| {
            if let Some(form) = view.connector_form.get_mut() {
                form.by_program = true;
            }
            view.slid(CONNECTOR_KIND, 0);
            cx.notify();
        }));
        let where_ = if form.by_program {
            div()
                .flex()
                .flex_col()
                .gap_4()
                .child(field_ringed(
                    theme,
                    window,
                    cx,
                    said.connector_program,
                    [],
                    &form.program,
                    self.connector_bad == Some(ConnectorBad::Where),
                ))
                .child(field(
                    theme,
                    window,
                    cx,
                    said.connector_args,
                    [],
                    &form.args,
                ))
        } else {
            div().child(field_ringed(
                theme,
                window,
                cx,
                said.connector_address,
                [],
                &form.address,
                self.connector_bad == Some(ConnectorBad::Where),
            ))
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(field_ringed(
                theme,
                window,
                cx,
                said.name,
                [form::about(said.connector_name_hint)],
                &form.name,
                self.connector_bad == Some(ConnectorBad::Name),
            ))
            .children((form.asks_token() && !parts).then(|| {
                form::row_beside(
                    theme,
                    said.connector_kind,
                    self.track(
                        theme,
                        window,
                        CONNECTOR_KIND,
                        kind,
                        vec![
                            (said.connector_address.into(), address),
                            (said.connector_program.into(), program),
                        ],
                    ),
                    [],
                )
            }))
            .children((!parts).then_some(where_))
            .children(self.connector_credentials(theme, window, cx, form))
            .children(
                self.connector_note
                    .clone()
                    .map(|note| div().text_xs().text_color(theme.danger).child(note)),
            )
            .child(form::row_beside(
                theme,
                said.connector_ask,
                switch(
                    theme,
                    "connector-ask",
                    form.ask,
                    self.flipped("connector-ask"),
                )
                .in_tab_order(theme)
                .on_click(cx.listener(|view, _, _, cx| {
                    if let Some(form) = view.connector_form.get_mut() {
                        form.ask = !form.ask;
                    }
                    view.slid("connector-ask", 0);
                    cx.notify();
                })),
                [],
            ))
            .children(
                form.signing
                    .as_ref()
                    .and_then(|signing| signing.url.as_deref())
                    .map(|url| self.login_url_box(theme, "", url, cx)),
            )
            .child(match &form.signing {
                Some(signing) => div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .debug_selector(|| String::from("connector-signing"))
                            .child(spinner(theme, SharedString::from("connector-spin")))
                            .child(div().text_xs().text_color(theme.muted).child(
                                if signing.url.is_some() {
                                    said.connector_logging_in
                                } else {
                                    said.connector_checking
                                },
                            )),
                    )
                    .child(
                        text_button(theme, "connector-signing-cancel", said.connector_cancel)
                            .in_tab_order(theme)
                            .on_click(cx.listener(|view, _, _, cx| view.cancel_draft_sign_in(cx))),
                    ),
                None if form.editing.is_some() => edit_actions(
                    text_button(theme, "connector-edit-cancel", said.connector_cancel)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| view.cancel_connector(cx))),
                    save_button(theme, "connector-save", said.save)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| view.submit_connector(cx))),
                ),
                None => div().flex().justify_end().pt_1().child(
                    save_button(theme, "connector-add", said.connector_add)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| view.submit_connector(cx))),
                ),
            })
    }

    fn connector_credentials(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        form: &ConnectorForm,
    ) -> Option<Div> {
        let said = &words().settings;
        let mut fields: Vec<Div> = Vec::new();
        if form.asks_token() {
            fields.push(field_ringed(
                theme,
                window,
                cx,
                said.connector_token,
                [],
                &form.token,
                self.connector_bad == Some(ConnectorBad::Token),
            ));
        }
        if form.asks_client {
            let bad = self.connector_bad == Some(ConnectorBad::Client);
            fields.push(field_ringed(
                theme,
                window,
                cx,
                said.connector_client_id,
                [],
                &form.client_id,
                bad,
            ));
            fields.push(field_ringed(
                theme,
                window,
                cx,
                said.connector_client_secret,
                (!form.keeps_client_secret(cx))
                    .then(|| form::about(said.connector_client_secret_optional)),
                &form.client_secret,
                bad,
            ));
        }
        let page = form.page().map(|page| {
            let shown = page
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_end_matches('/');
            div().flex().text_xs().line_height(px(18.)).child(link(
                theme,
                "connector-token-page",
                shown.to_owned(),
                page,
            ))
        });
        if fields.is_empty() && page.is_none() {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(div().flex().flex_col().gap_4().children(fields))
                .children(page),
        )
    }

    fn connector_picker(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let said = &words().settings;
        let query = self.connector_search.read(cx).text().to_owned();
        let mut rows: Vec<Row> = presets_left(&self.connectors, &query)
            .into_iter()
            .map(|at| {
                let preset = &PRESETS[at];
                Row::new(
                    format!("preset-{}", preset.name),
                    vec![named(
                        theme,
                        &Mark::Icon(preset.icon),
                        preset.title,
                        words().connectors[at],
                    )],
                )
                .leads(cx.listener(move |view, _, _, cx| view.begin_connector(Some(at), cx)))
            })
            .collect();
        rows.push(
            Row::new(
                "connector-own",
                vec![named(
                    theme,
                    &Mark::Icon(PLUS_ICON),
                    said.connector_own,
                    said.connector_own_about,
                )],
            )
            .leads(cx.listener(|view, _, _, cx| view.begin_connector(None, cx))),
        );
        table(
            theme,
            &[Column {
                name: said.connectors_known,
                width: Width::Rest,
            }],
            rows,
        )
    }
}

struct ClientFields {
    id: Entity<TextInput>,
    secret: Entity<TextInput>,
}

pub(super) struct ConnectorLogin {
    name: String,
    asks_client: Option<ClientFields>,
    url: Option<String>,
    _run: Option<sign_in::Run>,
}

pub(super) struct FormSignIn {
    pub(super) draft: Draft,
    pub(super) url: Option<String>,
    pub(super) _run: Option<sign_in::Run>,
}

pub(super) struct ConnectorSaid {
    name: String,
    text: SharedString,
    alarm: bool,
}

pub(super) struct ConnectorForm {
    preset: Option<usize>,
    pub(super) name: Entity<TextInput>,
    pub(super) address: Entity<TextInput>,
    pub(super) program: Entity<TextInput>,
    args: Entity<TextInput>,
    pub(super) token: Entity<TextInput>,
    pub(super) client_id: Entity<TextInput>,
    pub(super) client_secret: Entity<TextInput>,
    pub(super) by_program: bool,
    pub(super) ask: bool,
    pub(super) asks_client: bool,
    pub(super) signing: Option<FormSignIn>,
    pub(super) editing: Option<RelaySettings>,
}

impl ConnectorForm {
    fn place(&self, cx: &App) -> RelaySettings {
        let parts = self
            .editing
            .as_ref()
            .is_some_and(|server| !server.parts.is_empty());
        let read = |input: &Entity<TextInput>| input.read(cx).text().trim().to_owned();
        RelaySettings {
            url: (!parts && !self.by_program).then(|| read(&self.address)),
            command: (!parts && self.by_program).then(|| read(&self.program)),
            args: if !parts && self.by_program {
                read(&self.args)
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect()
            } else {
                Vec::new()
            },
            ..RelaySettings::default()
        }
    }

    pub(super) fn keeps_token(&self, cx: &App) -> bool {
        self.editing.as_ref().is_some_and(|was| {
            was.token_name.is_some() && connector_add::same_place(was, &self.place(cx))
        })
    }

    pub(super) fn keeps_client_secret(&self, cx: &App) -> bool {
        self.editing.as_ref().is_some_and(|was| {
            was.client_secret_name.is_some()
                && connector_add::same_place(was, &self.place(cx))
                && was.client_id.as_deref() == Some(self.client_id.read(cx).text().trim())
        })
    }

    pub(super) fn preset(&self) -> Option<&'static Preset> {
        self.preset.map(|at| &PRESETS[at])
    }

    fn sign_in(&self) -> Option<&'static SignIn> {
        self.preset().map(|preset| &preset.sign_in)
    }

    fn asks_token(&self) -> bool {
        matches!(self.sign_in(), None | Some(SignIn::Token { .. }))
    }

    pub(super) fn page(&self) -> Option<&'static str> {
        match self.sign_in()? {
            SignIn::Token { page } => Some(page),
            SignIn::Registers => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ConnectorBad {
    Name,
    Where,
    Token,
    Client,
}

fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "https" | "http") {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    (!host.is_empty() && !host.contains('@')).then(|| format!("{scheme}://{host}"))
}

pub(super) fn presets_left(connectors: &[RelaySettings], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    PRESETS
        .iter()
        .enumerate()
        .filter(|(_, preset)| !connectors.iter().any(|server| server.name == preset.name))
        .filter(|(at, preset)| {
            [preset.title, preset.name, words().connectors[*at]]
                .iter()
                .any(|text| text.to_lowercase().contains(&query))
        })
        .map(|(at, _)| at)
        .collect()
}

fn worst_state<'a>(states: impl Iterator<Item = &'a State>) -> Option<&'a State> {
    states.max_by_key(|state| match state {
        State::NeedsLogin => 2,
        State::Failed(_) => 1,
        State::Connected { .. } => 0,
    })
}

const CONNECTOR_KIND: &str = "connector-kind";

fn spinner(theme: &Theme, id: impl Into<gpui::ElementId>) -> impl IntoElement {
    svg()
        .path(SPINNER_ICON)
        .size(px(14.))
        .text_color(theme.muted)
        .with_animation(
            id,
            Animation::new(SPIN.duration)
                .repeat()
                .with_easing(|t| SPIN.curve.ease(t)),
            |icon, t| {
                icon.with_transformation(Transformation::rotate(radians(t * std::f32::consts::TAU)))
            },
        )
}
