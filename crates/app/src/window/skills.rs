//! The skills page: the skills dotori kept, in one table, and one skill's
//! text, files and the ways to change or remove it. Nothing here reads the disk on the drawing
//! thread, and a change goes through the store that replicates it to the other PCs.

use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dotori_core::clock::now_ms;
use dotori_link::window::Hinted;
use dotori_link::window::SkillFile;
use dotori_link::window::SkillList;
use dotori_link::window::SkillPage;
use dotori_link::window::SkillRow;
use dotori_mcp::skills;
use dotori_mcp::skills::Broken;
use dotori_mcp::skills::Listing;
use dotori_mcp::skills::Refusal;
use dotori_mcp::skills::Skill;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::Focusable;
use gpui::Hsla;
use gpui::ScrollHandle;
use gpui::SharedString;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::accounts;
use crate::home::Home;
use crate::site_icons;
use crate::site_icons::Kept;
use crate::site_icons::Source;
use crate::skills::Skills;
use crate::vault::Vault;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folding;
use crate::window::form;
use crate::window::icons::SKILL_ICON;
use crate::window::input::TextInput;
use crate::window::pages::SearchField;
use crate::window::pages::finds;
use crate::window::pages::search_field;
use crate::window::parts::empty_state;
use crate::window::parts::prose;
use crate::window::select::Selection;
use crate::window::skeleton::Awaited;
use crate::window::skeleton::Skeleton;
use crate::window::surface::framed;
use crate::window::surface::hairline;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Mark;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::words::words;

mod detail;
mod editing;

const REFRESH: Duration = Duration::from_secs(5);
const FILES: f32 = 72.;
const BODY_RADIUS: f32 = 8.;

type ReadIcons = fn(&Path, &[Source]) -> bool;

/// Asks the page's card to offer the skill `name` for removing in a modal. `base` is the
/// fingerprint of the skill as the owner was looking at it, which the removal must still find.
#[derive(Clone)]
pub(crate) struct ForgetSkill {
    pub(crate) name: String,
    pub(crate) base: String,
}

/// Asks the page's card whether a changed text may be let go, before the page goes on to `then`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DiscardEdit {
    pub(crate) then: AfterEdit,
}

/// Where the skill's page goes once the text being changed is let go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum AfterEdit {
    /// The skill's text, as it was.
    Read,
    /// The list of skills.
    List,
    /// The conversation, with the skill's text as it was.
    Chat,
}

struct Edit {
    id: u64,
    field: Entity<TextInput>,
    refused: Option<String>,
    saving: bool,
    save_again: bool,
}

struct Detail {
    skill: Skill,
    base: String,
    viewing: Folding<()>,
    edit: Option<Edit>,
    focus_edit: bool,
    copied: bool,
    _uncopy: Option<Task<()>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Shelf {
    listing: Listing,
    icons: HashMap<String, Awaited<Option<PathBuf>>>,
}

impl Shelf {
    fn read(folder: &Path, icons: &Path, asked: bool) -> Self {
        let listing = skills::list(folder);
        let icons = kept_icons(icons, &listing, asked);
        Self { listing, icons }
    }

    fn after(mut self, earlier: Option<&Self>) -> Self {
        if let Some(earlier) = earlier {
            for (origin, icon) in &mut self.icons {
                if *icon == Awaited::Reading
                    && let Some(known @ Awaited::Known(_)) = earlier.icons.get(origin)
                {
                    *icon = known.clone();
                }
            }
        }
        self
    }

    fn named(&self, name: &str) -> Option<&Skill> {
        self.listing.skills.iter().find(|skill| skill.name == name)
    }

    fn mark(&self, skill: &Skill) -> Option<Mark> {
        let origin = skill.origin.as_deref()?;
        Some(Mark::looked_up(
            self.icons
                .get(origin)
                .cloned()
                .unwrap_or(Awaited::Known(None)),
            &accounts::host(origin),
        ))
    }
}

fn origins(listing: &Listing) -> Vec<String> {
    let mut origins: Vec<String> = listing
        .skills
        .iter()
        .filter_map(|skill| skill.origin.clone())
        .collect();
    origins.sort();
    origins.dedup();
    origins
}

fn kept_icons(
    folder: &Path,
    listing: &Listing,
    asked: bool,
) -> HashMap<String, Awaited<Option<PathBuf>>> {
    origins(listing)
        .into_iter()
        .map(|origin| {
            let icon = match site_icons::kept(folder, &Source::Site(origin.clone())) {
                Kept::Icon(icon) => Awaited::Known(Some(icon)),
                Kept::Due if !asked => Awaited::Reading,
                Kept::Nothing | Kept::Due => Awaited::Known(None),
            };
            (origin, icon)
        })
        .collect()
}

/// The skills page worded for a window on another device, with why the owner's last change did
/// not take, if it did not.
pub(crate) fn listed(folder: &Path, failed: Option<String>) -> SkillList {
    let said = &words().skills;
    let listing = skills::list(folder);
    SkillList {
        skills: listing
            .skills
            .iter()
            .map(|skill| SkillRow {
                name: skill.name.clone(),
                summary: if skill.confirmed {
                    skill.summary()
                } else {
                    String::from(said.unconfirmed)
                },
                files: skill.files.len(),
                site: skill.origin.as_deref().map(accounts::host),
            })
            .collect(),
        broken: listing
            .broken
            .iter()
            .map(|broken| Hinted {
                title: broken.name.clone(),
                hint: String::from(said.broken),
            })
            .collect(),
        empty: Hinted {
            title: String::from(said.empty),
            hint: String::from(said.empty_hint),
        },
        failed,
    }
}

/// The skill `name` opened for a window on another device, or `None` when there is none by that
/// name.
pub(crate) fn shown(folder: &Path, name: &str) -> Option<SkillPage> {
    let skill = skills::list(folder)
        .skills
        .into_iter()
        .find(|skill| skill.name == name)?;
    Some(SkillPage {
        base: skills::fingerprint(&skill.files),
        files: skill
            .files
            .iter()
            .filter(|entry| entry.path != skills::MAIN)
            .map(|entry| SkillFile {
                path: entry.path.clone(),
                text: entry.text.clone(),
            })
            .collect(),
        name: skill.name,
        description: skill.description,
        site: skill.origin.as_deref().map(accounts::host),
        confirmed: skill.confirmed,
        body: skill.body,
    })
}

/// Why the skill was not removed, as the skills page says it.
pub(crate) fn not_removed(refusal: &Refusal) -> String {
    (words().skills.remove_failed)(refusal.trouble).to_owned()
}

/// Why the skill was not confirmed, as the skills page says it.
pub(crate) fn not_confirmed(refusal: &Refusal) -> String {
    (words().skills.save_failed)(refusal.trouble).to_owned()
}

/// The skills page. Its list is read in the background, so the page draws at once as waiting.
pub(crate) struct SkillsView {
    home: Home,
    store: Arc<Skills>,
    vault: Arc<Vault>,
    shelf: Option<Shelf>,
    query: Entity<TextInput>,
    open: Option<Detail>,
    failed: Option<String>,
    selection: Selection,
    page: ScrollHandle,
    edits: u64,
    wanted: Option<String>,
    _refresh: Task<()>,
}

impl gpui::EventEmitter<ForgetSkill> for SkillsView {}
impl gpui::EventEmitter<DiscardEdit> for SkillsView {}

impl SkillsView {
    /// The page, inside a card that scrolls it with `page`.
    pub(crate) fn new(home: &Home, page: ScrollHandle, cx: &mut Context<Self>) -> Self {
        Self::with(home, page, site_icons::refresh, cx)
    }

    pub(crate) fn with(
        home: &Home,
        page: ScrollHandle,
        read_icons: ReadIcons,
        cx: &mut Context<Self>,
    ) -> Self {
        let folder = home.skill_files();
        let icons = home.site_icons();
        let refresh = cx.spawn(async move |view, cx| {
            loop {
                let (read_folder, read_icons_folder) = (folder.clone(), icons.clone());
                let shelf = cx
                    .background_spawn(async move {
                        Shelf::read(&read_folder, &read_icons_folder, false)
                    })
                    .await;
                let wanted: Vec<Source> = origins(&shelf.listing)
                    .into_iter()
                    .map(Source::Site)
                    .collect();
                if view.update(cx, |view, cx| view.show(shelf, cx)).is_err() {
                    return;
                }
                let (read_folder, read_icons_folder) = (folder.clone(), icons.clone());
                let fetched = cx
                    .background_spawn(async move {
                        read_icons(&read_icons_folder, &wanted);
                        Shelf::read(&read_folder, &read_icons_folder, true)
                    })
                    .await;
                if view.update(cx, |view, cx| view.show(fetched, cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(REFRESH).await;
            }
        });
        let query = cx.new(|cx| TextInput::new(words().skills.search, cx));
        cx.observe(&query, |_, _, cx| cx.notify()).detach();
        Self {
            home: home.clone(),
            store: Skills::of(home),
            vault: Arc::new(Vault::new(home)),
            shelf: None,
            query,
            open: None,
            failed: None,
            selection: Selection::default(),
            page,
            edits: 0,
            wanted: None,
            _refresh: refresh,
        }
    }

    /// The fingerprint of the open skill as it was when it was opened, which a save or a removal
    /// must still find in the folder.
    pub(crate) fn open_base(&self) -> Option<&str> {
        self.open.as_ref().map(|detail| detail.base.as_str())
    }

    /// The name of the skill whose page is open.
    pub(crate) fn open_name(&self) -> Option<&str> {
        self.open.as_ref().map(|detail| detail.skill.name.as_str())
    }

    /// Whether the skills folder holds nothing, not even a folder that is not a skill.
    pub(crate) fn holds_nothing(&self) -> bool {
        self.shelf
            .as_ref()
            .is_some_and(|shelf| shelf.listing.skills.is_empty() && shelf.listing.broken.is_empty())
    }

    /// The search field over the list of skills, while the list shows. It stays while a query is
    /// typed even when the folder empties, so a query never hides a skill kept after it.
    pub(crate) fn search_box(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &gpui::App,
    ) -> Option<SearchField> {
        let listed = self.shelf.is_some() && self.open.is_none();
        let worth = !self.holds_nothing() || !self.query.read(cx).text().is_empty();
        (listed && worth).then(|| search_field(theme, window, cx, &self.query))
    }

    /// Whether the open skill's text is being changed.
    pub(crate) fn is_editing(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|detail| detail.edit.is_some())
    }

    #[cfg(test)]
    pub(crate) fn typed(&self, cx: &gpui::App) -> Option<String> {
        let edit = self.open.as_ref()?.edit.as_ref()?;
        Some(edit.field.read(cx).text().to_owned())
    }

    #[cfg(test)]
    pub(crate) fn rows(&self, cx: &gpui::App) -> Vec<String> {
        self.shelf
            .iter()
            .flat_map(|shelf| {
                let (skills, broken) = self.found(shelf, cx);
                skills
                    .into_iter()
                    .map(|skill| skill.name.clone())
                    .chain(broken.into_iter().map(|broken| broken.name.clone()))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn found<'a>(&self, shelf: &'a Shelf, cx: &gpui::App) -> (Vec<&'a Skill>, Vec<&'a Broken>) {
        let query = self.query.read(cx).text();
        let skills = shelf
            .listing
            .skills
            .iter()
            .filter(|skill| {
                let host = skill
                    .origin
                    .as_deref()
                    .map(accounts::host)
                    .unwrap_or_default();
                finds(query, &[&skill.name, &skill.description, &host])
            })
            .collect();
        let broken = shelf
            .listing
            .broken
            .iter()
            .filter(|broken| finds(query, &[&broken.name]))
            .collect();
        (skills, broken)
    }

    fn show(&mut self, shelf: Shelf, cx: &mut Context<Self>) {
        let shelf = shelf.after(self.shelf.as_ref());
        if self.shelf.as_ref() != Some(&shelf) {
            self.shelf = Some(shelf);
            cx.notify();
        }
        if let Some(name) = self.wanted.take() {
            self.reveal(name, cx);
        }
    }

    /// Opens the page of the skill `name`, or does once the folder is first read, for a skill
    /// asked for from outside the page. A skill the folder no longer holds leaves the list.
    pub(crate) fn reveal(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(shelf) = &self.shelf else {
            self.wanted = Some(name);
            return;
        };
        if shelf.named(&name).is_some() {
            self.open_skill(&name, cx);
        } else {
            self.go_back(cx);
        }
    }

    /// Turns back to the list, once the owner lets go of a text they changed.
    pub(crate) fn go_back(&mut self, cx: &mut Context<Self>) {
        self.wanted = None;
        self.leave(AfterEdit::List, cx);
    }

    /// Opens the page of the skill `name`, as it stands in the folder now.
    pub(crate) fn open_skill(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(skill) = self.shelf.as_ref().and_then(|shelf| shelf.named(name)) else {
            return;
        };
        self.open = Some(Detail {
            base: skills::fingerprint(&skill.files),
            skill: skill.clone(),
            viewing: Folding::default(),
            edit: None,
            focus_edit: false,
            copied: false,
            _uncopy: None,
        });
        self.failed = None;
        cx.notify();
    }

    /// Removes the skill `name` as the owner allowed, if it is still the one `base` is the
    /// fingerprint of, the one the owner was looking at when they were asked.
    pub(crate) fn remove(&mut self, name: &str, base: &str, cx: &mut Context<Self>) {
        let (name, base) = (name.to_owned(), base.to_owned());
        let store = self.store.clone();
        let (folder, icons) = (self.home.skill_files(), self.home.site_icons());
        cx.spawn(async move |view, cx| {
            let removed = cx
                .background_spawn(async move {
                    store.drop_skill(&name, &base, now_ms())?;
                    Ok::<_, Refusal>(Shelf::read(&folder, &icons, true))
                })
                .await;
            let _ = view.update(cx, |view, cx| view.removed(removed, cx));
        })
        .detach();
    }

    /// Keeps the open skill as the owner confirmed it, if it is still the one they are looking
    /// at.
    pub(crate) fn confirm(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = &self.open else {
            return;
        };
        let (name, base) = (detail.skill.name.clone(), detail.base.clone());
        let store = self.store.clone();
        let (folder, icons) = (self.home.skill_files(), self.home.site_icons());
        cx.spawn(async move |view, cx| {
            let confirmed = cx
                .background_spawn({
                    let name = name.clone();
                    async move {
                        store.confirm(&name, &base, now_ms())?;
                        Ok::<_, Refusal>(Shelf::read(&folder, &icons, true))
                    }
                })
                .await;
            let _ = view.update(cx, |view, cx| match confirmed {
                Ok(shelf) => {
                    view.show(shelf, cx);
                    view.open_skill(&name, cx);
                }
                Err(refusal) => {
                    eprintln!("dotori: a skill was not confirmed: {refusal}");
                    view.failed = Some(not_confirmed(&refusal));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn removed(&mut self, removed: Result<Shelf, Refusal>, cx: &mut Context<Self>) {
        match removed {
            Ok(shelf) => {
                self.open = None;
                self.failed = None;
                self.show(shelf, cx);
            }
            Err(refusal) => {
                eprintln!("dotori: a skill was not removed: {refusal}");
                self.failed = Some(not_removed(&refusal));
            }
        }
        cx.notify();
    }

    fn row(&self, skill: &Skill, shelf: &Shelf, theme: &Theme, cx: &mut Context<Self>) -> Row {
        let said = &words().skills;
        let name = skill.name.clone();
        let mark = shelf.mark(skill).unwrap_or(Mark::Icon(SKILL_ICON));
        let under = if skill.confirmed {
            skill.summary()
        } else {
            String::from(said.unconfirmed)
        };
        let cells = vec![
            table::named(theme, &mark, &skill.name, under.as_str()),
            table::said((said.files)(skill.files.len()), theme.muted),
        ];
        let remove = table::remove(
            theme,
            SharedString::from(format!("skill-remove-{name}")),
            said.remove,
        )
        .in_tab_order(theme)
        .on_click(cx.listener({
            let name = name.clone();
            let base = skills::fingerprint(&skill.files);
            move |_, _, _, cx| {
                cx.emit(ForgetSkill {
                    name: name.clone(),
                    base: base.clone(),
                })
            }
        }));
        Row::new(format!("skill-{name}"), cells)
            .removed_by(remove)
            .leads(cx.listener(move |view, _, _, cx| view.open_skill(&name, cx)))
    }

    fn broken_row(&self, broken: &Broken, theme: &Theme) -> Row {
        let cells = vec![
            table::named(
                theme,
                &Mark::Icon(SKILL_ICON),
                &broken.name,
                words().skills.broken,
            ),
            div().into_any_element(),
        ];
        Row::new(format!("skill-broken-{}", broken.name), cells)
    }

    fn list(&self, shelf: &Shelf, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let said = &words().skills;
        let (skills, broken) = self.found(shelf, cx);
        if skills.is_empty() && broken.is_empty() {
            return form::empty(theme, said.no_match)
                .debug_selector(|| "skills-no-match".to_owned());
        }
        let rows: Vec<Row> = skills
            .into_iter()
            .map(|skill| self.row(skill, shelf, theme, cx))
            .chain(
                broken
                    .into_iter()
                    .map(|broken| self.broken_row(broken, theme)),
            )
            .collect();
        let columns = [
            Column {
                name: said.skill_column,
                width: Width::Rest,
            },
            Column {
                name: said.files_column,
                width: Width::Fixed(FILES),
            },
        ];
        div()
            .debug_selector(|| "skills-table".to_owned())
            .child(table(theme, &columns, rows))
    }

    fn waiting(&self, theme: &Theme) -> Div {
        div()
            .debug_selector(|| "skills-loading".to_owned())
            .flex()
            .flex_col()
            .gap_5()
            .children((0..3).map(|n| {
                Skeleton::row(
                    theme,
                    SharedString::from(format!("skills-skeleton-{n}")),
                    [(32., 32.), (180., 14.)],
                )
            }))
    }
}

fn body_box(theme: &Theme, ring: Option<Hsla>, window: &Window, inner: impl IntoElement) -> Div {
    let width = hairline(window);
    framed(
        ring,
        BODY_RADIUS - width,
        width,
        div()
            .rounded(px(BODY_RADIUS) - px(width))
            .bg(theme.canvas)
            .px_4()
            .py_3()
            .child(inner),
    )
}

impl Render for SkillsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        if let Some(detail) = &mut self.open {
            detail.viewing.settle(window, cx);
        }
        if let Some(detail) = &mut self.open
            && std::mem::take(&mut detail.focus_edit)
            && let Some(edit) = &detail.edit
        {
            window.focus(&edit.field.focus_handle(cx));
            cx.notify();
        }
        let failed = self.failed.clone().map(|failed| {
            div()
                .debug_selector(|| "skills-failed".to_owned())
                .text_xs()
                .text_color(theme.danger)
                .child(prose(&failed))
        });
        let shown = match (&self.shelf, &self.open) {
            (None, _) => self.waiting(&theme).into_any_element(),
            (Some(_), Some(detail)) => self.detail(detail, &theme, window, cx).into_any_element(),
            (Some(_), None) if self.holds_nothing() => empty_state(
                &theme,
                SKILL_ICON,
                words().skills.empty,
                words().skills.empty_hint,
            )
            .debug_selector(|| "skills-empty".to_owned())
            .into_any_element(),
            (Some(shelf), None) => self.list(shelf, &theme, cx).into_any_element(),
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(shown)
            .children(failed)
    }
}

#[cfg(test)]
#[path = "skills.test.rs"]
mod tests;
