//! The tray icon that dotori runs with its daemon. Clicking it opens the chat window and its menu
//! comes up on a right click, as with most apps in a tray. Windows open as processes of their own,
//! and quitting from the tray stops the daemon.

use std::env;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use tokio::runtime::Runtime;
use tokio::sync::oneshot;
use tray_icon::Icon;
use tray_icon::MouseButton;
use tray_icon::MouseButtonState;
use tray_icon::TrayIcon;
use tray_icon::TrayIconBuilder;
use tray_icon::TrayIconEvent;
use tray_icon::menu::Menu;
use tray_icon::menu::MenuEvent;
use tray_icon::menu::MenuItem;

use crate::autostart;
use crate::daemon;
use crate::door;
use crate::home::Home;
use crate::language;
use crate::language::Language;
use crate::lock::Exclusive;
use crate::pc_store::PcStore;
use crate::window::app_icon;
use crate::window::identity;
use crate::words::words;

const POLL: Duration = Duration::from_millis(100);
const ICON_SIZE: u32 = 32;

/// Runs the tray on this thread and the daemon on the workers of `runtime`. Either one ending ends
/// both. When dotori already runs for this home, it opens the chat window there and ends, as
/// clicking the app in a launcher means to. The tray needs no GPUI, so this process never becomes a
/// windowed app. Without a display it does not start.
pub(crate) fn run(home: Home, runtime: &Runtime) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if gpui::guess_compositor() == "Headless" {
        return Err(String::from("dotori needs a desktop, and none was found"));
    }
    let Some(lock) = Exclusive::try_take(&home.lock())? else {
        open("window");
        return Ok(());
    };
    let (quit, quitting) = oneshot::channel::<()>();
    let ready = Arc::new(AtomicBool::new(false));
    let daemon_ready = Arc::clone(&ready);
    let onboarding = Arc::new(AtomicBool::new(false));
    let daemon_onboarding = Arc::clone(&onboarding);
    let store = PcStore::new(&home);
    autostart::settle(&store);
    let daemon = runtime.spawn(daemon::serve(
        home,
        lock,
        Some(move || daemon_onboarding.store(true, Ordering::SeqCst)),
        move || daemon_ready.store(true, Ordering::SeqCst),
        async {
            let _ = quitting.await;
        },
    ));
    let mut watch = Watch {
        ready,
        onboarding,
        quit: Some(quit),
        shown: None,
        tried: false,
    };
    let looped = dotori_native::run_tray_loop(POLL, || !daemon.is_finished() && watch.tick());
    drop(watch.shown.take());
    if let Some(quit) = watch.quit.take()
        && !daemon.is_finished()
    {
        let _ = quit.send(());
        if let Ok(Some(open)) = store.door(door::DAEMON) {
            let _ = store.close_door(door::DAEMON, &open);
        }
    }
    let stopped = runtime
        .block_on(daemon)
        .unwrap_or_else(|error| Err(error.to_string()));
    looped.and(stopped)
}

struct Items {
    chat: MenuItem,
    settings: MenuItem,
    quit: MenuItem,
    shown: (String, Language),
}

impl Items {
    fn follow(&mut self, tray: &TrayIcon) {
        let now = (identity::name(), language::current());
        if now == self.shown {
            return;
        }
        let words = &words().common;
        if let Err(error) = tray.set_tooltip(Some(&now.0)) {
            eprintln!("dotori: the tray keeps its old name: {error}");
        }
        self.chat.set_text(words.open_chat);
        self.settings.set_text(words.settings);
        self.quit.set_text(words.quit);
        self.shown = now;
    }
}

struct Watch {
    ready: Arc<AtomicBool>,
    onboarding: Arc<AtomicBool>,
    quit: Option<oneshot::Sender<()>>,
    shown: Option<(TrayIcon, Items)>,
    tried: bool,
}

impl Watch {
    fn tick(&mut self) -> bool {
        let walking = self.onboarding.load(Ordering::SeqCst);
        if !self.tried && (self.ready.load(Ordering::SeqCst) || walking) {
            self.tried = true;
            if walking {
                open("onboarding");
            }
            match tray() {
                Ok(made) => self.shown = Some(made),
                Err(error) => eprintln!("dotori: no tray icon: {error}"),
            }
        }
        let Some((tray, items)) = &mut self.shown else {
            return true;
        };
        items.follow(tray);
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if opens_chat(&event) {
                open("window");
            }
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == *items.chat.id() {
                open("window");
            } else if event.id == *items.settings.id() {
                open("settings");
            } else if event.id == *items.quit.id()
                && let Some(quit) = self.quit.take()
            {
                items.quit.set_enabled(false);
                let _ = quit.send(());
            }
        }
        true
    }
}

fn opens_chat(event: &TrayIconEvent) -> bool {
    matches!(
        event,
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        }
    )
}

fn tray() -> Result<(TrayIcon, Items), String> {
    let words = &words().common;
    let chat = MenuItem::new(words.open_chat, true, None);
    let settings = MenuItem::new(words.settings, true, None);
    let quit = MenuItem::new(words.quit, true, None);
    let menu = Menu::new();
    menu.append_items(&[&chat, &settings, &quit])
        .map_err(|error| error.to_string())?;
    let icon = tray_picture()?;
    let name = identity::name();
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip(&name)
        .with_icon(icon)
        .build()
        .map_err(|error| error.to_string())?;
    let items = Items {
        chat,
        settings,
        quit,
        shown: (name, language::current()),
    };
    Ok((tray, items))
}

/// Starts another dotori process that shows `command`, such as the settings window.
pub(crate) fn open(command: &str) {
    launch(&[command]);
}

/// Starts dotori with its tray, as a window does when it finds dotori not running.
pub(crate) fn start() {
    launch(&[]);
}

fn launch(arguments: &[&str]) {
    if cfg!(test) {
        return;
    }
    let started =
        env::current_exe().and_then(|exe| dotori_native::command(exe).args(arguments).spawn());
    match started {
        Ok(mut child) => {
            thread::spawn(move || child.wait());
        }
        Err(error) => eprintln!("dotori: cannot start {arguments:?}: {error}"),
    }
}

/// The acorn as the tray shows it.
pub(crate) fn tray_picture() -> Result<Icon, String> {
    Icon::from_rgba(app_icon::rgba(ICON_SIZE), ICON_SIZE, ICON_SIZE)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "tray.test.rs"]
mod tests;
