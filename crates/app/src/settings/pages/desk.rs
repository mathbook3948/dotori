//! What the settings window calls general: its look, the language, the time zone, the browser and
//! what starts by itself. A build without windows has no look and never starts at login.

use std::path::Path;
use std::path::PathBuf;

use dotori_core::clock::now_ms;
use dotori_link::window::SettingsOption;
use dotori_link::window::SettingsPart;
use dotori_link::window::SettingsRow;
use dotori_link::window::SettingsValue;

use crate::routines::Routines;
use crate::settings::BrowserSettings;
use crate::settings::COMMANDS_ASK;
use crate::settings::Settings;
use crate::settings::choices::browser_file;
use crate::settings::choices::zone_cities;
use crate::settings::choices::zones;
use crate::words::words;

use super::LANGUAGE;
use super::Pages;
use super::language_row;
use super::rows::option;
use super::rows::row;
use super::rows::text;
use super::set;

const ZONE: &str = "zone";
const CHECKS_IN: &str = "checks-in";
const BROWSER: &str = "browser";
const COMMANDS: &str = "commands";
const PATH_LONGEST: u32 = 4096;
const ON: &str = "on";

impl Pages {
    pub(super) fn desk_rows(&self, settings: &Settings) -> Vec<SettingsRow> {
        let said = &words().settings;
        let mut rows = look_rows(settings);
        rows.push(language_row(self.path()));
        let routines = Routines::of(&self.home);
        let zone = routines.zone_name().ok().flatten();
        rows.push(SettingsRow {
            under: Some(said.zone_about.to_owned()),
            ..row(
                ZONE,
                said.zone_title,
                SettingsValue::Choice {
                    blank: zone.clone().unwrap_or_default(),
                    chosen: zone.unwrap_or_default(),
                    options: zones()
                        .into_iter()
                        .map(|zone| SettingsOption {
                            also: zone_cities(&zone.value).to_owned(),
                            usual: zone.default,
                            ..option(&zone.value, &zone.label)
                        })
                        .collect(),
                    longest: None,
                },
            )
        });
        rows.push(row(
            CHECKS_IN,
            said.checks_in,
            SettingsValue::Switch {
                on: routines.checks_in().unwrap_or(true),
            },
        ));
        let shown = |path: &Path| path.display().to_string();
        let browser = settings
            .browser
            .as_ref()
            .and_then(|browser| browser.path.as_deref())
            .map(shown)
            .unwrap_or_default();
        let found = dotori_mcp::browser::automatic(&self.home.chrome())
            .map(|path| shown(&path))
            .unwrap_or_default();
        rows.push(row(
            BROWSER,
            said.browser_title,
            text(browser, PATH_LONGEST, &found),
        ));
        rows.extend(login_row(self.store()));
        rows.push(row(
            COMMANDS,
            said.commands_alone,
            SettingsValue::Switch {
                on: !settings.commands_ask,
            },
        ));
        rows
    }

    pub(super) fn set_desk(&self, row: &str, value: &str) -> Result<(), String> {
        match row {
            LANGUAGE => set(self.path(), SettingsPart::General, row, value, None),
            ZONE => {
                Routines::of(&self.home).set_zone((!value.is_empty()).then_some(value), now_ms())
            }
            CHECKS_IN => Routines::of(&self.home).set_checks_in(value == ON, now_ms()),
            BROWSER => {
                let typed = PathBuf::from(browser_file(value));
                let none = typed.as_os_str().is_empty();
                if !none && !(typed.is_absolute() && typed.is_file()) {
                    return Err(words().settings.browser_not_a_file.to_owned());
                }
                Settings::change_part(self.path(), BROWSER, |settings| {
                    settings.browser = (!none).then_some(BrowserSettings { path: Some(typed) });
                })
            }
            COMMANDS => Settings::change_part(self.path(), COMMANDS_ASK, |settings| {
                settings.commands_ask = value != ON;
            }),
            _ => self.set_window(row, value),
        }
    }
}

#[cfg(feature = "window")]
mod of_window {
    use dotori_link::window::SettingsRow;
    use dotori_link::window::SettingsValue;
    use dotori_link::window::ThemeOption;
    use dotori_link::window::ThemeSide;

    use crate::autostart;
    use crate::pc_store::PcStore;
    use crate::settings::Settings;
    use crate::window::theme;
    use crate::window::theme::Look;
    use crate::window::theme::Theme;
    use crate::words::words;

    use super::super::Pages;
    use super::super::rows::option;
    use super::super::rows::row;
    use super::ON;

    const THEME: &str = "theme";
    const LOOK: &str = "look";
    const LOGIN: &str = "login";
    const WINDOW: &str = "window";

    pub(super) fn look_rows(settings: &Settings) -> Vec<SettingsRow> {
        let said = &words().settings;
        let common = &words().common;
        let chosen = settings.window.clone().unwrap_or_default();
        let named = chosen.theme.unwrap_or_default();
        let theme = theme::names()
            .find(|name| *name == named)
            .or_else(|| theme::names().next())
            .unwrap_or_default();
        let look = Look::named(chosen.look.as_deref().unwrap_or_default());
        let options = theme::names()
            .filter_map(|name| {
                let (light, dark) = theme::named(name)?;
                Some(ThemeOption {
                    id: name.to_owned(),
                    label: (common.theme)(name).to_owned(),
                    light: side(&light),
                    dark: side(&dark),
                })
            })
            .collect();
        vec![
            SettingsRow {
                under: theme::overridden().then(|| said.theme_overridden.to_owned()),
                ..row(
                    THEME,
                    said.theme,
                    SettingsValue::Themes {
                        chosen: theme.to_owned(),
                        options,
                    },
                )
            },
            row(
                LOOK,
                said.look,
                SettingsValue::Track {
                    chosen: look.name().to_owned(),
                    options: vec![
                        option(Look::System.name(), common.follow_system),
                        option(Look::Light.name(), common.light),
                        option(Look::Dark.name(), common.dark),
                    ],
                },
            ),
        ]
    }

    fn side(theme: &Theme) -> ThemeSide {
        ThemeSide {
            canvas: theme::written(theme.canvas),
            line: theme::written(theme.line),
            primary: theme::written(theme.primary),
        }
    }

    pub(super) fn login_row(store: &PcStore) -> Option<SettingsRow> {
        let on = store.starts_at_login().unwrap_or(true);
        Some(row(
            LOGIN,
            words().settings.start_at_login,
            SettingsValue::Switch { on },
        ))
    }

    impl Pages {
        pub(super) fn set_window(&self, row: &str, value: &str) -> Result<(), String> {
            let known = match row {
                THEME => theme::names().any(|name| name == value),
                LOOK => Look::named(value).name() == value,
                LOGIN => {
                    return autostart::choose(self.store(), value == ON).map_err(|error| {
                        eprintln!("dotori: the start at login stays as it was: {error}");
                        words().settings.start_at_login_failed.to_owned()
                    });
                }
                _ => false,
            };
            if !known {
                return Err(words().settings.not_on_phone.to_owned());
            }
            Settings::change_part(self.path(), WINDOW, |settings| {
                let mut window = settings.window.take().unwrap_or_default();
                if row == THEME {
                    window.theme = Some(value.to_owned());
                } else {
                    window.look = Some(value.to_owned());
                }
                settings.window = Some(window);
            })
        }
    }
}

#[cfg(not(feature = "window"))]
mod of_window {
    use dotori_link::window::SettingsRow;

    use crate::pc_store::PcStore;
    use crate::settings::Settings;
    use crate::words::words;

    use super::super::Pages;

    pub(super) fn look_rows(_: &Settings) -> Vec<SettingsRow> {
        Vec::new()
    }

    pub(super) fn login_row(_: &PcStore) -> Option<SettingsRow> {
        None
    }

    impl Pages {
        pub(super) fn set_window(&self, _: &str, _: &str) -> Result<(), String> {
            Err(words().settings.not_on_phone.to_owned())
        }
    }
}

use of_window::login_row;
use of_window::look_rows;
