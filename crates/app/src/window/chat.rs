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
use dotori_link::window::JobNow;
use dotori_link::window::RanFace;
use dotori_link::window::RanNote;
use dotori_link::window::RanOutput;
use dotori_link::window::RanTone;
use dotori_link::window::ToWindow;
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
use gpui::actions;
use gpui::div;
use gpui::list;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;
use jiff::tz::TimeZone;
use tokio::sync::mpsc;

use crate::asked;
use crate::dictation::Ears;
use crate::home::Home;
use crate::link;
use crate::link::Link;
use crate::screen_link::ScreenLink;
use crate::window::Title;
use crate::window::attach;
use crate::window::browser::BrowserWindow;
use crate::window::chrome::Frame;
use crate::window::chrome::TOP_HEIGHT;
use crate::window::feed::Feed;
use crate::window::find::FindView;
use crate::window::focus::FocusExt;
use crate::window::focus::TabStopExt;
use crate::window::head::Head;
use crate::window::input::Copy;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::kept::Kept;
use crate::window::kept::KeptView;
use crate::window::motion::Animate;
use crate::window::motion::Fold;
use crate::window::motion::MESSAGE_ENTER;
use crate::window::motion::RISE;
use crate::window::motion::now;
use crate::window::parts::Copied;
use crate::window::parts::SMALL_BUTTON_SIDE;
use crate::window::parts::lock;
use crate::window::parts::prose;
use crate::window::parts::thinking;
use crate::window::parts::typeface;
use crate::window::screen::ScreenView;
use crate::window::select::Selection;
use crate::window::settings::SettingsView;
use crate::window::side;
use crate::window::side::Held;
use crate::window::side::Keeper;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::COLUMN;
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
use dictation::Dictating;
use earlier::Earlier;
use form_card::FormCard;
use header::cover;
use header::head;
use jiff::civil::Date;
use page_card::CardKey;
use tool_lines::Tone;
use tool_lines::decision_shown;
use tool_lines::shell_shown;

const BOTTOM_SLACK: f32 = 8.;
const TURN_SPACE: f32 = 36.;
const CHAT_KEYS: &str = "Chat";
const ROW_ICON: f32 = 14.;
const META_GAP: f32 = 6.;
const META_TOP: f32 = TURN_SPACE - SMALL_BUTTON_SIDE - META_GAP;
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

actions!(chat, [Find]);

/// The keys of the chat window: copying what the owner selected in the conversation, and
/// searching it.
pub(crate) fn bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("secondary-c", Copy, Some(CHAT_KEYS)),
        KeyBinding::new("secondary-f", Find, Some(CHAT_KEYS)),
    ]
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
    forms_before: HashMap<u64, FormCard>,
    came: HashSet<u64>,
    selection: Selection,
    clicked: HashSet<u64>,
    whole: HashSet<u64>,
    unfolded: HashMap<u64, Instant>,
    jobs: HashMap<String, JobNow>,
    jobs_open: HashMap<String, Instant>,
    ticking: Option<Task<()>>,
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
    find: Option<Entity<FindView>>,
    finding: Option<Task<()>>,
    earlier: Option<Earlier>,
    showing: Showing,
    menu: Option<(usize, Point<Pixels>)>,
    menu_focus: FocusHandle,
    replying: Option<QuoteForm>,
    jump: Option<Jump>,
    latest_fade: Option<Fold>,
    watched_sent: Option<bool>,
    ears: Option<Ears>,
    dictating: Dictating,
    _typed: Subscription,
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
    /// The search card over the conversation.
    Find,
}

impl Showing {
    /// Whether leaving this goes back to a drawer that was open when it opened.
    pub(crate) fn returns_to_drawer(self) -> bool {
        match self {
            Self::Settings => true,
            Self::Chat | Self::Kept | Self::Find => false,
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
        view.ears = home.clone().map(Ears::of);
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

    fn show(&mut self, event: ToWindow, now: Instant) {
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
        let owner = matches!(event, ToWindow::Owner { .. });
        if !owner {
            self.entered.insert(self.lines.len(), now);
        }
        if owner || self.follow != Follow::Off || self.at_bottom() {
            self.go_down(now);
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
        if let Some(text) = self.selection.copied(|n| match self.line_at(n)? {
            ToWindow::Owner { text, .. }
            | ToWindow::Reply { text, .. }
            | ToWindow::Traffic { text, .. } => Some(text.clone()),
            _ => None,
        }) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            cx.stop_propagation();
        }
    }

    fn pane(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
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
                if view.earlier.is_some() {
                    if moved < px(0.) && view.earlier.as_ref().is_some_and(Earlier::ended) {
                        view.leave_earlier(cx);
                    }
                } else if moved > px(0.) {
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
        match &mut self.earlier {
            Some(earlier) => earlier.mark(&self.zone, today),
            None => {
                if self.marked != Some((self.lines.len(), today)) {
                    self.marks = marks(&self.lines, &self.zone, today);
                    self.marked = Some((self.lines.len(), today));
                }
                self.scroll.hold(self.lines.len(), self.card.kind.is_some());
            }
        }
        if self.feed().landing() {
            window.request_animation_frame();
        }
        self.read_on(cx);
        let chat = cx.entity().downgrade();
        pane.child(self.turning().watch())
            .child(
                list(self.feed().list(), move |n, window, cx| {
                    chat.update(cx, |chat, cx| chat.item(n, window, cx))
                        .unwrap_or_else(|_| div().into_any_element())
                })
                .size_full(),
            )
            .children(
                self.fade_to_latest(window, now(cx))
                    .map(|shown| self.to_latest(theme, shown, cx)),
            )
            .into_any_element()
    }

    fn status(&self) -> Option<String> {
        let LinkState::Down(reason) = &self.link else {
            return self.dictating.failure().map(String::from);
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
        let now = now(cx);
        self.loading.update(cx, |head, _| head.work(!failed, now));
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
        let now = now(cx);
        self.entered
            .retain(|_, at| MESSAGE_ENTER.moving(now.saturating_duration_since(*at)));
        let following = self.step_follow(now);
        let jumping = self.step_jump(now);
        self.keep_ticking(cx);
        let unfolding = self
            .unfolded
            .values()
            .chain(self.jobs_open.values())
            .chain(self.failure_open.as_ref().map(|(_, at)| at))
            .any(|at| MESSAGE_ENTER.moving(now.saturating_duration_since(*at)));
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
        self.head.update(cx, |head, _| head.work(working, now));
        let working_at = if working && self.earlier.is_none() {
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
                    .child(self.turning().bar(Track::Own)),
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
            frame.leading().strip(
                &theme,
                side::menu_button(&theme, cx),
                self.find_button(&theme, cx),
            )
        };
        let drawer = self.drawer_shown(window, now);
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
                    .child(head(self.head.clone(), &theme, self.head_jobs(&theme, cx)))
                    .children(self.kept_card())
                    .children(self.find_card())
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
            .on_action(cx.listener(|view, _: &Find, window, cx| view.open_find(window, cx)))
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

pub(super) fn entering(row: Div, progress: f32) -> Div {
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
            .update(cx, |chat, cx| chat.pane(&theme, window, cx))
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
            .animate("working", MESSAGE_ENTER.animation(), entering)
    }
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

/// The foot of a card for a call to `tool` the owner allowed, worded from what the main session
/// heard of it, `text`, as this window draws it, for windows that do not word it themselves.
pub(crate) fn ran_face(tool: &str, text: &str) -> RanFace {
    let came = came(tool, text);
    let note = came.status.and_then(|(said, tone)| match tone {
        Tone::Quiet => Some(RanNote {
            text: said.to_string(),
            tone: RanTone::Quiet,
        }),
        Tone::Warn => Some(RanNote {
            text: said.to_string(),
            tone: RanTone::Warn,
        }),
        Tone::Danger => Some(RanNote {
            text: String::from(words().chat.error),
            tone: RanTone::Danger,
        }),
        Tone::Ok => None,
    });
    RanFace {
        note,
        body: if came.body.trim().is_empty() {
            String::new()
        } else {
            came.body
        },
        outputs: came
            .streams
            .into_iter()
            .map(|(label, text)| RanOutput {
                label: String::from(label),
                text,
            })
            .collect(),
    }
}

mod ask_card;
mod composer;
mod dictation;
mod earlier;
mod events;
mod files;
mod follow;
mod form_card;
mod header;
mod job_card;
mod line_menu;
mod page_card;
mod pages;
mod tool_lines;
mod transcript;
mod watch;

#[cfg(test)]
#[path = "chat.test.rs"]
mod tests;
