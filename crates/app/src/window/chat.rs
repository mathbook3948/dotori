use std::collections::HashMap;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use dotori_connectors::channel::DECISION;
use dotori_link::form;
use dotori_link::quote::QuoteForm;
use dotori_link::room::RoomName;
use dotori_link::window::FromWindow;
use dotori_link::window::ToWindow;
use gpui::AnimationExt;
use gpui::AnyElement;
use gpui::AnyView;
use gpui::App;
use gpui::ClickEvent;
use gpui::ClipboardItem;
use gpui::Context;
use gpui::Div;
use gpui::ElementId;
use gpui::Entity;
use gpui::ExternalPaths;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::Hsla;
use gpui::KeyBinding;
use gpui::ListState;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::MouseMoveEvent;
use gpui::MouseUpEvent;
use gpui::Pixels;
use gpui::Point;
use gpui::RenderImage;
use gpui::ScrollWheelEvent;
use gpui::SharedString;
use gpui::Stateful;
use gpui::StyleRefinement;
use gpui::Subscription;
use gpui::Task;
use gpui::WeakEntity;
use gpui::Window;
use gpui::WindowHandle;
use gpui::div;
use gpui::linear_color_stop;
use gpui::linear_gradient;
use gpui::list;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;
use jiff::tz::TimeZone;
use tokio::sync::mpsc;

use crate::asked;
use crate::home::Home;
use crate::link;
use crate::link::Link;
use crate::link::Update;
use crate::screen_link::ScreenLink;
use crate::settings::Settings;
use crate::window::Title;
use crate::window::attach;
use crate::window::browser::BrowserWindow;
use crate::window::chrome::Frame;
use crate::window::chrome::TOP_HEIGHT;
use crate::window::feed::Feed;
use crate::window::focus::FocusExt;
use crate::window::focus::TabStopExt;
use crate::window::head::Head;
use crate::window::identity;
use crate::window::input::Copy;
use crate::window::input::PastedPicture;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::kept::Kept;
use crate::window::kept::KeptView;
use crate::window::kept::OpenSettings;
use crate::window::line::line;
use crate::window::motion::Fold;
use crate::window::motion::MESSAGE_ENTER;
use crate::window::motion::RISE;
use crate::window::parts::Copied;
use crate::window::parts::SETTINGS_ICON;
use crate::window::parts::icon_button;
use crate::window::parts::lock;
use crate::window::parts::prose;
use crate::window::parts::thinking;
use crate::window::parts::typeface;
use crate::window::screen::ScreenView;
use crate::window::select::Selection;
use crate::window::settings::BackToChat;
use crate::window::settings::Part;
use crate::window::settings::SettingsView;
use crate::window::side;
use crate::window::side::Held;
use crate::window::side::Keeper;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::COLUMN;
use crate::window::tokens::FORM;
use crate::window::tokens::GROUP_RADIUS;
use crate::window::tokens::PICTURE;
use crate::window::tokens::RING;
use crate::window::wheel::Track;
use crate::window::wheel::Wheel;
use crate::window::wheel::Wheels;
use crate::window::when::Mark;
use crate::window::when::marks;
use crate::window::when::today;
use crate::words::words;
use form_card::FormCard;
use jiff::civil::Date;
use page_card::CardKey;
use tool_lines::Tone;
use tool_lines::decision_shown;
use tool_lines::shell_shown;

const BOTTOM_SLACK: f32 = 8.;
const TURN_SPACE: f32 = 36.;
const CHAT_KEYS: &str = "Chat";
const ROW_ICON: f32 = 14.;
const META_BUTTON: f32 = 20.;
const META_GAP: f32 = 6.;
const META_TOP: f32 = TURN_SPACE - META_BUTTON - META_GAP;
const SEND_SIDE: f32 = 34.;
pub(super) const EDGE: f32 = 20.;
const BOTTOM_GAP: f32 = 4.;
const WORKING_ROW: f32 = 40.;
const HEAD_TOP: f32 = 8.;
const NAME_LINE: f32 = 18.;
const NAME_OVER: f32 = 4.;
const NAME_PAD: (f32, f32) = (4., 8.);
const HEAD: f32 = HEAD_TOP + PICTURE - NAME_OVER + NAME_LINE + 2. * NAME_PAD.0;
const GLANCE_EVERY: Duration = Duration::from_secs(5);

/// The keys of the chat window: copying what the owner selected in the conversation.
pub(crate) fn bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("secondary-c", Copy, Some(CHAT_KEYS))]
}

/// The chat window: the conversation with dotori and the traffic of every other channel.
pub(crate) struct ChatView {
    keeper: Option<Keeper>,
    held: Held,
    glancing: Option<Task<()>>,
    drawer: Option<Fold>,
    drawer_focus: FocusHandle,
    lines: Vec<ToWindow>,
    screen: Entity<ScreenView>,
    link: LinkState,
    browser_at: Option<(String, bool)>,
    rooms: HashMap<(String, String), Option<RoomName>>,
    input: Entity<TextInput>,
    say: mpsc::UnboundedSender<FromWindow>,
    scroll: Feed,
    wheel: Wheel<ListState>,
    wheels: Wheels,
    zone: TimeZone,
    marks: Vec<Mark>,
    marked: Option<(usize, Date)>,
    copied: Option<usize>,
    form_copied: Copied,
    hovered: Option<usize>,
    leaving: HashMap<usize, Instant>,
    turned: Option<usize>,
    decided: HashMap<u64, Option<bool>>,
    ran: HashMap<u64, String>,
    forms: HashMap<u64, FormCard>,
    came: HashSet<u64>,
    selection: Selection,
    clicked: HashSet<u64>,
    whole: HashSet<u64>,
    unfolded: HashMap<u64, Instant>,
    failure_open: Option<(usize, Instant)>,
    live: bool,
    entered: HashMap<usize, Instant>,
    follow: Follow,
    busy: bool,
    working_shown: bool,
    rows: Entity<Rows>,
    working: Entity<WorkingView>,
    head: Entity<Head>,
    loading: Entity<Head>,
    browser: Option<WindowHandle<BrowserWindow>>,
    card: CardKey,
    card_picture: Option<usize>,
    preview_at: Option<Instant>,
    preview_pending: bool,
    preview: Option<Arc<RenderImage>>,
    focus_card: bool,
    focus_composer: bool,
    focus_drawer: bool,
    drawer_behind: bool,
    keys: FocusHandle,
    _uncopy: Option<Task<()>>,
    title: Title,
    _pump: Task<()>,
    _pasted: Subscription,
    drafts: Vec<PathBuf>,
    sent_files: HashMap<PathBuf, bool>,
    looked_at: usize,
    thumbs: HashMap<PathBuf, attach::Thumb>,
    spots: HashMap<u64, attach::Thumb>,
    spots_looked: usize,
    home: Option<Home>,
    pub(super) settings: Option<Entity<SettingsView>>,
    kept: Option<Entity<KeptView>>,
    showing: Showing,
    menu: Option<(usize, Point<Pixels>)>,
    menu_focus: FocusHandle,
    replying: Option<QuoteForm>,
    jump: Option<Jump>,
    watched_sent: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Follow {
    Off,
    Going { began: Instant, done: f32 },
    Kept,
}

#[derive(Clone, Copy, Debug)]
struct Jump {
    began: Instant,
    distance: Pixels,
    gone: Pixels,
}

/// What the chat window shows: the conversation, a page it turned to, or a card over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Showing {
    Chat,
    /// A page in the conversation's place. Leaving it finds the drawer as it was.
    Settings,
    /// A modal card over the conversation, such as the memory, the routines or the skills.
    /// Closing it leaves to the bare conversation, never to the drawer it came from.
    Kept,
}

impl Showing {
    /// Whether leaving this goes back to a drawer that was open when it opened.
    pub(crate) fn returns_to_drawer(self) -> bool {
        match self {
            Self::Settings => true,
            Self::Chat | Self::Kept => false,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum LinkState {
    /// The link has not said anything yet. It answers within moments, so the window shows only
    /// its strip rather than a splash that would flash before a running dotori connects.
    Opening,
    Starting,
    CouldNotStart,
    Connected,
    Down(String),
}

impl LinkState {
    fn after_down(reason: String) -> Self {
        match reason.as_str() {
            link::COULD_NOT_START => Self::CouldNotStart,
            link::STARTING => Self::Starting,
            _ => Self::Down(reason),
        }
    }

    fn splash(&self) -> bool {
        matches!(self, Self::Opening | Self::Starting | Self::CouldNotStart)
    }
}

impl ChatView {
    /// The window with the conversation, and the settings opening in it. With `settings_first`
    /// it opens on the settings.
    pub(crate) fn new(
        link: Link,
        screen: ScreenLink,
        home: Option<Home>,
        settings_first: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::talking(link, screen, cx);
        cx.observe_window_activation(window, |_, _, cx| cx.notify())
            .detach();
        view.keeper = home.as_ref().map(|home| Keeper::of(home, cx));
        view.home = home;
        if settings_first {
            view.open_settings(None, window, cx);
        }
        #[cfg(debug_assertions)]
        if std::env::var_os("DOTORI_OPEN_MEMORY").is_some() {
            view.open_kept(Kept::Memory, window, cx);
        }
        #[cfg(debug_assertions)]
        if std::env::var_os("DOTORI_OPEN_ROUTINES").is_some() {
            view.open_kept(Kept::Routines, window, cx);
        }
        #[cfg(debug_assertions)]
        if std::env::var_os("DOTORI_OPEN_SKILLS").is_some() {
            view.open_kept(Kept::Skills, window, cx);
        }
        view
    }

    fn show_side(&mut self, shown: bool, cx: &mut Context<Self>) {
        if shown == self.glancing.is_some() {
            return;
        }
        let keeper = self.keeper.clone().filter(|_| shown);
        self.glancing = keeper.map(|keeper| {
            cx.spawn(async move |view, cx| {
                loop {
                    let keeper = keeper.clone();
                    let read = cx.background_spawn(async move { keeper.read() }).await;
                    let kept = view.update(cx, |view, cx| {
                        if view.held != read {
                            view.held = read;
                            cx.notify();
                        }
                    });
                    if kept.is_err() {
                        return;
                    }
                    cx.background_executor().timer(GLANCE_EVERY).await;
                }
            })
        });
    }

    /// Shows the settings in this window, at `part` when one is named.
    pub(crate) fn open_settings(
        &mut self,
        part: Option<Part>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.showing != Showing::Settings {
            self.settings = None;
        }
        if self.settings.is_none() {
            let Some(home) = self.home.clone() else {
                return;
            };
            let settings = match Settings::load(&home.settings()) {
                Ok(settings) => settings,
                Err(error) => {
                    eprintln!("dotori: the settings cannot be read: {error}");
                    return;
                }
            };
            let view = cx.new(|cx| SettingsView::new(home, settings, window, cx));
            cx.subscribe(&view, |chat, _, _: &BackToChat, cx| chat.back_to_chat(cx))
                .detach();
            self.settings = Some(view);
        }
        if let (Some(settings), Some(part)) = (&self.settings, part) {
            settings.update(cx, |settings, cx| settings.go_to(part, cx));
        }
        self.turn_to(Showing::Settings, cx);
    }

    /// Shows the memory, the routines or the skills in this window.
    pub(crate) fn open_kept(&mut self, page: Kept, window: &mut Window, cx: &mut Context<Self>) {
        match &self.kept {
            Some(kept) => kept.update(cx, |kept, cx| kept.open(page, cx)),
            None => {
                let Some(home) = self.home.clone() else {
                    return;
                };
                let say = self.say.clone();
                let view = cx.new(|cx| KeptView::new(home, say, page, cx));
                cx.subscribe(&view, |chat, _, _: &BackToChat, cx| chat.back_to_chat(cx))
                    .detach();
                cx.subscribe_in(
                    &view,
                    window,
                    |chat, _, event: &OpenSettings, window, cx| {
                        chat.open_settings(Some(event.0), window, cx)
                    },
                )
                .detach();
                self.kept = Some(view);
            }
        }
        self.turn_to(Showing::Kept, cx);
    }

    fn page(&self) -> Option<Div> {
        let settings = self
            .settings
            .clone()
            .filter(|_| self.showing == Showing::Settings)?;
        Some(div().flex_1().min_h_0().child(settings))
    }

    fn kept_card(&self) -> Option<Div> {
        let kept = self
            .kept
            .clone()
            .filter(|_| self.showing == Showing::Kept)?;
        Some(div().absolute().inset_0().child(kept))
    }

    fn back_to_chat(&mut self, cx: &mut Context<Self>) {
        self.turn_to(Showing::Chat, cx);
        if std::mem::take(&mut self.drawer_behind) {
            self.drawer = Some(Fold::open(Instant::now()));
            self.focus_drawer = true;
        } else {
            self.focus_composer = true;
        }
    }

    fn turn_to(&mut self, showing: Showing, cx: &mut Context<Self>) {
        if self.showing == Showing::Settings && showing != Showing::Settings {
            self.keep_settings(cx);
        }
        if self.showing == Showing::Chat && showing != Showing::Chat {
            self.drawer_behind =
                showing.returns_to_drawer() && self.drawer.is_some_and(|drawer| drawer.opens());
        }
        self.showing = showing;
        if showing != Showing::Chat {
            self.drawer = None;
        }
        if let Some(kept) = &self.kept {
            kept.update(cx, |kept, cx| {
                kept.set_visible(showing == Showing::Kept, cx)
            });
        }
        cx.notify();
    }

    fn keep_settings(&self, cx: &mut App) {
        if let Some(settings) = &self.settings {
            settings.update(cx, |settings, cx| settings.save_all(cx));
        }
    }

    fn shows_buttons(&self) -> bool {
        !matches!(self.link, LinkState::Opening | LinkState::Starting)
            || self.showing != Showing::Chat
    }

    fn settings_button(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        div().when(self.showing == Showing::Chat, |strip| {
            strip.child(
                icon_button("settings", SETTINGS_ICON, words().common.settings, theme)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .in_tab_order(theme)
                    .on_click(
                        cx.listener(|view, _, window, cx| view.open_settings(None, window, cx)),
                    ),
            )
        })
    }

    /// Opens the drawer from where it is now.
    pub(crate) fn open_drawer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        match &mut self.drawer {
            Some(drawer) => drawer.turn(true, now),
            None => self.drawer = Some(Fold::opening(now)),
        }
        window.focus(&self.drawer_focus);
        cx.notify();
    }

    /// Closes the drawer from where it is now and gives the composer its focus back.
    pub(crate) fn shut_drawer(&mut self, cx: &mut Context<Self>) {
        if let Some(drawer) = &mut self.drawer {
            drawer.turn(false, Instant::now());
            self.focus_composer = true;
            cx.notify();
        }
    }

    fn drawer_shown(&mut self, window: &mut Window, now: Instant) -> Option<f32> {
        let drawer = self.drawer?;
        if drawer.shut(now) {
            self.drawer = None;
            return None;
        }
        if drawer.moving(now) {
            drawer.seen(now);
            window.request_animation_frame();
        }
        Some(drawer.shown_at(now))
    }

    fn talking(link: Link, screen: ScreenLink, cx: &mut Context<Self>) -> Self {
        let Link { mut updates, say } = link;
        let screen = cx.new(|cx| ScreenView::new(screen, cx));
        let scroll = Feed::new();
        let wheel = Wheel::over(scroll.list());
        cx.observe(&screen, |view, _, cx| view.screen_changed(cx))
            .detach();
        let input = cx.new(|cx| TextInput::multiline(words().chat.welcome, cx).taking_pictures());
        let pasted = cx.subscribe(&input, |view, _, pasted: &PastedPicture, cx| {
            view.keep_pasted(pasted.0.clone(), cx)
        });
        let closed = cx.entity().downgrade();
        cx.on_window_closed(move |cx| {
            let closed = closed.clone();
            cx.spawn(async move |cx| {
                let _ = closed.update(cx, |view, cx| view.screen_changed(cx));
            })
            .detach();
        })
        .detach();
        let chat = cx.entity();
        let rows = cx.new(|cx| {
            cx.observe(&chat, |_, _, cx| cx.notify()).detach();
            Rows {
                chat: chat.downgrade(),
            }
        });
        let working = cx.new(|_| WorkingView);
        let head = cx.new(|_| Head::new(PICTURE, |theme| theme.canvas));
        let loading = cx.new(|_| Head::new(PICTURE, |theme| theme.canvas));
        cx.on_app_quit(|chat, cx| {
            chat.keep_settings(cx);
            async {}
        })
        .detach();
        cx.on_release(|chat, cx| chat.keep_settings(cx)).detach();
        let pump = cx.spawn(async move |view, cx| {
            while let Some(update) = updates.recv().await {
                if update == Update::Gone {
                    let _ = cx.update(|cx| cx.quit());
                    return;
                }
                let applied = view.update(cx, |view, cx| {
                    view.apply(update, cx);
                    cx.notify();
                });
                if applied.is_err() {
                    return;
                }
            }
        });
        Self {
            keeper: None,
            held: Held::default(),
            glancing: None,
            drawer: None,
            drawer_focus: cx.focus_handle(),
            lines: Vec::new(),
            screen,
            link: LinkState::Opening,
            browser_at: None,
            rooms: HashMap::new(),
            input,
            say,
            scroll,
            wheel,
            wheels: Wheels::default(),
            marks: Vec::new(),
            marked: None,
            zone: TimeZone::system(),
            copied: None,
            form_copied: Copied::default(),
            hovered: None,
            leaving: HashMap::new(),
            turned: None,
            decided: HashMap::new(),
            ran: HashMap::new(),
            forms: HashMap::new(),
            came: HashSet::new(),
            selection: Selection::default(),
            clicked: HashSet::new(),
            whole: HashSet::new(),
            unfolded: HashMap::new(),
            failure_open: None,
            live: false,
            entered: HashMap::new(),
            follow: Follow::Kept,
            busy: false,
            working_shown: false,
            rows,
            working,
            head,
            loading,
            browser: None,
            card: CardKey::default(),
            card_picture: None,
            preview_at: None,
            preview_pending: false,
            preview: None,
            focus_card: false,
            focus_composer: false,
            focus_drawer: false,
            drawer_behind: false,
            keys: cx.focus_handle(),
            _uncopy: None,
            title: Title::new(identity::name),
            _pump: pump,
            _pasted: pasted,
            drafts: Vec::new(),
            sent_files: HashMap::new(),
            looked_at: 0,
            thumbs: HashMap::new(),
            spots: HashMap::new(),
            spots_looked: 0,
            home: None,
            settings: None,
            kept: None,
            showing: Showing::Chat,
            menu: None,
            menu_focus: cx.focus_handle(),
            replying: None,
            jump: None,
            watched_sent: None,
        }
    }

    pub(super) fn apply(&mut self, update: Update, cx: &mut Context<Self>) {
        let event = match update {
            Update::Connected => {
                self.lines.clear();
                self.selection.forget();
                self.scroll.forget();
                self.marked = None;
                self.looked_at = 0;
                self.sent_files.clear();
                self.forms.clear();
                self.came.clear();
                self.copied = None;
                self.hovered = None;
                self.leaving.clear();
                self.turned = None;
                self.decided.clear();
                self.clicked.clear();
                self.whole.clear();
                self.unfolded.clear();
                self.failure_open = None;
                self.browser_at = None;
                self.rooms.clear();
                self.live = false;
                self.entered.clear();
                self.follow = Follow::Kept;
                self.menu = None;
                self.jump = None;
                self.busy = false;
                self.watched_sent = None;
                self.link = LinkState::Connected;
                return;
            }
            Update::Down(reason) => {
                self.link = LinkState::after_down(reason);
                self.busy = false;
                return;
            }
            Update::Gone => return,
            Update::Event(event) => event,
        };
        match event {
            ToWindow::Decided { id, ok } => {
                self.decided.insert(id, Some(ok));
            }
            ToWindow::Lapsed { id } => {
                self.decided.insert(id, None);
            }
            ToWindow::Ran { id, text } => {
                self.ran.insert(id, text);
            }
            ToWindow::FormClosed { id, closed } => {
                if let Some(card) = self.forms.get_mut(&id) {
                    card.close(closed);
                }
            }
            ToWindow::Form { id, ref form, .. } => {
                self.forms.insert(id, FormCard::new(form.clone(), cx));
                self.show(event);
            }
            ToWindow::BrowserAt { pc, here } => self.browser_at = Some((pc, here)),
            ToWindow::Named {
                channel,
                place,
                room,
            } => {
                self.rooms.insert((channel, place), room);
            }
            ToWindow::Live => self.live = true,
            ToWindow::Reveal { at } => self.reveal(at, cx),
            ToWindow::Working { busy } => self.busy = busy,
            event => self.show(event),
        }
    }

    fn show(&mut self, event: ToWindow) {
        let Some(event) = crate::greeting::shown(event) else {
            return;
        };
        if let ToWindow::Traffic { channel, text, .. } = &event
            && channel == DECISION
            && self.ran.values().any(|ran| ran.trim() == text.trim())
        {
            return;
        }
        if let ToWindow::Traffic { channel, text, .. } = &event
            && channel == DECISION
            && let Some((came, _)) = form::Came::read(text)
        {
            self.came.insert(came.id);
        }
        if !self.live {
            self.lines.push(event);
            return;
        }
        let now = Instant::now();
        let owner = matches!(event, ToWindow::Owner { .. });
        if !owner {
            self.entered.insert(self.lines.len(), now);
        }
        if owner || self.follow != Follow::Off || self.at_bottom() {
            self.go_down();
        }
        self.lines.push(event);
    }

    fn failure_card(&self) -> Option<usize> {
        let last = self.lines.len().checked_sub(1)?;
        matches!(self.lines[last], ToWindow::ModelFailed { .. }).then_some(last)
    }

    fn waits_on_the_owner(&self) -> bool {
        self.forms.values().any(FormCard::waits)
            || self.lines.iter().any(|line| match line {
                ToWindow::Ask { id, .. } => {
                    !self.decided.contains_key(id) && !self.clicked.contains(id)
                }
                _ => false,
            })
    }

    fn copy_selection(&mut self, _: &Copy, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).has_selection() && self.input.focus_handle(cx).is_focused(window) {
            return;
        }
        if let Some(text) = self.selection.copied(|n| match self.lines.get(n)? {
            ToWindow::Owner { text, .. }
            | ToWindow::Reply { text, .. }
            | ToWindow::Traffic { text, .. } => Some(text.clone()),
            _ => None,
        }) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            cx.stop_propagation();
        }
    }

    fn pane(&mut self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        self.selection.begin(theme.selection.into());
        let pane = div()
            .id("conversation")
            .relative()
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, _, cx| {
                    view.selection.press(event.position, event.click_count);
                    cx.notify();
                }),
            )
            .on_scroll_wheel(cx.listener(|view, event: &ScrollWheelEvent, window, cx| {
                let moved = event.delta.pixel_delta(window.line_height()).y;
                if moved > px(0.) {
                    view.follow = Follow::Off;
                }
                if moved != px(0.) {
                    view.jump = None;
                }
                if view.menu.take().is_some() {
                    cx.notify();
                }
                if view.shows_working() {
                    cx.notify();
                }
            }));
        let today = today(&self.zone);
        if self.marked != Some((self.lines.len(), today)) {
            self.marks = marks(&self.lines, &self.zone, today);
            self.marked = Some((self.lines.len(), today));
        }
        self.scroll.hold(self.lines.len(), self.card.kind.is_some());
        let chat = cx.entity().downgrade();
        pane.child(self.wheel.watch())
            .child(
                list(self.scroll.list(), move |n, window, cx| {
                    chat.update(cx, |chat, cx| chat.item(n, window, cx))
                        .unwrap_or_else(|_| div().into_any_element())
                })
                .size_full(),
            )
            .children(self.shows_to_latest().then(|| self.to_latest(theme, cx)))
            .into_any_element()
    }

    fn status(&self) -> Option<String> {
        let LinkState::Down(reason) = &self.link else {
            return None;
        };
        let chat = &words().chat;
        Some(if reason == link::OTHER_BUILD {
            (chat.other_build)()
        } else if reason.contains("closed the connection") {
            (chat.closed)()
        } else if reason.contains("not reachable") {
            (chat.unreachable)()
        } else {
            (chat.not_connected)()
        })
    }

    fn splash(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.link == LinkState::Opening {
            return div().flex_1().into_any_element();
        }
        let failed = self.link == LinkState::CouldNotStart;
        self.loading
            .update(cx, |head, _| head.work(!failed, Instant::now()));
        div()
            .id("splash")
            .debug_selector(|| String::from("splash"))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .px(px(EDGE))
            .pb(px(PICTURE))
            .child(self.loading.clone())
            .when(failed, |splash| {
                splash.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .child(words().chat.could_not_start)
                        .child(words().chat.open_again),
                )
            })
            .into_any_element()
    }
}

impl Focusable for ChatView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for ChatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.title.keep(window);
        self.report_watch(window);
        if self.focus_composer && self.showing == Showing::Chat {
            self.focus_composer = false;
            window.focus(&self.input.focus_handle(cx));
        }
        if self.focus_drawer && self.showing == Showing::Chat {
            self.focus_drawer = false;
            window.focus(&self.drawer_focus);
        }
        let theme = Theme::of(window);
        self.look_at_sent(cx);
        self.load_thumbs(cx);
        self.load_spots(cx);
        self.entered
            .retain(|_, at| MESSAGE_ENTER.moving(at.elapsed()));
        let following = self.step_follow();
        let jumping = self.step_jump();
        let unfolding = self
            .unfolded
            .values()
            .chain(self.failure_open.as_ref().map(|(_, at)| at))
            .any(|at| MESSAGE_ENTER.moving(at.elapsed()));
        if following || jumping || unfolding || !self.entered.is_empty() {
            window.request_animation_frame();
        }
        let frame = Frame::of(window);
        if self.link.splash() {
            self.drawer = None;
        }
        self.show_side(
            !self.link.splash()
                && self.showing == Showing::Chat
                && self.drawer.is_some_and(|drawer| drawer.opens()),
            cx,
        );
        if self.link.splash() {
            let strip = if self.shows_buttons() {
                frame.strip(&theme, self.settings_button(&theme, cx), div())
            } else {
                frame.bare().strip(&theme, div(), div())
            };
            let root = div()
                .flex()
                .flex_col()
                .size_full()
                .font(typeface())
                .bg(theme.canvas)
                .text_color(theme.text)
                .child(div().flex_none().h(px(TOP_HEIGHT)))
                .when(self.showing == Showing::Settings, |root| {
                    root.children(self.page())
                })
                .when(self.showing != Showing::Settings, |root| {
                    root.child(self.splash(cx))
                })
                .children(self.kept_card())
                .child(div().absolute().top_0().left_0().right_0().child(strip));
            return frame.resizable(root).into_any_element();
        }
        let working = self.shows_working();
        if working && !self.working_shown {
            if self.follow == Follow::Off && self.at_bottom() {
                self.follow = Follow::Kept;
                self.scroll.scroll_to_bottom();
            }
            window.request_animation_frame();
        }
        self.working_shown = working;
        self.head
            .update(cx, |head, _| head.work(working, Instant::now()));
        let working_at = if working {
            if !self.scroll.laid_out() {
                window.request_animation_frame();
            }
            self.working_top()
        } else {
            None
        };
        let column = COLUMN;
        let conversation = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .on_action(cx.listener(Self::submit))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .h_full()
                            .w_full()
                            .max_w(px(column))
                            .relative()
                            .child(
                                AnyView::from(self.rows.clone())
                                    .cached(StyleRefinement::default().size_full()),
                            )
                            .children(working_at.map(|top| {
                                div()
                                    .absolute()
                                    .left(px(EDGE))
                                    .top(top)
                                    .child(self.working.clone())
                            })),
                    )
                    .child(self.wheel.bar(Track::Own)),
            )
            .child(
                div().flex().justify_center().child(
                    div()
                        .w_full()
                        .max_w(px(column))
                        .child(self.composer(&theme, window, cx)),
                ),
            );
        let settings = self.page();
        let strip = if self.showing != Showing::Chat {
            frame.strip(&theme, div(), div())
        } else {
            frame
                .leading()
                .strip(&theme, side::menu_button(&theme, cx), div())
        };
        let drawer = self.drawer_shown(window, Instant::now());
        let canvas = Hsla::from(theme.canvas);
        let (strip, body) = match settings {
            Some(settings) => (Some(strip), settings),
            None => (
                None,
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .flex()
                    .child(conversation)
                    .child(cover(canvas))
                    .child(head(self.head.clone(), &theme))
                    .children(self.kept_card())
                    .child(div().absolute().top_0().left_0().right_0().child(strip))
                    .children(drawer.map(|shown| {
                        side::drawer(
                            &self.held,
                            &self.wheels,
                            &theme,
                            frame,
                            shown,
                            &self.drawer_focus,
                            cx,
                        )
                    }))
                    .child(drop_frame(
                        &theme,
                        cx.listener(|view, dropped: &ExternalPaths, _, cx| {
                            view.attach(dropped.paths().to_vec(), cx)
                        }),
                    )),
            ),
        };
        let root = div()
            .flex()
            .flex_col()
            .size_full()
            .font(typeface())
            .bg(theme.canvas)
            .text_color(theme.text)
            .text_sm()
            .line_height(px(21.))
            .key_context(CHAT_KEYS)
            .track_focus(&self.keys)
            .keyboard_root()
            .on_action(cx.listener(Self::submit))
            .capture_action(cx.listener(Self::copy_selection))
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                if !view.selection.dragging() {
                    return;
                }
                if event.pressed_button != Some(MouseButton::Left) {
                    view.selection.release();
                } else if view.selection.drag(event.position) {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _: &MouseUpEvent, _, _| view.selection.release()),
            )
            .children(strip)
            .child(body)
            .children(self.line_menu(&theme, cx));
        frame.resizable(root).into_any_element()
    }
}

fn drop_frame(
    theme: &Theme,
    dropped: impl Fn(&ExternalPaths, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let ring = theme.primary;
    div()
        .id("drop-frame")
        .absolute()
        .top_2()
        .left_2()
        .right_2()
        .bottom_2()
        .rounded(px(GROUP_RADIUS))
        .border(px(RING))
        .border_color(gpui::transparent_black())
        .on_drop(dropped)
        .drag_over::<ExternalPaths>(move |frame, _, _, _| frame.border_color(ring))
}

fn entering(row: Div, progress: f32) -> Div {
    row.relative()
        .top(px(RISE * (1.0 - progress)))
        .opacity(progress)
}

struct Rows {
    chat: WeakEntity<ChatView>,
}

impl Render for Rows {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        self.chat
            .update(cx, |chat, cx| chat.pane(&theme, cx))
            .unwrap_or_else(|_| div().into_any_element())
    }
}

struct WorkingView;

impl Render for WorkingView {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        div()
            .flex()
            .items_center()
            .h(px(WORKING_ROW))
            .child(
                div()
                    .px_4()
                    .py_2()
                    .rounded_2xl()
                    .raised(&theme)
                    .child(thinking(theme.muted, "working-dots")),
            )
            .with_animation("working", MESSAGE_ENTER.animation(), entering)
    }
}

fn cover(canvas: Hsla) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .flex()
        .flex_col()
        .child(
            div()
                .debug_selector(|| String::from("cover"))
                .h(px(HEAD))
                .bg(canvas),
        )
        .child(div().h(px(TURN_SPACE)).bg(linear_gradient(
            180.,
            linear_color_stop(canvas, 0.),
            linear_color_stop(canvas.opacity(0.), 1.),
        )))
}

fn head(picture: Entity<Head>, theme: &Theme) -> Div {
    div()
        .debug_selector(|| String::from("head"))
        .absolute()
        .top(px(HEAD_TOP))
        .left_0()
        .right_0()
        .flex()
        .flex_col()
        .items_center()
        .child(picture)
        .child(
            div()
                .debug_selector(|| String::from("head-name"))
                .mt(px(-NAME_OVER))
                .max_w(px(COLUMN - 2. * EDGE))
                .py(px(NAME_PAD.0))
                .px(px(NAME_PAD.1))
                .rounded_full()
                .bg(theme.bubble)
                .text_size(px(13.))
                .line_height(px(NAME_LINE))
                .font_weight(FontWeight::SEMIBOLD)
                .child(line(identity::name())),
        )
}

struct Came {
    status: Option<(SharedString, Tone)>,
    body: String,
    streams: Vec<(&'static str, String)>,
}

impl Came {
    fn copied(&self) -> String {
        self.streams
            .iter()
            .map(|(_, output)| output.as_str())
            .chain((!self.body.trim().is_empty()).then_some(self.body.as_str()))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn came(tool: &str, text: &str) -> Came {
    let (status, body) = decision_shown(text);
    let body = if !asked::shows_output(tool) {
        String::new()
    } else if tool == "run_shell" {
        body
    } else {
        asked::readable_text(&body)
    };
    let came = match &status {
        Some((_, tone)) if tool == "run_shell" => match shell_shown(*tone == Tone::Ok, &body) {
            Some(shell) => Came {
                status: Some(shell.status),
                body: String::new(),
                streams: shell.streams,
            },
            None => Came {
                status,
                body,
                streams: Vec::new(),
            },
        },
        _ => Came {
            status,
            body,
            streams: Vec::new(),
        },
    };
    match came.status {
        Some((_, Tone::Danger)) => Came {
            status: came.status,
            body: String::new(),
            streams: Vec::new(),
        },
        _ => came,
    }
}

mod ask_card;
mod composer;
mod files;
mod follow;
mod form_card;
mod line_menu;
mod page_card;
mod tool_lines;
mod transcript;
mod watch;

#[cfg(test)]
#[path = "chat.test.rs"]
mod tests;
