//! The About section of the settings: the version, the data folder, and fetching and starting a
//! newer dotori.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use gpui::App;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;

use super::SettingsView;
use crate::about;
use crate::home::Home;
use crate::releases;
use crate::releases::Installer;
use crate::releases::Release;
use crate::releases::Unfetched;
use crate::update;
use crate::update::Updated;
use crate::window::focus::TabStopExt;
use crate::window::form;
use crate::window::icons::FOLDER_ICON;
use crate::window::icons::OPEN_ICON;
use crate::window::line::Elide;
use crate::window::line::line;
use crate::window::parts::icon_button;
use crate::window::parts::link;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::GROUP_GAP;
use crate::words::facts;
use crate::words::words;

impl SettingsView {
    pub(super) fn ask_for_update(&mut self, cx: &mut Context<Self>) {
        self.newer = Newer::Asking;
        let ask = self.ask_releases;
        self.updating = Some(cx.spawn(async move |view, cx| {
            let found = cx
                .background_spawn(async move {
                    dotori_native::own_program()
                        .ok()
                        .and_then(|program| ask(&program))
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.newer = match found {
                    Some(release) => Newer::Out(release, Fetch::Ready),
                    None => Newer::Latest,
                };
                cx.notify();
            });
        }));
    }

    fn update_now(&mut self, cx: &mut Context<Self>) {
        let Newer::Out(release, fetch) = &mut self.newer else {
            return;
        };
        if *fetch == Fetch::Updating {
            return;
        }
        let Some(installer) = release.installer.clone() else {
            cx.open_url(&release.page);
            return;
        };
        *fetch = Fetch::Updating;
        self.got.store(0, Ordering::Relaxed);
        cx.notify();
        let (home, install, got) = (self.home.clone(), self.install, Arc::clone(&self.got));
        self.updating = Some(cx.spawn(async move |view, cx| {
            let installing = cx.background_spawn(async move {
                let program = dotori_native::own_program()
                    .map_err(|error| Unfetched::Failed(error.to_string()))?;
                install(&home, &program, &installer, &|so_far| {
                    got.store(so_far, Ordering::Relaxed);
                })
            });
            let showing = cx.spawn({
                let view = view.clone();
                async move |cx| {
                    loop {
                        cx.background_executor().timer(PROGRESS_EVERY).await;
                        let shown = view.update(cx, |view, cx| {
                            cx.notify();
                            matches!(view.newer, Newer::Out(_, Fetch::Updating))
                        });
                        if !matches!(shown, Ok(true)) {
                            return;
                        }
                    }
                }
            });
            let installed = installing.await;
            drop(showing);
            let _ = view.update(cx, |view, cx| {
                let Newer::Out(release, fetch) = &mut view.newer else {
                    return;
                };
                *fetch = match installed {
                    Ok(Updated::Restarting) => Fetch::Updating,
                    Ok(Updated::ByHand(path)) => {
                        (view.open_file)(&path, cx);
                        Fetch::Ready
                    }
                    Err(Unfetched::Unverified) => {
                        eprintln!(
                            "dotori: the release's signed checksums do not vouch for the installer"
                        );
                        cx.open_url(&release.page);
                        Fetch::Failed
                    }
                    Err(Unfetched::Failed(error)) => {
                        eprintln!("dotori: the new version did not go in: {error}");
                        Fetch::Failed
                    }
                };
                cx.notify();
            });
        }));
    }

    fn update_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let Newer::Out(release, fetch) = &self.newer else {
            return None;
        };
        let said = &words().settings;
        let updating = *fetch == Fetch::Updating;
        let button = div()
            .id("about-update")
            .debug_selector(|| "about-update".to_owned())
            .flex_none()
            .relative()
            .overflow_hidden()
            .px_4()
            .py_2()
            .rounded_md()
            .font_weight(FontWeight::SEMIBOLD);
        let button = if updating {
            let size = release
                .installer
                .as_ref()
                .map_or(0, |installer| installer.size);
            button
                .bg(theme.line)
                .text_color(theme.text)
                .child(
                    div()
                        .debug_selector(|| "about-update-filled".to_owned())
                        .absolute()
                        .top_0()
                        .left_0()
                        .bottom_0()
                        .w(relative(filled(self.got.load(Ordering::Relaxed), size)))
                        .bg(theme.text)
                        .opacity(FILL_OPACITY),
                )
                .child(div().relative().child(said.update))
        } else {
            button
                .main_button(theme)
                .child(said.update)
                .cursor_pointer()
                .hover(|button| button.opacity(0.9))
                .in_tab_order(theme)
                .on_click(cx.listener(|view, _, _, cx| view.update_now(cx)))
        };
        let end = div()
            .flex()
            .items_center()
            .gap_4()
            .when(*fetch == Fetch::Failed, |end| {
                end.child(
                    div()
                        .debug_selector(|| "about-update-failed".to_owned())
                        .flex_none()
                        .text_color(theme.danger)
                        .child(said.update_failed),
                )
            })
            .child(button);
        Some(form::filled(
            theme,
            div()
                .flex()
                .items_center()
                .min_h(px(form::FIELD_HEIGHT))
                .gap_5()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_weight(FontWeight::MEDIUM)
                        .child(facts(said.update_out, &[&release.version])),
                )
                .child(link(
                    theme,
                    "about-changes",
                    said.update_changes,
                    release.page.clone(),
                ))
                .child(end),
        ))
    }

    pub(super) fn about_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let said = &words().settings;
        let notices = dotori_native::own_program()
            .ok()
            .and_then(|program| about::notices(&program))
            .map(|path| {
                form::row_beside(
                    theme,
                    said.notices,
                    icon_button("about-notices", OPEN_ICON, said.notices_open, theme)
                        .in_tab_order(theme)
                        .on_click(move |_, _, cx| cx.open_with_system(&path)),
                    [],
                )
            });
        let root = self.home.root.clone();
        let home_folder = form::row_beside(
            theme,
            said.home_folder,
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .debug_selector(|| "about-home".to_owned())
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .justify_end()
                        .text_color(theme.muted)
                        .child(line(root.display().to_string()).elide(Elide::Path)),
                )
                .child(
                    icon_button("about-home-open", FOLDER_ICON, said.home_folder_open, theme)
                        .in_tab_order(theme)
                        .on_click(move |_, _, cx| cx.open_with_system(&root)),
                ),
            [],
        );
        let rows = [
            Some(home_folder),
            Some(form::row_beside(
                theme,
                said.license,
                div().text_color(theme.muted).child(about::LICENSE),
                [],
            )),
            notices,
            Some(form::row_beside(
                theme,
                said.source,
                link(theme, "about-source", about::source_shown(), about::SOURCE),
                [],
            )),
            Some(form::row_beside(
                theme,
                said.issues,
                icon_button("about-issues", OPEN_ICON, said.issues_open, theme)
                    .in_tab_order(theme)
                    .on_click(|_, _, cx| cx.open_url(about::ISSUES)),
                [],
            )),
        ];
        div()
            .flex()
            .flex_col()
            .gap(px(GROUP_GAP))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .pt_6()
                    .child(self.about_picture.clone())
                    .child(
                        div()
                            .mt_2()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(about::NAME),
                    )
                    .child(
                        div()
                            .debug_selector(|| "about-version".to_owned())
                            .text_sm()
                            .text_color(theme.muted)
                            .child(about::VERSION),
                    ),
            )
            .children(self.update_card(theme, cx))
            .child(form::filled(
                theme,
                form::rows(theme, rows.into_iter().flatten()),
            ))
    }
}

/// What the About page knows of a newer dotori.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Newer {
    /// GitHub was not asked yet.
    Unasked,
    Asking,
    /// No newer dotori is out, or GitHub could not be reached.
    Latest,
    Out(Release, Fetch),
}

/// How far the owner got with putting the newer dotori in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fetch {
    Ready,
    /// The installer is on its way and readied, and dotori is told to quit. Once it does, the
    /// window closes and the new version starts.
    Updating,
    Failed,
}

pub(super) type AskReleases = fn(&Path) -> Option<Release>;

pub(super) type Install = fn(&Home, &Path, &Installer, &dyn Fn(u64)) -> Result<Updated, Unfetched>;

pub(super) type OpenFile = fn(&Path, &mut App);

pub(super) const ASK_RELEASES: AskReleases = if cfg!(test) {
    |_| None
} else {
    releases::check
};

const PROGRESS_EVERY: Duration = Duration::from_millis(100);

const FILL_OPACITY: f32 = 0.22;

pub(super) const INSTALL: Install = if cfg!(test) {
    |_, _, _, _| Err(Unfetched::Failed(String::from("tests install nothing")))
} else {
    update::install
};

pub(super) const OPEN_FILE: OpenFile = if cfg!(test) {
    |_, _| {}
} else {
    |path, cx| cx.open_with_system(path)
};

pub(super) fn filled(got: u64, size: u64) -> f32 {
    if size == 0 {
        return 0.;
    }
    (got as f64 / size as f64).clamp(0., 1.) as f32
}
