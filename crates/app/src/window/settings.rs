use std::collections::BTreeMap;
use std::collections::HashMap;
use std::mem;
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
use gpui::AnimationExt;
use gpui::AnyElement;
use gpui::App;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::EntityId;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::MouseButton;
use gpui::Pixels;
use gpui::ScrollHandle;
use gpui::SharedString;
use gpui::Subscription;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;
use gpui::svg;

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
use crate::settings::ASSISTANT_NAME_LONGEST;
use crate::settings::AssistantSettings;
use crate::settings::BrowserSettings;
use crate::settings::DISCORD_KEY;
use crate::settings::DiscordForm;
use crate::settings::Form;
use crate::settings::LARGEST_CONTEXT_WINDOW;
use crate::settings::LARGEST_MAX_TOKENS;
use crate::settings::ModelSettings;
use crate::settings::PC_NAME_LONGEST;
use crate::settings::PcSettings;
use crate::settings::Provider;
use crate::settings::ProviderSettings;
use crate::settings::RelaySettings;
use crate::settings::SLACK_APP_KEY;
use crate::settings::SLACK_BOT_KEY;
use crate::settings::Settings;
use crate::settings::SlackForm;
use crate::settings::SubSessionSettings;
use crate::settings::TELEGRAM_KEY;
use crate::settings::TelegramForm;
use crate::settings::optional_key;
use crate::site_icons;
use crate::site_icons::Source;
use crate::vault::Vault;
use crate::vault::lookup;
use crate::window::Title;
use crate::window::focus::FocusExt;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folding;
use crate::window::form;
use crate::window::head::Head;
use crate::window::identity;
use crate::window::identity::Identity;
use crate::window::input::TextInput;
use crate::window::line::Elide;
use crate::window::modal::Modal;
use crate::window::motion::GLIDE;
use crate::window::motion::SWITCH;
use crate::window::pages;
use crate::window::pages::PANE_EDGE;
use crate::window::pages::PANE_GAP;
use crate::window::pages::PANE_TOP;
use crate::window::pages::about_line;
use crate::window::pages::back_head;
use crate::window::pages::back_to_chat;
use crate::window::pages::page_head;
use crate::window::pages::search_field;
use crate::window::pages::searched;
use crate::window::parts::BACK_ICON;
use crate::window::parts::BUBBLE_ICON;
use crate::window::parts::CHIP_ICON;
use crate::window::parts::Copied;
use crate::window::parts::INFO_ICON;
use crate::window::parts::LOCK_ICON;
use crate::window::parts::PERSON_ICON;
use crate::window::parts::PLUG_ICON;
use crate::window::parts::RUNNER_ICON;
use crate::window::parts::SCREEN_ICON;
use crate::window::parts::SLIDERS_ICON;
use crate::window::parts::add_button;
use crate::window::parts::icon_button;
use crate::window::parts::prose;
use crate::window::parts::typeface;
use crate::window::pcs::Joiner;
use crate::window::pcs::PcsView;
use crate::window::pcs::join_in_background;
use crate::window::sandbox::SandboxSetup;
use crate::window::sandbox::State as SandboxState;
use crate::window::surface::SurfaceExt;
use crate::window::surface::framed;
use crate::window::surface::hairline;
use crate::window::theme::Theme;
use crate::window::tokens::ABOUT;
use crate::window::tokens::AVATAR;
use crate::window::tokens::FIELD_RADIUS;
use crate::window::tokens::GREETING;
use crate::window::tokens::GROUP_GAP;
use crate::window::tokens::PAGE;
use crate::window::tokens::SETTINGS;
use crate::window::tokens::SIDEBAR;
use crate::window::wheel::Scroller;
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

impl Step {
    fn parts(self) -> &'static [&'static str] {
        match self {
            Step::Welcome => &[],
            Step::Key => &["model"],
            Step::Look => &["assistant"],
            Step::Elsewhere => &["slack", "telegram", "discord"],
            Step::Sandbox => &[],
        }
    }

    fn label(self) -> Option<&'static str> {
        let words = &words().onboarding;
        match self {
            Step::Welcome => None,
            Step::Key => Some(words.key_step),
            Step::Look => Some(words.look_step),
            Step::Elsewhere => Some(words.elsewhere_step),
            Step::Sandbox => Some(words.sandbox_step),
        }
    }

    fn action(self) -> &'static str {
        let words = &words().onboarding;
        match self {
            Step::Welcome => words.start,
            _ => words.next,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Assistant,
    Ai,
    Connections,
    About,
}

impl Group {
    fn label(self) -> Option<String> {
        let said = &words().settings;
        match self {
            Self::Assistant => Some((said.group_assistant)()),
            Self::Ai => Some(said.group_ai.to_owned()),
            Self::Connections => Some(said.group_connections.to_owned()),
            Self::About => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Profile,
    General,
    Model,
    SubSessions,
    Messengers,
    Connectors,
    Vault,
    Pcs,
    About,
}

impl Section {
    const ALL: [Self; 9] = [
        Self::Profile,
        Self::General,
        Self::Model,
        Self::SubSessions,
        Self::Messengers,
        Self::Connectors,
        Self::Vault,
        Self::Pcs,
        Self::About,
    ];

    fn group(self) -> Group {
        match self {
            Self::Profile | Self::General => Group::Assistant,
            Self::Model | Self::SubSessions => Group::Ai,
            Self::Messengers | Self::Connectors | Self::Vault | Self::Pcs => Group::Connections,
            Self::About => Group::About,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Profile => "profile",
            Self::General => "general",
            Self::Model => "model",
            Self::SubSessions => "sub-sessions",
            Self::Messengers => "messengers",
            Self::Connectors => "connectors",
            Self::Pcs => "pcs",
            Self::Vault => "vault",
            Self::About => "about",
        }
    }

    fn label(self) -> &'static str {
        let all = words();
        match self {
            Self::Profile => all.settings.profile,
            Self::General => all.settings.general,
            Self::Model => all.settings.models,
            Self::SubSessions => all.settings.sub_sessions,
            Self::Messengers => all.settings.messengers,
            Self::Connectors => all.settings.connectors_title,
            Self::Pcs => all.pcs.title,
            Self::Vault => all.settings.vault_title,
            Self::About => all.settings.about,
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Profile => PERSON_ICON,
            Self::General => SLIDERS_ICON,
            Self::Model => CHIP_ICON,
            Self::SubSessions => RUNNER_ICON,
            Self::Messengers => BUBBLE_ICON,
            Self::Connectors => PLUG_ICON,
            Self::Pcs => SCREEN_ICON,
            Self::Vault => LOCK_ICON,
            Self::About => INFO_ICON,
        }
    }
}

/// One part of the settings, which a section shows as a block and a link can lead to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Identity,
    Look,
    Language,
    Zone,
    Browser,
    Login,
    Model,
    SubSessions,
    Search,
    Slack,
    Telegram,
    Discord,
    Connectors,
    Instructions,
    Pcs,
    Apps,
    Vault,
    About,
}

impl Part {
    const ALL: [Self; 18] = [
        Self::Identity,
        Self::Instructions,
        Self::Look,
        Self::Language,
        Self::Zone,
        Self::Browser,
        Self::Login,
        Self::Model,
        Self::SubSessions,
        Self::Search,
        Self::Slack,
        Self::Telegram,
        Self::Discord,
        Self::Connectors,
        Self::Pcs,
        Self::Apps,
        Self::Vault,
        Self::About,
    ];

    fn is_rows(self) -> bool {
        matches!(
            self,
            Self::Identity
                | Self::Instructions
                | Self::Look
                | Self::Language
                | Self::Zone
                | Self::Browser
                | Self::Login
                | Self::Slack
                | Self::Telegram
                | Self::Discord
        )
    }

    fn draws_own(self) -> bool {
        matches!(
            self,
            Self::Model
                | Self::Search
                | Self::SubSessions
                | Self::Connectors
                | Self::Pcs
                | Self::Apps
                | Self::Vault
                | Self::About
        )
    }

    fn section(self) -> Section {
        match self {
            Self::Identity | Self::Instructions => Section::Profile,
            Self::Look | Self::Language | Self::Zone | Self::Browser | Self::Login => {
                Section::General
            }
            Self::Model | Self::Search => Section::Model,
            Self::SubSessions => Section::SubSessions,
            Self::Slack | Self::Telegram | Self::Discord => Section::Messengers,
            Self::Connectors => Section::Connectors,
            Self::Pcs | Self::Apps => Section::Pcs,
            Self::Vault => Section::Vault,
            Self::About => Section::About,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Identity => "part-identity",
            Self::Look => "part-look",
            Self::Language => "part-language",
            Self::Zone => "part-zone",
            Self::Browser => "part-browser",
            Self::Model => "part-model",
            Self::SubSessions => "part-sub-sessions",
            Self::Slack => "part-slack",
            Self::Telegram => "part-telegram",
            Self::Discord => "part-discord",
            Self::Connectors => "part-connectors",
            Self::Search => "part-search",
            Self::Instructions => "part-instructions",
            Self::Pcs => "part-pcs",
            Self::Apps => "part-apps",
            Self::Vault => "part-vault",
            Self::Login => "part-login",
            Self::About => "part-about",
        }
    }
}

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

    fn save_part(&mut self, part: &'static str, quiet: bool, cx: &mut Context<Self>) {
        let shown = self.shown_part(part, cx);
        if self.walk.is_some() || self.saved.get(part) == Some(&shown) {
            return;
        }
        let unpicked =
            !self.provider.knows_models() && self.model.read(cx).text().trim().is_empty();
        if part == "model" && unpicked {
            return;
        }
        if part == "memory" && self.search_unfinished(cx) {
            return;
        }
        let gaps = self.gaps(&[part], cx);
        if !quiet || gaps.is_empty() {
            self.gaps.retain(|gap| gap.part != part);
        }
        if !gaps.is_empty() {
            if !quiet {
                self.gaps.extend(gaps);
            }
            cx.notify();
            return;
        }
        let model = self.model_form(cx);
        match self.persist_with(&model, &[part], cx) {
            Ok(()) => {
                if part == "browser" {
                    let cleaned = self.shown_part(part, cx);
                    self.browser_path
                        .update(cx, |input, cx| input.set_text(&cleaned, cx));
                }
                self.saved.insert(part, self.shown_part(part, cx));
                self.note = None;
            }
            Err(_) if quiet => {}
            Err(error) => self.note = Some(Note::Failed(SharedString::from(error))),
        }
        cx.notify();
    }

    /// Saves every part as the owner leaves the settings, then drops the keys nothing reads any
    /// more.
    pub(crate) fn save_all(&mut self, cx: &mut Context<Self>) {
        for part in ALL_PARTS {
            self.save_part(part, true, cx);
        }
        self.save_instructions(cx);
        self.drop_unused_keys();
    }

    /// Saves every part as the owner closes the window, unless the walk is still going.
    pub(crate) fn save_on_close(&mut self, cx: &mut Context<Self>) {
        if self.walk.is_none() {
            self.save_all(cx);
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
        if section == Section::About && self.newer == Newer::Unasked {
            self.ask_for_update(cx);
        }
        self.look_up_site_icons(cx);
        self.slides.clear();
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    }

    fn persist(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let model = self.model_form(cx);
        let parts = self.walk.map_or(&ALL_PARTS[..], Step::parts);
        self.persist_with(&model, parts, cx)
    }

    fn model_form(&self, cx: &Context<Self>) -> ModelForm {
        ModelForm {
            form: self.form(cx),
            key: Secret::new(self.api_key.read(cx).text().trim().to_owned()),
        }
    }

    fn persist_with(
        &mut self,
        model: &ModelForm,
        parts: &[&'static str],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let slack = self.slack_form(cx);
        let telegram = self.telegram_form(cx);
        let discord = self.discord_form(cx);
        let typed_name = self.name.read(cx).text().trim().to_owned();
        let typed_pc = self.pcs.read(cx).typed_name(cx);
        let memory = self.memory_settings(cx);
        let owns = |part: &str| parts.contains(&part);
        let owns_search = owns("memory") && !self.search_unfinished(cx);
        let wanted = Settings::load(&self.home.settings()).and_then(|on_disk| {
            Ok(Settings {
                model: if owns("model") {
                    model.form.clone().settings()?
                } else {
                    on_disk.model.clone()
                },
                sub_sessions: if owns("sub_sessions") {
                    self.sub_session_settings()
                } else {
                    on_disk.sub_sessions.clone()
                },
                memory: if owns_search {
                    memory.clone()
                } else {
                    on_disk.memory.clone()
                },
                slack: if owns("slack") {
                    slack.settings()?
                } else {
                    on_disk.slack.clone()
                },
                telegram: if owns("telegram") {
                    telegram.settings()?
                } else {
                    on_disk.telegram.clone()
                },
                discord: if owns("discord") {
                    discord.settings()?
                } else {
                    on_disk.discord.clone()
                },
                assistant: if owns("assistant") {
                    assistant_named(on_disk.assistant.clone(), &typed_name)?
                } else {
                    on_disk.assistant.clone()
                },
                pc: if owns("pc") {
                    pc_named(&typed_pc)?
                } else {
                    on_disk.pc.clone()
                },
                browser: if owns("browser") {
                    let typed = browser_file(self.browser_path.read(cx).text());
                    (!typed.is_empty()).then(|| BrowserSettings {
                        path: Some(PathBuf::from(typed)),
                    })
                } else {
                    on_disk.browser.clone()
                },
                ..on_disk
            })
        });
        let saved = wanted.and_then(|settings| {
            let typed = self.typed_secrets(model, parts, cx);
            if let Some(gap) = self.gaps(parts, cx).first() {
                return Err(gap.words.to_string());
            }
            self.keep_secrets(&typed, cx)?;
            let used_before = Settings::load(&self.home.settings())?.used_secrets();
            settings.save_parts(&self.home.settings(), parts)?;
            let used_after = settings.used_secrets();
            self.earlier = settings;
            identity::choose(Identity::read(&self.home.settings()));
            for name in used_before {
                if !used_after.contains(&name) && !self.unused.contains(&name) {
                    self.unused.push(name);
                }
            }
            Ok(())
        });
        self.kept = self.vault.names().unwrap_or_default();
        self.sites = accounts::sites(&self.vault).unwrap_or_default();
        self.named = secrets::named(&self.vault).unwrap_or_default();
        saved
    }

    fn drop_unused_keys(&mut self) {
        let unused = mem::take(&mut self.unused);
        let Ok(used) =
            Settings::load(&self.home.settings()).map(|settings| settings.used_secrets())
        else {
            return;
        };
        let kept = self.vault.names().unwrap_or_default();
        for name in unused {
            if !used.contains(&name) && kept.contains(&name) {
                let _ = self
                    .vault
                    .remove(&name, now_ms())
                    .map_err(|error| vault_failed(false, &error));
            }
        }
        self.kept = self.vault.names().unwrap_or_default();
    }

    fn model_key_missing(&self) -> bool {
        let name = self.api_key_name();
        !optional_key(name) && !self.kept.iter().any(|kept| kept == name)
    }

    fn leave(
        &mut self,
        step: Step,
        model: Option<&ModelForm>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if step != Step::Welcome {
            match model {
                Some(model) => self.persist_with(model, step.parts(), cx)?,
                None => self.persist(cx)?,
            }
        }
        if step == Step::Key && self.model_key_missing() {
            return Err(String::from(words().settings.key_needed));
        }
        Ok(())
    }

    fn advance(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(step) = self.walk else {
            return;
        };
        if self.held() {
            return;
        }
        if self.join.is_some() {
            self.join_advance(window, cx);
            return;
        }
        if step == Step::Sandbox {
            self.sandbox_advance(window, cx);
            return;
        }
        if self.walk_action(step, cx).is_none() {
            return;
        }
        if step == Step::Key {
            let model = self.model_form(cx);
            let checked = self
                .model_to_check(&model)
                .map(|(settings, typed)| (self.check)(self.home.clone(), settings, typed));
            match checked {
                Err(error) => self.note = Some(Note::Failed(SharedString::from(error))),
                Ok(checked) => {
                    self.note = None;
                    self.lock_model_fields(true, cx);
                    let provider = model.form.provider;
                    let moves = self.moves;
                    self.checking = Some(cx.spawn_in(window, async move |view, cx| {
                        let checked = checked.await.unwrap_or(Err(CheckError::NoAnswer));
                        let _ = view.update_in(cx, |view, window, cx| {
                            view.checking = None;
                            view.lock_model_fields(false, cx);
                            if view.walk != Some(step) || view.moves != moves {
                                return;
                            }
                            let passed = checked
                                .map_err(|error| check_failed(&error, provider))
                                .and_then(|()| view.leave(step, Some(&model), cx));
                            match passed {
                                Ok(()) => view.step_on(step, window, cx),
                                Err(error) => {
                                    view.note = Some(Note::Failed(SharedString::from(error)));
                                }
                            }
                            cx.notify();
                        });
                    }));
                }
            }
            cx.notify();
            return;
        }
        let gaps = self.gaps(step.parts(), cx);
        self.gaps.retain(|gap| !step.parts().contains(&gap.part));
        if !gaps.is_empty() {
            self.gaps.extend(gaps);
            cx.notify();
            return;
        }
        match self.leave(step, None, cx) {
            Err(error) => self.note = Some(Note::Failed(SharedString::from(error))),
            Ok(()) => self.step_on(step, window, cx),
        }
        cx.notify();
    }

    fn lock_model_fields(&self, locked: bool, cx: &mut Context<Self>) {
        for input in [
            &self.api_key,
            &self.base_url,
            &self.model,
            &self.summary_model,
            &self.effort,
        ] {
            input.update(cx, |input, cx| input.set_locked(locked, cx));
        }
    }

    fn model_to_check(&self, model: &ModelForm) -> Result<(ModelSettings, TypedKey), String> {
        let settings = model.form.clone().settings()?;
        let typed = !model.key.expose().is_empty();
        if !typed && self.model_key_missing() {
            return Err(String::from(words().settings.key_needed));
        }
        Ok((
            settings,
            typed.then(|| (model.key_name().to_owned(), model.key.clone())),
        ))
    }

    fn checking(&self) -> bool {
        self.checking.is_some()
    }

    /// Whether the onboarding waits on something, a model check or the chat it turns into, and
    /// so takes no step.
    pub(super) fn held(&self) -> bool {
        self.checking() || self.chat_opening
    }

    /// Ends the onboarding by turning its window into the chat. The window stays as it is, the
    /// button showing it works, until the chat can show the conversation.
    pub(super) fn begin_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_opening = true;
        self.note = None;
        cx.notify();
        (self.open_chat)(window, cx);
    }

    pub(crate) fn watch_sandbox(&mut self, setup: Entity<SandboxSetup>, cx: &mut Context<Self>) {
        cx.observe(&setup, |_, _, cx| cx.notify()).detach();
        self.sandbox = Some(setup);
    }

    fn walks_sandbox(&self, cx: &App) -> Option<bool> {
        if self.walk == Some(Step::Sandbox) {
            return Some(true);
        }
        match &self.sandbox {
            Some(setup) => setup.read(cx).needed,
            None => Some(false),
        }
    }

    fn step_after(&self, step: Step, cx: &App) -> Option<Step> {
        step.next()
            .filter(|next| *next != Step::Sandbox || self.walks_sandbox(cx) == Some(true))
    }

    fn walked_steps(&self, cx: &App) -> Vec<Step> {
        Step::ALL
            .into_iter()
            .filter(|step| *step != Step::Sandbox || self.walks_sandbox(cx) == Some(true))
            .collect()
    }

    fn walk_action(&self, step: Step, cx: &App) -> Option<&'static str> {
        let words = &words().onboarding;
        if step != Step::Sandbox {
            if step.next() == Some(Step::Sandbox) && self.walks_sandbox(cx).is_none() {
                return None;
            }
            return Some(match self.step_after(step, cx) {
                None => words.begin_chat,
                Some(_) => step.action(),
            });
        }
        let state = self.sandbox.as_ref().map(|setup| setup.read(cx).state);
        match state {
            Some(SandboxState::Checking | SandboxState::Installing) => None,
            Some(SandboxState::Off) => Some(words.sandbox_install),
            Some(SandboxState::Failed(_)) => Some(words.sandbox_retry),
            Some(SandboxState::On | SandboxState::Blocked(_)) | None => Some(words.begin_chat),
        }
    }

    fn sandbox_advance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(setup) = self.sandbox.clone() else {
            self.step_on(Step::Sandbox, window, cx);
            return;
        };
        match setup.read(cx).state {
            SandboxState::Checking | SandboxState::Installing => {}
            SandboxState::Off | SandboxState::Failed(_) => {
                setup.update(cx, |setup, cx| setup.install(cx));
            }
            SandboxState::On | SandboxState::Blocked(_) => {
                self.step_on(Step::Sandbox, window, cx);
            }
        }
    }

    fn step_on(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.step_after(step, cx);
        let reached = next.map_or(FirstRun::Done, FirstRun::At);
        let store = PcStore::new(&self.home);
        let recorded = reached == FirstRun::Done || first_run::read(&store) != FirstRun::Done;
        if recorded && let Err(error) = first_run::write(&store, reached) {
            self.note = Some(Note::Failed(SharedString::from(error)));
            return;
        }
        match next {
            Some(next) => {
                self.walk = Some(next);
                self.moves += 1;
                self.slides.clear();
                self.forward = true;
                self.note = None;
                if next == Step::Key {
                    window.focus(&self.api_key.focus_handle(cx));
                }
            }
            None => self.begin_chat(window, cx),
        }
    }

    fn go_back(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.held() {
            return;
        }
        if self.join.is_some() {
            self.leave_join(cx);
            return;
        }
        if let Some(previous) = self.walk.and_then(Step::previous) {
            self.walk = Some(previous);
            self.moves += 1;
            self.slides.clear();
            self.forward = false;
            self.note = None;
            cx.notify();
        }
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
    fn section_head(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let head = self.named_head(theme, cx);
        if self.section == Section::Connectors && self.picks_connector() {
            return searched(
                head,
                search_field(theme, window, cx, &self.connector_search),
            );
        }
        head
    }

    fn named_head(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let said = &words().settings;
        if self.section == Section::About {
            return div();
        }
        if self.section == Section::Connectors {
            let adding = self
                .connector_form
                .get()
                .filter(|form| form.editing.is_none());
            let title = match adding {
                Some(form) => Some(match form.preset() {
                    Some(preset) => (said.connector_add_named)(preset.title),
                    None => said.add_connector.to_owned(),
                }),
                None => (self.connector_picking && !self.connectors.is_empty())
                    .then(|| said.add_connector.to_owned()),
            };
            if let Some(title) = title {
                let back = pages::tucked(
                    icon_button("connector-back", BACK_ICON, said.back, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, window, cx| {
                            if view.connector_form.get().is_some() {
                                view.cancel_connector(cx);
                                view.pick_connector(window, cx);
                            } else {
                                view.stop_picking_connector(cx);
                            }
                        })),
                );
                return back_head(back, &title, None::<Div>);
            }
        }
        let (about, action) = match self.section {
            Section::Messengers => (Some(about_line(theme, &(said.elsewhere_about)())), None),
            Section::Vault => (Some(about_line(theme, said.vault_about)), None),
            Section::Connectors
                if self
                    .connector_form
                    .get()
                    .is_none_or(|form| form.editing.is_some()) =>
            {
                (
                    Some(about_line(theme, said.connectors_about)),
                    (!self.picks_connector()).then(|| {
                        add_button(theme, "connector-new", said.add_connector)
                            .in_tab_order(theme)
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.pick_connector(window, cx);
                            }))
                    }),
                )
            }
            _ => (None, None),
        };
        page_head(self.section.label(), about, action)
    }

    fn shown_parts(&self) -> Vec<Part> {
        Part::ALL
            .into_iter()
            .filter(|part| part.section() == self.section)
            .collect()
    }

    fn section_blocks(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let parts = self.shown_parts();
        let joined =
            |n: usize| n > 0 && n < parts.len() && parts[n].is_rows() && parts[n - 1].is_rows();
        parts
            .iter()
            .copied()
            .enumerate()
            .map(|(n, part)| {
                let block = match part {
                    Part::Identity => self.identity_card(theme, window, cx).into_any_element(),
                    Part::Look => self.look_card(theme, window, cx).into_any_element(),
                    Part::Language => self.language_card(theme, window, cx).into_any_element(),
                    Part::Zone => self.zone_card(theme, window, cx).into_any_element(),
                    Part::Browser => self.browser_card(theme, window, cx).into_any_element(),
                    Part::Login => self.login_card(theme, cx).into_any_element(),
                    Part::Model => self.model_card(theme, window, cx).into_any_element(),
                    Part::SubSessions => {
                        self.sub_sessions_card(theme, window, cx).into_any_element()
                    }
                    Part::Slack => self.slack_card(theme, window, cx).into_any_element(),
                    Part::Telegram => self.telegram_card(theme, window, cx).into_any_element(),
                    Part::Discord => self.discord_card(theme, window, cx).into_any_element(),
                    Part::Connectors => self.connectors_card(theme, window, cx).into_any_element(),
                    Part::Search => self.search_card(theme, window, cx).into_any_element(),
                    Part::Instructions => {
                        self.instructions_card(theme, window, cx).into_any_element()
                    }
                    Part::Pcs => self.pcs.clone().into_any_element(),
                    Part::Apps => self.apps_card(theme, cx).into_any_element(),
                    Part::Vault => self.vault_card(theme, window, cx).into_any_element(),
                    Part::About => self.about_card(theme, cx).into_any_element(),
                };
                div()
                    .debug_selector(move || part.id().to_owned())
                    .w_full()
                    .max_w(px(PAGE))
                    .mx_auto()
                    .when(!part.draws_own(), |wrap| {
                        form::group(theme, wrap, !joined(n), !joined(n + 1))
                    })
                    .child(block)
                    .into_any_element()
            })
            .collect()
    }

    /// Opens the section `part` is in and scrolls it to the top of the pane, as a link to it does.
    pub(crate) fn go_to(&mut self, part: Part, cx: &mut Context<Self>) {
        self.open_section(part.section(), cx);
        self.glide = Some(Glide { part, began: None });
        cx.notify();
    }

    fn step_glide(&mut self, window: &mut Window) {
        let Some(glide) = self.glide else {
            return;
        };
        self.scroll.stop();
        window.request_animation_frame();
        let Some((began, from)) = glide.began else {
            self.glide = Some(Glide {
                began: Some((std::time::Instant::now(), self.scroll.offset().y)),
                ..glide
            });
            return;
        };
        let to = self
            .shown_parts()
            .iter()
            .position(|shown| *shown == glide.part)
            .and_then(|at| self.scroll.bounds_for_item(at * 2))
            .map(|part| {
                let top = self.scroll.bounds().top() - part.top() + px(PANE_TOP);
                top.clamp(-self.scroll.max_offset().height, px(0.))
            });
        let Some(to) = to else {
            self.glide = None;
            return;
        };
        let elapsed = began.elapsed();
        let moving = GLIDE.moving(elapsed);
        let t = if moving { GLIDE.at(elapsed) } else { 1. };
        crate::window::motion::seen::moving(GLIDE.name, if moving { t } else { 1. });
        let offset = self.scroll.offset();
        self.scroll
            .set_offset(gpui::point(offset.x, from + (to - from) * t));
        if !moving {
            self.glide = None;
        }
    }

    fn sidebar(&self, theme: &Theme, cx: &mut Context<Self>) -> Scroller {
        let back = back_to_chat(theme)
            .mb_2()
            .in_tab_order(theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(BackToChat)));
        let mut list = div().flex().flex_col().gap(px(2.)).child(back);
        let mut group = None;
        for section in Section::ALL {
            if group != Some(section.group()) {
                group = Some(section.group());
                list = list.child(group_name(section.group(), theme));
            }
            list = list.child(self.section_item(section, theme, cx));
        }
        self.wheels
            .scroller("sections")
            .flex_none()
            .w(px(SIDEBAR))
            .px_3()
            .pt_1()
            .pb_4()
            .child(list)
    }

    fn section_item(
        &self,
        section: Section,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let chosen = self.section == section;
        div()
            .id(section.id())
            .debug_selector(move || format!("section-{}", section.id()))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(38.))
            .px_3()
            .rounded_md()
            .cursor_pointer()
            .when(chosen, |item| {
                item.bg(theme.bubble).font_weight(FontWeight::SEMIBOLD)
            })
            .when(!chosen, |item| item.hover(|item| item.bg(theme.bubble)))
            .child(
                svg()
                    .path(section.icon())
                    .flex_none()
                    .size(px(17.))
                    .text_color(if chosen { theme.text } else { theme.muted }),
            )
            .child(section.label())
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| view.open_section(section, cx)))
    }

    fn text_field(
        placeholder: &'static str,
        text: Option<String>,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        cx.new(|cx| {
            let mut input = TextInput::new(placeholder, cx);
            if let Some(text) = text {
                input.set_text(&text, cx);
            }
            input
        })
    }
}

impl SettingsView {
    fn secrets(&self) -> [(&Entity<TextInput>, &'static str); 5] {
        [
            (&self.api_key, self.api_key_name()),
            (&self.slack_app_token, SLACK_APP_KEY),
            (&self.slack_bot_token, SLACK_BOT_KEY),
            (&self.telegram_token, TELEGRAM_KEY),
            (&self.discord_token, DISCORD_KEY),
        ]
    }

    fn api_key_name(&self) -> &'static str {
        self.provider.key_name()
    }

    fn typed_secrets(&self, model: &ModelForm, parts: &[&str], cx: &Context<Self>) -> Vec<Typed> {
        let [(model_input, _), slack_app, slack_bot, telegram, discord] = self.secrets();
        let model_key = parts.contains(&"model").then(|| Typed {
            input: model_input.clone(),
            name: model.key_name().to_owned(),
            value: model.key.clone(),
        });
        let channels = [
            ("slack", self.slack_on, slack_app),
            ("slack", self.slack_on, slack_bot),
            ("telegram", self.telegram_on, telegram),
            ("discord", self.discord_on, discord),
        ]
        .into_iter()
        .filter(|(part, on, _)| *on && parts.contains(part))
        .map(|(_, _, (input, name))| Typed {
            input: input.clone(),
            name: name.to_owned(),
            value: Secret::new(input.read(cx).text().trim().to_owned()),
        });
        model_key
            .into_iter()
            .chain(self.typed_search_key(parts, cx))
            .chain(channels)
            .collect()
    }

    fn gaps(&self, parts: &[&str], cx: &Context<Self>) -> Vec<Gap> {
        let said = &words().settings;
        let [
            _,
            (app, app_name),
            (bot, bot_name),
            (telegram, telegram_name),
            (discord, discord_name),
        ] = self.secrets();
        let empty = |input: &Entity<TextInput>| input.read(cx).text().trim().is_empty();
        let no_token = |input: &Entity<TextInput>, name: &str| {
            empty(input) && !self.kept.iter().any(|kept| kept == name)
        };
        let shape = |part: &str| match part {
            "slack" => self.slack_form(cx).settings().err(),
            "telegram" => self.telegram_form(cx).settings().err(),
            _ => self.discord_form(cx).settings().err(),
        };
        let channels = [
            (
                "slack",
                "Slack",
                self.slack_on,
                vec![
                    (app, no_token(app, app_name), said.missing_app_token),
                    (bot, no_token(bot, bot_name), said.missing_bot_token),
                    (
                        &self.slack_owner,
                        empty(&self.slack_owner),
                        said.missing_member_id,
                    ),
                ],
                &self.slack_owner,
            ),
            (
                "telegram",
                "Telegram",
                self.telegram_on,
                vec![
                    (
                        telegram,
                        no_token(telegram, telegram_name),
                        said.missing_bot_token,
                    ),
                    (
                        &self.telegram_owner,
                        empty(&self.telegram_owner),
                        said.missing_user_id,
                    ),
                ],
                &self.telegram_owner,
            ),
            (
                "discord",
                "Discord",
                self.discord_on,
                vec![
                    (
                        discord,
                        no_token(discord, discord_name),
                        said.missing_bot_token,
                    ),
                    (
                        &self.discord_owner,
                        empty(&self.discord_owner),
                        said.missing_user_id,
                    ),
                ],
                &self.discord_owner,
            ),
        ];
        let mut gaps = Vec::new();
        if parts.contains(&"browser") {
            let typed = browser_file(self.browser_path.read(cx).text());
            let path = Path::new(&typed);
            if !typed.is_empty() && !(path.is_absolute() && path.is_file()) {
                gaps.push(Gap {
                    part: "browser",
                    fields: vec![self.browser_path.entity_id()],
                    words: SharedString::new_static(said.browser_not_a_file),
                });
            }
        }
        if parts.contains(&"model") {
            let counts = [
                (&self.context_window, LARGEST_CONTEXT_WINDOW),
                (&self.max_tokens, LARGEST_MAX_TOKENS),
            ];
            let mut unreadable = false;
            for (input, largest) in counts {
                if typed_count(input, largest, cx).is_err() {
                    unreadable = true;
                    gaps.push(Gap {
                        part: "model",
                        fields: vec![input.entity_id()],
                        words: SharedString::from((said.capacity_range)(largest)),
                    });
                }
            }
            if !unreadable && self.form(cx).reply_exceeds_window() {
                gaps.push(Gap {
                    part: "model",
                    fields: vec![self.max_tokens.entity_id(), self.context_window.entity_id()],
                    words: SharedString::from(said.reply_exceeds_window),
                });
            }
        }
        if parts.contains(&"memory")
            && self.embedding.by == search::SearchBy::Api
            && self.typed_dimensions(cx).is_err()
        {
            gaps.push(Gap {
                part: "memory",
                fields: vec![self.embedding.dimensions.entity_id()],
                words: SharedString::from(said.whole_number),
            });
        }
        for (part, name, on, fields, owner) in channels {
            if !on || !parts.contains(&part) {
                continue;
            }
            let missing: Vec<_> = fields.into_iter().filter(|(_, gone, _)| *gone).collect();
            if !missing.is_empty() {
                let named: Vec<&str> = missing.iter().map(|(_, _, named)| *named).collect();
                gaps.push(Gap {
                    part,
                    fields: missing
                        .iter()
                        .map(|(input, _, _)| input.entity_id())
                        .collect(),
                    words: SharedString::from((said.channel_missing)(name, &named)),
                });
            } else if let Some(error) = shape(part) {
                gaps.push(Gap {
                    part,
                    fields: vec![owner.entity_id()],
                    words: SharedString::from(error),
                });
            }
        }
        gaps
    }

    fn alarmed(&self, input: &Entity<TextInput>) -> bool {
        self.gaps
            .iter()
            .any(|gap| gap.fields.contains(&input.entity_id()))
    }

    fn missing_note(&self, part: &str) -> Option<form::Note> {
        let gap = self.gaps.iter().find(|gap| gap.part == part)?;
        Some(form::alarm(prose(&gap.words)))
    }

    fn missing_line(&self, theme: &Theme, part: &str) -> Option<Div> {
        let gap = self.gaps.iter().find(|gap| gap.part == part)?;
        Some(
            div()
                .text_xs()
                .text_color(theme.danger)
                .child(prose(&gap.words)),
        )
    }

    fn keep_secrets(&mut self, typed: &[Typed], cx: &mut Context<Self>) -> Result<(), String> {
        let typed: Vec<&Typed> = typed
            .iter()
            .filter(|secret| !secret.value.expose().is_empty())
            .collect();
        for secret in &typed {
            self.vault
                .set(&secret.name, secret.value.expose(), now_ms())
                .map_err(|error| vault_failed(true, &error.to_string()))?;
        }
        if self.walk.is_none() {
            for secret in typed {
                secret.input.update(cx, |input, cx| input.set_text("", cx));
            }
        }
        Ok(())
    }

    fn secret_field(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        label: &'static str,
        input: &Entity<TextInput>,
    ) -> impl IntoElement + use<> {
        field_ringed(theme, window, cx, label, [], input, self.alarmed(input))
    }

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

    fn flipped(&self, switch: &'static str) -> Option<usize> {
        self.slides.get(switch).map(|(_, moved)| *moved)
    }

    fn slid(&mut self, switch: &'static str, from: usize) {
        let (_, moved) = self.slides.get(switch).copied().unwrap_or_default();
        self.slides.insert(switch, (from, moved + 1));
    }

    fn track(
        &self,
        theme: &Theme,
        window: &Window,
        switch: &'static str,
        chosen: usize,
        options: Vec<(SharedString, gpui::Stateful<Div>)>,
    ) -> Div {
        let count = options.len().max(1) as f32;
        let choice = choice_width(window, options.iter().map(|(label, _)| label.clone()));
        let options = options.into_iter().map(|(_, option)| option);
        let to = chosen as f32;
        let thumb = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(relative(1. / count))
            .left(relative(to / count))
            .rounded(px(8.))
            .raised(theme);
        let thumb = match self.slides.get(switch).copied() {
            Some((from, moved)) => {
                let from = from as f32;
                thumb
                    .with_animation((switch, moved), SWITCH.animation(), move |thumb, t| {
                        thumb.left(relative((from + (to - from) * t) / count))
                    })
                    .into_any_element()
            }
            None => thumb.into_any_element(),
        };
        div().flex().min_w_0().child(
            div()
                .w(px(choice * count + 2. * TRACK_PADDING))
                .max_w_full()
                .min_w_0()
                .p(px(TRACK_PADDING))
                .rounded(px(11.))
                .bg(theme.bubble)
                .child(
                    div()
                        .relative()
                        .grid()
                        .grid_cols(options.len().max(1) as u16)
                        .child(thumb)
                        .children(options),
                ),
        )
    }
}

const VAULT_LOOK_EVERY: Duration = Duration::from_secs(3);

fn a_name(typed: &str, longest: usize) -> Result<(), String> {
    if typed.chars().count() > longest {
        return Err((words().settings.name_too_long)(longest));
    }
    if typed.chars().any(char::is_control) {
        return Err(String::from(words().settings.name_control));
    }
    Ok(())
}

fn pc_named(typed: &str) -> Result<Option<PcSettings>, String> {
    a_name(typed, PC_NAME_LONGEST)?;
    Ok((!typed.is_empty()).then(|| PcSettings {
        name: Some(typed.to_owned()),
    }))
}

fn assistant_named(
    assistant: Option<AssistantSettings>,
    typed: &str,
) -> Result<Option<AssistantSettings>, String> {
    a_name(typed, ASSISTANT_NAME_LONGEST)?;
    let mut assistant = assistant.unwrap_or_default();
    assistant.name = (!typed.is_empty() && typed != ASSISTANT_NAME).then(|| typed.to_owned());
    Ok((assistant != AssistantSettings::default()).then_some(assistant))
}

fn group_name(group: Group, theme: &Theme) -> Div {
    let named = div().debug_selector(move || format!("group-{group:?}"));
    match group.label() {
        Some(label) => named
            .px_3()
            .pt(px(12.))
            .pb_1()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(theme.muted)
            .child(label),
        None => named.mx_3().my(px(12.)).h(px(1.)).bg(theme.line),
    }
}

pub(super) fn switch(
    theme: &Theme,
    id: impl Into<SharedString>,
    on: bool,
    flipped: Option<usize>,
) -> gpui::Stateful<gpui::Div> {
    let to = if on { 1. } else { 0. };
    let (lit, surface) = (theme.primary, theme.surface);
    let drawn = move |inner: Div, at: f32| {
        inner
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_full()
                    .bg(lit)
                    .opacity(at),
            )
            .child(
                div()
                    .absolute()
                    .top(px(2.))
                    .left(px(2. + KNOB_TRAVEL * at))
                    .size(px(18.))
                    .rounded_full()
                    .bg(surface)
                    .shadow_sm(),
            )
    };
    let inner = div().relative().size_full();
    let inner = match flipped {
        Some(moved) => inner
            .with_animation(("flip", moved), SWITCH.animation(), move |inner, t| {
                drawn(inner, (1. - to) + (2. * to - 1.) * t)
            })
            .into_any_element(),
        None => drawn(inner, to).into_any_element(),
    };
    let id: SharedString = id.into();
    div()
        .id(id.clone())
        .debug_selector(move || id.to_string())
        .flex_none()
        .w(px(40.))
        .h(px(22.))
        .rounded_full()
        .cursor_pointer()
        .bg(theme.line)
        .child(inner)
}

const KNOB_TRAVEL: f32 = 18.;

const TRACK_PADDING: f32 = 3.;

const SEGMENT_PADDING: f32 = 20.;

const SEGMENT_TEXT: f32 = 13.;

fn typed_count(input: &Entity<TextInput>, largest: u32, cx: &App) -> Result<Option<u32>, ()> {
    let typed = input.read(cx).text().trim();
    if typed.is_empty() {
        return Ok(None);
    }
    typed
        .parse::<u32>()
        .ok()
        .filter(|count| (1..=largest).contains(count))
        .map(Some)
        .ok_or(())
}

fn field(
    theme: &Theme,
    window: &Window,
    cx: &App,
    label: &'static str,
    notes: impl IntoIterator<Item = form::Note>,
    input: &Entity<TextInput>,
) -> Div {
    field_ringed(theme, window, cx, label, notes, input, false)
}

fn field_ringed(
    theme: &Theme,
    window: &Window,
    cx: &App,
    label: &'static str,
    notes: impl IntoIterator<Item = form::Note>,
    input: &Entity<TextInput>,
    alarm: bool,
) -> Div {
    form::row(
        theme,
        label,
        field_box(theme, window, cx, input, alarm),
        notes,
    )
}

fn masked_field(cx: &mut Context<SettingsView>) -> Entity<TextInput> {
    let input = cx.new(|cx| TextInput::masked("", cx));
    cx.observe(&input, |_, _, cx| cx.notify()).detach();
    input
}

fn save_button(theme: &Theme, id: &'static str, label: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || String::from(id))
        .px_4()
        .py_2()
        .rounded_md()
        .main_button(theme)
        .cursor_pointer()
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|button| button.opacity(0.9))
        .child(label)
}

fn edit_actions(cancel: gpui::Stateful<Div>, save: gpui::Stateful<Div>) -> Div {
    div()
        .flex()
        .items_center()
        .justify_end()
        .gap_3()
        .pt_1()
        .child(cancel)
        .child(save)
}

fn field_box(
    theme: &Theme,
    window: &Window,
    cx: &App,
    input: &Entity<TextInput>,
    alarm: bool,
) -> Div {
    let focus = input.focus_handle(cx);
    let ring = if alarm {
        Some(theme.danger.into())
    } else {
        (focus.is_focused(window) && window.is_window_active()).then(|| theme.primary.into())
    };
    let width = hairline(window);
    framed(
        ring,
        FIELD_RADIUS - width,
        width,
        div()
            .id(gpui::ElementId::View(input.entity_id()))
            .px_3()
            .py(px(form::FIELD_PADDING))
            .rounded(px(FIELD_RADIUS) - px(width))
            .bg(theme.canvas)
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus);
                cx.stop_propagation();
            })
            .child(input.clone()),
    )
}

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

pub(super) fn inline_field(
    theme: &Theme,
    window: &Window,
    cx: &App,
    input: &Entity<TextInput>,
    alarm: bool,
    min_height: Option<Pixels>,
) -> Div {
    let focus = input.focus_handle(cx);
    let ring = if alarm {
        Some(theme.danger.into())
    } else {
        (focus.is_focused(window) && window.is_window_active()).then(|| theme.primary.into())
    };
    let width = hairline(window);
    framed(
        ring,
        FIELD_RADIUS - width,
        width,
        div()
            .id(gpui::ElementId::View(input.entity_id()))
            .px_3()
            .py_1p5()
            .when_some(min_height, |field, height| field.min_h(height))
            .rounded(px(FIELD_RADIUS) - px(width))
            .bg(theme.canvas)
            .text_size(px(13.))
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus);
                cx.stop_propagation();
            })
            .child(input.clone()),
    )
}

fn text_button(
    theme: &Theme,
    id: impl Into<SharedString>,
    text: impl Into<SharedString>,
) -> gpui::Stateful<Div> {
    let id = id.into();
    let selector = id.to_string();
    div()
        .id(id)
        .debug_selector(move || selector.clone())
        .flex_none()
        .px_2()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .text_xs()
        .text_color(theme.muted)
        .hover(|button| button.text_color(theme.text))
        .child(text.into())
}

fn segment(theme: &Theme, id: String, label: SharedString, chosen: bool) -> gpui::Stateful<Div> {
    div()
        .id(SharedString::from(id.clone()))
        .debug_selector(move || id.clone())
        .flex_1()
        .min_w_0()
        .px(px(SEGMENT_PADDING))
        .py_1()
        .rounded(px(8.))
        .flex()
        .justify_center()
        .text_size(px(SEGMENT_TEXT))
        .cursor_pointer()
        .when(chosen, |segment| {
            segment
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
        })
        .when(!chosen, |segment| segment.text_color(theme.muted))
        .child(label)
}

mod about;
mod apps;
mod connectors;
mod general;
mod instructions;
mod messengers;
mod onboarding;
mod picker;
mod providers;
mod search;
mod vault;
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
use dotori_core::clock::now_ms;
use general::browser_file;
use general::choice_width;
use picker::Served;
use providers::ProviderDraft;
use providers::ProviderForm;
use providers::ReadModels;
use providers::RunnerModels;
use providers::check_failed;
use vault::VaultForm;
use vault::vault_failed;

#[cfg(test)]
#[path = "settings.test.rs"]
mod tests;
