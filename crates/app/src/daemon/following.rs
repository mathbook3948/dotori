//! Following the settings file while the daemon runs, and listening for the other PCs as it asks.
//! The daemon is also what stops the other PCs again once an invite that let them is over, since
//! the window that made the invite may be closed by then.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::now;
use dotori_link::window::Persona;
use tokio::sync::watch;
use tokio::time;

use crate::home::Home;
use crate::identity::Identity;
use crate::live;
use crate::page::Maker;
use crate::page::Page;
use crate::peers;
use crate::settings::Settings;

const FOLLOW_EVERY: Duration = Duration::from_millis(500);
const ADDRESS_EVERY: u32 = 6;
const REBIND_TRIES: u32 = 20;
const REBIND_WAIT: Duration = Duration::from_millis(50);

pub(super) async fn follow_settings(
    home: Home,
    mut seen: Option<i64>,
    hub: Option<Arc<Hub>>,
    persona: watch::Sender<Persona>,
) {
    let mut ticks = 0_u32;
    let mut maker = Maker::default();
    let mut opened = None;
    loop {
        time::sleep(FOLLOW_EVERY).await;
        ticks = ticks.wrapping_add(1);
        let looking = home.clone();
        let for_hub = hub.is_some();
        let Ok(looked) = tokio::task::spawn_blocking(move || {
            look_at_settings(&looking, seen, ticks, for_hub, maker)
        })
        .await
        else {
            maker = Maker::default();
            continue;
        };
        maker = looked.maker;
        let changed = looked.changes != seen;
        seen = looked.changes;
        if let Some(now) = looked.persona {
            persona.send_replace(now);
        }
        if let (Some(hub), Some(settings)) = (&hub, looked.settings) {
            let door = settings.as_ref().ok().map(peers::door);
            if changed || door != opened {
                listen_when_asked(&home, hub, settings).await;
                opened = door;
            } else if let Ok(settings) = settings {
                hub.set_address(peers::advertised(&settings));
            }
        }
    }
}

struct Looked {
    changes: Option<i64>,
    persona: Option<Persona>,
    settings: Option<Result<Settings, String>>,
    maker: Maker,
}

fn look_at_settings(
    home: &Home,
    seen: Option<i64>,
    ticks: u32,
    for_hub: bool,
    mut maker: Maker,
) -> Looked {
    if ticks.is_multiple_of(ADDRESS_EVERY)
        && let Err(error) = peers::close_opened_reach(home, now())
    {
        eprintln!("dotori: the other PCs can still reach this one: {error}");
    }
    let changes = crate::settings::changes(&home.settings());
    let changed = changes != seen;
    if changed {
        live::take_settings(home);
    }
    let wanted = for_hub && (changed || ticks.is_multiple_of(ADDRESS_EVERY));
    let settings = wanted.then(|| Settings::load(&home.settings()));
    if let Some(Ok(settings)) = &settings {
        make_page(home, settings, &mut maker);
    }
    Looked {
        changes,
        persona: changed
            .then(|| Settings::load(&home.settings()).ok())
            .flatten()
            .map(|settings| {
                let language = crate::language::kept_in(&settings);
                Identity::of(settings).persona(language)
            }),
        settings,
        maker,
    }
}

fn make_page(home: &Home, settings: &Settings, maker: &mut Maker) {
    let Some(error) = maker.look(settings.opens_to_browsers()) else {
        return;
    };
    eprintln!("dotori: no page for browsers: {error}");
    if Page::of_this_build().folder().is_none()
        && let Err(error) = peers::let_browsers(home, false)
    {
        eprintln!("dotori: browsers are still let in: {error}");
    }
}

async fn listen_when_asked(home: &Home, hub: &Arc<Hub>, settings: Result<Settings, String>) {
    let listened = match settings {
        Ok(settings) => {
            hub.set_address(peers::advertised(&settings));
            let door = peers::door(&settings);
            let wanted = peers::listen(&door);
            let serves = door.page.is_some();
            hub.set_door(door);
            let listened = listen_at(hub, wanted).await;
            peers::keep_web(home, serves, &listened);
            listened
        }
        Err(error) => Err(error),
    };
    if let Err(error) = listened {
        eprintln!("dotori: the other PCs cannot reach this one: {error}");
    }
}

async fn listen_at(hub: &Arc<Hub>, wanted: Option<SocketAddr>) -> Result<(), String> {
    let Some(wanted) = wanted else {
        hub.stop_listening();
        return Ok(());
    };
    if hub.listening().is_some() {
        return Ok(());
    }
    let mut tries = REBIND_TRIES;
    loop {
        match hub.listen_at(wanted).await {
            Ok(_) => return Ok(()),
            Err(_) if tries > 0 => {
                tries -= 1;
                time::sleep(REBIND_WAIT).await;
            }
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
#[path = "following.test.rs"]
mod tests;
