//! The site icons of the connectors: looked up once per site, kept, and shown beside each one.

use std::collections::HashMap;
use std::path::PathBuf;

use dotori_mcp::relay::State;
use gpui::Context;
use gpui::prelude::*;

use crate::settings::RelaySettings;
use crate::site_icons;
use crate::site_icons::Kept;
use crate::site_icons::Source;
use crate::window::icons::preset_icon;
use crate::window::skeleton::Awaited;
use crate::window::table::Mark;
use crate::words::connectors::PRESETS;

use super::super::SettingsView;
use super::super::sections::Section;
use super::origin_of;

impl SettingsView {
    pub(in crate::window::settings) fn connector_icon_sources(
        &self,
        server: &RelaySettings,
    ) -> Vec<Source> {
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

    pub(in crate::window::settings) fn connector_mark(&self, server: &RelaySettings) -> Mark {
        if let Some(preset) = PRESETS.iter().find(|preset| preset.name == server.name) {
            return Mark::Icon(preset_icon(preset.name));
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

    pub(in crate::window::settings) fn site_icon(
        &self,
        source: &Source,
    ) -> Awaited<Option<PathBuf>> {
        match self.site_icons.get(source) {
            Some(icon) => Awaited::Known(icon.clone()),
            None if self.site_icons_task.is_some() => Awaited::Reading,
            None => Awaited::Known(None),
        }
    }

    pub(in crate::window::settings) fn look_up_site_icons(&mut self, cx: &mut Context<Self>) {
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

    pub(in crate::window::settings) fn keep_site_icons(
        &mut self,
        kept: HashMap<Source, Option<PathBuf>>,
        cx: &mut Context<Self>,
    ) {
        let mut icons = self.site_icons.clone();
        icons.extend(kept);
        self.show_site_icons(icons, cx);
    }

    pub(in crate::window::settings) fn show_site_icons(
        &mut self,
        icons: HashMap<Source, Option<PathBuf>>,
        cx: &mut Context<Self>,
    ) {
        if self.site_icons != icons {
            self.site_icons = icons;
            cx.notify();
        }
    }
}
