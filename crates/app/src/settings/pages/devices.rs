//! The devices part: this PC to the owner's other devices, the invite for a new one, and the
//! devices linked so far.

use std::path::Path;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::time::Duration;

use dotori_core::lock::locked;
use dotori_link::window::ConnectorStatus;
use dotori_link::window::ConnectorTone;
use dotori_link::window::DeviceInvite;
use dotori_link::window::DeviceLink;
use dotori_link::window::DevicesNote;
use dotori_link::window::InviteWay;
use dotori_link::window::LinkedDevice;
use dotori_link::window::QrPicture;
use dotori_link::window::SettingsPart;
use dotori_link::window::SettingsRow;
use dotori_link::window::SettingsValue;

use crate::home::Home;
use crate::joining::shown_name;
use crate::pc_store::Web;
use crate::peers;
use crate::peers::Route;
use crate::qr::Modules;
use crate::settings::PC_NAME_LONGEST;
use crate::settings::Settings;
use crate::settings::devices::Devices;
use crate::settings::devices::Guest;
use crate::settings::devices::Linked;
use crate::words::words;

use super::PC;
use super::count;
use super::rows::option;
use super::rows::row;
use super::rows::text;

const REACH: &str = "reach";
const WEB: &str = "web";
const WEB_ADDRESS: &str = "web_address";
const DEVICES: &str = "devices";
const ON: &str = "on";
const APP: &str = "app";
const BROWSER: &str = "browser";
const TAILSCALE: &str = "tailscale";
const LOCAL: &str = "local";
const LOOK_AGAIN: Duration = Duration::from_secs(2);

pub(super) struct DevicesPart {
    home: Home,
    open: Mutex<Option<Devices>>,
}

impl DevicesPart {
    pub(super) fn new(home: &Home) -> Self {
        Self {
            home: home.clone(),
            open: Mutex::default(),
        }
    }

    fn with<T>(&self, settings: &Settings, then: impl FnOnce(&mut Devices) -> T) -> T {
        let mut open: MutexGuard<'_, Option<Devices>> = locked(&self.open);
        let devices = open.get_or_insert_with(|| Devices::new(self.home.clone(), settings.clone()));
        then(devices)
    }

    /// Waits a little while an invite is open, so the page shows the device that takes it, and
    /// says whether one still is.
    pub(super) fn settle(&self) -> bool {
        let invited = locked(&self.open)
            .as_ref()
            .is_some_and(|devices| devices.invite.is_some());
        if invited {
            std::thread::sleep(LOOK_AGAIN);
        }
        invited
    }

    pub(super) fn rows(&self, settings: &Settings) -> Vec<SettingsRow> {
        self.with(settings, |devices| {
            devices.reload();
            rows(settings, devices)
        })
    }

    pub(super) fn set(&self, path: &Path, row: &str, value: &str) -> Result<(), String> {
        if row == PC {
            return super::set(path, SettingsPart::General, PC, value, None);
        }
        let settings = Settings::load(path)?;
        self.with(&settings, |devices| {
            devices.reload();
            match (row, value) {
                (REACH, value) => devices.set_reachable(value == ON),
                (WEB, value) => devices.set_browsers(value == ON),
                ("invite", _) => {
                    devices.make_invite();
                }
                ("revoke", _) => devices.revoke(),
                ("guest", APP) => {
                    devices.choose_guest(Guest::App);
                }
                ("guest", BROWSER) => {
                    devices.choose_guest(Guest::Browser);
                }
                ("way", TAILSCALE) => {
                    devices.choose_via(Route::Tailscale);
                }
                ("way", LOCAL) => {
                    devices.choose_via(Route::Local);
                }
                ("remove", key) => devices.remove(key),
                _ => return Err(words().settings.not_on_phone.to_owned()),
            }
            Ok(())
        })
    }
}

fn rows(settings: &Settings, devices: &Devices) -> Vec<SettingsRow> {
    let words = &words().pcs;
    let name = settings.pc.as_ref().and_then(|pc| pc.name.clone());
    let mut rows = vec![
        SettingsRow {
            under: Some(words.name_hint.to_owned()),
            ..row(
                PC,
                words.name_title,
                text(
                    name.unwrap_or_default(),
                    count(PC_NAME_LONGEST),
                    &peers::unnamed(),
                ),
            )
        },
        row(
            REACH,
            words.reach_title,
            SettingsValue::Switch {
                on: devices.reachable(),
            },
        ),
    ];
    if devices.offers_web() {
        let on = devices.opens_to_browsers();
        let warned = |text: &str| {
            Some(ConnectorStatus {
                tone: ConnectorTone::Warn,
                text: text.to_owned(),
                needs_login: false,
            })
        };
        rows.push(SettingsRow {
            under: (on && devices.web == Web::Waiting).then(|| words.web_waiting.to_owned()),
            status: match devices.web {
                Web::Open if on && devices.reaches.is_empty() => warned(words.web_nowhere),
                Web::Failed if on => warned(words.web_failed),
                _ => None,
            },
            ..row(WEB, words.web_title, SettingsValue::Switch { on })
        });
        if let Some(reach) = devices.web_reach() {
            rows.push(SettingsRow {
                status: match reach.route {
                    Route::Local => warned(words.web_unsafe),
                    Route::Tailscale => None,
                },
                ..row(
                    WEB_ADDRESS,
                    words.web_address,
                    SettingsValue::Copied {
                        text: format!("http://{}", reach.address),
                    },
                )
            });
        }
    }
    rows.push(linked(devices));
    rows
}

fn linked(devices: &Devices) -> SettingsRow {
    let items = devices.book.peers.iter().map(|peer| {
        let (state, link) = devices.state_of(peer);
        LinkedDevice {
            id: peer.public_key.clone(),
            name: shown_name(&peer.name, &peer.device),
            address: peer.address.clone().unwrap_or_default(),
            browser: peers::is_browser(peer),
            state,
            link: match link {
                Linked::Now => DeviceLink::Linked,
                Linked::Away => DeviceLink::Away,
                Linked::OtherVersion => DeviceLink::OtherVersion,
            },
        }
    });
    row(
        DEVICES,
        "",
        SettingsValue::Devices {
            items: items.collect(),
            invite: devices
                .invite
                .as_ref()
                .map(|(code, until)| Box::new(invite(devices, code.expose(), *until))),
            note: devices.note.clone().map(|note| match note {
                Ok(text) => DevicesNote { text, good: true },
                Err(text) => DevicesNote { text, good: false },
            }),
        },
    )
}

fn invite(devices: &Devices, code: &str, until: u64) -> DeviceInvite {
    let words = &words().pcs;
    let route = |route: Route| match route {
        Route::Tailscale => (TAILSCALE, words.tailscale_route),
        Route::Local => (LOCAL, words.local_route),
    };
    DeviceInvite {
        code: code.to_owned(),
        qr: Modules::of(code).map(|modules| QrPicture {
            side: count(modules.whole()),
            path: modules.drawn(),
        }),
        said: devices.invite_left(until),
        guest: match devices.guest() {
            Guest::App => APP.to_owned(),
            Guest::Browser => BROWSER.to_owned(),
        },
        guests: if devices.picks_guest() {
            vec![
                option(APP, words.for_app),
                option(BROWSER, words.for_browser),
            ]
        } else {
            Vec::new()
        },
        way: devices
            .picked()
            .map(|picked| route(picked).0.to_owned())
            .unwrap_or_default(),
        ways: devices
            .reaches
            .iter()
            .map(|reach| {
                let (id, label) = route(reach.route);
                InviteWay {
                    id: id.to_owned(),
                    label: label.to_owned(),
                    address: reach.address.clone(),
                }
            })
            .collect(),
    }
}

#[cfg(test)]
#[path = "devices.test.rs"]
mod tests;
