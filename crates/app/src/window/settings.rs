use std::collections::BTreeMap;
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use std::thread;

use dotori_connectors::channel::link::Link;
use dotori_core::llm::CheckError;
use dotori_mcp::relay::State;
use dotori_secret::Secret;
use gpui::App;
use gpui::Context;
use gpui::Entity;
use gpui::EntityId;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::MouseButton;
use gpui::ScrollHandle;
use gpui::SharedString;
use gpui::Subscription;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use tokio::sync::oneshot;

use crate::accounts;
use crate::accounts::Site;
use crate::channel_states;
use crate::character::Character;
use crate::connector_states;
use crate::desktop_apps;
use crate::desktop_apps::AllowedApp;
use crate::first_run;
use crate::first_run::FirstRun;
use crate::first_run::Step;
use crate::home::Home;
use crate::pc_store::PcStore;
use crate::provider_status;
use crate::provider_status::Status as ProviderStatus;
use crate::routines::Routines;
use crate::secrets;
use crate::secrets::Named;
use crate::settings::ASSISTANT_NAME;
use crate::settings::AssistantSettings;
use crate::settings::DiscordForm;
use crate::settings::Form;
use crate::settings::LARGEST_CONTEXT_WINDOW;
use crate::settings::LARGEST_MAX_TOKENS;
use crate::settings::ModelSettings;
use crate::settings::Provider;
use crate::settings::ProviderSettings;
use crate::settings::RelaySettings;
use crate::settings::Settings;
use crate::settings::SlackForm;
use crate::settings::SubSessionSettings;
use crate::settings::TelegramForm;
use crate::site_icons;
use crate::site_icons::Source;
use crate::usage::Span;
use crate::vault::Vault;
use crate::vault::lookup;
use crate::window::Title;
use crate::window::focus::FocusExt;
use crate::window::fold::Folding;
use crate::window::form;
use crate::window::head::Head;
use crate::window::identity;
use crate::window::identity::Identity;
use crate::window::input::TextInput;
use crate::window::line::Elide;
use crate::window::modal::Modal;
use crate::window::pages::PANE_EDGE;
use crate::window::pages::PANE_GAP;
use crate::window::pages::PANE_TOP;
use crate::window::parts::Copied;
use crate::window::parts::prose;
use crate::window::parts::typeface;
use crate::window::pcs::Joiner;
use crate::window::pcs::PcsView;
use crate::window::pcs::join_in_background;
use crate::window::sandbox::SandboxSetup;
use crate::window::theme::Theme;
use crate::window::tokens::ABOUT;
use crate::window::tokens::AVATAR;
use crate::window::tokens::FIELD_RADIUS;
use crate::window::tokens::GREETING;
use crate::window::tokens::GROUP_GAP;
use crate::window::tokens::PAGE;
use crate::window::tokens::SETTINGS;
use crate::window::wheel::Wheel;
use crate::window::wheel::Wheels;
use crate::window::wheel::scroller;
use crate::words::words;

/// The settings window. It changes the settings, which the daemon follows while it runs.
pub(crate) struct SettingsView {
    home: Home,
    title: Option<Title>,
    earlier: Settings,
    provider: Provider,
    model: Entity<TextInput>,
    summary_model: Entity<TextInput>,
    base_url: Entity<TextInput>,
    api_key: Entity<TextInput>,
    context_window: Entity<TextInput>,
    max_tokens: Entity<TextInput>,
    effort: Entity<TextInput>,
    providers: Vec<ProviderDraft>,
    provider_status: Vec<ProviderStatus>,
    provider_status_tasks: Vec<Task<()>>,
    provider_form_task: Option<Task<()>>,
    provider_login_task: Option<Task<()>>,
    provider_card_tasks: Vec<Task<()>>,
    provider_card_seq: usize,
    provider_status_seq: usize,
    runner_models: RunnerModels,
    read_runner_models: ReadModels,
    provider_form: Folding<ProviderForm>,
    ask: Option<Modal>,
    hidden: HashMap<Provider, Form>,
    slack_on: bool,
    slack_owner: Entity<TextInput>,
    slack_app_token: Entity<TextInput>,
    slack_bot_token: Entity<TextInput>,
    telegram_on: bool,
    telegram_owner: Entity<TextInput>,
    telegram_token: Entity<TextInput>,
    discord_on: bool,
    discord_owner: Entity<TextInput>,
    discord_token: Entity<TextInput>,
    connectors: Vec<RelaySettings>,
    connector_form: Folding<ConnectorForm>,
    vault_form: Folding<VaultForm>,
    connector_picking: bool,
    connector_search: Entity<TextInput>,
    connector_note: Option<SharedString>,
    connector_bad: Option<ConnectorBad>,
    connector_states: BTreeMap<String, State>,
    channel_states: BTreeMap<String, Link>,
    connector_login: Option<ConnectorLogin>,
    connector_said: Option<ConnectorSaid>,
    copied: Copied,
    vault: Vault,
    site_icons: HashMap<Source, Option<PathBuf>>,
    site_icons_task: Option<Task<()>>,
    site_icons_stale: bool,
    read_site_icons: fn(&Path, &[Source]) -> bool,
    kept: Vec<String>,
    sites: Vec<Site>,
    named: Vec<Named>,
    apps: Vec<AllowedApp>,
    app_flips: HashMap<String, usize>,
    _watch_vault: Task<()>,
    name: Entity<TextInput>,
    browser_path: Entity<TextInput>,
    dressing: bool,
    browsing: Option<Task<()>>,
    note: Option<Note>,
    gaps: Vec<Gap>,
    look_saving: Option<Task<()>>,
    pcs: Entity<PcsView>,
    instructions: instructions::Instructions,
    walk: Option<Step>,
    sandbox: Option<Entity<SandboxSetup>>,
    moves: usize,
    slides: HashMap<&'static str, (usize, usize)>,
    forward: bool,
    checking: Option<Task<()>>,
    check: Check,
    open_chat: fn(&mut Window, &mut App),
    chat_opening: bool,
    join: Option<onboarding::JoinScreen>,
    joiner: Joiner,
    section: Section,
    scroll: Wheel<ScrollHandle>,
    saved: HashMap<&'static str, String>,
    watching: Vec<Subscription>,
    open_picker: Option<&'static str>,
    highlight: usize,
    picker_focus: FocusHandle,
    picker_scroll: Wheel<ScrollHandle>,
    wheels: Wheels,
    drawn: picker::Drawn,
    served: Served,
    served_for: Option<picker::Asked>,
    asking: Option<Task<()>>,
    list: picker::List,
    zone: Option<String>,
    usage_span: Span,
    usage: usage::Shown,
    search: Entity<TextInput>,
    embedding: search::Search,
    unused: Vec<String>,
    glide: Option<Glide>,
    greeting_picture: Entity<Head>,
    avatar_picture: Entity<Head>,
    about_picture: Entity<Head>,
    starts_at_login: bool,
    newer: Newer,
    updating: Option<Task<()>>,
    ask_releases: AskReleases,
    install: Install,
    open_file: OpenFile,
    got: Arc<AtomicU64>,
}

#[derive(Clone, Copy)]
struct Glide {
    part: Part,
    began: Option<(std::time::Instant, gpui::Pixels)>,
}

const ALL_PARTS: [&str; 9] = [
    "model",
    "sub_sessions",
    "memory",
    "slack",
    "telegram",
    "discord",
    "assistant",
    "pc",
    "browser",
];

/// Asks the window the settings are in to show the conversation again.
pub(crate) struct BackToChat;

impl gpui::EventEmitter<BackToChat> for SettingsView {}

#[derive(Clone)]
enum Note {
    Failed(SharedString),
}

#[derive(Clone)]
struct Gap {
    part: &'static str,
    fields: Vec<EntityId>,
    words: SharedString,
}

impl SettingsView {
    pub(crate) fn new(
        home: Home,
        settings: Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::opened(home, settings, None, window, cx)
    }

    /// The settings walked one step at a time, from the step the owner had not finished, or
    /// else from the welcome.
    pub(crate) fn onboarding(
        home: Home,
        settings: Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let linux = cfg!(target_os = "linux");
        let step = match first_run::read(&PcStore::new(&home)) {
            FirstRun::At(Step::Sandbox) if !linux => Step::Elsewhere,
            FirstRun::At(step) => step,
            FirstRun::Unbegun | FirstRun::Joined | FirstRun::Done => Step::Welcome,
        };
        let mut view = Self::opened(home.clone(), settings, Some(step), window, cx);
        if linux {
            let setup = cx.new(|cx| SandboxSetup::new(home, cx));
            view.watch_sandbox(setup, cx);
        }
        view
    }

    fn opened(
        home: Home,
        settings: Settings,
        walk: Option<Step>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let form = Form::of(&settings.model);
        let apps = desktop_apps::apps(&settings).to_vec();
        let field = |placeholder: &'static str, text: Option<String>, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut input = TextInput::new(placeholder, cx);
                if let Some(text) = text {
                    input.set_text(&text, cx);
                }
                input
            })
        };
        let secret = |cx: &mut Context<Self>| {
            let input = cx.new(|cx| TextInput::masked("", cx));
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            input
        };
        let api_key = secret(cx);
        let hidden = Provider::ALL
            .into_iter()
            .filter(|provider| *provider != form.provider)
            .map(|provider| {
                (
                    provider,
                    Form {
                        provider,
                        ..Form::default()
                    },
                )
            })
            .collect();
        let pcs = {
            let home = home.clone();
            let settings = settings.clone();
            cx.new(|cx| PcsView::new(home, settings, cx))
        };
        let zone = Routines::of(&home).zone_name().ok().flatten();
        let search = cx.new(|cx| TextInput::new(words().settings.search, cx));
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        let connector_search = cx.new(|cx| TextInput::new(words().settings.connector_search, cx));
        cx.observe(&connector_search, |_, _, cx| cx.notify())
            .detach();
        let embedding = search::Search::of(&settings, cx);
        let instructions = instructions::Instructions::of(&settings, home.settings(), cx);
        let slack = SlackForm::of(settings.slack.as_ref());
        let sessions = settings.sub_sessions.clone().unwrap_or_default();
        let entries = sessions.effective();
        let providers: Vec<ProviderDraft> = entries
            .into_iter()
            .map(|provider| ProviderDraft {
                id: provider.id,
                label: provider.label,
                kind: provider.kind,
                command: provider
                    .command
                    .map(|command| command.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                model: provider.model.unwrap_or_default(),
                account: provider.account,
            })
            .collect();
        let provider_status = vec![ProviderStatus::Checking; providers.len()];
        let telegram = TelegramForm::of(settings.telegram.as_ref());
        let telegram_token = secret(cx);
        let discord = DiscordForm::of(settings.discord.as_ref());
        let discord_token = secret(cx);
        let slack_app_token = secret(cx);
        let slack_bot_token = secret(cx);
        let vault = Vault::new(&home);
        let kept = vault.names().unwrap_or_default();
        let sites = accounts::sites(&vault).unwrap_or_default();
        let named = secrets::named(&vault).unwrap_or_default();
        let connector_states = connector_states::read(&PcStore::new(&home));
        let channel_states = channel_states::read(&PcStore::new(&home));
        let watch_vault = {
            let watched = Arc::new(Vault::new(&home));
            let states_store = PcStore::new(&home);
            let settings_path = home.settings();
            cx.spawn(async move |view, cx| {
                let mut seen = None;
                loop {
                    let vault = Arc::clone(&watched);
                    let changes = cx
                        .background_spawn(async move { vault.changes().ok() })
                        .await;
                    let changed = seen.is_some() && changes != seen;
                    seen = changes;
                    let states_at = states_store.clone();
                    let settings_at = settings_path.clone();
                    let (states, links, apps) = cx
                        .background_spawn(async move {
                            (
                                connector_states::read(&states_at),
                                channel_states::read(&states_at),
                                Settings::load(&settings_at)
                                    .ok()
                                    .map(|settings| desktop_apps::apps(&settings).to_vec()),
                            )
                        })
                        .await;
                    let shown = view.update(cx, |view, cx| {
                        if let Some(apps) = apps
                            && view.apps != apps
                        {
                            view.apps = apps;
                            cx.notify();
                        }
                        if view.connector_states != states {
                            view.connector_states = states;
                            view.look_up_site_icons(cx);
                            cx.notify();
                        }
                        if view.channel_states != links {
                            view.channel_states = links;
                            cx.notify();
                        }
                    });
                    if shown.is_err() {
                        return;
                    }
                    if changed {
                        let vault = Arc::clone(&watched);
                        let (kept, sites, named) = cx
                            .background_spawn(async move {
                                (
                                    vault.names().unwrap_or_default(),
                                    accounts::sites(&vault).unwrap_or_default(),
                                    secrets::named(&vault).unwrap_or_default(),
                                )
                            })
                            .await;
                        let shown = view.update(cx, |view, cx| {
                            view.kept = kept;
                            view.sites = sites;
                            view.named = named;
                            view.look_up_site_icons(cx);
                            cx.notify();
                        });
                        if shown.is_err() {
                            return;
                        }
                    }
                    cx.background_executor().timer(VAULT_LOOK_EVERY).await;
                }
            })
        };
        let name = field(
            ASSISTANT_NAME,
            settings
                .assistant
                .as_ref()
                .and_then(|assistant| assistant.name.clone()),
            cx,
        );
        let connectors = settings.mcp.clone();
        let browser_path = cx.new(|cx| {
            let placeholder = dotori_mcp::browser::automatic(&home.chrome())
                .map(|path| path.display().to_string())
                .unwrap_or_default();
            let mut input = TextInput::new(placeholder, cx).eliding(Elide::Path);
            if let Some(path) = settings
                .browser
                .as_ref()
                .and_then(|browser| browser.path.as_ref())
            {
                input.set_text(&path.display().to_string(), cx);
            }
            input
        });
        let starts_at_login = PcStore::new(&home).starts_at_login().unwrap_or(true);
        let mut view = Self {
            title: walk
                .is_some()
                .then(|| Title::new(|| (words().common.onboarding_title)())),
            pcs,
            instructions,
            home,
            earlier: settings,
            provider: form.provider,
            model: field("", form.model, cx),
            summary_model: field("", form.summary_model, cx),
            base_url: field("", form.base_url, cx),
            api_key,
            context_window: field("", form.context_window.map(|tokens| tokens.to_string()), cx),
            max_tokens: field("", form.max_tokens.map(|tokens| tokens.to_string()), cx),
            effort: field("", form.effort, cx),
            providers,
            provider_status,
            provider_status_tasks: Vec::new(),
            provider_form_task: None,
            provider_login_task: None,
            provider_card_tasks: Vec::new(),
            provider_card_seq: 0,
            provider_status_seq: 0,
            runner_models: RunnerModels::default(),
            read_runner_models: if cfg!(test) {
                |_, _, _, _| Vec::new()
            } else {
                provider_status::models
            },
            provider_form: Folding::default(),
            ask: None,
            hidden,
            slack_on: slack.on,
            slack_owner: field("U012AB3CD", slack.owner, cx),
            slack_app_token,
            slack_bot_token,
            telegram_on: telegram.on,
            telegram_owner: field("123456789", telegram.owner, cx),
            telegram_token,
            discord_on: discord.on,
            discord_owner: field("123456789012345678", discord.owner, cx),
            discord_token,
            connectors,
            connector_form: Folding::default(),
            vault_form: Folding::default(),
            connector_picking: false,
            connector_search,
            connector_note: None,
            connector_bad: None,
            connector_states,
            channel_states,
            connector_login: None,
            copied: Copied::default(),
            connector_said: None,
            vault,
            site_icons: HashMap::new(),
            site_icons_task: None,
            site_icons_stale: false,
            read_site_icons: site_icons::refresh,
            kept,
            sites,
            named,
            apps,
            app_flips: HashMap::new(),
            _watch_vault: watch_vault,
            name,
            browser_path,
            dressing: false,
            browsing: None,
            note: None,
            gaps: Vec::new(),
            look_saving: None,
            walk,
            sandbox: None,
            moves: 0,
            slides: HashMap::new(),
            forward: true,
            checking: None,
            check: check_model,
            open_chat: crate::window::turn_to_chat,
            chat_opening: false,
            join: None,
            joiner: join_in_background,
            section: Section::ALL[0],
            scroll: Wheel::new(),
            saved: HashMap::new(),
            watching: Vec::new(),
            open_picker: None,
            highlight: 0,
            picker_focus: cx.focus_handle(),
            picker_scroll: Wheel::new(),
            wheels: Wheels::default(),
            drawn: picker::Drawn::default(),
            served: Served::Unasked,
            served_for: None,
            asking: None,
            list: picker::LIST,
            zone,
            usage_span: Span::default(),
            usage: usage::Shown::default(),
            search,
            embedding,
            unused: Vec::new(),
            glide: None,
            greeting_picture: cx.new(|_| Head::new(GREETING, |theme| theme.canvas)),
            avatar_picture: cx.new(|_| Head::new(AVATAR, |theme| theme.surface)),
            about_picture: cx.new(|_| Head::new(ABOUT, |theme| theme.surface)),
            starts_at_login,
            newer: Newer::Unasked,
            updating: None,
            ask_releases: ASK_RELEASES,
            install: INSTALL,
            got: Arc::default(),
            open_file: OPEN_FILE,
        };
        view.show_saved_key(cx);
        view.saved = ALL_PARTS
            .iter()
            .map(|part| (*part, view.shown_part(part, cx)))
            .collect();
        view.watch_fields(window, cx);
        view
    }

    fn show_saved_key(&mut self, cx: &mut Context<Self>) {
        if self.walk.is_none() || !self.api_key.read(cx).text().is_empty() {
            return;
        }
        let saved = self.vault.get(self.api_key_name()).ok().flatten();
        if let Some(saved) = saved {
            self.api_key
                .update(cx, |input, cx| input.set_text(saved.expose(), cx));
        }
    }

    fn choose(&mut self, provider: Provider, cx: &mut Context<Self>) {
        if self.provider == provider || self.held() {
            return;
        }
        self.slid(PROVIDER, self.provider.place());
        let shown = self.form(cx);
        self.hidden.insert(self.provider, shown);
        let next = self.hidden.remove(&provider).unwrap_or(Form {
            provider,
            ..Form::default()
        });
        let fill = |field: &Entity<TextInput>, text: Option<String>, cx: &mut Context<Self>| {
            field.update(cx, |input, cx| {
                input.set_text(text.as_deref().unwrap_or(""), cx)
            });
        };
        fill(&self.model, next.model, cx);
        fill(&self.summary_model, next.summary_model, cx);
        fill(&self.base_url, next.base_url, cx);
        self.api_key.update(cx, |input, cx| input.set_text("", cx));
        fill(&self.effort, next.effort, cx);
        fill(
            &self.context_window,
            next.context_window.map(|tokens| tokens.to_string()),
            cx,
        );
        fill(
            &self.max_tokens,
            next.max_tokens.map(|tokens| tokens.to_string()),
            cx,
        );
        self.provider = provider;
        self.served = Served::Unasked;
        self.served_for = None;
        self.open_picker = None;
        self.show_saved_key(cx);
        self.note = None;
        self.save_part("model", true, cx);
        cx.notify();
    }

    fn form(&self, cx: &Context<Self>) -> Form {
        let read = |field: &Entity<TextInput>| {
            let text = field.read(cx).text().trim().to_owned();
            (!text.is_empty()).then_some(text)
        };
        Form {
            provider: self.provider,
            model: read(&self.model),
            summary_model: read(&self.summary_model),
            base_url: read(&self.base_url),
            context_window: typed_count(&self.context_window, LARGEST_CONTEXT_WINDOW, cx)
                .ok()
                .flatten(),
            max_tokens: typed_count(&self.max_tokens, LARGEST_MAX_TOKENS, cx)
                .ok()
                .flatten(),
            effort: self
                .provider
                .has_effort()
                .then(|| read(&self.effort))
                .flatten(),
        }
    }

    fn checking(&self) -> bool {
        self.checking.is_some()
    }

    fn sub_session_settings(&self) -> Option<SubSessionSettings> {
        let command = |provider: &ProviderDraft| {
            (!provider.command.trim().is_empty())
                .then(|| provider.command.trim().to_owned())
                .map(PathBuf::from)
        };
        let model = |provider: &ProviderDraft| {
            (!provider.model.trim().is_empty()).then(|| provider.model.trim().to_owned())
        };
        Some(SubSessionSettings {
            providers: self
                .providers
                .iter()
                .map(|provider| ProviderSettings {
                    id: provider.id.clone(),
                    label: provider.label.clone(),
                    kind: provider.kind,
                    command: command(provider),
                    model: model(provider),
                    account: provider.account.clone(),
                })
                .collect(),
        })
    }

    fn slack_form(&self, cx: &Context<Self>) -> SlackForm {
        let read = |field: &Entity<TextInput>| {
            let text = field.read(cx).text().trim().to_owned();
            (!text.is_empty()).then_some(text)
        };
        SlackForm {
            on: self.slack_on,
            owner: read(&self.slack_owner),
        }
    }

    fn telegram_form(&self, cx: &Context<Self>) -> TelegramForm {
        let read = |field: &Entity<TextInput>| {
            let text = field.read(cx).text().trim().to_owned();
            (!text.is_empty()).then_some(text)
        };
        TelegramForm {
            on: self.telegram_on,
            owner: read(&self.telegram_owner),
        }
    }

    fn discord_form(&self, cx: &Context<Self>) -> DiscordForm {
        let read = |field: &Entity<TextInput>| {
            let text = field.read(cx).text().trim().to_owned();
            (!text.is_empty()).then_some(text)
        };
        DiscordForm {
            on: self.discord_on,
            owner: read(&self.discord_owner),
        }
    }

    fn shown_part(&self, part: &str, cx: &App) -> String {
        let text = |input: &Entity<TextInput>| input.read(cx).text().to_owned();
        match part {
            "model" => format!(
                "{:?}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
                self.provider,
                text(&self.model),
                text(&self.summary_model),
                text(&self.base_url),
                text(&self.api_key),
                text(&self.effort),
                text(&self.context_window),
                text(&self.max_tokens),
            ),
            "sub_sessions" => self
                .providers
                .iter()
                .map(|provider| {
                    format!(
                        "{:?}|{}|{}|{}|{:?}",
                        provider.kind,
                        provider.label,
                        provider.command,
                        provider.model,
                        provider.account,
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
            "slack" => format!(
                "{}\n{}\n{}\n{}",
                self.slack_on,
                text(&self.slack_owner),
                text(&self.slack_app_token),
                text(&self.slack_bot_token),
            ),
            "telegram" => format!(
                "{}\n{}\n{}",
                self.telegram_on,
                text(&self.telegram_owner),
                text(&self.telegram_token),
            ),
            "discord" => format!(
                "{}\n{}\n{}",
                self.discord_on,
                text(&self.discord_owner),
                text(&self.discord_token),
            ),
            "memory" => self.shown_search(cx),
            "assistant" => text(&self.name),
            "browser" => browser_file(&text(&self.browser_path)),
            "pc" => self.pcs.read(cx).typed_name(cx),
            _ => String::new(),
        }
    }

    fn watch_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [&self.base_url, &self.api_key] {
            let handle = input.focus_handle(cx);
            let watched = cx.on_blur(&handle, window, |view, _, cx| view.ask_served(cx));
            self.watching.push(watched);
        }
        let fields = [
            (&self.model, "model"),
            (&self.summary_model, "model"),
            (&self.base_url, "model"),
            (&self.api_key, "model"),
            (&self.context_window, "model"),
            (&self.max_tokens, "model"),
            (&self.effort, "model"),
            (&self.embedding.base_url, "memory"),
            (&self.embedding.model, "memory"),
            (&self.embedding.key, "memory"),
            (&self.embedding.dimensions, "memory"),
            (&self.slack_owner, "slack"),
            (&self.slack_app_token, "slack"),
            (&self.slack_bot_token, "slack"),
            (&self.telegram_owner, "telegram"),
            (&self.telegram_token, "telegram"),
            (&self.discord_owner, "discord"),
            (&self.discord_token, "discord"),
            (&self.name, "assistant"),
            (&self.browser_path, "browser"),
            (&self.pcs.read(cx).name, "pc"),
        ]
        .map(|(input, part)| (input.focus_handle(cx), part));
        for (handle, part) in fields {
            let watched = cx.on_blur(&handle, window, move |view, _, cx| {
                if view.walk.is_none() {
                    view.save_part(part, false, cx);
                }
            });
            self.watching.push(watched);
        }
        let field = self.instructions.field.focus_handle(cx);
        let watched = cx.on_blur(&field, window, |view, _, cx| {
            if view.walk.is_none() {
                view.save_instructions(cx);
            }
        });
        self.watching.push(watched);
    }

    fn open_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.section == section {
            return;
        }
        self.section = section;
        self.glide = None;
        self.note = None;
        self.open_picker = None;
        self.connector_picking = false;
        if section == Section::Pcs {
            self.reload_apps();
        }
        if section == Section::General {
            self.zone = Routines::of(&self.home).zone_name().ok().flatten();
            self.starts_at_login = PcStore::new(&self.home)
                .starts_at_login()
                .unwrap_or(self.starts_at_login);
        }
        if section == Section::SubSessions {
            self.refresh_provider_status(cx);
        }
        if section == Section::Usage {
            self.read_usage();
        }
        if section == Section::About && self.newer == Newer::Unasked {
            self.ask_for_update(cx);
        }
        self.look_up_site_icons(cx);
        self.slides.clear();
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    }
}

struct Typed {
    input: Entity<TextInput>,
    name: String,
    value: Secret<String>,
}

#[derive(Clone, Debug)]
struct ModelForm {
    form: Form,
    key: Secret<String>,
}

impl ModelForm {
    fn key_name(&self) -> &'static str {
        self.form.provider.key_name()
    }
}

impl Focusable for SettingsView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.model.focus_handle(cx)
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(title) = &mut self.title {
            title.keep(window);
        }
        self.provider_form.settle(window, cx);
        self.connector_form.settle(window, cx);
        self.vault_form.settle(window, cx);
        self.name_the_fields(cx);
        if let Some(ask) = &self.ask
            && !ask.focus_handle().contains_focused(window, cx)
        {
            window.focus(&ask.focus_handle());
        }
        let theme = Theme::of(window);
        if let Some(step) = self.walk {
            return self
                .walk_view(step, &theme, window, cx)
                .on_mouse_down(MouseButton::Left, |_, window, _| window.blur())
                .keyboard_root()
                .into_any_element();
        }
        self.step_glide(window);
        if self.section == Section::Model {
            self.ask_served_once(cx);
        }
        let note = self.note.clone().map(|note| {
            let (color, soft, words) = match note {
                Note::Failed(error) => (theme.danger, theme.danger_soft, error),
            };
            div().flex_none().px(px(PANE_EDGE)).pb_4().pt_2().child(
                div()
                    .px_3()
                    .py_1p5()
                    .rounded_lg()
                    .bg(soft)
                    .text_color(color)
                    .text_xs()
                    .child(prose(&words)),
            )
        });
        let parts = self.shown_parts();
        let joined =
            |n: usize| n > 0 && n < parts.len() && parts[n].is_rows() && parts[n - 1].is_rows();
        let blocks = self
            .section_blocks(&theme, window, cx)
            .into_iter()
            .enumerate()
            .flat_map(|(n, block)| {
                [
                    (n > 0).then(|| {
                        if joined(n) {
                            form::seam(&theme).into_any_element()
                        } else {
                            div().w_full().h(px(GROUP_GAP)).into_any_element()
                        }
                    }),
                    Some(block),
                ]
            })
            .flatten();
        div()
            .on_mouse_down(MouseButton::Left, |_, window, _| window.blur())
            .keyboard_root()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .font(typeface())
            .bg(theme.canvas)
            .text_color(theme.text)
            .text_sm()
            .line_height(px(form::LINE))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .max_w(px(SETTINGS))
                    .mx_auto()
                    .pr(px(PANE_GAP))
                    .pb(px(PANE_GAP))
                    .flex()
                    .child(self.sidebar(&theme, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .rounded(px(16.))
                            .bg(theme.surface)
                            .child(
                                div().flex().justify_center().child(
                                    self.section_head(&theme, window, cx)
                                        .w_full()
                                        .max_w(px(PAGE + 2. * PANE_EDGE)),
                                ),
                            )
                            .child(
                                scroller("settings", &self.scroll)
                                    .flex_1()
                                    .px(px(PANE_EDGE))
                                    .pt(px(PANE_TOP))
                                    .pb(px(PANE_EDGE))
                                    .children(blocks),
                            )
                            .children(note),
                    ),
            )
            .children(
                self.ask
                    .as_ref()
                    .map(|ask| div().absolute().inset_0().child(ask.render(window, &theme))),
            )
            .into_any_element()
    }
}

impl SettingsView {
    /// Dresses the assistant as `character` and keeps it in the settings.
    pub(super) fn dress(&mut self, character: Character, cx: &mut Context<Self>) {
        let dressed = Settings::load(&self.home.settings()).and_then(|mut settings| {
            let mut assistant = settings.assistant.take().unwrap_or_default();
            assistant.character = (character != Character::default()).then_some(character);
            settings.assistant = (assistant != AssistantSettings::default()).then_some(assistant);
            settings.save_parts(&self.home.settings(), &["assistant"])?;
            self.earlier.assistant = settings.assistant;
            identity::choose(Identity::read(&self.home.settings()));
            Ok(())
        });
        self.note = dressed
            .err()
            .map(|error| Note::Failed(SharedString::from(error)));
        cx.refresh_windows();
    }

    fn identity_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let words = &words().settings;
        form::rows(
            theme,
            [
                field(
                    theme,
                    window,
                    cx,
                    words.name,
                    [form::about(words.identity_about)],
                    &self.name,
                ),
                form::row_beside(theme, words.character, self.avatar(theme, cx), []),
            ]
            .into_iter()
            .chain(self.dressing.then(|| self.wardrobe_rows(theme, cx))),
        )
    }
}

const VAULT_LOOK_EVERY: Duration = Duration::from_secs(3);

type TypedKey = Option<(String, Secret<String>)>;

type Check = fn(Home, ModelSettings, TypedKey) -> oneshot::Receiver<Result<(), CheckError>>;

fn check_model(
    home: Home,
    model: ModelSettings,
    typed: TypedKey,
) -> oneshot::Receiver<Result<(), CheckError>> {
    let (tell, told) = oneshot::channel();
    thread::spawn(move || {
        let unbuilt = |error: String| {
            eprintln!("dotori: the model to check could not be made: {error}");
            CheckError::NoAnswer
        };
        let checked = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| unbuilt(error.to_string()))
            .and_then(|runtime| {
                let vault = Vault::new(&home);
                let saved = lookup(&vault);
                let key = |name: &str| match &typed {
                    Some((typed_name, value)) if typed_name == name => Some(value.clone()),
                    _ => saved(name),
                };
                let model = Settings {
                    model,
                    ..Settings::default()
                }
                .model(key)
                .map_err(|error| unbuilt(error.to_string()))?;
                runtime.block_on(model.check())
            });
        let _ = tell.send(checked);
    });
    told
}

const PROVIDER: &str = "provider";

mod about;
mod apps;
mod connectors;
mod fields;
mod gaps;
mod general;
mod instructions;
mod keys;
mod messengers;
mod onboarding;
mod page;
mod picker;
mod providers;
mod saving;
mod search;
mod sections;
mod usage;
mod vault;
mod walking;
mod wardrobe;

use about::ASK_RELEASES;
use about::AskReleases;
use about::INSTALL;
use about::Install;
use about::Newer;
use about::OPEN_FILE;
use about::OpenFile;
use connectors::ConnectorBad;
use connectors::ConnectorForm;
use connectors::ConnectorLogin;
use connectors::ConnectorSaid;
use fields::field;
pub(super) use fields::switch;
use fields::typed_count;
use general::browser_file;
use picker::Served;
use providers::ProviderDraft;
use providers::ProviderForm;
use providers::ReadModels;
use providers::RunnerModels;
pub(crate) use sections::Part;
use sections::Section;
use vault::VaultForm;

#[cfg(test)]
#[path = "settings.test.rs"]
mod tests;
