//! The lines between a chat window and the daemon. A window on a PC sends them over local TCP,
//! and a window on another device over the Noise wire.

use dotori_core::sub_session::Ran;
use dotori_core::sub_session::SubSessionOutcome;
use std::sync::OnceLock;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use dotori_core::llm::Failure;
use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeMap;

use crate::form::Closed;
use crate::form::Form;
use crate::notice::Preview;
use crate::notice::Seat;
use crate::quote::QuoteForm;
use crate::room::RoomName;

/// How often the daemon tells each window again whether it is working, so a window that hears
/// nothing for a few of these knows the link is dead even while the connection stays open.
pub const STILL: Duration = Duration::from_secs(15);

/// The first line a window sends, once both ends proved they know the daemon door's secret. A
/// window that names its `build` is answered with a [`Welcome`] before anything else, and hung
/// up on after it when the daemon runs another build.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    /// The connection only asks dotori to quit, as an update does before it puts the new
    /// version in place. It gets no lines a window would, only [`ToWindow::Quitting`] once
    /// dotori quits, so it can wait for that answer without leaving lines unread.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quit: bool,
}

/// The daemon's first line to a window that named its build: the build the daemon runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub build: String,
}

/// The build of dotori this process runs: the size and change time its program file had when
/// this was first asked, so a program rebuilt since then reads as another build. Ask it as the
/// process starts.
pub fn build() -> &'static str {
    static BUILD: OnceLock<String> = OnceLock::new();
    BUILD.get_or_init(|| {
        let file = std::env::current_exe().and_then(std::fs::metadata);
        let Ok(file) = file else {
            return String::new();
        };
        let changed = file
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_nanos());
        format!("{}-{changed}", file.len())
    })
}

/// What a window sends after its hello, one JSON object per line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FromWindow {
    /// `files` are absolute paths on this PC, sent with the text. `carried` are files a window
    /// on another device, such as a phone, brings over whole, which this PC keeps with the files
    /// the owner sends. `quote` is the earlier line the owner answers, when they picked one.
    /// `id` names the message for a window that sends it again when its line broke before this
    /// PC said [`ToWindow::Taken`], and this PC takes a message of one name once.
    Say {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        carried: Vec<Carried>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quote: Option<QuoteForm>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        topic: Option<String>,
    },
    /// The owner allows (`ok`) or declines a call dotori asked about. With `app_wide`, the owner
    /// also lets dotori act on that app from now on without asking.
    Decide {
        id: u64,
        ok: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        app_wide: bool,
    },
    /// A window asks to erase a fact the owner chose to erase on its memory screen. It is not
    /// the owner's words to the agent.
    ForgetFact { id: String },
    /// The owner takes a fact back out of the fact that absorbed it, on the memory page. It is
    /// not the owner's words to the agent.
    SplitFact { id: String },
    /// The owner splits another name back off into the person, place or thing it was, on the
    /// memory page. It is not the owner's words to the agent.
    SplitAlias { id: String },
    /// The owner takes a person, place or thing out of a group, on the memory page. It is not
    /// the owner's words to the agent.
    LeaveGroup { entity: String, group: String },
    /// The owner splits another name of a group back off into the group it was, on the memory
    /// page. It is not the owner's words to the agent.
    SplitGroupName { id: String },
    /// The owner asks to call the model again after it failed in `topic`.
    Retry {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        topic: Option<String>,
    },
    /// The owner asks to stop a sub-session job from its card.
    StopJob { id: String },
    /// What the owner typed on the form card `id`, by field, or `None` when they put it off.
    Fill {
        id: u64,
        values: Option<BTreeMap<String, Secret<String>>>,
    },
    /// Asks for the file a line names at `path`, which is not at that place on this PC, as
    /// [`ToWindow::SoughtFile`]. It is brought here from the PC that sent it when `whole` is set
    /// or it is small, and otherwise only looked for.
    SeekFile {
        path: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        whole: bool,
    },
    /// Asks for the piece from byte `at` of the file a line names at `path`, as
    /// [`ToWindow::FilePiece`]. It is for a window on another device, such as a phone, which
    /// cannot open a path on a PC.
    ReadFile {
        path: String,
        #[serde(default)]
        at: u64,
    },
    /// Whether the owner can see the conversation in this window now: it is in front and shows
    /// the conversation. Sent whenever it changes and again after each connect. It is not the
    /// owner's words to the agent.
    Watched {
        watched: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        topic: Option<String>,
    },
    /// Switches this window to `topic` (`None` for the default conversation). The daemon answers
    /// with [`ToWindow::Topic`], that topic's backlog, working state, and [`ToWindow::Live`].
    OpenTopic {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        topic: Option<String>,
    },
    /// Creates a new named topic and switches this window to it.
    AddTopic { name: String },
    /// Removes the named topic `id`. Any window viewing it returns to the default conversation.
    RemoveTopic { id: String },
    /// The owner dragged a named topic to another place in the list. `ids` are all the topics in
    /// the order the window shows now. Sent only when [`ToWindow::Topics`] says `arranges`.
    ArrangeTopics { ids: Vec<String> },
    /// The owner wrote the `instructions` the assistant keeps in the topic `id` alone, or emptied
    /// them (`None` is the default conversation). Sent only when [`ToWindow::Topics`] says
    /// `instructs`. `before` is what was kept there when they began to write, so what changed
    /// meanwhile stays; an older window does not say it.
    InstructTopic {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<String>,
        instructions: String,
    },
    /// How a window on another device, such as a phone, hears notifications: as lines while it
    /// `stays` connected in the background, and through `push` while it sleeps. Sent after each
    /// connect and whenever either changes.
    Notices {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        stays: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        push: Option<Seat>,
    },
    /// A window on another device, such as a phone, starts hearing the browser's screen through
    /// this line: what dotori's browser asks the owner now, without the page's pictures.
    WatchScreen,
    /// The newest picture of the browser's page, once: now when one came after the last one this
    /// window got, or else as soon as the next one comes. A window asks again after it drew one,
    /// so pictures never pile up on a slow line.
    NextFrame,
    /// A line for the browser's screen, as a window on this PC writes to the screen door, such
    /// as the owner's answer to a card the browser shows.
    ToScreen { line: String },
    /// A window on another device asks what its drawer lists, as [`ToWindow::Glanced`].
    Glance,
    /// A window on another device looks for `query` in everything that was said, as
    /// [`ToWindow::Found`]. `before` is the `next` of what it was told last, to hear more. A new
    /// search ends the one before it.
    Find {
        query: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<String>,
    },
    /// A window on another device reads the conversation `toward` a side of the record `id`, as
    /// [`ToWindow::PastShown`].
    Past {
        id: String,
        #[serde(default)]
        toward: Toward,
    },
    /// A window on another device asks for the routines page, as [`ToWindow::RoutinesListed`].
    Routines,
    /// A window on another device turns the routine `id` on or off.
    TurnRoutine { id: String, on: bool },
    /// A window on another device removes the routine `id`.
    RemoveRoutine { id: String },
    /// A window on another device asks for the skills page, as [`ToWindow::SkillsListed`].
    Skills,
    /// A window on another device opens the skill `name`, as [`ToWindow::SkillShown`].
    Skill { name: String },
    /// A window on another device removes the skill `name`, if it is still the one `base` is
    /// the fingerprint of.
    RemoveSkill { name: String, base: String },
    /// A window on another device gives the skill `name` the instructions `body`, if it is still
    /// the one `base` is the fingerprint of, then hears [`ToWindow::SkillShown`].
    ChangeSkill {
        name: String,
        base: String,
        body: String,
    },
    /// A window on another device asks for the memory page, finding `query` when it is not
    /// empty, as [`ToWindow::MemoryListed`].
    Memory {
        #[serde(default)]
        query: String,
    },
    /// A window on another device opens the fact `id`, as [`ToWindow::FactShown`].
    Fact { id: String },
    /// A window on another device asks how many tokens the models used over `span`, as
    /// [`ToWindow::UsageShown`].
    Usage { span: UsageSpan },
    /// A window on another device opens the settings part `part`, as
    /// [`ToWindow::SettingsShown`].
    Settings { part: SettingsPart },
    /// A window on another device sets the row `row` of the settings part `part` to `value`,
    /// and hears the part again, as [`ToWindow::SettingsShown`]. `was` is the text the window
    /// showed before the change, so a change made elsewhere meanwhile is merged, not lost.
    SetSetting {
        part: SettingsPart,
        row: String,
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        was: Option<String>,
    },
    /// A window on another device asks for the vault page, as [`ToWindow::VaultListed`].
    Vault,
    /// A window on another device changes a named secret in the vault, then hears
    /// [`ToWindow::VaultListed`]. Leaving `value` empty keeps the existing value unless `hosts`
    /// widens beyond the hosts it was given for, and an `id` left out keeps the account's id.
    ChangeSecret {
        name: String,
        hosts: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default)]
        value: Secret<String>,
    },
    /// A window on another device removes a named secret from the vault, then hears
    /// [`ToWindow::VaultListed`].
    ForgetSecret { name: String },
    /// A window on another device changes a linked site account in the vault, then hears
    /// [`ToWindow::VaultListed`]. Leaving `password` empty keeps the existing password.
    ChangeSite {
        name: String,
        site: String,
        #[serde(default)]
        id: String,
        #[serde(default)]
        password: Secret<String>,
        #[serde(default)]
        trusted: bool,
    },
    /// A window on another device unlinks a site account from the vault, then hears
    /// [`ToWindow::VaultListed`].
    UnlinkSite { name: String },
    /// A window on another device asks for the connectors page, as [`ToWindow::ConnectorsListed`].
    Connectors,
    /// A window on another device adds an MCP connector, then hears [`ToWindow::ConnectorsListed`].
    /// `signs_in` says the window can take the owner through a sign-in in the browser first.
    AddConnector {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preset: Option<String>,
        name: String,
        #[serde(default)]
        by_program: bool,
        #[serde(default)]
        address: String,
        #[serde(default)]
        program: String,
        #[serde(default)]
        args: String,
        #[serde(default)]
        token: Secret<String>,
        #[serde(default)]
        client_id: String,
        #[serde(default)]
        client_secret: Secret<String>,
        ask: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        signs_in: bool,
    },
    /// A window on another device changes an MCP connector, then hears
    /// [`ToWindow::ConnectorsListed`]. Leaving `token` or `client_secret` empty keeps the existing
    /// value while the connector still reaches the same place. `signs_in` is as for
    /// [`FromWindow::AddConnector`].
    ChangeConnector {
        was: String,
        name: String,
        #[serde(default)]
        by_program: bool,
        #[serde(default)]
        address: String,
        #[serde(default)]
        program: String,
        #[serde(default)]
        args: String,
        #[serde(default)]
        token: Secret<String>,
        #[serde(default)]
        client_id: String,
        #[serde(default)]
        client_secret: Secret<String>,
        ask: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        signs_in: bool,
    },
    /// A window on another device moves the sign-in to a connector on, then hears
    /// [`ToWindow::ConnectorsListed`] now and whenever the sign-in gets further.
    ConnectorLogin { step: LoginStep },
    /// A window on another device removes an MCP connector, then hears
    /// [`ToWindow::ConnectorsListed`].
    RemoveConnector { name: String },
    /// A window on another device changes a script connector's ask policy, then hears
    /// [`ToWindow::ConnectorsListed`].
    SetScriptConnectorAsk { name: String, ask: String },
    /// A window on another device removes a script connector, then hears
    /// [`ToWindow::ConnectorsListed`].
    RemoveScriptConnector { name: String },
}

/// What the owner does next in the sign-in to a connector.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LoginStep {
    /// Signs in to the kept connector `name`, with the client the owner registered for it if they
    /// typed one.
    Start {
        name: String,
        #[serde(default)]
        client_id: String,
        #[serde(default)]
        client_secret: Secret<String>,
    },
    /// Signs in to the connector the form card `id` asks to add, and answers the card with it.
    Card { id: u64 },
    /// Hands over the address the browser ended at, from a device this PC's way back is not on.
    Back { address: Secret<String> },
    /// Gives the sign-in up.
    Cancel,
}

/// A part of this PC's settings a window on another device opens. `Index` lists the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsPart {
    #[default]
    Index,
    General,
    Instructions,
    Model,
    Connectors,
    Vault,
    About,
    /// The assistant's name, its character and the owner's instructions, as the settings window
    /// of a PC shows them together.
    Profile,
    /// What the settings window calls general: its look, the language, the time zone, the browser
    /// and what starts by itself.
    Desk,
    /// [`Self::Model`] with who carries the conversation to choose too, as the settings window
    /// draws it.
    DeskModel,
    /// The messengers the owner can talk to the assistant through.
    Messengers,
    /// The coding agents that run the sub-sessions on this PC.
    SubSessions,
    /// This PC to the other devices of the owner, and those linked to it.
    Devices,
}

/// What this PC's owner calls the assistant and how they dressed its character, by the names the
/// settings use: the kind of nut, the texture on its body, and the paints of its body and top.
/// `theme` and `look` are how the owner dressed the windows, which a browser follows, and empty
/// for the usual ones.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Persona {
    pub name: String,
    /// The language this PC speaks, by its code such as `ko`, which a phone speaks too. Empty from
    /// a PC that does not say.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub language: String,
    pub kind: String,
    pub texture: String,
    pub body: String,
    pub top: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub theme: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub look: String,
}

/// A settings part worded by this PC: its title, its rows, what it says while it has no rows,
/// and `note`, which says why the last change did not take when it did not. `late` marks a page
/// that follows one the window already has with what this PC heard elsewhere since, so a note
/// shown there stays unless this one brings its own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsPage {
    pub part: SettingsPart,
    pub title: String,
    /// What the part is for.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    #[serde(default)]
    pub rows: Vec<SettingsRow>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub empty: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub late: bool,
}

/// One row of a settings part: what [`FromWindow::SetSetting`] names it by, its label, words
/// under the label, and what it holds. Rows that follow each other with the same `group` stand
/// together under that name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsRow {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    /// What its group is for.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group_about: String,
    /// Words under the label that open pages, in place of `under`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hint: Vec<Piece>,
    /// What is wrong with what it turns on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ConnectorStatus>,
    pub value: SettingsValue,
}

/// Some of the words of one sentence, which open the web address `url` when they have one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// What a settings row holds and how a window changes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SettingsValue {
    /// Words the owner types, at most `longest` characters, on many lines when `lines`, and what
    /// stands in for them while there are none: `blank`, such as the name this PC goes by then.
    /// Only digits when `digits`.
    Text {
        text: String,
        longest: u32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        lines: bool,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        blank: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        digits: bool,
    },
    /// One of `options`, by id. `blank` stands in for the choice while none of them is chosen.
    /// With a `longest`, the owner may also type a value of at most that many characters that is
    /// none of the options.
    Choice {
        chosen: String,
        options: Vec<SettingsOption>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        blank: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        longest: Option<u32>,
    },
    /// A secret the owner can replace but never read back: `set` says whether one is kept.
    /// `blank` stands in for it while none is.
    Secret {
        set: bool,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        blank: String,
    },
    /// Words only to read, and what they are said to be good for.
    Shown {
        text: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        about: String,
    },
    /// Opens the web address `url`, which `text` stands for. A phone that does not know links
    /// only shows `text`.
    Link { text: String, url: String },
    /// Opens the settings part `part`.
    Opens { part: SettingsPart },
    /// On or off, set with `on` or `off`.
    Switch { on: bool },
    /// One of a few `options` that all stay in sight.
    Track {
        chosen: String,
        options: Vec<SettingsOption>,
    },
    /// One of the color themes, by id.
    Themes {
        chosen: String,
        options: Vec<ThemeOption>,
    },
    /// The assistant's character as it is `worn`, with what the owner can dress it in. A dress is
    /// set by its four names in the order of [`Dress`], with a space between them.
    Character { worn: Dress, rows: Vec<DressRow> },
    /// What the owner does outside dotori first, one step after another.
    Steps { steps: Vec<Vec<Piece>> },
    /// Words to copy, such as an address.
    Copied { text: String },
    /// The devices linked to this PC, and the invite for a new one while one is open.
    Devices {
        items: Vec<LinkedDevice>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        invite: Option<Box<DeviceInvite>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<DevicesNote>,
    },
    /// What runs the sub-sessions, the `kinds` the owner can add, and the one being filled in.
    Runners {
        items: Vec<Runner>,
        kinds: Vec<RunnerKindOption>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        form: Option<Box<RunnerForm>>,
    },
}

/// What the owner's last change to the devices came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicesNote {
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub good: bool,
}

/// A device linked to this PC, by the `id` it is unlinked with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedDevice {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub address: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub browser: bool,
    pub state: String,
    pub link: DeviceLink,
}

/// How a device is linked now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceLink {
    Linked,
    Away,
    OtherVersion,
}

/// An open invite: its `code`, the same as a QR code, what it is for and the ways it leads in
/// by, where the owner has a choice.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInvite {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qr: Option<QrPicture>,
    pub said: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub guest: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guests: Vec<SettingsOption>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub way: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ways: Vec<InviteWay>,
}

impl std::fmt::Debug for DeviceInvite {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DeviceInvite")
            .field("said", &self.said)
            .finish_non_exhaustive()
    }
}

/// The dark modules of a QR code as an SVG path, in a square whose sides are `side` long.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QrPicture {
    pub side: u32,
    pub path: String,
}

impl std::fmt::Debug for QrPicture {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("QrPicture")
            .field("side", &self.side)
            .finish_non_exhaustive()
    }
}

/// One way into this PC for a new device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteWay {
    pub id: String,
    pub label: String,
    pub address: String,
}

/// A coding agent the owner registered. `model` is missing while its name is still read, and
/// `state` while its sign-in is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Runner {
    pub id: String,
    pub kind: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub account: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<RanNote>,
}

/// A kind of coding agent the owner can register.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerKindOption {
    pub id: String,
    pub name: String,
    pub about: String,
}

/// A coding agent being registered, or changed when it has an `id`. `accounts` and `skips` are
/// missing for a kind that has no such choice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerForm {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub kind: String,
    pub label: String,
    pub model: String,
    pub models: Vec<SettingsOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accounts: Option<Vec<RunnerAccount>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skips: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<RunnerLogin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// An account a coding agent signs in with. The one it is signed in to by itself has no `id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerAccount {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chosen: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<RanNote>,
}

/// A sign-in the owner finishes in a browser: the page to open, the `code` to type there, or
/// whether the page gives a code that goes back to the agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerLogin {
    pub said: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub shown: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub takes_code: bool,
}

/// A color theme as a small picture of its light and dark side, each color as `#rrggbb`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeOption {
    pub id: String,
    pub label: String,
    pub light: ThemeSide,
    pub dark: ThemeSide,
}

/// The colors a theme's picture is drawn in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeSide {
    pub canvas: String,
    pub line: String,
    pub primary: String,
}

/// How the character is dressed, by the names the settings use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dress {
    pub kind: String,
    pub texture: String,
    pub body: String,
    pub top: String,
}

/// One row of the wardrobe: its name, and the whole dress each choice leads to. `paints` says
/// that the choices differ only in one paint, `body` or `top`, and show as dots of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DressRow {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub paints: String,
    pub choices: Vec<Dress>,
}

/// A choice in a [`SettingsValue::Choice`] row: its id and its words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsOption {
    pub id: String,
    pub label: String,
    /// Other words that find it, such as a time zone's cities.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub also: String,
    /// Whether it is what counts while the owner has chosen nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub usual: bool,
}

/// How far back the usage page counts: today by the hour, the last 7 or 30 days by the day, or
/// everything by the month.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageSpan {
    #[default]
    Today,
    Week,
    Month,
    All,
}

/// The most bytes of carried files one message brings, all together. A phone keeps under it, and
/// this PC keeps none of a message's files past it.
pub const CARRIED_MOST: usize = 24 * 1024 * 1024;

/// A file a window on another device brings over whole: its name, and its bytes in standard
/// base64. `id` is the window's own name for it, which comes back in [`ToWindow::Kept`] beside
/// the path it was kept at, and is empty from a window that asks for none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carried {
    pub name: String,
    pub data: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
}

/// The owner's PCs as one of them tells a window on another device, and the keys of the devices
/// the owner took away, so the window forgets a PC among them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownPcs {
    pub pcs: Vec<KnownPc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<String>,
}

/// One of the owner's PCs: its key, what the owner calls it, and the address the others reach
/// it at, when it gives one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownPc {
    #[serde(rename = "key")]
    pub public_key: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

/// A carried file this PC kept: the `id` its window gave it, and the path it is at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptFile {
    pub id: String,
    pub path: String,
}

/// What a window's drawer lists, worded by this PC: the routines that run next, the facts dotori
/// learned lately and the skills that changed last. A PC from before these lists sends none of
/// them, and a drawer with no list shows only its headings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Glance {
    #[serde(default)]
    pub coming: Vec<Glimpse>,
    #[serde(default)]
    pub learned: Vec<Glimpse>,
    #[serde(default)]
    pub changed: Vec<Glimpse>,
}

/// One row of a drawer: the id that opens its thing, its one line, and the fainter line under
/// it, which says when the routine runs next, the day the fact was learned or the day the skill
/// last changed. `under` is left out when that day is not known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Glimpse {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<String>,
}

/// Lines a search found, newest first, worded by this PC. `next` asks for more when there may be
/// more. `none` is what the list says when nothing was found, and `failed` why the record could
/// not be read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finds {
    pub hits: Vec<Hit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    pub none: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// One line a search found: the record `id` that holds it and its place `nth` among that
/// record's lines, who said it, its words on one line cut near the first match, where the
/// matches are in `text`, the day it was said, and the channel it came through when it was not
/// said in the conversation itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub id: String,
    pub nth: u32,
    pub who: String,
    pub text: String,
    pub marks: Vec<Mark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
}

/// A stretch of a text, counted in UTF-16 code units as a phone counts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub from: u32,
    pub to: u32,
}

/// Which side of a record a window reads the conversation on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Toward {
    /// The record itself with what was said on both sides of it.
    #[default]
    Around,
    Before,
    After,
}

/// A run of the conversation, oldest first. `older` and `newer` are the records to read on from
/// when the record holds more on that side, and `failed` says why the record could not be read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastRun {
    pub lines: Vec<PastLine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub older: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// A line of the conversation as it was said, with the record `id` that holds it and its place
/// `nth` among that record's lines.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastLine {
    pub id: String,
    pub nth: u32,
    pub line: ToWindow,
}

/// The routines page worded by this PC: what the page is for, each routine, each routine file that cannot be read,
/// what the page says when it holds nothing, and why the owner's last change did not take.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutineList {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    pub routines: Vec<RoutineRow>,
    #[serde(default)]
    pub broken: Vec<Hinted>,
    pub empty: Hinted,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// One routine on the routines page: the id that names it back, its name, what it does, empty
/// while it has no description, when it runs and where it sends what it finds, when it runs
/// next, whether it is on, why its last run failed, and the app it sends to, as `telegram`, or
/// `None` when it tells the conversation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutineRow {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    pub under: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    pub on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

/// The skills page worded by this PC: what the page is for, each skill, each folder that is not one, what the page
/// says when it holds nothing, and why the owner's last change did not take.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillList {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    pub skills: Vec<SkillRow>,
    #[serde(default)]
    pub broken: Vec<Hinted>,
    pub empty: Hinted,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// One skill on the skills page: its name, its description on one line, how many files it
/// holds, and the site it is bound to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillRow {
    pub name: String,
    pub summary: String,
    pub files: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
}

/// A site's own icon as this PC keeps it, for a window on another device that cannot read this
/// PC's files: the site by the name the page shows it under, and its icon as a PNG in standard
/// base64. `reading` says this PC is still asking the site, and neither says the site gave none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteIcon {
    pub site: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reading: bool,
}

/// One skill opened: its description, the site it is bound to, its instructions as Markdown,
/// the fingerprint a removal must still find, and its other files.
/// `confirmed` is always true, since a phone on 0.1.8 or older draws a confirm button without it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillPage {
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    pub body: String,
    pub base: String,
    #[serde(default)]
    pub confirmed: bool,
    #[serde(default)]
    pub files: Vec<SkillFile>,
}

/// A file of a skill other than its instructions: its path in the skill and its text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillFile {
    pub path: String,
    pub text: String,
}

/// The memory page worded by this PC: what it holds, the newest facts or those `query` finds,
/// what the page says when none are listed, and why it could not be read. Without a `query`,
/// `parts` holds every fact arranged to be read, and is empty from a PC that does not arrange them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryList {
    #[serde(default)]
    pub query: String,
    pub overview: String,
    pub facts: Vec<FactRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<MemoryPart>,
    pub empty: Hinted,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// A part of the memory page that opens on its own: the newest facts by day, with the id
/// `recent`, or one part of the owner's life, with the id the part has in memory. `about` says
/// in a few words what is in it, and `count` how many facts, unless it is the newest ones.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryPart {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    pub sections: Vec<MemorySection>,
}

/// Facts under one heading, or under none when `name` is empty. `kind` says what the heading
/// names: `person`, `organization`, `place`, `thing`, `pc`, `group`, `day`, or `rest` for the
/// facts that share no heading. `caption` is what it is a part of. `names` are the other names
/// taken into it, `groups` the groups it is in, and `members` who is in it when it is a group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemorySection {
    pub id: String,
    pub kind: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub caption: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<HeadingName>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<HeadingGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<HeadingName>,
    pub facts: Vec<FactRow>,
}

/// A name under a heading, with the id that names it back when it is split off or taken out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadingName {
    pub id: String,
    pub name: String,
}

/// A group the heading is in, with the other names taken into the group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadingGroup {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<HeadingName>,
}

/// One fact on the memory page: the id that names it back, its words, the day it was learned,
/// and the name of what it is about where no heading says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactRow {
    pub id: String,
    pub text: String,
    pub learned: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subject: String,
}

/// One fact opened: its words, the day it was learned, the words it rests on, and the facts
/// around it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactPage {
    pub id: String,
    pub text: String,
    pub learned: String,
    #[serde(default)]
    pub heard: Vec<Heard>,
    #[serde(default)]
    pub around: Vec<Around>,
}

/// Words a fact rests on: the app they came through, when this PC is not where they were said,
/// and when they were said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heard {
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    pub at: String,
}

/// Something around a fact, under a label: a fact it took in, replaced or was replaced by, or
/// the last day it held. `opens` is set when the row names a fact the page can open, and `undo`
/// when the owner can take back what tidying memory did there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Around {
    pub id: String,
    pub label: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub when: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub opens: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<Undo>,
}

/// Taking back what tidying memory did: the fact to send in [`FromWindow::SplitFact`], and the
/// words on the button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Undo {
    pub fact: String,
    pub label: String,
}

/// The usage page worded by this PC for one span: the spans to choose from, the totals, a bar
/// for each hour, day or month, and the counts by model and by kind of work. `empty` says why
/// there is nothing to count, and then the rest is empty. `total` is every token of the span in
/// round words, empty from a PC that does not send it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageReport {
    pub span: UsageSpan,
    pub spans: Vec<SpanName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub total: String,
    #[serde(default)]
    pub totals: Vec<Figure>,
    #[serde(default)]
    pub bars: Vec<UsageBar>,
    #[serde(default)]
    pub models: Counted,
    #[serde(default)]
    pub works: Counted,
}

/// A span the usage page can count over, and its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpanName {
    pub span: UsageSpan,
    pub label: String,
}

/// A count under its name, both worded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Figure {
    pub label: String,
    pub value: String,
}

/// One bar of the usage chart: the hour, day or month it counts, how many tokens it counts
/// worded, and its height in thousandths of the tallest bar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageBar {
    pub name: String,
    pub count: String,
    pub height: u16,
}

/// The counts under one title, one row for each model or kind of work.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counted {
    pub title: String,
    #[serde(default)]
    pub rows: Vec<CountedRow>,
}

/// One model or kind of work and its counts, in the order of the report's totals, and all its
/// tokens in round words, empty from a PC that does not send it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountedRow {
    pub name: String,
    pub figures: Vec<Figure>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub total: String,
}

/// A line on the routines page with a quieter line under it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hinted {
    pub title: String,
    pub hint: String,
}

/// Where in the conversation a window brings the owner to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Spot {
    /// The card that asks the owner to allow the call `id`.
    Ask { id: u64 },
    /// The card that asks the owner to type something, by its id.
    Form { id: u64 },
    /// The newest line.
    End,
}

/// A card that asks the owner before a tool runs, worded as a chat room shows it: its title while
/// it asks and once it no longer does, empty from a PC that does not say, the
/// rows of what the call would do, whether a value was cut short, whether the owner answers it on
/// the card, and the PC the call acts on, for a call that acts on one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskFace {
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub settled: String,
    pub rows: Vec<AskRow>,
    #[serde(default)]
    pub cut: bool,
    #[serde(default = "answerable")]
    pub answerable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pc: Option<String>,
}

/// One row of an [`AskFace`]: what it is, its value, whether the value is code, as a command or a
/// file's text, drawn in a fixed-width face, and its part in the card, if it is more than a field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskRow {
    pub label: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub code: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<AskPart>,
}

/// What a row of an [`AskFace`] is to its card, for a window wide enough to lay the card out as
/// the PC does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskPart {
    /// The tool of another server, as the server and the tool with a space between.
    Tool,
    /// What the call is for, said without a label.
    Lead,
    /// The name of what the call makes or changes.
    Name,
    /// A name written in code, as a skill's.
    CodeName,
    /// What the thing named is for.
    About,
    /// Paths, one on each line.
    Paths,
    /// Records the call takes along, one on each line, folded under their count.
    Records,
}

/// A form card worded as a window shows it: its title, the lines under it, the fields the owner
/// types into, its two buttons, whether the owner answers it only on the PC, as a connector that
/// signs in through the PC's browser, and whether it connects a connector.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormFace {
    pub title: String,
    pub lines: Vec<String>,
    pub fields: Vec<FormField>,
    pub keep: String,
    pub later: String,
    #[serde(default)]
    pub on_pc: bool,
    #[serde(default)]
    pub connector: bool,
}

/// One field of a [`FormFace`]: the name its value goes back under, its label, and whether what
/// is typed stays hidden.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormField {
    pub name: String,
    pub label: String,
    #[serde(default)]
    pub hidden: bool,
}

/// What came of a call the owner allowed, worded as a card's foot shows it: how it ended when
/// that is worth a word, what the tool returned as Markdown, and each output a command wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RanFace {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<RanNote>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub outputs: Vec<RanOutput>,
}

/// What came of a card the owner answered, worded as the conversation keeps it, for a window that
/// cannot word it itself, such as a phone's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameFace {
    pub said: String,
    /// The form card this came of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub connector: bool,
    /// What the owner may do about it later.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub under: String,
}

/// How a call ended, in the owner's words, and how loudly it reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RanNote {
    pub text: String,
    pub tone: RanTone,
}

/// How loudly a [`RanNote`] reads: calm, worth a look, or failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RanTone {
    Quiet,
    Warn,
    Danger,
}

/// One output of a command, under its label.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RanOutput {
    pub label: String,
    pub text: String,
}

/// How a job dotori handed to a sub-session ended: when, whether it finished, whether it was
/// stopped on request before it finished, whether its agent did not have the model the owner
/// chose, and the usage limit that ended it, if one did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobEnd {
    pub at: i64,
    pub finished: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stopped: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_model: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<JobLimit>,
}

/// The usage limit of a coding agent that ended a job. `resets` is when the agent has usage
/// again, in milliseconds since the Unix epoch, or `None` when it did not tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobLimit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets: Option<i64>,
}

impl JobLimit {
    pub fn of(outcome: &SubSessionOutcome) -> Option<Self> {
        match outcome {
            SubSessionOutcome::Limited { resets, .. } => Some(Self { resets: *resets }),
            _ => None,
        }
    }

    /// The outcome of a job that did not finish for `why`, with `limit` if one ended it.
    pub fn ended(limit: Option<Self>, why: String) -> SubSessionOutcome {
        match limit {
            Some(Self { resets }) => SubSessionOutcome::Limited { why, resets },
            None => SubSessionOutcome::Failed(why),
        }
    }
}

/// Where a job ran and what ran it, for the owner to see on its card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobRan {
    pub pc: String,
    /// The code of the coding agent, which tells its mark.
    pub agent: String,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl JobRan {
    pub fn of(ran: &Ran) -> Self {
        Self {
            pc: ran.pc.clone(),
            agent: ran.agent.clone(),
            provider: ran.provider.clone(),
            model: ran.model.clone(),
        }
    }

    pub fn into_ran(self) -> Ran {
        Ran {
            pc: self.pc,
            agent: self.agent,
            provider: self.provider,
            model: self.model,
        }
    }
}

/// How a job dotori handed to a sub-session goes now, as the PC that runs it tells it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobNow {
    /// The job's own name, as the [`ToWindow::Job`] line carries it.
    pub id: String,
    /// When the PC that runs it started it, in milliseconds since the Unix epoch.
    pub started: i64,
    /// The last steps, oldest first, worded for the owner. Older ones are dropped.
    #[serde(default)]
    pub steps: Vec<JobStep>,
    /// How many steps there were in all, the dropped ones too.
    #[serde(default)]
    pub count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<JobEnd>,
    /// Where it runs and what runs it, once a provider took it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ran: Option<JobRan>,
    /// The key of the PC that runs it. `None` from a dotori that does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    /// Whether the PC that runs it is out of reach of the PC that tells this window, so how it
    /// goes is known only as last told. Each PC finds this for itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub away: bool,
}

/// One step of a job, worded for the owner, and when it started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobStep {
    pub at: i64,
    pub said: String,
}

fn answerable() -> bool {
    true
}

impl ToWindow {
    /// The line itself, whether it is this conversation's own or shown here of another topic.
    pub fn itself(&self) -> &Self {
        match self {
            Self::From { line, .. } => line,
            line => line,
        }
    }
}

/// What the daemon sends to every window, one JSON object per line.
/// A window that connects first gets the recent backlog, then everything live.
/// A window that falls too far behind is hung up on, so it reconnects and reads the backlog.
/// The lines of the conversation carry `at`, when the first PC showed them, in milliseconds since
/// the Unix epoch, or 0 from a dotori that did not say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToWindow {
    /// What the owner wrote in some window, the paths of the files sent with it, and the
    /// earlier line it answers.
    Owner {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quote: Option<QuoteForm>,
        #[serde(default)]
        at: i64,
    },
    /// Where this PC kept the files this window carried over with one message, for those the
    /// window gave an id. Only that window gets it.
    Kept { files: Vec<KeptFile> },
    /// What came of asking for the file `path`: where it is on this PC now, or whether another PC
    /// has it. Only the window that asked gets it.
    SoughtFile {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        elsewhere: bool,
    },
    /// The piece from byte `at` of the file a line names at `path`, whose whole size is `size`:
    /// `data` in Base64, or nothing when the file is gone or its PC is off.
    FilePiece {
        path: String,
        at: u64,
        size: u64,
        modified_ms: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data: Option<String>,
    },
    /// This PC took the message a window named `id`. Only that window gets it.
    Taken { id: String },
    /// What dotori answered in the app, and the paths of the files it sent with it.
    Reply {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(default)]
        at: i64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        before_card: bool,
    },
    /// What the chat app calls the place of the lines of `channel` at `place` now, or `None`
    /// when it cannot tell. Sent once a place is looked up and again when its name changes, and
    /// a window keeps the last one per place. Every window that connects gets them before the
    /// backlog. Another PC passes them over, as its own daemon names the places for its windows.
    Named {
        channel: String,
        place: String,
        room: Option<RoomName>,
    },
    /// A message or reply on another channel, such as Slack. Only what dotori passes between
    /// topics tells its `files`, by path.
    Traffic {
        channel: String,
        place: String,
        who: String,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(default)]
        at: i64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        before_card: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        came: Option<CameFace>,
    },
    /// A line of the topic `topic`, called `name`, that the default conversation shows too, so
    /// the owner can answer that topic's cards there. Its card has the id it has in the topic, so
    /// one answer settles both. Each PC makes these for its own windows, and never keeps them or
    /// passes them on.
    From {
        topic: String,
        name: String,
        line: Box<ToWindow>,
    },
    /// dotori wants to call a tool that acts toward other people, and waits for the owner.
    /// `face` is the card already worded, for a window that cannot word it from `tool` and
    /// `input` itself, such as a phone's.
    Ask {
        id: u64,
        tool: String,
        input: String,
        #[serde(default)]
        at: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<AskFace>,
    },
    /// dotori handed the job `id` to a sub-session, named `title`, with `brief` as the
    /// sub-session got it. `ended` is how it ended and `ran` is where, when the record already
    /// says so, as after a restart.
    Job {
        id: String,
        title: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        brief: String,
        #[serde(default)]
        at: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ended: Option<JobEnd>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ran: Option<JobRan>,
    },
    /// How the job `now.id` goes now. Never kept in the conversation: a window that connects
    /// hears the latest of each job this PC knows, and then each change.
    JobNow { now: JobNow },
    /// A stop request from a job card could not be delivered, so windows clear their stopping
    /// state and show the stop button again. Never kept in the conversation.
    JobStopFailed { id: String },
    /// The owner allowed or declined what dotori asked about.
    Decided { id: u64, ok: bool },
    /// What dotori asked about no longer waits, so the owner's answer came too late.
    Lapsed { id: u64 },
    /// What came of the call `id` once the owner decided, as the main session hears it on the
    /// decision channel, so the card can show it, with what the card shows worded for windows
    /// that do not word it themselves.
    Ran {
        id: u64,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<RanFace>,
    },
    /// The owner's PCs a window on another device, such as a phone, may open a line to, this one
    /// included, and the keys of the devices the owner took away. Sent only to such a window,
    /// once it is caught up and whenever they change, and never kept in the conversation.
    Pcs {
        #[serde(flatten)]
        known: KnownPcs,
    },
    /// Which of the owner's PCs has the browser the windows show. Sent only while PCs are linked, and never
    /// kept in the conversation.
    BrowserAt { pc: String, here: bool },
    /// Everything before this came from the backlog, and what follows happens now. Sent once to
    /// each window, so it can let new lines move in without moving the history. `at` is this
    /// PC's clock as it says so, or 0 from a PC that does not tell, for a window whose own clock
    /// differs to tell how long ago the times this PC stamped were.
    Live {
        #[serde(default)]
        at: i64,
    },
    /// Whether dotori is at work now, thinking or running tools. Sent to a window when it
    /// connects, whenever it changes, and again every [`STILL`], and never kept in the
    /// conversation.
    Working { busy: bool },
    /// The model could not answer. The owner can try again until something comes after it.
    ModelFailed {
        #[serde(flatten, with = "crate::failure::told")]
        failure: Failure,
        detail: String,
        #[serde(default)]
        at: i64,
    },
    /// The owner's ask to try again was taken, so the model is called again.
    Retried,
    /// dotori asks the owner to type something it keeps, on a card. What they type goes back
    /// with [`FromWindow::Fill`]. `face` is the card already worded, for a window that cannot
    /// word it from `form` itself, such as a phone's.
    Form {
        id: u64,
        form: Form,
        #[serde(default)]
        at: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<FormFace>,
    },
    /// The form card `id` no longer waits, and how it ended. `said` is how the card reads now,
    /// for a window that cannot word it itself.
    FormClosed {
        id: u64,
        closed: Closed,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<String>,
    },
    /// Everything shown so far is dropped, and the backlog follows again, as when this PC took
    /// the conversation from the PC that runs the main session.
    Again,
    /// The owner asks to see `at`, as by clicking a notification about it. The window turns to
    /// the conversation (and switches to `topic` when set) and scrolls there. Never kept in the
    /// conversation, and a window that connects soon after hears it once it is caught up.
    Reveal {
        at: Spot,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        topic: Option<String>,
    },
    /// The owner's named topics with their latest line preview and unread state, sent on connect
    /// and whenever the list or any unread mark changes. `arranges` says that this PC takes
    /// [`FromWindow::ArrangeTopics`], and `instructs` that it takes
    /// [`FromWindow::InstructTopic`], which one with an older dotori does not. `default_instructions`
    /// are the ones for the default conversation alone. Never kept in the
    /// conversation.
    Topics {
        list: Vec<TopicInfo>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        default_unread: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        arranges: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        instructs: bool,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        default_instructions: String,
    },
    /// Everything that follows until [`ToWindow::Live`] (and live lines after it) belongs to
    /// `topic` (`None` for the default conversation). Replaces the window's shown conversation.
    Topic {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        topic: Option<String>,
    },
    /// A line from the browser's screen, as the screen door writes it to a window on this PC.
    /// Sent only to the window that watches the screen through its line, and never kept in the
    /// conversation.
    Screen { line: String },
    /// The browser's screen went away, as when another PC took the browser. The window that
    /// watches it hears it again once it is back.
    ScreenDown,
    /// A notification to show, worded as this PC's own, for a window on another device that
    /// stays connected while the owner is away from the conversation. It replaces the one with
    /// the same tag. Never kept in the conversation.
    Notice { preview: Preview },
    /// The notification `tag` is no longer news, as when its card was answered.
    NoticeGone { tag: String },
    /// The owner sees the conversation again, so every notification is taken back.
    NoticesGone,
    /// What the drawer lists now, worded for a window that cannot read this PC's files. Sent
    /// only to the window that asked, and never kept in the conversation.
    Glanced { glance: Glance },
    /// What the search for `query` before `before` found, for the window on another device that
    /// asked.
    Found {
        query: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<String>,
        found: Finds,
    },
    /// The conversation `toward` a side of the record `id`, for the window on another device
    /// that asked.
    PastShown {
        id: String,
        toward: Toward,
        run: PastRun,
    },
    /// The routines page, worded by this PC, for the window on another device that asked or
    /// changed a routine.
    RoutinesListed { list: RoutineList },
    /// The skills page, worded by this PC, for the window on another device that asked or
    /// removed a skill.
    SkillsListed { list: SkillList },
    /// The icons of the sites a page names, for the window on another device that asked for the
    /// page: before the page with what this PC keeps, and once more when it has asked the sites
    /// it had nothing kept for.
    SiteIcons { icons: Vec<SiteIcon> },
    /// The skill `name` the window on another device opened or changed, or `None` once it is
    /// gone. After a change, `changed` says whether it was kept, and `refused` why it was not.
    SkillShown {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        skill: Option<SkillPage>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        changed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        refused: Option<String>,
    },
    /// The memory page, worded by this PC, for the window on another device that asked.
    MemoryListed { list: MemoryList },
    /// The fact `id` the window on another device opened, or `None` once it is gone.
    FactShown {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fact: Option<FactPage>,
    },
    /// The usage page, worded by this PC, for the window on another device that asked.
    UsageShown { usage: Box<UsageReport> },
    /// A settings part, worded by this PC, for the window on another device that asked.
    SettingsShown { page: SettingsPage },
    /// The vault page, worded by this PC, for the window on another device that asked or changed
    /// an entry.
    VaultListed { list: VaultList },
    /// The connectors page, worded by this PC, for the window on another device that asked or
    /// changed a connector.
    ConnectorsListed { list: ConnectorList },
    /// This PC failed to answer the oldest ask of `page` still without an answer, so the window
    /// on another device that asked stops waiting for it. Whether a change it asked for took is
    /// not known. A window that does not know this line passes it over.
    Unanswered {
        #[serde(flatten)]
        page: AskedPage,
    },
    /// The assistant as this PC names and draws it, sent as a window joins and again when the
    /// owner changes it.
    Persona { persona: Persona },
    /// dotori is quitting, so the window closes now instead of waiting to reconnect. The last
    /// line a window hears, never kept in the conversation.
    Quitting,
}

/// A page whose asks are answered in the order they came, one answer each, so a window on another
/// device knows which of its asks an answer is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "page", rename_all = "snake_case")]
pub enum AskedPage {
    Settings { part: SettingsPart },
    Vault,
    Connectors,
}

/// The vault page worded by this PC: its caption, each named secret and linked site account, what
/// it says when nothing is kept or nothing matches a search, and why the last change did not take.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultList {
    pub about: String,
    #[serde(default)]
    pub items: Vec<VaultItem>,
    pub empty: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub no_match: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<VaultNote>,
}

/// Why the last change to the vault did not take: the row it was for, the field that was refused,
/// and the worded reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultNote {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<VaultField>,
    pub text: String,
}

/// Which field of a vault edit was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultField {
    Hosts,
    Value,
    Label,
    Id,
}

/// One entry in the vault: either a named token or a linked site account. Never holds a secret
/// value or password. A token's `username` is the id of the account it signs in to, and
/// `takes_id` says that this PC takes one with [`FromWindow::ChangeSecret`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VaultItem {
    Secret {
        id: String,
        name: String,
        hosts: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        username: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        takes_id: bool,
        label: String,
        detail: String,
    },
    Site {
        id: String,
        site: String,
        host: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        username: Option<String>,
        account: String,
        detail: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        trusted: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        can_trust: bool,
    },
}

/// How loudly a connector status reads: worth a look or failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectorTone {
    Warn,
    Danger,
}

/// What a connector says under its row when it needs sign-in, approval, or failed to connect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectorStatus {
    pub tone: ConnectorTone,
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub needs_login: bool,
}

/// Which field of a connector add or edit form was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectorField {
    Name,
    Where,
    Token,
    Client,
}

/// Why the last change to connectors did not take: the row it was for, the field that was refused,
/// and the worded reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectorNote {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<ConnectorField>,
    pub text: String,
}

/// One ready-made connector the owner has not added yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectorPreset {
    pub id: String,
    pub title: String,
    pub about: String,
    pub address: String,
    pub ask: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pc_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_page: Option<String>,
}

/// One entry on the connectors page: an MCP server, a script connector, or a broken script file.
/// Never holds a token or client secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectorItem {
    Mcp {
        id: String,
        name: String,
        location: String,
        #[serde(default)]
        by_program: bool,
        #[serde(default)]
        address: String,
        #[serde(default)]
        program: String,
        #[serde(default)]
        args: String,
        #[serde(default)]
        multi_part: bool,
        #[serde(default)]
        has_token: bool,
        #[serde(default)]
        asks_token: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token_page: Option<String>,
        #[serde(default)]
        client_id: String,
        #[serde(default)]
        has_client_secret: bool,
        #[serde(default)]
        has_login: bool,
        ask: String,
        ask_label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<ConnectorStatus>,
    },
    Script {
        id: String,
        name: String,
        #[serde(default)]
        description: String,
        hosts: String,
        ask: String,
        ask_label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<ConnectorStatus>,
    },
    Broken {
        id: String,
        name: String,
        status: String,
    },
}

/// The sign-in to a connector: how far it got, or why it ended without letting dotori in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectorLogin {
    /// The row it is for, or the form of a new connector.
    pub item: String,
    /// Whether it holds back what the owner sent from a form until it is done.
    #[serde(default)]
    pub from_form: bool,
    #[serde(default)]
    pub going: bool,
    pub said: String,
    /// Whether `said` tells of a failure.
    #[serde(default)]
    pub alarm: bool,
    /// The page to sign in at, once the server named it, and the short form a window shows.
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub shown: String,
    /// Whether it needs a client the owner registered.
    #[serde(default)]
    pub asks_client: bool,
}

/// The connectors page worded by this PC: every kept connector, the ready-made presets not yet
/// taken, the approval choices for MCP and script connectors, empty and no-match copy, and why the
/// last change did not take.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectorList {
    #[serde(default)]
    pub items: Vec<ConnectorItem>,
    #[serde(default)]
    pub presets: Vec<ConnectorPreset>,
    #[serde(default)]
    pub mcp_asks: Vec<SettingsOption>,
    #[serde(default)]
    pub script_asks: Vec<SettingsOption>,
    pub empty: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub no_match: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<ConnectorNote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<Box<ConnectorLogin>>,
    /// Whether the page goes out because the sign-in got further, not as an answer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub late: bool,
}

/// One named topic in the owner's topic switcher, with an optional one-line preview and unread
/// indicator.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicInfo {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_at: Option<i64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unread: bool,
    /// What the owner told the assistant to keep in this topic, or empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instructions: String,
}

#[cfg(test)]
#[path = "window.test.rs"]
mod tests;
