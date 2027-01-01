pub(crate) mod app_icon;
mod attach;
mod browser;
mod chat;
mod chrome;
mod compose;
mod event_loop;
mod feed;
mod figure;
mod find;
mod focus;
mod fold;
mod form;
mod front;
mod head;
mod hug;
mod icons;
mod input;
mod kept;
mod line;
mod long;
mod memory;
mod modal;
mod motion;
mod pages;
mod parts;
mod password;
mod pcs;
mod pick;
mod picture;
mod pinned;
mod place;
mod qr;
mod removal;
mod reply;
mod rich;
mod routines;
mod sandbox;
mod screen;
mod select;
mod settings;
mod side;
mod sign_in;
pub(crate) mod sign_in_page;
mod skeleton;
mod skill_card;
mod skills;
mod spaced;
mod stall;
mod surface;
mod table;
pub(crate) mod theme;
mod themes;
mod tokens;
mod topped;
mod wheel;

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui::AnyWindowHandle;
use gpui::App;
use gpui::AppContext;
use gpui::BorrowAppContext;
use gpui::Bounds;
use gpui::Entity;
use gpui::Focusable;
use gpui::Global;
use gpui::KeyBinding;
use gpui::SharedString;
use gpui::Task;
use gpui::TitlebarOptions;
use gpui::Window;
use gpui::WindowBackgroundAppearance;
use gpui::WindowBounds;
use gpui::WindowDecorations;
use gpui::WindowHandle;
use gpui::WindowOptions;
use gpui::actions;
use gpui::point;
use gpui::size;
use tokio::sync::mpsc;

use crate::door::Opener;
use crate::first_run;
use crate::home::Home;
use crate::identity;
use crate::identity::Identity;
use crate::language;
use crate::link;
use crate::link::Link;
use crate::lock::Exclusive;
use crate::pc_store::PcStore;
use crate::screen_link;
use crate::screen_link::ScreenLink;
use crate::window::chat::ChatView;
use crate::window::front::Front;
use crate::window::front::Shown;
use crate::window::icons::Assets;
use crate::window::parts::FONT_FILES;
use crate::window::place::Places;
use crate::window::settings::SettingsView;
use crate::window::theme::Look;
use crate::window::tokens::WINDOW;
use crate::window::tokens::WINDOW_MIN;
use crate::words::words;
use gpui::px;

actions!(dotori, [Quit]);

const LOOK_EVERY: Duration = Duration::from_millis(500);
const UNSEEN_VARIABLE: &str = "DOTORI_WINDOW_UNSEEN";
const UNSEEN_AT: f32 = -20_000.;
const WINDOW_LOCK_WAIT: Duration = Duration::from_millis(200);
const PLACE_SETTLES: Duration = Duration::from_millis(500);

/// What a launch asks to see. The settings are a page of the chat window, so asking for them
/// shows the chat window on that page rather than a window of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Which {
    Chat,
    Settings,
    Onboarding,
}

impl Which {
    /// The name another launch asks for it by.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Settings => "settings",
            Self::Onboarding => "onboarding",
        }
    }

    /// The window `name` asks for, if it names one.
    pub(crate) fn named(name: &str) -> Option<Self> {
        [Self::Chat, Self::Settings, Self::Onboarding]
            .into_iter()
            .find(|which| which.name() == name)
    }

    fn window(self) -> Kind {
        match self {
            Self::Chat | Self::Settings => Kind::Chat,
            Self::Onboarding => Kind::Onboarding,
        }
    }
}

/// A window this process holds, at most one of each. Every window runs in one process apart from
/// the daemon, which ends with its last window, so closing them all frees everything GPUI held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Chat,
    Onboarding,
}

impl Kind {
    /// The name its place is kept under.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Onboarding => "onboarding",
        }
    }
}

/// Opens the window of `which` in the one process that holds every window, or asks that process
/// to show it when one already runs. The process ends with its last window.
pub(crate) fn run(home: Home, which: Which) -> Result<(), String> {
    event_loop::may_start_here()?;
    let Some(_windows_lock) = take_or_hand_over(&home, which)? else {
        return Ok(());
    };
    let (asked, mut asks) = mpsc::unbounded_channel();
    let mut reachable = Front::open(&home, asked)
        .inspect_err(|error| {
            eprintln!("dotori: another launch cannot reach these windows: {error}");
        })
        .ok();
    let settings_path = home.settings();
    let seen = crate::settings::changes(&settings_path);
    apply_look(&settings_path);
    language::choose(language::saved(&settings_path));
    identity::choose(Identity::read(&settings_path));
    let failed = Rc::new(RefCell::new(None));
    let failure = Rc::clone(&failed);
    let application = gpui_platform::application().with_assets(Assets);
    let reopening = home.clone();
    application.on_reopen(move |cx| {
        show(reopened(&reopening), cx).detach();
    });
    application.run(move |cx: &mut App| {
        app_icon::show_in_dock();
        let fonts = FONT_FILES.iter().map(|file| Cow::Borrowed(*file)).collect();
        if let Err(error) = cx.text_system().add_fonts(fonts) {
            eprintln!("dotori: the windows write in the system font: {error}");
        }
        cx.bind_keys(input::bindings(cx));
        cx.bind_keys(chat::bindings(cx));
        focus::install(cx);
        password::install(cx);
        compose::install(cx);
        stall::install(&home);
        cx.bind_keys([
            KeyBinding::load("secondary-q", Box::new(Quit), None, false, None, cx)
                .expect("a key spelled right"),
        ]);
        cx.set_global(Windows::new(home, app_icon::show_on, Dial::DAEMON, failure));
        show(which, cx).detach();
        cx.spawn(async move |cx| {
            while let Some(ask) = asks.recv().await {
                let which = ask.which;
                let shown = cx.update(|cx| show(which, cx)).await;
                ask.answer(shown);
            }
        })
        .detach();
        cx.on_app_quit(move |cx| {
            reachable.take();
            cx.update_global(|windows: &mut Windows, _| windows.places.save_all());
            async {}
        })
        .detach();
        follow_look(settings_path.clone(), seen, cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_window_closed(|cx, _| {
            if closed(cx) {
                cx.spawn(async |cx| cx.update(|cx| cx.quit())).detach();
            }
        })
        .detach();
    });
    match failed.take() {
        Some(error) => Err(format!("cannot open a window: {error}")),
        None => Ok(()),
    }
}

fn reopened(home: &Home) -> Which {
    if first_run::walking(&PcStore::new(home)) {
        Which::Onboarding
    } else {
        Which::Chat
    }
}

/// Shows the window of `which` in this process: brings it to the front if it is open, or else
/// opens it. Once the last window has closed the process is ending, and it opens none.
pub(crate) fn show(which: Which, cx: &mut App) -> Task<Shown> {
    if !cx.has_global::<Windows>() {
        return Task::ready(Shown::Failed);
    }
    cx.update_global(|windows: &mut Windows, cx| windows.show(which, cx))
}

fn closed(cx: &mut App) -> bool {
    let left = cx.windows();
    cx.update_global(|windows: &mut Windows, _| windows.keep_only(&left))
}

fn take_or_hand_over(home: &Home, which: Which) -> Result<Option<Exclusive>, String> {
    loop {
        if let Some(taken) = Opener::Windows.take_within(home, WINDOW_LOCK_WAIT)? {
            return Ok(Some(taken));
        }
        match front::ask(home, which) {
            Some(Shown::Yes) => return Ok(None),
            Some(Shown::Failed) => return Err(format!("cannot open the {} window", which.name())),
            Some(Shown::Closing) => {}
            None => {
                return Opener::Windows
                    .take_within(home, WINDOW_LOCK_WAIT)?
                    .map(Some)
                    .ok_or_else(|| String::from("the windows do not answer"));
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Dial {
    link: fn(Home) -> Link,
    screen: fn(Home) -> ScreenLink,
}

impl Dial {
    const DAEMON: Self = Self {
        link: link::open,
        screen: screen_link::open,
    };
}

struct Windows {
    home: Home,
    open: HashMap<Kind, AnyWindowHandle>,
    opening: HashMap<Kind, Which>,
    failure: Rc<RefCell<Option<String>>>,
    dress: fn(&Window),
    dial: Dial,
    closing: bool,
    places: Places,
    settling: bool,
}

impl Global for Windows {}

impl Windows {
    fn new(
        home: Home,
        dress: fn(&Window),
        dial: Dial,
        failure: Rc<RefCell<Option<String>>>,
    ) -> Self {
        Self {
            places: Places::new(PcStore::new(&home)),
            home,
            open: HashMap::new(),
            opening: HashMap::new(),
            failure,
            dress,
            dial,
            closing: false,
            settling: false,
        }
    }

    fn keep_only(&mut self, left: &[AnyWindowHandle]) -> bool {
        let places = &mut self.places;
        self.open.retain(|which, handle| {
            let open = left.contains(handle);
            if !open {
                places.closed(*which);
            }
            open
        });
        self.closing = left.is_empty() && self.opening.is_empty();
        self.closing
    }

    fn has(&self, kind: Kind) -> bool {
        self.open.contains_key(&kind) || self.opening.contains_key(&kind)
    }

    fn show(&mut self, which: Which, cx: &mut App) -> Task<Shown> {
        if self.closing {
            return Task::ready(Shown::Closing);
        }
        let unseen = std::env::var_os(UNSEEN_VARIABLE).is_some();
        let kind = which.window();
        if self.raise(which, unseen, cx) {
            return Task::ready(Shown::Yes);
        }
        if let Some(wanted) = self.opening.get_mut(&kind) {
            if which == Which::Settings {
                *wanted = which;
            }
            return Task::ready(Shown::Yes);
        }
        let opening = match self.open_window(which, unseen, cx) {
            Ok(opening) => opening,
            Err(error) => return Task::ready(self.failed(error, cx)),
        };
        self.opening.insert(kind, which);
        cx.spawn(async move |cx| {
            let opened = opening.await;
            cx.update(|cx| {
                cx.update_global(|windows: &mut Windows, cx| {
                    windows.opened(which, unseen, opened, cx)
                })
            })
        })
    }

    fn raise(&self, which: Which, unseen: bool, cx: &mut App) -> bool {
        self.open.get(&which.window()).is_some_and(|handle| {
            handle
                .update(cx, |root, window, cx| {
                    if which == Which::Settings
                        && let Ok(chat) = root.downcast::<ChatView>()
                    {
                        chat.update(cx, |chat, cx| chat.open_settings(None, window, cx));
                    }
                    window.activate_window();
                    if !unseen {
                        cx.activate(true);
                    }
                })
                .is_ok()
        })
    }

    fn opened(
        &mut self,
        which: Which,
        unseen: bool,
        opened: gpui::Result<AnyWindowHandle>,
        cx: &mut App,
    ) -> Shown {
        let kind = which.window();
        let wanted = self.opening.remove(&kind).unwrap_or(which);
        let handle = match opened {
            Ok(handle) => handle,
            Err(error) => return self.failed(error.to_string(), cx),
        };
        if !unseen && let Ok(bounds) = handle.update(cx, |_, window, _| window.window_bounds()) {
            self.places.opened(kind, bounds);
        }
        self.open.insert(kind, handle);
        if !unseen {
            cx.activate(true);
        }
        if wanted != which {
            self.raise(wanted, unseen, cx);
        }
        Shown::Yes
    }

    fn failed(&mut self, error: String, cx: &mut App) -> Shown {
        eprintln!("dotori: cannot open a window: {error}");
        if cx.windows().is_empty() && self.opening.is_empty() {
            *self.failure.borrow_mut() = Some(error);
            cx.quit();
        }
        Shown::Failed
    }

    fn open_window(
        &mut self,
        which: Which,
        unseen: bool,
        cx: &mut App,
    ) -> Result<Task<gpui::Result<AnyWindowHandle>>, String> {
        let home = self.home.clone();
        let dress = self.dress;
        let dial = self.dial;
        let kind = which.window();
        let title = match kind {
            Kind::Chat => identity::name(),
            Kind::Onboarding => (words().common.onboarding_title)(),
        };
        let opens_as = size(px(WINDOW.0), px(WINDOW.1));
        let kept = if unseen {
            None
        } else {
            let screens: Vec<_> = cx.displays().iter().map(|screen| screen.bounds()).collect();
            self.places.opening(kind, &screens)
        };
        let bounds = match kept {
            Some(kept) => kept,
            None if unseen => {
                WindowBounds::Windowed(Bounds::new(point(px(UNSEEN_AT), px(UNSEEN_AT)), opens_as))
            }
            None => WindowBounds::Windowed(Bounds::centered(None, opens_as, cx)),
        };
        let maximized = matches!(bounds, WindowBounds::Maximized(_));
        let options = WindowOptions {
            window_bounds: Some(bounds),
            focus: !unseen,
            window_min_size: Some(size(px(WINDOW_MIN.0), px(WINDOW_MIN.1))),
            is_resizable: true,
            titlebar: Some(TitlebarOptions {
                title: Some(SharedString::from(title)),
                appears_transparent: true,
                traffic_light_position: Some(chrome::traffic_lights()),
            }),
            window_background: WindowBackgroundAppearance::Opaque,
            window_decorations: Some(WindowDecorations::Client),
            app_id: Some(String::from("dotori")),
            ..WindowOptions::default()
        };
        Ok(match kind {
            Kind::Chat => {
                let opening = cx.open_window(options, move |window, cx| {
                    let view = cx.new(|cx| {
                        let link = (dial.link)(home.clone());
                        let screen = (dial.screen)(home.clone());
                        chat_view(home, link, screen, which == Which::Settings, window, cx)
                    });
                    window.focus(&view.read(cx).focus_handle(cx), cx);
                    follow_place(kind, unseen, maximized, &view, window, cx);
                    dress(window);
                    view
                });
                cx.spawn(async move |_| opening.await.map(AnyWindowHandle::from))
            }
            Kind::Onboarding => {
                let settings = crate::settings::Settings::load(&home.settings())?;
                let home_lock = home.lock();
                let opening = cx.open_window(options, move |window, cx| {
                    let view = cx.new(|cx| {
                        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
                            .detach();
                        SettingsView::onboarding(home, settings, window, cx)
                    });
                    let closing = view.downgrade();
                    window.on_window_should_close(cx, move |_, cx| {
                        let _ = closing.update(cx, |view, cx| view.save_on_close(cx));
                        true
                    });
                    window.focus(&view.read(cx).focus_handle(cx), cx);
                    follow_place(kind, unseen, maximized, &view, window, cx);
                    dress(window);
                    view
                });
                cx.spawn(async move |cx| {
                    let handle = opening.await?;
                    cx.update(|cx| close_with_dotori(home_lock, handle, cx));
                    Ok(AnyWindowHandle::from(handle))
                })
            }
        })
    }
}

fn chat_view(
    home: Home,
    link: Link,
    screen: ScreenLink,
    settings_first: bool,
    window: &mut Window,
    cx: &mut gpui::Context<ChatView>,
) -> ChatView {
    cx.observe_window_appearance(window, |_, _, cx| cx.notify())
        .detach();
    ChatView::new(link, screen, Some(home), settings_first, window, cx)
}

/// Turns the onboarding `window`, just finished, into the chat window. The window keeps its
/// place and shows the onboarding until the daemon, which only starts once onboarding is done,
/// welcomes the chat's link, so nothing such as a splash or a second window comes between the
/// two. When a chat window is already open, that one comes to the front and this one closes.
pub(crate) fn turn_to_chat(window: &mut Window, cx: &mut App) {
    if !cx.has_global::<Windows>() {
        window.remove_window();
        return;
    }
    if cx.global::<Windows>().has(Kind::Chat) {
        show(Which::Chat, cx).detach();
        window.remove_window();
        return;
    }
    let handle = window.window_handle();
    let windows = cx.global::<Windows>();
    let link = (windows.dial.link)(windows.home.clone());
    cx.spawn(async move |cx| {
        let Some(reached) = link.reached().await else {
            return;
        };
        let _ = handle.update(cx, |_, window, cx| swap_to_chat(reached, window, cx));
    })
    .detach();
}

fn swap_to_chat(reached: (Link, link::Update), window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    let swap = cx.update_global(|windows: &mut Windows, _| {
        if windows.open.get(&Kind::Onboarding) != Some(&handle) {
            return None;
        }
        if windows.has(Kind::Chat) {
            return Some(false);
        }
        windows.open.remove(&Kind::Onboarding);
        windows.places.closed(Kind::Onboarding);
        Some(true)
    });
    match swap {
        None => return,
        Some(false) => {
            show(Which::Chat, cx).detach();
            window.remove_window();
            return;
        }
        Some(true) => {}
    }
    let windows = cx.global::<Windows>();
    let home = windows.home.clone();
    let screen = (windows.dial.screen)(home.clone());
    let (link, heard) = reached;
    let view = window.replace_root(cx, |window, cx| {
        let mut view = chat_view(home, link, screen, false, window, cx);
        view.apply(heard, cx);
        view
    });
    window.set_window_title(&identity::name());
    window.focus(&view.read(cx).focus_handle(cx), cx);
    let bounds = window.window_bounds();
    cx.update_global(|windows: &mut Windows, _| {
        windows.places.moved(Kind::Chat, bounds);
        windows.open.insert(Kind::Chat, handle);
    });
    follow_place(Kind::Chat, false, false, &view, window, cx);
}

fn follow_place<V: 'static>(
    which: Kind,
    unseen: bool,
    maximized: bool,
    view: &Entity<V>,
    window: &mut Window,
    cx: &mut App,
) {
    if unseen {
        return;
    }
    if maximized && !window.is_maximized() {
        window.zoom_window();
    }
    view.update(cx, |_, cx| {
        cx.observe_window_bounds(window, move |_, window, cx| {
            let bounds = window.window_bounds();
            cx.defer(move |cx| moved(which, bounds, cx));
        })
        .detach();
    });
}

fn moved(which: Kind, bounds: WindowBounds, cx: &mut App) {
    if !cx.has_global::<Windows>() {
        return;
    }
    let settle = cx.update_global(|windows: &mut Windows, _| {
        let settle = windows.places.moved(which, bounds) && !windows.settling;
        windows.settling |= settle;
        settle
    });
    if settle {
        cx.spawn(async |cx| {
            cx.background_executor().timer(PLACE_SETTLES).await;
            cx.update(|cx| {
                cx.update_global(|windows: &mut Windows, _| {
                    windows.settling = false;
                    windows.places.save_all();
                });
            });
        })
        .detach();
    }
}

fn saved_look(settings: &Path) -> Option<(String, Look)> {
    let chosen = crate::settings::Settings::load(settings)
        .ok()?
        .window
        .unwrap_or_default();
    Some((
        chosen.theme.unwrap_or_default(),
        Look::named(chosen.look.as_deref().unwrap_or_default()),
    ))
}

fn apply_look(settings: &Path) {
    if let Some((name, look)) = saved_look(settings) {
        theme::choose(&name, look);
    }
}

fn dotori_stopped(seen: &mut bool, held: bool) -> bool {
    if held {
        *seen = true;
        return false;
    }
    *seen
}

fn close_with_dotori(lock: PathBuf, handle: WindowHandle<SettingsView>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut seen = false;
        loop {
            cx.background_executor().timer(LOOK_EVERY).await;
            let path = lock.clone();
            let held = cx
                .background_executor()
                .spawn(async move { Exclusive::held(&path) })
                .await;
            if handle.update(cx, |_, _, _| ()).is_err() {
                return;
            }
            let Ok(held) = held else {
                continue;
            };
            if dotori_stopped(&mut seen, held) {
                let _ = handle.update(cx, |view, _, cx| view.save_all(cx));
                cx.update(|cx| cx.quit());
                return;
            }
        }
    })
    .detach();
}

/// A window's title, which names the assistant in the language in use. The window sets it
/// again when either changes, since the title bar, the taskbar and Alt+Tab show it.
pub(crate) struct Title {
    says: fn() -> String,
    shown: String,
}

impl Title {
    /// A title that reads `says`, as the window opened with it.
    pub(crate) fn new(says: fn() -> String) -> Self {
        Self {
            shown: says(),
            says,
        }
    }

    /// Sets the title of `window` again if what it says changed.
    pub(crate) fn keep(&mut self, window: &mut Window) {
        let now = (self.says)();
        if now != self.shown {
            window.set_window_title(&now);
            self.shown = now;
        }
    }
}

fn follow_look(settings: PathBuf, mut seen: Option<i64>, cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(LOOK_EVERY).await;
            let path = settings.clone();
            let last = seen;
            let (now, look, identity) = cx
                .background_executor()
                .spawn(async move {
                    let now = crate::settings::changes(&path);
                    let changed = now != last;
                    let look = if changed {
                        saved_look(&path).map(|look| (look, language::saved(&path)))
                    } else {
                        None
                    };
                    let identity = changed.then(|| Identity::read(&path));
                    (now, look, identity)
                })
                .await;
            let renamed = identity.is_some_and(identity::choose);
            if now == seen && !renamed {
                continue;
            }
            seen = now;
            if let Some(((name, look), speaking)) = look {
                theme::choose(&name, look);
                language::choose(speaking);
            }
            cx.update(|cx| cx.refresh_windows());
        }
    })
    .detach();
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
