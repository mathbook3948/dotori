use std::collections::HashMap;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use dotori_connectors::channel::DECISION;
use dotori_link::form;
use dotori_link::quote::QuoteForm;
use dotori_link::room::RoomName;
use dotori_link::window::FromWindow;
use dotori_link::window::JobNow;
use dotori_link::window::Spot;
use dotori_link::window::ToWindow;
use dotori_link::window::TopicInfo;
use gpui::Action;
use gpui::AnimationExt;
use gpui::AnyElement;
use gpui::AnyView;
use gpui::App;
use gpui::AvailableSpace;
use gpui::Bounds;
use gpui::ClickEvent;
use gpui::ClipboardItem;
use gpui::ContentMask;
use gpui::Context;
use gpui::Div;
use gpui::Element;
use gpui::ElementId;
use gpui::Entity;
use gpui::ExternalPaths;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::GlobalElementId;
use gpui::Hsla;
use gpui::InspectorElementId;
use gpui::KeyBinding;
use gpui::KeyBindingContextPredicate;
use gpui::LayoutId;
use gpui::ListState;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::MouseMoveEvent;
use gpui::MouseUpEvent;
use gpui::Pixels;
use gpui::Point;
use gpui::Position;
use gpui::RenderImage;
use gpui::ScrollEvent;
use gpui::SharedString;
use gpui::Stateful;
use gpui::Style;
use gpui::StyleRefinement;
use gpui::Subscription;
use gpui::Task;
use gpui::WeakEntity;
use gpui::Window;
use gpui::actions;
use gpui::div;
use gpui::list;
use gpui::point;
use gpui::prelude::*;
use gpui::px;
use gpui::size;
use gpui::svg;
use jiff::tz::TimeZone;
use tokio::sync::mpsc;

use crate::dictation::Ears;
use crate::home::Home;
use crate::link;
use crate::link::Link;
use crate::screen_link::ScreenLink;
use crate::when::Mark;
use crate::when::marks;
use crate::when::today;
use crate::window::Title;
use crate::window::attach;
use crate::window::browser::Browser;
use crate::window::chrome::Frame;
use crate::window::chrome::TOP_HEIGHT;
use crate::window::feed::Feed;
use crate::window::find::FindView;
use crate::window::focus::FocusExt;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folding;
use crate::window::head::Head;
use crate::window::input::Copy;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::kept::Kept;
use crate::window::kept::KeptView;
use crate::window::modal::Modal;
use crate::window::motion::Fold;
use crate::window::motion::MESSAGE_ENTER;
use crate::window::motion::RISE;
use crate::window::motion::now;
use crate::window::parts::Copied;
use crate::window::parts::lock;
use crate::window::parts::prose;
use crate::window::parts::thinking;
use crate::window::parts::typeface;
use crate::window::picture::PictureView;
use crate::window::screen::ScreenView;
use crate::window::select::Selection;
use crate::window::settings::SettingsView;
use crate::window::side;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::COLUMN;
use crate::window::tokens::EDGE;
use crate::window::tokens::GROUP_RADIUS;
use crate::window::tokens::MESSAGE_RADIUS;
use crate::window::tokens::PICTURE;
use crate::window::tokens::RING;
use crate::window::tokens::SEND_SIDE;
use crate::window::tokens::SMALL_BUTTON_SIDE;
use crate::window::tokens::TURN_SPACE;
use crate::window::wheel::Track;
use crate::window::wheel::Wheel;
use crate::window::wheel::Wheels;
use crate::worded::drawer::Held;
use crate::worded::drawer::Keeper;
use crate::words::words;
use dictation::Dictating;
use earlier::Earlier;
use form_card::FormCard;
use header::cover;
use header::head;
use jiff::civil::Date;
use page_card::CardKey;
use topic_drag::TopicDrag;
use topic_instructions::Instructing;
use topic_menu::TopicMenu;

const BOTTOM_SLACK: f32 = 8.;
const CHAT_KEYS: &str = "Chat";
const ROW_ICON: f32 = 14.;
const META_GAP: f32 = 6.;
const META_TOP: f32 = TURN_SPACE - SMALL_BUTTON_SIDE - META_GAP;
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
pub(crate) fn bindings(cx: &App) -> Vec<KeyBinding> {
    let chat = KeyBindingContextPredicate::parse(CHAT_KEYS)
        .ok()
        .map(Rc::new);
    let bound = |key, action| {
        KeyBinding::load(key, action, chat.clone(), false, None, cx).expect("a key spelled right")
    };
    vec![
        bound("secondary-c", Box::new(Copy) as Box<dyn Action>),
        bound("secondary-f", Box::new(Find)),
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
    jobs_open: Folding<()>,
    long_open: Folding<()>,
    jobs_stopping: HashSet<String>,
    ticking: Option<Task<()>>,
    failed_elsewhere: HashMap<String, usize>,
    failure_open: Option<(usize, Instant)>,
    live: bool,
    entered: HashMap<usize, Instant>,
    follow: Follow,
    busy: bool,
    working_shown: bool,
    waited_from: usize,
    rows: Entity<Rows>,
    working: Entity<WorkingView>,
    head: Entity<Head>,
    loading: Entity<Head>,
    browser: Browser,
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
    sent_files: HashMap<PathBuf, files::Held>,
    looked_at: usize,
    sent_sizes: HashSet<(PathBuf, attach::Size)>,
    thumbs: HashMap<(PathBuf, attach::Size), attach::Thumb>,
    stamps: HashMap<PathBuf, attach::Stamp>,
    spots: HashMap<u64, attach::Thumb>,
    spots_looked: usize,
    home: Option<Home>,
    pub(super) settings: Option<Entity<SettingsView>>,
    kept: Option<Entity<KeptView>>,
    find: Option<Entity<FindView>>,
    looking: Option<Entity<PictureView>>,
    finding: Option<Task<()>>,
    earlier: Option<Earlier>,
    showing: Showing,
    menu: Option<(usize, Point<Pixels>)>,
    menu_focus: FocusHandle,
    replying: Option<QuoteForm>,
    jump: Option<Jump>,
    latest_fade: Option<Fold>,
    watched_sent: Option<(bool, Option<String>)>,
    topic: Option<String>,
    topics: Vec<TopicInfo>,
    default_unread: bool,
    default_instructions: String,
    instructs: bool,
    topic_adding: bool,
    topic_add_focus: FocusHandle,
    topic_input: Entity<TextInput>,
    hovered_topic: Option<String>,
    topic_menu: Option<TopicMenu>,
    topic_instructing: Option<Instructing>,
    topic_instructions: Entity<TextInput>,
    topic_instructions_focus: FocusHandle,
    topic_drag: Option<TopicDrag>,
    topic_remove: Option<Modal>,
    pending_reveal: Option<(Option<String>, Spot)>,
    pending_found: Option<(Option<String>, crate::past::Said, crate::query::Query)>,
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
        view.keeper = home.as_ref().map(|home| side::keeper(home, cx));
        view.ears = home.as_ref().map(|home| Ears::of(home, cx));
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
        let advances = matches!(
            event,
            ToWindow::Owner { .. }
                | ToWindow::Reply { .. }
                | ToWindow::Traffic { .. }
                | ToWindow::ModelFailed { .. }
                | ToWindow::Retried
                | ToWindow::Job { ended: Some(_), .. }
        );
        self.append_shown(event, now);
        if advances {
            self.waited_from = self.lines.len();
        }
    }

    fn append_shown(&mut self, event: ToWindow, now: Instant) {
        if let ToWindow::Job {
            id,
            title,
            brief,
            at,
            ended,
            ran,
        } = &event
            && !id.is_empty()
            && let Some(ToWindow::Job {
                title: known_title,
                brief: known_brief,
                ended: known_ended,
                ran: known_ran,
                ..
            }) = self
                .lines
                .iter_mut()
                .find(|line| matches!(line, ToWindow::Job { id: known, .. } if known == id))
        {
            if !title.is_empty() {
                *known_title = title.clone();
            }
            *known_brief = brief.clone();
            *known_ended = *ended;
            if ran.is_some() {
                known_ran.clone_from(ran);
            }
            self.jobs_stopping.remove(id);
            if ended.is_none()
                && self
                    .jobs
                    .get(id)
                    .is_some_and(|now| now.ended.is_some_and(|end| end.at <= *at))
            {
                self.jobs.remove(id);
            }
            return;
        }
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
        let last = self
            .lines
            .iter()
            .rposition(|line| !matches!(line, ToWindow::From { .. }))?;
        matches!(self.lines[last], ToWindow::ModelFailed { .. }).then_some(last)
    }

    fn waiting_cards(&self) -> impl Iterator<Item = usize> + '_ {
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, line)| self.card_waits(line.itself()))
            .map(|(n, _)| n)
    }

    fn card_waits(&self, line: &ToWindow) -> bool {
        match line {
            ToWindow::Ask { id, .. } => {
                !self.decided.contains_key(id) && !self.clicked.contains(id)
            }
            ToWindow::Form { id, .. } => self.forms.get(id).is_some_and(FormCard::waits),
            _ => false,
        }
    }

    fn waits_on_the_owner(&self) -> bool {
        self.lines[self.waited_from.min(self.lines.len())..]
            .iter()
            .any(|line| self.card_waits(line))
    }

    fn copy_selection(&mut self, _: &Copy, window: &mut Window, cx: &mut Context<Self>) {
        if (self.input.read(cx).has_selection() && self.input.focus_handle(cx).is_focused(window))
            || [&self.topic_input, &self.topic_instructions]
                .into_iter()
                .any(|field| {
                    field.read(cx).has_selection() && field.focus_handle(cx).is_focused(window)
                })
        {
            return;
        }
        if let Some(text) = self.selection.copied(|n| match self.line_at(n)?.itself() {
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
            .on_scroll(cx.listener(|view, event: &ScrollEvent, window, cx| {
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
            }));
        let today = today(&self.zone);
        let hidden = self.waiting_out_of_sight();
        match &mut self.earlier {
            Some(earlier) => earlier.mark(&self.zone, today),
            None => {
                if self.marked != Some((self.lines.len(), today)) {
                    self.marks = marks(&self.lines, &self.zone, today);
                    self.marked = Some((self.lines.len(), today));
                    if self.waiting_cards().next().is_some() {
                        window.request_animation_frame();
                    }
                }
                self.scroll.hold(self.lines.len(), self.card.kind.is_some());
            }
        }
        if self.feed().landing() {
            window.request_animation_frame();
        }
        self.read_on(cx);
        let chat = cx.entity().downgrade();
        let to_latest = self
            .fade_to_latest(window, now(cx))
            .map(|shown| self.to_latest(theme, shown, cx).into_any_element());
        let waiting = self
            .to_waiting(theme, &hidden, cx)
            .map(IntoElement::into_any_element);
        pane.child(self.turning().watch())
            .child(
                list(self.feed().list(), move |n, window, cx| {
                    chat.update(cx, |chat, cx| chat.item(n, window, cx))
                        .unwrap_or_else(|_| div().into_any_element())
                })
                .size_full(),
            )
            .children((waiting.is_some() || to_latest.is_some()).then(|| {
                div()
                    .absolute()
                    .bottom_3()
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .items_center()
                    .gap_2()
                    .children(waiting)
                    .children(to_latest)
            }))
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
            let field = match self.topic_instructing {
                Some(_) => &self.topic_instructions,
                None => &self.input,
            };
            window.focus(&field.focus_handle(cx), cx);
        }
        if self.focus_drawer && self.showing == Showing::Chat && !self.topic_adding {
            self.focus_drawer = false;
            window.focus(&self.drawer_focus, cx);
        }
        let theme = Theme::of(window);
        self.look_at_sent(cx);
        self.load_thumbs(cx);
        self.load_spots(cx);
        let now = now(cx);
        self.entered
            .retain(|_, at| MESSAGE_ENTER.moving(now.saturating_duration_since(*at)));
        let following = self.step_follow(now, cx);
        let jumping = self.step_jump(now);
        self.keep_ticking(cx);
        let unfolding = self
            .unfolded
            .values()
            .chain(self.failure_open.as_ref().map(|(_, at)| at))
            .any(|at| MESSAGE_ENTER.moving(now.saturating_duration_since(*at)));
        self.jobs_open.settle(window, cx);
        self.long_open.settle(window, cx);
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
        let showing_working = working && self.showing == Showing::Chat && self.earlier.is_none();
        if showing_working && !self.working_shown && self.follow == Follow::Off && self.at_bottom()
        {
            self.follow = Follow::Kept;
            self.scroll.scroll_to_bottom();
        }
        self.working_shown = showing_working;
        self.head.update(cx, |head, _| head.work(working, now));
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
                            .when(working && self.earlier.is_none(), |column| {
                                column.child(WorkingSlot::new(
                                    self.scroll.list(),
                                    self.working.clone(),
                                ))
                            }),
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
        let active_topic = self.active_topic_name().map(str::to_owned);
        let other_unread = self.has_other_unread_topic();
        let strip = if self.showing != Showing::Chat || self.looking.is_some() {
            frame.strip(&theme, div(), div())
        } else {
            frame.leading().strip(
                &theme,
                side::menu_button(other_unread, &theme, cx),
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
                    .child(head(self.head.clone(), active_topic.as_deref(), &theme))
                    .children(self.kept_card())
                    .children(self.find_card())
                    .children(self.looking.clone())
                    .child(div().absolute().top_0().left_0().right_0().child(strip))
                    .children(drawer.map(|shown| {
                        let topics = self.topics_section(&theme, window, cx);
                        side::drawer(
                            topics,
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
            .children(self.line_menu(&theme, cx))
            .children(self.topic_menu_shown(&theme, cx))
            .children(self.topic_add_modal(&theme, cx))
            .children(self.topic_instructions_modal(&theme, cx))
            .children(self.topic_remove_modal(&theme, window));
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
            .debug_selector(|| String::from("working"))
            .flex()
            .items_center()
            .h(px(WORKING_ROW))
            .child(
                div()
                    .px_4()
                    .py_2()
                    .rounded(px(MESSAGE_RADIUS))
                    .raised(&theme)
                    .child(thinking(theme.muted, "working-dots")),
            )
            .with_animation("working", MESSAGE_ENTER.animation(), entering)
    }
}

struct WorkingSlot {
    list: ListState,
    child: AnyElement,
}

impl WorkingSlot {
    fn new(list: ListState, working: Entity<WorkingView>) -> Self {
        Self {
            list,
            child: working.into_any_element(),
        }
    }
}

impl Element for WorkingSlot {
    type RequestLayoutState = ();
    type PrepaintState = Option<Bounds<Pixels>>;

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::Name(SharedString::new_static("working-slot")))
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = Style {
            position: Position::Absolute,
            ..Default::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let top = follow::working_top(&self.list)?;
        let viewport = self.list.viewport_bounds();
        let origin = point(viewport.left() + px(EDGE), viewport.top() + top);
        let space = size(AvailableSpace::MinContent, AvailableSpace::MinContent);
        window.with_content_mask(Some(ContentMask { bounds: viewport }), |window| {
            self.child.prepaint_as_root(origin, space, window, cx);
        });
        Some(viewport)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _layout: &mut Self::RequestLayoutState,
        viewport: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(viewport) = *viewport {
            window.with_content_mask(Some(ContentMask { bounds: viewport }), |window| {
                self.child.paint(window, cx);
            });
        }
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
mod topic_drag;
mod topic_instructions;
mod topic_menu;
mod transcript;
mod unfold;
mod watch;

#[cfg(test)]
#[path = "chat.test.rs"]
mod tests;
