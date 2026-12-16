use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;
use std::env;
use std::mem;
use std::path::Path;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use std::thread;

use dotori_connectors::channel::link::Link;
use dotori_core::llm::CheckError;
use dotori_mcp::oauth;
use dotori_mcp::oauth::Credential;
use dotori_mcp::oauth::NotStarted;
use dotori_mcp::oauth::Snag;
use dotori_mcp::relay::State;
use dotori_secret::Secret;
use gpui::Animation;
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
use gpui::Rgba;
use gpui::ScrollHandle;
use gpui::SharedString;
use gpui::Subscription;
use gpui::Task;
use gpui::Transformation;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::radians;
use gpui::relative;
use gpui::svg;

use tokio::sync::oneshot;

use crate::about;
use crate::accounts;
use crate::accounts::Site;
use crate::accounts::Unchanged;
use crate::autostart;
use crate::channel_states;
use crate::character::Character;
use crate::connector_add;
use crate::connector_add::Draft;
use crate::connector_add::Refused;
use crate::connector_states;
use crate::first_run;
use crate::first_run::FirstRun;
use crate::first_run::Step;
use crate::home::Home;
use crate::language;
use crate::language::Language;
use crate::pc_store::PcStore;
use crate::provider_status;
use crate::provider_status::Account as ProviderAccount;
use crate::provider_status::Login;
use crate::provider_status::Seen as LoginSeen;
use crate::provider_status::Status as ProviderStatus;
use crate::releases;
use crate::releases::Installer;
use crate::releases::Release;
use crate::releases::Unfetched;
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
use crate::settings::RunnerKind;
use crate::settings::SLACK_APP_KEY;
use crate::settings::SLACK_BOT_KEY;
use crate::settings::Settings;
use crate::settings::SlackForm;
use crate::settings::SubSessionSettings;
use crate::settings::TELEGRAM_KEY;
use crate::settings::TelegramForm;
use crate::settings::WindowSettings;
use crate::settings::new_provider_id;
use crate::settings::optional_key;
use crate::site_icons;
use crate::site_icons::Kept;
use crate::site_icons::Source;
use crate::update;
use crate::update::Updated;
use crate::vault;
use crate::vault::Vault;
use crate::vault::now_ms;
use crate::window::Title;
use crate::window::focus::FocusExt;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folded;
use crate::window::fold::Folding;
use crate::window::form;
use crate::window::head::Head;
use crate::window::identity;
use crate::window::identity::Identity;
use crate::window::input::TextInput;
use crate::window::line::Elide;
use crate::window::line::line;
use crate::window::modal::Modal;
use crate::window::motion::GLIDE;
use crate::window::motion::SPIN;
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
use crate::window::parts::CLAUDE_ICON;
use crate::window::parts::CLOSE_ICON;
use crate::window::parts::CODEX_ICON;
use crate::window::parts::Copied;
use crate::window::parts::FOLDER_ICON;
use crate::window::parts::INFO_ICON;
use crate::window::parts::LOCK_ICON;
use crate::window::parts::OPEN_ICON;
use crate::window::parts::OPENCODE_ICON;
use crate::window::parts::PERSON_ICON;
use crate::window::parts::PI_ICON;
use crate::window::parts::PLUG_ICON;
use crate::window::parts::PLUS_ICON;
use crate::window::parts::REFRESH_ICON;
use crate::window::parts::RUNNER_ICON;
use crate::window::parts::SCREEN_ICON;
use crate::window::parts::SLIDERS_ICON;
use crate::window::parts::SPINNER_ICON;
use crate::window::parts::TRASH_ICON;
use crate::window::parts::Value;
use crate::window::parts::add_button;
use crate::window::parts::icon_button;
use crate::window::parts::link;
use crate::window::parts::linked;
use crate::window::parts::prose;
use crate::window::parts::short_url;
use crate::window::parts::typeface;
use crate::window::parts::value_field;
use crate::window::pcs::Joiner;
use crate::window::pcs::PcsView;
use crate::window::pcs::join_in_background;
use crate::window::pick;
use crate::window::pick::Ask;
use crate::window::sandbox::SandboxSetup;
use crate::window::sandbox::State as SandboxState;
use crate::window::sign_in;
use crate::window::skeleton::Awaited;
use crate::window::skeleton::Skeleton;
use crate::window::surface::SurfaceExt;
use crate::window::surface::framed;
use crate::window::surface::hairline;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Mark;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::named;
use crate::window::table::table;
use crate::window::theme::Look;
use crate::window::theme::Theme;
use crate::window::tokens::ABOUT;
use crate::window::tokens::AVATAR;
use crate::window::tokens::CHOICE;
use crate::window::tokens::FIELD_RADIUS;
use crate::window::tokens::GREETING;
use crate::window::tokens::GROUP_GAP;
use crate::window::tokens::PAGE;
use crate::window::tokens::PICKER;
use crate::window::tokens::SETTINGS;
use crate::window::tokens::SIDEBAR;
use crate::window::wheel::Scroller;
use crate::window::wheel::Wheel;
use crate::window::wheel::Wheels;
use crate::window::wheel::scroller;
use crate::window::zoom::pt;
use crate::words::Linked;
use crate::words::connectors::PRESETS;
use crate::words::connectors::Preset;
use crate::words::connectors::SignIn;
use crate::words::facts;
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

/// What the About page knows of a newer dotori.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Newer {
    /// GitHub was not asked yet.
    Unasked,
    Asking,
    /// No newer dotori is out, or GitHub could not be reached.
    Latest,
    Out(Release, Fetch),
}

/// How far the owner got with putting the newer dotori in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fetch {
    Ready,
    /// The installer is on its way and readied, and dotori is told to quit. Once it does, the
    /// window closes and the new version starts.
    Updating,
    Failed,
}

type AskReleases = fn(&Path) -> Option<Release>;
type Install = fn(&Home, &Path, &Installer, &dyn Fn(u64)) -> Result<Updated, Unfetched>;
type OpenFile = fn(&Path, &mut App);

const ASK_RELEASES: AskReleases = if cfg!(test) {
    |_| None
} else {
    releases::check
};
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
const FILL_OPACITY: f32 = 0.22;
const INSTALL: Install = if cfg!(test) {
    |_, _, _, _| Err(Unfetched::Failed(String::from("tests install nothing")))
} else {
    update::install
};
const OPEN_FILE: OpenFile = if cfg!(test) {
    |_, _| {}
} else {
    |path, cx| cx.open_with_system(path)
};

#[derive(Clone, Copy)]
struct Glide {
    part: Part,
    began: Option<(std::time::Instant, gpui::Pixels)>,
}

struct ClientFields {
    id: Entity<TextInput>,
    secret: Entity<TextInput>,
}

struct ConnectorLogin {
    name: String,
    asks_client: Option<ClientFields>,
    url: Option<String>,
    _run: Option<sign_in::Run>,
}

struct FormSignIn {
    draft: Draft,
    url: Option<String>,
    _run: Option<sign_in::Run>,
}

struct ConnectorSaid {
    name: String,
    text: SharedString,
    alarm: bool,
}

enum VaultEdit {
    Secret {
        name: String,
        hosts: Entity<TextInput>,
        value: Entity<TextInput>,
    },
    Site {
        name: String,
        label: Entity<TextInput>,
        id: Entity<TextInput>,
        password: Entity<TextInput>,
        trusted: bool,
    },
}

struct VaultForm {
    edit: VaultEdit,
    note: Option<SharedString>,
    bad: Option<VaultBad>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VaultBad {
    Hosts,
    Value,
    Label,
    Id,
}

impl VaultForm {
    fn row(&self) -> String {
        match &self.edit {
            VaultEdit::Secret { name, .. } => format!("secret-{name}"),
            VaultEdit::Site { name, .. } => name.clone(),
        }
    }
}

struct ConnectorForm {
    preset: Option<usize>,
    name: Entity<TextInput>,
    address: Entity<TextInput>,
    program: Entity<TextInput>,
    args: Entity<TextInput>,
    token: Entity<TextInput>,
    client_id: Entity<TextInput>,
    client_secret: Entity<TextInput>,
    by_program: bool,
    ask: bool,
    asks_client: bool,
    signing: Option<FormSignIn>,
    editing: Option<RelaySettings>,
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

    fn keeps_token(&self, cx: &App) -> bool {
        self.editing.as_ref().is_some_and(|was| {
            was.token_name.is_some() && connector_add::same_place(was, &self.place(cx))
        })
    }

    fn keeps_client_secret(&self, cx: &App) -> bool {
        self.editing.as_ref().is_some_and(|was| {
            was.client_secret_name.is_some()
                && connector_add::same_place(was, &self.place(cx))
                && was.client_id.as_deref() == Some(self.client_id.read(cx).text().trim())
        })
    }

    fn preset(&self) -> Option<&'static Preset> {
        self.preset.map(|at| &PRESETS[at])
    }

    fn sign_in(&self) -> Option<&'static SignIn> {
        self.preset().map(|preset| &preset.sign_in)
    }

    fn asks_token(&self) -> bool {
        matches!(self.sign_in(), None | Some(SignIn::Token { .. }))
    }

    fn page(&self) -> Option<&'static str> {
        match self.sign_in()? {
            SignIn::Token { page } => Some(page),
            SignIn::Registers => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnectorBad {
    Name,
    Where,
    Token,
    Client,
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
    Vault,
    About,
}

impl Part {
    const ALL: [Self; 17] = [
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
            Self::Pcs => Section::Pcs,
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

struct ProviderDraft {
    id: String,
    label: String,
    kind: RunnerKind,
    command: String,
    model: String,
    account: Option<String>,
}

struct ProviderForm {
    at: Option<usize>,
    kind: RunnerKind,
    label: Entity<TextInput>,
    command: Entity<TextInput>,
    model: Entity<TextInput>,
    account: Option<String>,
    accounts: Vec<ProviderAccount>,
    status: ProviderStatus,
    card_status: Vec<(Option<String>, ProviderStatus)>,
    seen: LoginSeen,
    login: Option<Login>,
    code: Option<Entity<TextInput>>,
    note: Option<SharedString>,
    bad_label: bool,
    signing: Option<Signing>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ModelsOf {
    kind: RunnerKind,
    program: Option<PathBuf>,
    account: Option<PathBuf>,
}

type ReadModels =
    fn(RunnerKind, Option<&Path>, Option<&Path>, &[String]) -> Vec<provider_status::Model>;

#[derive(Default)]
struct RunnerModels {
    read: HashMap<ModelsOf, Vec<provider_status::Model>>,
    reading: HashSet<ModelsOf>,
}

impl RunnerModels {
    fn of(&self, of: &ModelsOf) -> Awaited<&[provider_status::Model]> {
        match self.read.get(of) {
            Some(models) => Awaited::Known(models.as_slice()),
            None if self.reading.contains(of) => Awaited::Reading,
            None => Awaited::Known(&[]),
        }
    }

    fn begin(&mut self, of: &ModelsOf) -> bool {
        self.reading.insert(of.clone())
    }

    fn end(&mut self, of: ModelsOf, models: Vec<provider_status::Model>) {
        self.reading.remove(&of);
        if models.is_empty() {
            self.read.remove(&of);
        } else {
            self.read.insert(of, models);
        }
    }
}

struct Signing {
    previous: Option<String>,
    id: Option<String>,
}

impl ProviderForm {
    fn card_state(&self, account: Option<&str>) -> Option<&ProviderStatus> {
        self.card_status
            .iter()
            .find(|(kept, _)| kept.as_deref() == account)
            .map(|(_, status)| status)
    }

    fn choose(&mut self, account: Option<String>) {
        let left = std::mem::replace(&mut self.account, account);
        let status = std::mem::replace(&mut self.status, ProviderStatus::Checking);
        self.card_status
            .retain(|(kept, _)| *kept != self.account && *kept != left);
        if left != self.account {
            self.card_status.push((left, status));
        }
    }

    fn forget(&mut self, id: &str) {
        self.accounts.retain(|account| account.id != id);
        self.card_status
            .retain(|(account, _)| account.as_deref() != Some(id));
    }

    fn give_up_login(&mut self, home: &Home) {
        let Some(signing) = self.signing.take() else {
            return;
        };
        self.login = None;
        self.code = None;
        self.seen = LoginSeen::default();
        self.choose(signing.previous);
        if let Some(id) = signing.id
            && provider_status::abandon(home, &id)
        {
            self.forget(&id);
        }
    }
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
                    let (states, links) = cx
                        .background_spawn(async move {
                            (
                                connector_states::read(&states_at),
                                channel_states::read(&states_at),
                            )
                        })
                        .await;
                    let shown = view.update(cx, |view, cx| {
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
        self.scroll.set_offset(gpui::point(pt(0.), pt(0.)));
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
            div().flex_none().px(pt(PANE_EDGE)).pb_4().pt_2().child(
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
                            div().w_full().h(pt(GROUP_GAP)).into_any_element()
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
            .line_height(pt(form::LINE))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .max_w(pt(SETTINGS))
                    .mx_auto()
                    .pr(pt(PANE_GAP))
                    .pb(pt(PANE_GAP))
                    .flex()
                    .child(self.sidebar(&theme, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .rounded(pt(16.))
                            .bg(theme.surface)
                            .child(
                                div().flex().justify_center().child(
                                    self.section_head(&theme, window, cx)
                                        .w_full()
                                        .max_w(pt(PAGE + 2. * PANE_EDGE)),
                                ),
                            )
                            .child(
                                scroller("settings", &self.scroll)
                                    .flex_1()
                                    .px(pt(PANE_EDGE))
                                    .pt(pt(PANE_TOP))
                                    .pb(pt(PANE_EDGE))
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
                    Part::Vault => self.vault_card(theme, window, cx).into_any_element(),
                    Part::About => self.about_card(theme, cx).into_any_element(),
                };
                div()
                    .debug_selector(move || part.id().to_owned())
                    .w_full()
                    .max_w(pt(PAGE))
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
                let top = self.scroll.bounds().top() - part.top() + pt(PANE_TOP);
                top.clamp(-self.scroll.max_offset().height, pt(0.))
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
        let mut list = div().flex().flex_col().gap(pt(2.)).child(back);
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
            .w(pt(SIDEBAR))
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
            .gap(pt(10.))
            .h(pt(38.))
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
                    .size(pt(17.))
                    .text_color(if chosen { theme.text } else { theme.muted }),
            )
            .child(section.label())
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| view.open_section(section, cx)))
    }

    fn model_card(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let provider =
            |id: &'static str, label: &'static str, provider: Provider, cx: &mut Context<Self>| {
                (
                    label.into(),
                    segment(
                        theme,
                        id.to_owned(),
                        SharedString::new_static(label),
                        self.provider == provider,
                    )
                    .in_tab_order(theme)
                    .on_click(cx.listener(move |view, _, _, cx| view.choose(provider, cx))),
                )
            };
        let words = &words().settings;
        let served = self.served_line(cx).map(|(line, warn)| {
            if warn {
                form::warn(line)
            } else {
                form::about(line)
            }
        });
        let model = form::row(
            theme,
            words.chat_model,
            self.model_picker(theme, window, cx, Sits::Settings),
            served,
        );
        let summary = form::row(
            theme,
            words.summary_model,
            self.summary_model_picker(theme, window, cx),
            [],
        );
        let address = field(
            theme,
            window,
            cx,
            words.base_url,
            self.provider
                .needs_address()
                .then(|| form::about(crate::words::words().onboarding.server_hint)),
            &self.base_url,
        );
        let key = self.secret_field(theme, window, cx, words.api_key, &self.api_key);
        let capacity = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(field_ringed(
                theme,
                window,
                cx,
                words.context_window,
                [],
                &self.context_window,
                self.alarmed(&self.context_window),
            ))
            .child(field_ringed(
                theme,
                window,
                cx,
                words.max_tokens,
                [],
                &self.max_tokens,
                self.alarmed(&self.max_tokens),
            ));
        let fields = div().flex().flex_col().gap_4();
        let fields = if !self.provider.has_effort() {
            fields
                .child(address)
                .child(model)
                .child(summary)
                .child(key)
                .child(capacity)
        } else {
            let effort = form::row(
                theme,
                words.effort,
                self.effort_picker(theme, window, cx, Sits::Settings),
                [form::about(words.effort_hint)],
            );
            fields
                .child(address)
                .child(model)
                .child(summary)
                .child(key)
                .child(effort)
                .child(capacity)
        };
        let body = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(form::row_beside(
                theme,
                words.provider,
                self.track(
                    theme,
                    window,
                    PROVIDER,
                    self.provider.place(),
                    vec![
                        provider("anthropic", "Anthropic", Provider::Anthropic, cx),
                        provider("openai", "OpenAI", Provider::Openai, cx),
                        provider(
                            "openai-compatible",
                            words.openai_compatible,
                            Provider::OpenaiCompatible,
                            cx,
                        ),
                    ],
                ),
                [],
            ))
            .child(fields)
            .children(self.missing_line(theme, "model"));
        form::titled(
            theme,
            words.model_title,
            None::<Div>,
            None::<Div>,
            form::filled(theme, body),
        )
    }

    fn sub_sessions_card(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let words = &words().settings;
        let rows: Vec<Row> = (0..self.providers.len())
            .map(|at| self.provider_row(theme, window, cx, at))
            .collect();
        let listed = !rows.is_empty();
        let mine = if listed {
            table(
                theme,
                &[
                    Column {
                        name: words.provider_column,
                        width: Width::Share(0.45),
                    },
                    Column {
                        name: words.provider_account_column,
                        width: Width::Rest,
                    },
                ],
                rows,
            )
        } else {
            form::card(theme).p_1().flex().flex_col()
        };
        let mine = mine
            .children(
                self.provider_form
                    .get()
                    .filter(|form| form.at.is_none())
                    .map(|form| self.provider_new_block(theme, window, cx, form, listed)),
            )
            .child(self.provider_add_block(theme, window, cx, listed));
        form::titled(
            theme,
            words.sub_sessions_title,
            Some(words.sub_sessions_about),
            None::<Div>,
            mine,
        )
    }

    fn provider_row(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        at: usize,
    ) -> Row {
        let said = &words().settings;
        let provider = &self.providers[at];
        let kind = provider.kind;
        let status = self.provider_status.get(at).cloned().unwrap_or_default();
        let form = self.provider_form.find(&provider_key(Some(provider)), cx);
        let editing = form.as_ref().is_some_and(Folded::opens);
        let label = match &form {
            Some(form) => form.item.label.read(cx).text().to_owned(),
            None => provider.label.clone(),
        };
        let model = self.runner_model_caption(at);
        let who = match &status {
            ProviderStatus::Ready {
                account: Some(who), ..
            }
            | ProviderStatus::Ready {
                plan: Some(who), ..
            } => who.clone(),
            _ => String::new(),
        };
        let account = match provider_state_text(theme, &status) {
            None => div()
                .debug_selector(move || format!("provider-checking-{at}"))
                .child(Skeleton::row(
                    theme,
                    ("provider-skeleton", at),
                    [(84., 12.), (128., 12.)],
                ))
                .into_any_element(),
            Some((state, version, color)) => div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .when(!who.is_empty(), |cell| {
                    cell.child(div().text_size(pt(13.)).child(line(who)))
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(color)
                        .child(line(facts(&state, &[version]))),
                )
                .into_any_element(),
        };
        let remove = table::remove(
            theme,
            SharedString::from(format!("remove-provider-{at}")),
            said.provider_remove,
        )
        .in_tab_order(theme)
        .on_click(cx.listener(move |view, _, _, cx| {
            view.remove_provider(at, cx);
            cx.stop_propagation();
        }));
        Row::new(
            format!("provider-{at}"),
            vec![
                table::named(
                    theme,
                    &Mark::Icon(provider_icon(kind)),
                    &label,
                    model.as_ref().map(SharedString::as_str),
                ),
                account,
            ],
        )
        .removed_by(remove)
        .opens(cx.listener(move |view, _, _, cx| {
            if editing {
                view.close_provider(cx);
            } else {
                view.begin_provider(kind, Some(at), cx);
            }
        }))
        .folds(form, |form| self.provider_expanded(theme, window, cx, form))
    }

    fn provider_new_block(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        form: &ProviderForm,
        divided: bool,
    ) -> AnyElement {
        let words = &words().settings;
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .px_2()
            .py_2p5()
            .child(provider_tile(theme, form.kind, 30.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(line(words.provider_new)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(line(provider_about(form.kind))),
                    ),
            )
            .child(
                div()
                    .id("provider-close")
                    .debug_selector(|| String::from("provider-close"))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(pt(30.))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|close| close.bg(theme.bubble))
                    .child(svg().path(CLOSE_ICON).size(pt(16.)).text_color(theme.muted))
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| view.close_provider(cx))),
            );
        div()
            .flex()
            .flex_col()
            .rounded_lg()
            .when(divided, |block| block.border_t_1().border_color(theme.line))
            .child(header)
            .children(
                self.provider_form
                    .find(&provider_key(None), cx)
                    .map(|folded| folded.body(self.provider_expanded(theme, window, cx, form))),
            )
            .into_any_element()
    }

    fn provider_add_block(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        divided: bool,
    ) -> AnyElement {
        let words = &words().settings;
        let actions = vec![
            picker::Action::new(
                "provider-preset-claude",
                words.claude_code,
                |view: &mut Self, cx: &mut Context<Self>| {
                    view.begin_provider(RunnerKind::ClaudeCode, None, cx);
                },
            )
            .with_icon(CLAUDE_ICON)
            .with_detail(words.runner_about_claude),
            picker::Action::new(
                "provider-preset-codex",
                words.codex,
                |view: &mut Self, cx: &mut Context<Self>| {
                    view.begin_provider(RunnerKind::Codex, None, cx);
                },
            )
            .with_icon(CODEX_ICON)
            .with_detail(words.runner_about_codex),
            picker::Action::new(
                "provider-preset-opencode",
                words.opencode,
                |view: &mut Self, cx: &mut Context<Self>| {
                    view.begin_provider(RunnerKind::OpenCode, None, cx);
                },
            )
            .with_icon(OPENCODE_ICON)
            .with_detail(words.runner_about_opencode),
            picker::Action::new(
                "provider-preset-pi",
                words.pi,
                |view: &mut Self, cx: &mut Context<Self>| {
                    view.begin_provider(RunnerKind::Pi, None, cx);
                },
            )
            .with_icon(PI_ICON)
            .with_detail(words.runner_about_pi),
        ];
        let menu = (self.open_picker == Some("provider-add"))
            .then(|| self.actions_menu(theme, window, cx, "provider-add", actions))
            .flatten();
        div()
            .relative()
            .when(divided, |block| block.border_t_1().border_color(theme.line))
            .child(
                div()
                    .id("provider-add")
                    .debug_selector(|| String::from("provider-add"))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .py_2p5()
                    .rounded_lg()
                    .cursor_pointer()
                    .text_xs()
                    .text_color(theme.muted)
                    .hover(|row| row.bg(theme.bubble))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(pt(30.))
                            .rounded_lg()
                            .bg(theme.bubble)
                            .child(
                                svg()
                                    .path(PLUS_ICON)
                                    .flex_none()
                                    .size(pt(14.))
                                    .text_color(theme.muted),
                            ),
                    )
                    .child(words.provider_add)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.open_picker = Some("provider-add");
                        cx.notify();
                    })),
            )
            .child(self.drawn.note("provider-add"))
            .children(menu)
            .into_any_element()
    }

    fn provider_expanded(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        form: &ProviderForm,
    ) -> Div {
        let words = &words().settings;
        let mut fields = div().flex().flex_col().gap_4().px_2().pb_3().pt_1();
        fields = fields
            .child(field_ringed(
                theme,
                window,
                cx,
                words.provider_name,
                [],
                &form.label,
                form.bad_label,
            ))
            .child(form::row(
                theme,
                words.model,
                self.runner_model_picker(theme, window, cx),
                [],
            ));
        if form.kind.has_accounts() {
            fields = fields.child(form::row(
                theme,
                words.account,
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(
                        form.login
                            .is_some()
                            .then(|| self.login_panel(theme, window, cx, form)),
                    )
                    .child(self.provider_account_cards(theme, cx, form))
                    .child(
                        div().flex().child(
                            text_button(theme, "provider-account-add", words.account_add)
                                .in_tab_order(theme)
                                .on_click(
                                    cx.listener(|view, _, _, cx| view.login_account(true, cx)),
                                ),
                        ),
                    ),
                [],
            ));
        }
        fields
            .children(
                form.note
                    .clone()
                    .map(|note| div().text_xs().text_color(theme.danger).child(note)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_3()
                    .child(
                        text_button(theme, "provider-cancel", words.provider_cancel)
                            .in_tab_order(theme)
                            .on_click(cx.listener(|view, _, _, cx| view.close_provider(cx))),
                    )
                    .child(
                        div()
                            .id("provider-save")
                            .debug_selector(|| String::from("provider-save"))
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .main_button(theme)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if form.at.is_some() {
                                words.provider_save
                            } else {
                                words.provider_add
                            })
                            .when(form.login.is_none(), |add| {
                                add.cursor_pointer()
                                    .hover(|add| add.opacity(0.9))
                                    .in_tab_order(theme)
                                    .on_click(cx.listener(|view, _, _, cx| view.save_provider(cx)))
                            })
                            .when(form.login.is_some(), |add| add.opacity(0.5)),
                    ),
            )
    }

    fn provider_account_cards(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
        form: &ProviderForm,
    ) -> Div {
        let mut cards: Vec<AnyElement> = Vec::new();
        let default_active = form.account.is_none();
        cards.push(self.account_card(theme, cx, form, None, default_active));
        for account in &form.accounts {
            let active = form.account.as_deref() == Some(account.id.as_str());
            cards.push(self.account_card(theme, cx, form, Some(account), active));
        }
        div().flex().flex_col().gap_2().children(cards)
    }

    fn account_card(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
        form: &ProviderForm,
        account: Option<&ProviderAccount>,
        active: bool,
    ) -> AnyElement {
        let words = &words().settings;
        let id = account.map(|account| account.id.clone());
        let status = if active {
            Some(&form.status)
        } else {
            form.card_state(id.as_deref())
        };
        let title = match account {
            Some(account) => account
                .named()
                .unwrap_or_else(|| words.account_unnamed.to_owned()),
            None => match status {
                Some(ProviderStatus::Ready {
                    account: Some(email),
                    ..
                }) => email.clone(),
                _ => words.account_default.to_owned(),
            },
        };
        let selector = match &id {
            Some(id) => format!("provider-account-{id}"),
            None => String::from("provider-account-default"),
        };
        let plan = account.and_then(|account| account.plan.clone());
        let detail = match status {
            Some(status) => account_state_line(theme, &selector, plan.as_deref(), status, active),
            None => {
                let said = match (active, &id, &plan) {
                    (true, _, _) => words.account_active,
                    (false, None, None) => words.account_default_detail,
                    (false, _, _) => "",
                };
                div()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(line(facts(said, &[plan.as_deref().unwrap_or_default()])))
            }
        };
        let icon = |name: String, icon: &'static str| {
            let debug = name.clone();
            div()
                .id(SharedString::from(name))
                .debug_selector(move || debug.clone())
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(pt(26.))
                .rounded_md()
                .cursor_pointer()
                .hover(|button| button.bg(theme.bubble))
                .child(svg().path(icon).size(pt(14.)).text_color(theme.muted))
        };
        let actions =
            match &id {
                Some(id) => {
                    let again = id.clone();
                    let remove = id.clone();
                    let named = title.clone();
                    let again_id = format!("provider-account-again-{id}");
                    let remove_id = format!("provider-account-remove-{id}");
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_1()
                        .child(icon(again_id, REFRESH_ICON).in_tab_order(theme).on_click(
                            cx.listener(move |view, _, _, cx| {
                                view.login_account_for(Some(again.clone()), cx);
                                cx.stop_propagation();
                            }),
                        ))
                        .child(icon(remove_id, TRASH_ICON).in_tab_order(theme).on_click(
                            cx.listener(move |view, _, _, cx| {
                                view.ask_remove_account(remove.clone(), named.clone(), cx);
                                cx.stop_propagation();
                            }),
                        ))
                }
                None => div().flex().flex_none().items_center().child(
                    icon(String::from("provider-account-again-default"), REFRESH_ICON)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.login_account_for(None, cx);
                            cx.stop_propagation();
                        })),
                ),
            };
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded(pt(12.))
            .border_1()
            .border_color(if active { theme.primary } else { theme.line })
            .cursor_pointer()
            .hover(|card| card.bg(theme.bubble))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(line(title)),
                    )
                    .child(detail),
            )
            .child(actions)
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.set_account(id.clone(), cx);
            }))
            .into_any_element()
    }

    fn login_panel(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        form: &ProviderForm,
    ) -> Div {
        let words = &words().settings;
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .rounded(pt(12.))
            .border_1()
            .border_color(theme.line)
            .p_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(if form.seen.url.is_some() {
                                words.account_waiting
                            } else {
                                words.account_starting
                            }),
                    )
                    .child(
                        text_button(theme, "provider-login-cancel", words.account_cancel)
                            .in_tab_order(theme)
                            .on_click(cx.listener(|view, _, _, cx| view.cancel_login(cx))),
                    ),
            );
        if let Some(url) = &form.seen.url {
            panel = panel.child(value_field(
                theme,
                Value {
                    id: "provider-url",
                    text: url,
                    shown: Some(&short_url(url)),
                    opens: true,
                    mono: false,
                },
                (&self.copied, |view: &mut Self| &mut view.copied),
                cx,
            ));
        }
        if form.kind == RunnerKind::Codex
            && let Some(code) = &form.seen.code
        {
            panel = panel.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(words.account_code_enter),
                    )
                    .child(div().flex_1().min_w_0().child(value_field(
                        theme,
                        Value {
                            id: "provider-code",
                            text: code,
                            shown: None,
                            opens: false,
                            mono: true,
                        },
                        (&self.copied, |view: &mut Self| &mut view.copied),
                        cx,
                    ))),
            );
        }
        if form.kind == RunnerKind::ClaudeCode
            && let Some(code) = &form.code
        {
            panel = panel
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted)
                        .child(words.account_code_help),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(inline_field(theme, window, cx, code, false, None).flex_1())
                        .child(
                            div()
                                .id("provider-code-enter")
                                .debug_selector(|| String::from("provider-code-enter"))
                                .flex_none()
                                .px_3()
                                .py_1p5()
                                .rounded_md()
                                .main_button(theme)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .cursor_pointer()
                                .hover(|button| button.opacity(0.9))
                                .child(words.account_continue)
                                .in_tab_order(theme)
                                .on_click(cx.listener(|view, _, _, cx| view.enter_code(cx))),
                        ),
                );
        }
        panel
    }

    fn login_account_for(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.set_account(id, cx);
        self.login_account(false, cx);
    }

    fn ask_remove_account(&mut self, id: String, named: String, cx: &mut Context<Self>) {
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

    fn begin_provider(&mut self, kind: RunnerKind, at: Option<usize>, cx: &mut Context<Self>) {
        let status = at
            .and_then(|at| self.provider_status.get(at).cloned())
            .unwrap_or_default();
        let (label, command, model, account) = match at.and_then(|at| self.providers.get(at)) {
            Some(provider) => (
                provider.label.clone(),
                provider.command.clone(),
                provider.model.clone(),
                provider.account.clone(),
            ),
            None => (
                self.free_label(kind.default_label()),
                String::new(),
                String::new(),
                None,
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

    fn close_provider(&mut self, cx: &mut Context<Self>) {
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

    fn save_provider(&mut self, cx: &mut Context<Self>) {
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
                form.note = Some(SharedString::new_static(
                    words().settings.provider_label_problem,
                ));
                form.bad_label = true;
            }
            cx.notify();
            return;
        }
        let command = form.command.read(cx).text().trim().to_owned();
        let model = form.model.read(cx).text().trim().to_owned();
        let account = form.account.clone();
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
        };
        match at {
            Some(at) if at < self.providers.len() => self.providers[at] = provider,
            _ => self.providers.push(provider),
        }
        self.note = None;
        self.save_part("sub_sessions", false, cx);
        self.refresh_provider_status(cx);
        self.close_provider(cx);
        cx.notify();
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

    fn remove_provider(&mut self, at: usize, cx: &mut Context<Self>) {
        if self.providers.get(at).is_none() {
            return;
        }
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

    fn refresh_provider_status(&mut self, cx: &mut Context<Self>) {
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

    fn provider_checked(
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

    fn models_of(&self, kind: RunnerKind, command: &str, account: Option<&str>) -> ModelsOf {
        let typed = command.trim();
        ModelsOf {
            kind,
            program: (!typed.is_empty()).then(|| PathBuf::from(typed)),
            account: account.map(|id| self.home.account(id)),
        }
    }

    fn form_models_of(&self, cx: &App) -> Option<ModelsOf> {
        let form = self.provider_form.get()?;
        Some(self.models_of(
            form.kind,
            form.command.read(cx).text(),
            form.account.as_deref(),
        ))
    }

    fn form_models(&self, cx: &App) -> Awaited<&[provider_status::Model]> {
        self.form_models_of(cx)
            .map_or(Awaited::Known(&[]), |of| self.runner_models.of(&of))
    }

    fn runner_model_caption(&self, at: usize) -> Awaited<SharedString> {
        let Some(provider) = self.providers.get(at) else {
            return Awaited::Known(SharedString::default());
        };
        let of = self.models_of(
            provider.kind,
            &provider.command,
            provider.account.as_deref(),
        );
        let checking = matches!(self.provider_status.get(at), Some(ProviderStatus::Checking));
        let models = match self.runner_models.of(&of) {
            Awaited::Known([]) if checking => Awaited::Reading,
            models => models,
        };
        runner_model_shown(models, &provider.model)
    }

    fn read_models(&mut self, cx: &mut Context<Self>) {
        if let Some(of) = self.form_models_of(cx) {
            self.read_models_of(of, cx);
        }
    }

    fn read_models_of(&mut self, of: ModelsOf, cx: &mut Context<Self>) {
        if !self.runner_models.begin(&of) {
            return;
        }
        let hidden = self.earlier.secret_names();
        let read = self.read_runner_models;
        cx.spawn(async move |view, cx| {
            let asked = of.clone();
            let models = cx
                .background_spawn(async move {
                    read(
                        asked.kind,
                        asked.program.as_deref(),
                        asked.account.as_deref(),
                        &hidden,
                    )
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.runner_models.end(of, models);
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_form_status(&mut self, cx: &mut Context<Self>) {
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

    fn refresh_card_statuses(&mut self, cx: &mut Context<Self>) {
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

    fn set_account(&mut self, account: Option<String>, cx: &mut Context<Self>) {
        let changed = {
            let Some(form) = self.provider_form.get_mut() else {
                return;
            };
            if form.account == account {
                return;
            }
            form.give_up_login(&self.home);
            form.choose(account);
            form.login = None;
            form.code = None;
            form.seen = LoginSeen::default();
            form.note = None;
            true
        };
        if changed {
            self.refresh_form_status(cx);
            self.read_models(cx);
            cx.notify();
        }
    }

    fn login_account(&mut self, fresh: bool, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        let (kind, program, id) = {
            let Some(form) = self.provider_form.get() else {
                return;
            };
            if !form.kind.has_accounts() {
                return;
            }
            let kind = form.kind;
            let typed = form.command.read(cx).text().trim().to_owned();
            let program = (!typed.is_empty()).then(|| PathBuf::from(typed));
            let id = if fresh {
                Some(format!("{}-{}", account_slug(kind), now_ms()))
            } else {
                form.account.clone()
            };
            (kind, program, id)
        };
        let folder = id.as_deref().map(|id| self.home.account(id));
        let hidden = self.earlier.secret_names();
        match provider_status::start(kind, program.as_deref(), folder.as_deref(), &hidden) {
            Ok(login) => {
                let words = &words().settings;
                let code = (kind == RunnerKind::ClaudeCode)
                    .then(|| Self::text_field(words.account_code_hint, None, cx));
                if let Some(form) = self.provider_form.get_mut() {
                    form.signing = Some(Signing {
                        previous: form.account.clone(),
                        id: id.clone(),
                    });
                    form.choose(id.clone());
                    form.seen = LoginSeen::default();
                    form.login = Some(login);
                    form.code = code;
                    form.note = None;
                    if let Some(id) = &id
                        && !form.accounts.iter().any(|kept| &kept.id == id)
                    {
                        form.accounts.insert(
                            0,
                            ProviderAccount {
                                id: id.clone(),
                                kind,
                                email: None,
                                plan: None,
                            },
                        );
                    }
                }
                self.poll_login(kind, program, id, cx);
            }
            Err(error) => {
                if let Some(id) = &id {
                    provider_status::abandon(&self.home, id);
                }
                if let Some(form) = self.provider_form.get_mut() {
                    form.note = Some(SharedString::from(error));
                }
            }
        }
        cx.notify();
    }

    fn cancel_login(&mut self, cx: &mut Context<Self>) {
        let cancelled = {
            let Some(form) = self.provider_form.get_mut() else {
                return;
            };
            if form.login.is_none() {
                false
            } else {
                form.give_up_login(&self.home);
                form.status = ProviderStatus::Checking;
                true
            }
        };
        if cancelled {
            self.provider_login_task = None;
            self.refresh_form_status(cx);
            cx.notify();
        }
    }

    fn enter_code(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.provider_form.get_mut() else {
            return;
        };
        let Some(input) = form.code.clone() else {
            return;
        };
        let code = input.read(cx).text().trim().to_owned();
        if code.is_empty() {
            return;
        }
        let Some(login) = form.login.as_mut() else {
            return;
        };
        match login.enter(&code) {
            Ok(()) => {
                input.update(cx, |input, cx| input.set_text("", cx));
                form.note = None;
            }
            Err(error) => form.note = Some(SharedString::from(error)),
        }
        cx.notify();
    }

    fn poll_login(
        &mut self,
        kind: RunnerKind,
        program: Option<PathBuf>,
        id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if cfg!(test) {
            return;
        }
        let folder = id.as_deref().map(|id| self.home.account(id));
        let hidden = self.earlier.secret_names();
        self.provider_login_task = Some(cx.spawn(async move |view, cx| {
            let mut exited = false;
            for _ in 0..1800 {
                let alive = view
                    .update(cx, |view, cx| {
                        let Some(form) = view.provider_form.get_mut() else {
                            return false;
                        };
                        if form.account != id {
                            return false;
                        }
                        let Some(login) = form.login.as_mut() else {
                            return false;
                        };
                        form.seen = login.seen();
                        exited = login.finished().is_some();
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !alive || exited {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
            }
            let read = program.clone();
            let at = folder.clone();
            let status = cx
                .background_spawn(async move {
                    provider_status::read(kind, read.as_deref(), at.as_deref(), &hidden)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                let Some(form) = view.provider_form.get_mut() else {
                    return;
                };
                if form.account != id || form.login.is_none() {
                    return;
                }
                if matches!(status, ProviderStatus::Ready { .. }) {
                    form.status = status.clone();
                    if let Some(id) = &id {
                        provider_status::remember(&view.home, kind, id, &status);
                    }
                    form.accounts = provider_status::accounts(&view.home, kind);
                    form.note = None;
                    form.signing = None;
                    form.login = None;
                    form.code = None;
                    form.seen = LoginSeen::default();
                } else {
                    form.give_up_login(&view.home);
                    form.status = ProviderStatus::Checking;
                    form.note = Some(SharedString::new_static(
                        words().settings.account_login_failed,
                    ));
                }
                cx.notify();
                if matches!(status, ProviderStatus::Ready { .. }) {
                    view.refresh_provider_status(cx);
                    view.read_models(cx);
                } else {
                    view.refresh_form_status(cx);
                }
            });
        }));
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

    fn unlink(&mut self, name: &str, cx: &mut Context<Self>) {
        let unlinked =
            accounts::forget(&self.vault, name).map_err(|error| vault_failed(false, &error));
        self.refresh_vault(unlinked, cx);
    }

    fn forget_secret(&mut self, name: &str, cx: &mut Context<Self>) {
        let forgotten =
            secrets::forget(&self.vault, name).map_err(|error| vault_failed(false, &error));
        self.refresh_vault(forgotten, cx);
    }

    fn refresh_vault(&mut self, done: Result<(), String>, cx: &mut Context<Self>) {
        self.kept = self.vault.names().unwrap_or_default();
        self.sites = accounts::sites(&self.vault).unwrap_or_default();
        self.named = secrets::named(&self.vault).unwrap_or_default();
        self.note = done
            .err()
            .map(|error| Note::Failed(SharedString::from(error)));
        cx.notify();
    }

    fn edit_vault(&mut self, edit: VaultEdit, cx: &mut Context<Self>) {
        let form = VaultForm {
            edit,
            note: None,
            bad: None,
        };
        self.vault_form.open_only(form.row(), form, cx);
        self.slides.remove(VAULT_TRUSTED);
        cx.notify();
    }

    fn edit_secret(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(named) = self.named.iter().find(|named| named.name == name) else {
            return;
        };
        let hosts = Self::text_field("api.example.com", Some(named.hosts.join(", ")), cx);
        let value = masked_field(cx);
        let name = named.name.clone();
        self.edit_vault(VaultEdit::Secret { name, hosts, value }, cx);
    }

    fn edit_site(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(site) = self.sites.iter().find(|site| site.name == name) else {
            return;
        };
        let label = Self::text_field("", Some(site.site.clone()), cx);
        let id = Self::text_field(words().settings.no_id, site.id.clone(), cx);
        let password = masked_field(cx);
        let (name, trusted) = (site.name.clone(), site.trusted);
        self.edit_vault(
            VaultEdit::Site {
                name,
                label,
                id,
                password,
                trusted,
            },
            cx,
        );
    }

    fn close_vault_edit(&mut self, cx: &mut Context<Self>) {
        self.vault_form.close_all(cx);
        cx.notify();
    }

    fn keeps_value(&self, name: &str, hosts: &[String]) -> bool {
        self.named
            .iter()
            .find(|named| named.name == name)
            .is_some_and(|named| secrets::widens_none(&named.hosts, hosts))
    }

    fn save_vault_edit(&mut self, cx: &mut Context<Self>) {
        let said = &words().settings;
        let Some(form) = self.vault_form.get() else {
            return;
        };
        let read = |input: &Entity<TextInput>| input.read(cx).text().to_owned();
        let refused = match &form.edit {
            VaultEdit::Secret { name, hosts, value } => {
                let value = read(value);
                match secrets::hosts_of(&typed_hosts(&read(hosts))) {
                    Err(_) => Some((
                        Some(VaultBad::Hosts),
                        SharedString::from(said.vault_hosts_shape),
                    )),
                    Ok(hosts) if value.trim().is_empty() && !self.keeps_value(name, &hosts) => {
                        Some((
                            Some(VaultBad::Value),
                            SharedString::from(said.vault_value_again),
                        ))
                    }
                    Ok(hosts) => secrets::change(&self.vault, name, &value, &hosts)
                        .err()
                        .map(|error| (None, SharedString::from(vault_failed(true, &error)))),
                }
            }
            VaultEdit::Site {
                name,
                label,
                id,
                password,
                trusted,
            } => {
                let (label, id, password) = (read(label), read(id), read(password));
                match accounts::change(&self.vault, name, &label, &id, &password, *trusted) {
                    Ok(()) | Err(Unchanged::Gone) => None,
                    Err(Unchanged::Label) => Some((
                        Some(VaultBad::Label),
                        SharedString::from(if label.trim().is_empty() {
                            String::from(said.vault_needs_name)
                        } else {
                            (said.name_too_long)(accounts::LONGEST_LABEL)
                        }),
                    )),
                    Err(Unchanged::Taken) => Some((
                        Some(VaultBad::Id),
                        SharedString::from((said.vault_id_taken)(id.trim())),
                    )),
                    Err(Unchanged::Vault(error)) => {
                        Some((None, SharedString::from(vault_failed(true, &error))))
                    }
                }
            }
        };
        match refused {
            Some((bad, note)) => {
                if let Some(form) = self.vault_form.get_mut() {
                    form.note = Some(note);
                    form.bad = bad;
                }
                cx.notify();
            }
            None => {
                self.vault_form.close_all(cx);
                self.refresh_vault(Ok(()), cx);
            }
        }
    }

    fn vault_edit_body(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        form: &VaultForm,
    ) -> Div {
        let said = &words().settings;
        let fields = match &form.edit {
            VaultEdit::Secret { hosts, value, .. } => div()
                .flex()
                .flex_col()
                .gap_4()
                .child(field_ringed(
                    theme,
                    window,
                    cx,
                    said.vault_hosts,
                    [],
                    hosts,
                    form.bad == Some(VaultBad::Hosts),
                ))
                .child(form::row(
                    theme,
                    said.token,
                    field_box(theme, window, cx, value, form.bad == Some(VaultBad::Value)),
                    [],
                )),
            VaultEdit::Site {
                name,
                label,
                id,
                password,
                trusted,
            } => {
                let can_trust = self
                    .sites
                    .iter()
                    .any(|site| &site.name == name && (site.trusted || site.can_trust));
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(field_ringed(
                        theme,
                        window,
                        cx,
                        said.name,
                        [],
                        label,
                        form.bad == Some(VaultBad::Label),
                    ))
                    .child(field_ringed(
                        theme,
                        window,
                        cx,
                        words().chat.login_name,
                        [],
                        id,
                        form.bad == Some(VaultBad::Id),
                    ))
                    .child(form::row(
                        theme,
                        words().chat.login_secret,
                        field_box(theme, window, cx, password, false),
                        [],
                    ))
                    .children(can_trust.then(|| {
                        form::row_beside(
                            theme,
                            said.trusted,
                            switch(theme, VAULT_TRUSTED, *trusted, self.flipped(VAULT_TRUSTED))
                                .in_tab_order(theme)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    if let Some(VaultForm {
                                        edit: VaultEdit::Site { trusted, .. },
                                        ..
                                    }) = view.vault_form.get_mut()
                                    {
                                        *trusted = !*trusted;
                                    }
                                    view.slid(VAULT_TRUSTED, 0);
                                    cx.notify();
                                })),
                            [],
                        )
                    }))
            }
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .pt_1()
            .child(fields)
            .children(
                form.note
                    .clone()
                    .map(|note| div().text_xs().text_color(theme.danger).child(note)),
            )
            .child(edit_actions(
                text_button(theme, "vault-edit-cancel", said.connector_cancel)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| view.close_vault_edit(cx))),
                save_button(theme, "vault-save", said.save)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| view.save_vault_edit(cx))),
            ))
    }

    fn vault_card(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let said = &words().settings;
        if self.sites.is_empty() && self.named.is_empty() {
            return form::empty(theme, said.vault_empty);
        }
        let columns = [
            Column {
                name: said.vault_site,
                width: Width::Share(0.5),
            },
            Column {
                name: said.vault_account,
                width: Width::Rest,
            },
        ];
        let secrets = self.named.iter().map(|named| {
            let name = named.name.clone();
            let forget = table::remove(
                theme,
                SharedString::from(format!("forget-{name}")),
                said.forget,
            )
            .in_tab_order(theme)
            .on_click(cx.listener({
                let name = name.clone();
                move |view, _, _, cx| {
                    view.forget_secret(&name, cx);
                    cx.stop_propagation();
                }
            }));
            let key = format!("secret-{name}");
            let form = self.vault_form.find(&key, cx);
            let open = form.as_ref().is_some_and(Folded::opens);
            Row::new(
                key,
                vec![
                    table::named(
                        theme,
                        &Mark::picture_or_letter(None, &name),
                        &name,
                        named.hosts.join(", ").as_str(),
                    ),
                    table::stacked(theme, said.token, said.token_sent),
                ],
            )
            .removed_by(forget)
            .opens(cx.listener(move |view, _, _, cx| {
                if open {
                    view.close_vault_edit(cx);
                } else {
                    view.edit_secret(&name, cx);
                }
            }))
            .folds(form, |form| self.vault_edit_body(theme, window, cx, form))
        });
        let mut rows: Vec<Row> = secrets.collect();
        let sites = self.sites.iter().map(|site| {
            let name = site.name.clone();
            let mark = Mark::looked_up(
                self.site_icon(&Source::Site(site.origin.clone())),
                &site.site,
            );
            let id = site.id.as_deref().unwrap_or(said.no_id);
            let login = if site.trusted {
                said.logs_in_alone
            } else {
                said.login_asks
            };
            let unlink = table::remove(
                theme,
                SharedString::from(format!("unlink-{name}")),
                said.unlink,
            )
            .in_tab_order(theme)
            .on_click(cx.listener({
                let name = name.clone();
                move |view, _, _, cx| {
                    view.unlink(&name, cx);
                    cx.stop_propagation();
                }
            }));
            let form = self.vault_form.find(&name, cx);
            let open = form.as_ref().is_some_and(Folded::opens);
            Row::new(
                name.clone(),
                vec![
                    table::named(
                        theme,
                        &mark,
                        &site.site,
                        accounts::host(&site.origin).as_str(),
                    ),
                    table::stacked(theme, id, login),
                ],
            )
            .removed_by(unlink)
            .opens(cx.listener(move |view, _, _, cx| {
                if open {
                    view.close_vault_edit(cx);
                } else {
                    view.edit_site(&name, cx);
                }
            }))
            .folds(form, |form| self.vault_edit_body(theme, window, cx, form))
        });
        rows.extend(sites);
        table(theme, &columns, rows)
    }

    fn connector_icon_sources(&self, server: &RelaySettings) -> Vec<Source> {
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

    fn connector_mark(&self, server: &RelaySettings) -> Mark {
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

    fn site_icon(&self, source: &Source) -> Awaited<Option<PathBuf>> {
        match self.site_icons.get(source) {
            Some(icon) => Awaited::Known(icon.clone()),
            None if self.site_icons_task.is_some() => Awaited::Reading,
            None => Awaited::Known(None),
        }
    }

    fn look_up_site_icons(&mut self, cx: &mut Context<Self>) {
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

    fn keep_site_icons(&mut self, kept: HashMap<Source, Option<PathBuf>>, cx: &mut Context<Self>) {
        let mut icons = self.site_icons.clone();
        icons.extend(kept);
        self.show_site_icons(icons, cx);
    }

    fn show_site_icons(&mut self, icons: HashMap<Source, Option<PathBuf>>, cx: &mut Context<Self>) {
        if self.site_icons != icons {
            self.site_icons = icons;
            cx.notify();
        }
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

    fn set_look(&mut self, name: &str, look: Look, cx: &mut Context<Self>) {
        let was = crate::window::theme::saved().1;
        if was != look {
            let looks = [Look::System, Look::Light, Look::Dark];
            self.slid(
                LOOK,
                looks.iter().position(|option| *option == was).unwrap_or(0),
            );
        }
        crate::window::theme::choose(name, look);
        let path = self.home.settings();
        let window = WindowSettings {
            theme: Some(name.to_owned()),
            look: Some(look.name().to_owned()),
        };
        let earlier = self.look_saving.take();
        self.look_saving = Some(cx.spawn(async move |view, cx| {
            if let Some(earlier) = earlier {
                earlier.await;
            }
            let saved = cx
                .background_spawn(async move {
                    Settings::load(&path).and_then(|mut settings| {
                        settings.window = Some(window);
                        settings.save_parts(&path, &["window"])
                    })
                })
                .await;
            if let Err(error) = saved {
                let _ = view.update(cx, |view, cx| {
                    view.note = Some(Note::Failed(SharedString::from(error)));
                    cx.notify();
                });
            }
        }));
        cx.refresh_windows();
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

    fn look_card(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let said = &words().settings;
        let list = div().w_full().child(self.theme_list(theme, cx));
        let theme_row = form::row(
            theme,
            said.theme,
            list,
            crate::window::theme::overridden().then(|| form::about(said.theme_overridden)),
        );
        form::rows(
            theme,
            [
                theme_row,
                form::row_beside(theme, said.look, self.look_switch(theme, window, cx), []),
            ],
        )
    }

    fn theme_list(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let (index, look) = crate::window::theme::saved();
        let current = crate::window::theme::names().nth(index).unwrap_or_default();
        let themes = crate::window::theme::names().map(|name| {
            let chosen = name == current;
            let (light, dark) = crate::window::theme::named(name).unwrap_or((*theme, *theme));
            let half = |side: Theme, body: Div| {
                body.flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(side.canvas)
                    .flex()
                    .flex_col()
                    .justify_end()
                    .gap(pt(4.))
                    .p(pt(6.))
                    .child(
                        div()
                            .w(relative(0.7))
                            .h(pt(4.))
                            .rounded_full()
                            .bg(side.line),
                    )
                    .child(
                        div()
                            .w(relative(0.45))
                            .h(pt(4.))
                            .rounded_full()
                            .bg(side.primary),
                    )
            };
            div()
                .id(SharedString::from(format!("theme-{name}")))
                .debug_selector(move || format!("theme-{name}"))
                .flex()
                .flex_col()
                .gap_1p5()
                .cursor_pointer()
                .child(
                    div()
                        .h(pt(52.))
                        .rounded(pt(10.))
                        .p(pt(2.))
                        .bg(if chosen { theme.primary } else { theme.line })
                        .flex()
                        .child(half(light, div().rounded_l(pt(8.))))
                        .child(half(dark, div().rounded_r(pt(8.)))),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(if chosen { theme.text } else { theme.muted })
                        .when(chosen, |name| name.font_weight(FontWeight::SEMIBOLD))
                        .child(theme_label(name)),
                )
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _, _, cx| view.set_look(name, look, cx)))
        });
        div().grid().grid_cols(5).gap_2p5().children(themes)
    }

    fn look_switch(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let (index, look) = crate::window::theme::saved();
        let current = crate::window::theme::names().nth(index).unwrap_or_default();
        let looks = [Look::System, Look::Light, Look::Dark].map(|option| {
            let chosen = option == look;
            let common = &words().common;
            let label = match option {
                Look::System => common.follow_system,
                Look::Light => common.light,
                Look::Dark => common.dark,
            };
            (
                SharedString::new_static(label),
                segment(
                    theme,
                    format!("look-{}", option.name()),
                    SharedString::new_static(label),
                    chosen,
                )
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _, _, cx| view.set_look(current, option, cx))),
            )
        });
        let at = [Look::System, Look::Light, Look::Dark]
            .iter()
            .position(|option| *option == look)
            .unwrap_or(0);
        self.track(theme, window, LOOK, at, looks.into_iter().collect())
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
            .rounded(pt(8.))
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
                .w(pt(choice * count + 2. * TRACK_PADDING))
                .max_w_full()
                .min_w_0()
                .p(pt(TRACK_PADDING))
                .rounded(pt(11.))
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

    fn language_card(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        form::row_beside(
            theme,
            words().common.language,
            div()
                .w(pt(PICKER))
                .child(self.language_picker(theme, window, cx)),
            [],
        )
    }

    fn zone_card(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let said = &words().settings;
        form::row_beside(
            theme,
            said.zone_title,
            div()
                .w(pt(PICKER))
                .child(self.zone_picker(theme, window, cx)),
            [form::about(said.zone_about)],
        )
    }

    fn browser_card(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let said = &words().settings;
        form::row(
            theme,
            said.browser_title,
            path_field(
                theme,
                window,
                cx,
                &self.browser_path,
                self.alarmed(&self.browser_path),
                "browser-choose",
                cx.listener(|view, _, window, cx| {
                    let input = view.browser_path.clone();
                    view.pick_path(input, "browser", browser_file, window, cx);
                }),
            ),
            self.missing_note("browser"),
        )
    }

    fn login_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        form::row_beside(
            theme,
            words().settings.start_at_login,
            switch(
                theme,
                LOGIN_SWITCH,
                self.starts_at_login,
                self.flipped(LOGIN_SWITCH),
            )
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _, _, cx| view.flip_login(cx))),
            [],
        )
    }

    fn flip_login(&mut self, cx: &mut Context<Self>) {
        let on = !self.starts_at_login;
        match autostart::choose(&PcStore::new(&self.home), on) {
            Ok(()) => {
                self.slid(LOGIN_SWITCH, 0);
                self.starts_at_login = on;
                self.note = None;
            }
            Err(error) => {
                eprintln!("dotori: the start at login stays as it was: {error}");
                self.note = Some(Note::Failed(SharedString::new_static(
                    words().settings.start_at_login_failed,
                )));
            }
        }
        cx.notify();
    }

    fn ask_for_update(&mut self, cx: &mut Context<Self>) {
        self.newer = Newer::Asking;
        let ask = self.ask_releases;
        self.updating = Some(cx.spawn(async move |view, cx| {
            let found = cx
                .background_spawn(async move {
                    env::current_exe().ok().and_then(|program| ask(&program))
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.newer = match found {
                    Some(release) => Newer::Out(release, Fetch::Ready),
                    None => Newer::Latest,
                };
                cx.notify();
            });
        }));
    }

    fn update_now(&mut self, cx: &mut Context<Self>) {
        let Newer::Out(release, fetch) = &mut self.newer else {
            return;
        };
        if *fetch == Fetch::Updating {
            return;
        }
        let Some(installer) = release.installer.clone() else {
            cx.open_url(&release.page);
            return;
        };
        *fetch = Fetch::Updating;
        self.got.store(0, Ordering::Relaxed);
        cx.notify();
        let (home, install, got) = (self.home.clone(), self.install, Arc::clone(&self.got));
        self.updating = Some(cx.spawn(async move |view, cx| {
            let installing = cx.background_spawn(async move {
                let program =
                    env::current_exe().map_err(|error| Unfetched::Failed(error.to_string()))?;
                install(&home, &program, &installer, &|so_far| {
                    got.store(so_far, Ordering::Relaxed);
                })
            });
            let showing = cx.spawn({
                let view = view.clone();
                async move |cx| {
                    loop {
                        cx.background_executor().timer(PROGRESS_EVERY).await;
                        let shown = view.update(cx, |view, cx| {
                            cx.notify();
                            matches!(view.newer, Newer::Out(_, Fetch::Updating))
                        });
                        if !matches!(shown, Ok(true)) {
                            return;
                        }
                    }
                }
            });
            let installed = installing.await;
            drop(showing);
            let _ = view.update(cx, |view, cx| {
                let Newer::Out(release, fetch) = &mut view.newer else {
                    return;
                };
                *fetch = match installed {
                    Ok(Updated::Restarting) => Fetch::Updating,
                    Ok(Updated::ByHand(path)) => {
                        (view.open_file)(&path, cx);
                        Fetch::Ready
                    }
                    Err(Unfetched::Unverified) => {
                        eprintln!("dotori: the release's checksums do not vouch for the installer");
                        cx.open_url(&release.page);
                        Fetch::Failed
                    }
                    Err(Unfetched::Failed(error)) => {
                        eprintln!("dotori: the new version did not go in: {error}");
                        Fetch::Failed
                    }
                };
                cx.notify();
            });
        }));
    }

    fn update_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let Newer::Out(release, fetch) = &self.newer else {
            return None;
        };
        let said = &words().settings;
        let updating = *fetch == Fetch::Updating;
        let button = div()
            .id("about-update")
            .debug_selector(|| "about-update".to_owned())
            .flex_none()
            .relative()
            .overflow_hidden()
            .px_4()
            .py_2()
            .rounded_md()
            .font_weight(FontWeight::SEMIBOLD);
        let button = if updating {
            let size = release
                .installer
                .as_ref()
                .map_or(0, |installer| installer.size);
            button
                .bg(theme.line)
                .text_color(theme.text)
                .child(
                    div()
                        .debug_selector(|| "about-update-filled".to_owned())
                        .absolute()
                        .top_0()
                        .left_0()
                        .bottom_0()
                        .w(relative(filled(self.got.load(Ordering::Relaxed), size)))
                        .bg(theme.text)
                        .opacity(FILL_OPACITY),
                )
                .child(div().relative().child(said.update))
        } else {
            button
                .main_button(theme)
                .child(said.update)
                .cursor_pointer()
                .hover(|button| button.opacity(0.9))
                .in_tab_order(theme)
                .on_click(cx.listener(|view, _, _, cx| view.update_now(cx)))
        };
        let end = div()
            .flex()
            .items_center()
            .gap_4()
            .when(*fetch == Fetch::Failed, |end| {
                end.child(
                    div()
                        .debug_selector(|| "about-update-failed".to_owned())
                        .flex_none()
                        .text_color(theme.danger)
                        .child(said.update_failed),
                )
            })
            .child(button);
        Some(form::filled(
            theme,
            div()
                .flex()
                .items_center()
                .min_h(pt(form::FIELD_HEIGHT))
                .gap_5()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_weight(FontWeight::MEDIUM)
                        .child(facts(said.update_out, &[&release.version])),
                )
                .child(link(
                    theme,
                    "about-changes",
                    said.update_changes,
                    release.page.clone(),
                ))
                .child(end),
        ))
    }

    fn about_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let said = &words().settings;
        let notices = env::current_exe()
            .ok()
            .and_then(|program| about::notices(&program))
            .map(|path| {
                form::row_beside(
                    theme,
                    said.notices,
                    icon_button("about-notices", OPEN_ICON, said.notices_open, theme)
                        .in_tab_order(theme)
                        .on_click(move |_, _, cx| cx.open_with_system(&path)),
                    [],
                )
            });
        let root = self.home.root.clone();
        let home_folder = form::row_beside(
            theme,
            said.home_folder,
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .debug_selector(|| "about-home".to_owned())
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .justify_end()
                        .text_color(theme.muted)
                        .child(line(root.display().to_string()).elide(Elide::Path)),
                )
                .child(
                    icon_button("about-home-open", FOLDER_ICON, said.home_folder_open, theme)
                        .in_tab_order(theme)
                        .on_click(move |_, _, cx| cx.open_with_system(&root)),
                ),
            [],
        );
        let rows = [
            Some(home_folder),
            Some(form::row_beside(
                theme,
                said.license,
                div().text_color(theme.muted).child(about::LICENSE),
                [],
            )),
            notices,
            Some(form::row_beside(
                theme,
                said.source,
                link(theme, "about-source", about::source_shown(), about::SOURCE),
                [],
            )),
            Some(form::row_beside(
                theme,
                said.issues,
                icon_button("about-issues", OPEN_ICON, said.issues_open, theme)
                    .in_tab_order(theme)
                    .on_click(|_, _, cx| cx.open_url(about::ISSUES)),
                [],
            )),
        ];
        div()
            .flex()
            .flex_col()
            .gap(pt(GROUP_GAP))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .pt_6()
                    .child(self.about_picture.clone())
                    .child(
                        div()
                            .mt_2()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(about::NAME),
                    )
                    .child(
                        div()
                            .debug_selector(|| "about-version".to_owned())
                            .text_sm()
                            .text_color(theme.muted)
                            .child(about::VERSION),
                    ),
            )
            .children(self.update_card(theme, cx))
            .child(form::filled(
                theme,
                form::rows(theme, rows.into_iter().flatten()),
            ))
    }

    fn pick_path(
        &mut self,
        input: Entity<TextInput>,
        part: &'static str,
        fit: fn(&str) -> String,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.browsing.is_some() {
            return;
        }
        let near = {
            let field = input.read(cx);
            let typed = fit(field.text());
            if typed.is_empty() {
                field.placeholder().to_owned()
            } else {
                typed
            }
        };
        let picked = pick::files(
            Ask {
                title: Some(words().settings.choose_path),
                near: Some(&near),
                many: false,
            },
            Some(window),
        );
        self.browsing = Some(cx.spawn(async move |view, cx| {
            let path = picked.await.into_iter().next();
            let _ = view.update(cx, |view, cx| {
                view.browsing = None;
                let Some(path) = path else {
                    return;
                };
                input.update(cx, |input, cx| {
                    input.set_text(&fit(&path.display().to_string()), cx)
                });
                view.save_part(part, false, cx);
            });
        }));
    }

    fn set_zone(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        let routines = Routines::of(&self.home);
        match routines.set_zone(name.as_deref(), now_ms()) {
            Ok(()) => {
                self.zone = routines.zone_name().ok().flatten();
                self.note = None;
            }
            Err(error) => self.note = Some(Note::Failed(SharedString::from(error))),
        }
        cx.notify();
    }

    fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        language::choose(language);
        let path = self.home.settings();
        let earlier = self.look_saving.take();
        self.look_saving = Some(cx.spawn(async move |view, cx| {
            if let Some(earlier) = earlier {
                earlier.await;
            }
            let saved = cx
                .background_spawn(async move {
                    Settings::load(&path).and_then(|mut settings| {
                        settings.language = Some(language);
                        settings.save_parts(&path, &["language"])
                    })
                })
                .await;
            if let Err(error) = saved {
                let _ = view.update(cx, |view, cx| {
                    view.note = Some(Note::Failed(SharedString::from(error)));
                    cx.notify();
                });
            }
        }));
        cx.refresh_windows();
    }

    fn slack_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let on = self.slack_on;
        let words = &words().settings;
        let card = channel_card(
            theme,
            "Slack",
            (words.slack_about)(),
            self.link_line(theme, "slack", on),
            switch(theme, "slack-switch", on, self.flipped("slack-switch"))
                .in_tab_order(theme)
                .on_click(cx.listener(|view, _, _, cx| {
                    view.slid("slack-switch", 0);
                    view.slack_on = !view.slack_on;
                    view.note = None;
                    view.save_part("slack", true, cx);
                })),
        );
        if !on {
            return card;
        }
        let app_token =
            self.secret_field(theme, window, cx, words.app_token, &self.slack_app_token);
        let bot_token =
            self.secret_field(theme, window, cx, words.bot_token, &self.slack_bot_token);
        card.child(guide(theme, "slack", words.slack_steps))
            .child(field_ringed(
                theme,
                window,
                cx,
                words.slack_owner,
                [form::about(words.slack_owner_hint)],
                &self.slack_owner,
                self.alarmed(&self.slack_owner),
            ))
            .child(app_token)
            .child(bot_token)
            .children(self.missing_line(theme, "slack"))
    }

    fn telegram_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let on = self.telegram_on;
        let words = &words().settings;
        let card = channel_card(
            theme,
            "Telegram",
            (words.telegram_about)(),
            self.link_line(theme, "telegram", on),
            switch(
                theme,
                "telegram-switch",
                on,
                self.flipped("telegram-switch"),
            )
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _, _, cx| {
                view.slid("telegram-switch", 0);
                view.telegram_on = !view.telegram_on;
                view.note = None;
                view.save_part("telegram", true, cx);
            })),
        );
        if !on {
            return card;
        }
        let token = self.secret_field(theme, window, cx, words.bot_token, &self.telegram_token);
        card.child(guide(theme, "telegram", words.telegram_steps))
            .child(field_ringed(
                theme,
                window,
                cx,
                words.telegram_owner,
                [form::about(linked(
                    theme,
                    "telegram-owner",
                    words.telegram_owner_hint,
                ))],
                &self.telegram_owner,
                self.alarmed(&self.telegram_owner),
            ))
            .child(token)
            .children(self.missing_line(theme, "telegram"))
    }
}

impl SettingsView {
    fn link_line(&self, theme: &Theme, kind: &str, on: bool) -> Option<gpui::Div> {
        let link = self.channel_states.get(kind).filter(|_| on)?;
        let said = (words().settings.channel_link)(*link)?;
        let color = match link {
            Link::Retrying => theme.warn,
            _ => theme.danger,
        };
        Some(
            div()
                .debug_selector({
                    let kind = kind.to_owned();
                    move || format!("{kind}-link")
                })
                .text_xs()
                .text_color(color)
                .child(said),
        )
    }

    fn discord_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let on = self.discord_on;
        let words = &words().settings;
        let card = channel_card(
            theme,
            "Discord",
            (words.discord_about)(),
            self.link_line(theme, "discord", on),
            switch(theme, "discord-switch", on, self.flipped("discord-switch"))
                .in_tab_order(theme)
                .on_click(cx.listener(|view, _, _, cx| {
                    view.slid("discord-switch", 0);
                    view.discord_on = !view.discord_on;
                    view.note = None;
                    view.save_part("discord", true, cx);
                })),
        );
        if !on {
            return card;
        }
        let token = self.secret_field(theme, window, cx, words.bot_token, &self.discord_token);
        card.child(guide(theme, "discord", words.discord_steps))
            .child(field_ringed(
                theme,
                window,
                cx,
                words.discord_owner,
                [form::about(words.discord_owner_hint)],
                &self.discord_owner,
                self.alarmed(&self.discord_owner),
            ))
            .child(token)
            .children(self.missing_line(theme, "discord"))
    }
}

fn typed_hosts(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|host| !host.is_empty())
        .map(str::to_owned)
        .collect()
}

fn vault_failed(keeping: bool, error: &str) -> String {
    eprintln!("dotori: the vault: {error}");
    let words = &words().settings;
    String::from(match (error.contains("another key"), keeping) {
        (true, true) => words.vault_mismatch_keep,
        (true, false) => words.vault_mismatch_remove,
        (false, true) => words.vault_failed_keep,
        (false, false) => words.vault_failed_remove,
    })
}

const VAULT_TRUSTED: &str = "vault-trusted";

const LOGIN_SWITCH: &str = "login-switch";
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

impl SettingsView {
    fn picks_connector(&self) -> bool {
        self.connector_form.get().is_none()
            && (self.connector_picking || self.connectors.is_empty())
    }

    fn pick_connector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.connector_picking = true;
        self.connector_search
            .update(cx, |input, cx| input.set_text("", cx));
        window.focus(&self.connector_search.focus_handle(cx));
        cx.notify();
    }

    fn stop_picking_connector(&mut self, cx: &mut Context<Self>) {
        self.connector_picking = false;
        cx.notify();
    }

    fn begin_connector(&mut self, at: Option<usize>, cx: &mut Context<Self>) {
        self.open_connector_form(at, None, cx);
        self.scroll.set_offset(gpui::point(pt(0.), pt(0.)));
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

    fn cancel_connector(&mut self, cx: &mut Context<Self>) {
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

    fn submit_connector(&mut self, cx: &mut Context<Self>) {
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

    fn draft_signed_in(&mut self, done: Result<Credential, NotStarted>, cx: &mut Context<Self>) {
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

    fn remove_connector(&mut self, name: &str, cx: &mut Context<Self>) {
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

    fn login_connector(&mut self, name: &str, cx: &mut Context<Self>) {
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

    fn signed_in(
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

    fn connectors_card(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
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
            div().flex().text_xs().line_height(pt(18.)).child(link(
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

fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "https" | "http") {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    (!host.is_empty() && !host.contains('@')).then(|| format!("{scheme}://{host}"))
}

fn presets_left(connectors: &[RelaySettings], query: &str) -> Vec<usize> {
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

fn channel_card(
    theme: &Theme,
    title: &'static str,
    about: impl Into<SharedString>,
    link: Option<gpui::Div>,
    switch: impl IntoElement,
) -> gpui::Div {
    div().flex().flex_col().gap_4().child(
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(prose(&about.into())),
                    )
                    .children(link),
            )
            .child(switch),
    )
}

fn group_name(group: Group, theme: &Theme) -> Div {
    let named = div().debug_selector(move || format!("group-{group:?}"));
    match group.label() {
        Some(label) => named
            .px_3()
            .pt(pt(12.))
            .pb_1()
            .text_size(pt(12.))
            .line_height(pt(16.))
            .text_color(theme.muted)
            .child(label),
        None => named.mx_3().my(pt(12.)).h(pt(1.)).bg(theme.line),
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
                    .top(pt(2.))
                    .left(pt(2. + KNOB_TRAVEL * at))
                    .size(pt(18.))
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
        .w(pt(40.))
        .h(pt(22.))
        .rounded_full()
        .cursor_pointer()
        .bg(theme.line)
        .child(inner)
}

const KNOB_TRAVEL: f32 = 18.;

const TRACK_PADDING: f32 = 3.;

const SEGMENT_PADDING: f32 = 20.;

const SEGMENT_TEXT: f32 = 13.;

fn choice_width(window: &Window, labels: impl Iterator<Item = SharedString>) -> f32 {
    let mut style = window.text_style();
    style.font_weight = FontWeight::SEMIBOLD;
    let widest = labels
        .map(|label| {
            let run = style.to_run(label.len());
            f32::from(
                window
                    .text_system()
                    .shape_line(label, pt(SEGMENT_TEXT), &[run], None)
                    .width,
            )
        })
        .fold(0., f32::max);
    (widest + 2. * SEGMENT_PADDING).ceil().max(CHOICE)
}

fn guide(theme: &Theme, key: &str, steps: &[Linked]) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded_xl()
        .bg(theme.canvas)
        .text_xs()
        .text_color(theme.muted)
        .children(steps.iter().enumerate().map(|(n, words)| {
            div()
                .flex()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(pt(18.))
                        .mt(pt(1.5))
                        .rounded_full()
                        .bg(theme.selection)
                        .text_color(theme.text)
                        .text_size(pt(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from((n + 1).to_string())),
                )
                .child(div().flex_1().min_w_0().child(linked(
                    theme,
                    &format!("{key}-step-{n}"),
                    words,
                )))
        }))
}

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
            .py(pt(form::FIELD_PADDING))
            .rounded(pt(FIELD_RADIUS) - px(width))
            .bg(theme.canvas)
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus);
                cx.stop_propagation();
            })
            .child(input.clone()),
    )
}

fn path_field(
    theme: &Theme,
    window: &Window,
    cx: &App,
    input: &Entity<TextInput>,
    alarm: bool,
    id: &'static str,
    choose: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(field_box(theme, window, cx, input, alarm)),
        )
        .child(
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .flex_none()
                .px_4()
                .py_1p5()
                .rounded_lg()
                .cursor_pointer()
                .font_weight(FontWeight::MEDIUM)
                .bg(theme.canvas)
                .text_color(theme.text)
                .hover(|button| button.bg(theme.bubble))
                .child(words().settings.choose_path)
                .in_tab_order(theme)
                .on_click(choose),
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
                let saved = vault::lookup(&vault);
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

fn check_failed(error: &CheckError, provider: Provider) -> String {
    let words = &words().onboarding;
    match (error, provider) {
        (CheckError::KeyRefused, _) => words.key_refused.to_owned(),
        (CheckError::NoAnswer, Provider::Anthropic) => words.no_anthropic.to_owned(),
        (CheckError::NoAnswer, Provider::Openai) => words.no_openai.to_owned(),
        (CheckError::NoAnswer, Provider::OpenaiCompatible) => words.no_server.to_owned(),
    }
}

const PROVIDER: &str = "provider";
const LOOK: &str = "look";

fn provider_key(provider: Option<&ProviderDraft>) -> String {
    match provider {
        Some(provider) => format!("runner:{}", provider.id),
        None => String::from("runner:new"),
    }
}

fn provider_placeholder(kind: RunnerKind) -> &'static str {
    match kind {
        RunnerKind::ClaudeCode => "claude",
        RunnerKind::Codex => "codex",
        RunnerKind::OpenCode => "opencode",
        RunnerKind::Pi => "pi",
    }
}

fn provider_model_placeholder(kind: RunnerKind) -> &'static str {
    match kind {
        RunnerKind::ClaudeCode => "sonnet",
        RunnerKind::Codex => "gpt-6.2-sol",
        RunnerKind::OpenCode | RunnerKind::Pi => "provider/model",
    }
}

fn provider_icon(kind: RunnerKind) -> &'static str {
    match kind {
        RunnerKind::ClaudeCode => CLAUDE_ICON,
        RunnerKind::Codex => CODEX_ICON,
        RunnerKind::OpenCode => OPENCODE_ICON,
        RunnerKind::Pi => PI_ICON,
    }
}

fn provider_about(kind: RunnerKind) -> &'static str {
    let words = &words().settings;
    match kind {
        RunnerKind::ClaudeCode => words.runner_about_claude,
        RunnerKind::Codex => words.runner_about_codex,
        RunnerKind::OpenCode => words.runner_about_opencode,
        RunnerKind::Pi => words.runner_about_pi,
    }
}

fn provider_tile(theme: &Theme, kind: RunnerKind, side: f32) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(side))
        .rounded_lg()
        .bg(theme.bubble)
        .child(
            svg()
                .path(provider_icon(kind))
                .size(pt(side / 2.))
                .text_color(theme.text),
        )
}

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
            .rounded(pt(FIELD_RADIUS) - px(width))
            .bg(theme.canvas)
            .text_size(pt(13.))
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

fn filled(got: u64, size: u64) -> f32 {
    if size == 0 {
        return 0.;
    }
    (got as f64 / size as f64).clamp(0., 1.) as f32
}

fn spinner(theme: &Theme, id: impl Into<gpui::ElementId>) -> impl IntoElement {
    svg()
        .path(SPINNER_ICON)
        .size(pt(14.))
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

fn account_state_line(
    theme: &Theme,
    selector: &str,
    plan: Option<&str>,
    status: &ProviderStatus,
    active: bool,
) -> Div {
    let Some((said, version, color)) = provider_state_text(theme, status) else {
        return div().flex_none().child(Skeleton::row(
            theme,
            SharedString::from(format!("provider-account-skeleton-{selector}")),
            [(36., 12.), (104., 12.)],
        ));
    };
    let plan = plan_beside(plan, status).unwrap_or_default();
    let said = if active && matches!(status, ProviderStatus::Ready { .. }) {
        words().settings.account_active
    } else {
        &said
    };
    div()
        .text_xs()
        .text_color(color)
        .child(line(facts(said, &[plan, version])))
}

fn plan_beside<'a>(kept: Option<&'a str>, status: &'a ProviderStatus) -> Option<&'a str> {
    match status {
        ProviderStatus::Ready {
            plan: Some(_),
            account: None,
            ..
        } => None,
        ProviderStatus::Ready {
            plan: Some(read), ..
        } => Some(read),
        _ => kept,
    }
}

fn provider_state_text<'a>(
    theme: &Theme,
    status: &'a ProviderStatus,
) -> Option<(String, &'a str, Rgba)> {
    let words = &words().settings;
    Some(match status {
        ProviderStatus::Checking => return None,
        ProviderStatus::Missing => (words.account_missing.to_owned(), "", theme.danger),
        ProviderStatus::SignedOut { version } => {
            (words.account_needs_login.to_owned(), version, theme.warn)
        }
        ProviderStatus::Present { version } => {
            (words.account_present.to_owned(), version, theme.muted)
        }
        ProviderStatus::Ready {
            version,
            account,
            plan,
        } => {
            let said = match plan {
                Some(plan) if account.is_none() => (words.account_signed_in_with)(plan),
                _ => words.account_signed_in.to_owned(),
            };
            (said, version, theme.muted)
        }
        ProviderStatus::Failed => (words.account_failed.to_owned(), "", theme.warn),
    })
}

fn account_slug(kind: RunnerKind) -> &'static str {
    match kind {
        RunnerKind::ClaudeCode => "claude",
        RunnerKind::Codex => "codex",
        RunnerKind::OpenCode => "opencode",
        RunnerKind::Pi => "pi",
    }
}

fn segment(theme: &Theme, id: String, label: SharedString, chosen: bool) -> gpui::Stateful<Div> {
    div()
        .id(SharedString::from(id.clone()))
        .debug_selector(move || id.clone())
        .flex_1()
        .min_w_0()
        .px(pt(SEGMENT_PADDING))
        .py_1()
        .rounded(pt(8.))
        .flex()
        .justify_center()
        .text_size(pt(SEGMENT_TEXT))
        .cursor_pointer()
        .when(chosen, |segment| {
            segment
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
        })
        .when(!chosen, |segment| segment.text_color(theme.muted))
        .child(label)
}

fn theme_label(name: &str) -> &'static str {
    (words().common.theme)(name)
}

#[path = "onboarding.rs"]
mod onboarding;

#[path = "instructions.rs"]
mod instructions;

#[path = "picker.rs"]
mod picker;

#[path = "wardrobe.rs"]
mod wardrobe;

#[path = "search.rs"]
mod search;

use picker::Served;
use picker::Sits;
use picker::runner_model_shown;

#[cfg(test)]
#[path = "settings.test.rs"]
mod tests;

fn browser_file(typed: &str) -> String {
    let mut text = typed.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = text
            .strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
        {
            text = inner.trim();
            break;
        }
    }
    let path = Path::new(text);
    let bundle = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("app"));
    if bundle
        && path.is_dir()
        && let Some(stem) = path.file_stem()
    {
        return path
            .join("Contents")
            .join("MacOS")
            .join(stem)
            .display()
            .to_string();
    }
    text.to_owned()
}
