//! The skills page: the skills dotori kept, in one table, and one skill's
//! text, files and the ways to change or remove it. Nothing here reads the disk on the drawing
//! thread, and a change goes through the store that replicates it to the other PCs.

use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dotori_mcp::skills;
use dotori_mcp::skills::Broken;
use dotori_mcp::skills::Entry;
use dotori_mcp::skills::Listing;
use dotori_mcp::skills::Refusal;
use dotori_mcp::skills::Skill;
use dotori_mcp::skills::Trouble;
use gpui::ClipboardItem;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::Hsla;
use gpui::MouseButton;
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
use crate::skill_secrets;
use crate::skills::Skills;
use crate::vault::Vault;
use crate::vault::now_ms;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folding;
use crate::window::input::Cancel;
use crate::window::input::Save;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::line::Elide;
use crate::window::line::line;
use crate::window::parts::CHECK_ICON;
use crate::window::parts::CLOSE_ICON;
use crate::window::parts::COPIED_FOR;
use crate::window::parts::COPY_ICON;
use crate::window::parts::MONO;
use crate::window::parts::PENCIL_ICON;
use crate::window::parts::SKILL_ICON;
use crate::window::parts::empty_state;
use crate::window::parts::icon_button;
use crate::window::parts::prose;
use crate::window::parts::prose_in;
use crate::window::pinned::pinned;
use crate::window::rich::rich;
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
use crate::window::zoom::pt;
use crate::words::words;

const REFRESH: Duration = Duration::from_secs(5);
const FILES: f32 = 72.;
const BODY_RADIUS: f32 = 8.;
const BODY_HEAD: f32 = 28.;
const SECTION_GAP: f32 = 32.;
const DETAIL_LABEL: f32 = 72.;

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

struct Sent {
    edit: u64,
    text: String,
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

/// The skills page. Its list is read in the background, so the page draws at once as waiting.
pub(crate) struct SkillsView {
    home: Home,
    store: Arc<Skills>,
    vault: Arc<Vault>,
    shelf: Option<Shelf>,
    open: Option<Detail>,
    failed: Option<String>,
    selection: Selection,
    page: ScrollHandle,
    edits: u64,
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
        Self {
            home: home.clone(),
            store: Skills::of(home),
            vault: Arc::new(Vault::new(home)),
            shelf: None,
            open: None,
            failed: None,
            selection: Selection::default(),
            page,
            edits: 0,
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
    pub(crate) fn rows(&self) -> Vec<String> {
        self.shelf
            .iter()
            .flat_map(|shelf| {
                shelf
                    .listing
                    .skills
                    .iter()
                    .map(|skill| skill.name.clone())
                    .chain(
                        shelf
                            .listing
                            .broken
                            .iter()
                            .map(|broken| broken.name.clone()),
                    )
            })
            .collect()
    }

    fn show(&mut self, shelf: Shelf, cx: &mut Context<Self>) {
        let shelf = shelf.after(self.shelf.as_ref());
        if self.shelf.as_ref() != Some(&shelf) {
            self.shelf = Some(shelf);
            cx.notify();
        }
    }

    /// Turns back to the list, once the owner lets go of a text they changed.
    pub(crate) fn go_back(&mut self, cx: &mut Context<Self>) {
        self.leave(AfterEdit::List, cx);
    }

    /// Whether the text being changed differs from the skill's.
    pub(crate) fn changed(&self, cx: &gpui::App) -> bool {
        self.open.as_ref().is_some_and(|detail| {
            detail
                .edit
                .as_ref()
                .is_some_and(|edit| edit.field.read(cx).text() != detail.skill.body)
        })
    }

    fn leave(&mut self, then: AfterEdit, cx: &mut Context<Self>) {
        if self.changed(cx) {
            cx.emit(DiscardEdit { then });
        } else {
            self.discard(then, cx);
        }
    }

    /// Puts the owner back in the text they were changing.
    pub(crate) fn keep_editing(&mut self, cx: &mut Context<Self>) {
        if let Some(detail) = &mut self.open
            && detail.edit.is_some()
        {
            detail.focus_edit = true;
        }
        cx.notify();
    }

    /// Lets go of the text being changed and goes on to `then`.
    pub(crate) fn discard(&mut self, then: AfterEdit, cx: &mut Context<Self>) {
        match then {
            AfterEdit::Read | AfterEdit::Chat => {
                if let Some(detail) = &mut self.open {
                    detail.edit = None;
                }
            }
            AfterEdit::List => {
                self.open = None;
                self.failed = None;
            }
        }
        cx.notify();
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

    fn view_file(&mut self, path: &str, cx: &mut Context<Self>) {
        if let Some(detail) = &mut self.open {
            if detail.viewing.opens(path) {
                detail.viewing.close(path, cx);
            } else {
                detail.viewing.open(path.to_owned(), (), cx);
            }
        }
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = &mut self.open else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(detail.skill.body.clone()));
        detail.copied = true;
        detail._uncopy = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = view.update(cx, |view, cx| {
                if let Some(detail) = &mut view.open {
                    detail.copied = false;
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn begin_edit(&mut self, cx: &mut Context<Self>) {
        self.edits += 1;
        let id = self.edits;
        let Some(detail) = &mut self.open else {
            return;
        };
        let page = self.page.clone();
        let field = cx.new(|cx| TextInput::growing(page, cx));
        field.update(cx, |field, cx| {
            field.set_text(&detail.skill.body, cx);
            field.caret_to_start(cx);
        });
        detail.focus_edit = true;
        detail.edit = Some(Edit {
            id,
            field,
            refused: None,
            saving: false,
            save_again: false,
        });
        cx.notify();
    }

    /// Keeps the text being changed, if the store takes it.
    pub(crate) fn save(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = &mut self.open else {
            return;
        };
        let Some(edit) = &mut detail.edit else {
            return;
        };
        if edit.saving {
            edit.save_again = true;
            return;
        }
        edit.saving = true;
        edit.save_again = false;
        let typed = edit.field.read(cx).text().to_owned();
        let sent = Sent {
            edit: edit.id,
            text: typed.clone(),
        };
        let (name, base, description) = (
            detail.skill.name.clone(),
            detail.base.clone(),
            detail.skill.description.clone(),
        );
        let files = detail.skill.files.clone();
        let (store, vault) = (self.store.clone(), self.vault.clone());
        let (folder, icons) = (self.home.skill_files(), self.home.site_icons());
        cx.spawn(async move |view, cx| {
            let saved = cx
                .background_spawn(async move {
                    let kept =
                        save_body(&store, &vault, &name, &base, &description, files, &typed)?;
                    Ok::<_, Refusal>((kept, Shelf::read(&folder, &icons, true)))
                })
                .await;
            let _ = view.update(cx, |view, cx| view.saved(saved, sent, cx));
        })
        .detach();
    }

    fn saved(
        &mut self,
        saved: Result<(Skill, Shelf), Refusal>,
        sent: Sent,
        cx: &mut Context<Self>,
    ) {
        let saved = match saved {
            Ok((skill, shelf)) => {
                self.show(shelf, cx);
                Ok(skill)
            }
            Err(refusal) => {
                eprintln!("dotori: a skill was not saved: {refusal}");
                Err(refusal)
            }
        };
        let Some(detail) = &mut self.open else {
            return;
        };
        if let Ok(skill) = &saved
            && detail.skill.name == skill.name
        {
            detail.base = skills::fingerprint(&skill.files);
            detail.skill = skill.clone();
        }
        let Some(edit) = detail.edit.as_mut().filter(|edit| edit.id == sent.edit) else {
            cx.notify();
            return;
        };
        edit.saving = false;
        let again = match saved {
            Ok(_) if edit.field.read(cx).text() == sent.text => {
                detail.edit = None;
                false
            }
            Ok(_) => {
                edit.refused = None;
                edit.save_again
            }
            Err(refusal) => {
                edit.refused = Some((words().skills.save_failed)(refusal.trouble).to_owned());
                false
            }
        };
        if again {
            self.save(cx);
        }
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

    fn removed(&mut self, removed: Result<Shelf, Refusal>, cx: &mut Context<Self>) {
        match removed {
            Ok(shelf) => {
                self.open = None;
                self.failed = None;
                self.show(shelf, cx);
            }
            Err(refusal) => {
                eprintln!("dotori: a skill was not removed: {refusal}");
                self.failed = Some((words().skills.remove_failed)(refusal.trouble).to_owned());
            }
        }
        cx.notify();
    }

    fn row(&self, skill: &Skill, shelf: &Shelf, theme: &Theme, cx: &mut Context<Self>) -> Row {
        let said = &words().skills;
        let name = skill.name.clone();
        let mark = shelf.mark(skill).unwrap_or(Mark::Icon(SKILL_ICON));
        let cells = vec![
            table::named(theme, &mark, &skill.name, skill.summary().as_str()),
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
        let rows: Vec<Row> = shelf
            .listing
            .skills
            .iter()
            .map(|skill| self.row(skill, shelf, theme, cx))
            .chain(
                shelf
                    .listing
                    .broken
                    .iter()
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

    fn detail(
        &self,
        detail: &Detail,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let said = &words().skills;
        self.selection.begin(theme.selection.into());
        let site = detail.skill.origin.as_deref().map(|origin| {
            let mark = self
                .shelf
                .as_ref()
                .and_then(|shelf| shelf.mark(&detail.skill))
                .unwrap_or_else(|| Mark::picture_or_letter(None, &accounts::host(origin)));
            div()
                .debug_selector(|| "skill-site".to_owned())
                .flex()
                .items_center()
                .gap_4()
                .child(
                    div()
                        .flex_none()
                        .w(pt(DETAIL_LABEL))
                        .text_xs()
                        .text_color(theme.muted)
                        .child(said.site),
                )
                .child(site_cell(theme, &mark, &accounts::host(origin)))
        });
        let description = prose_in(&detail.skill.description, Some(&self.selection.pen(0)));
        let body = match &detail.edit {
            Some(edit) => self.editor(edit, theme, window, cx),
            None => body_box(
                theme,
                None,
                window,
                div()
                    .debug_selector(|| "skill-body".to_owned())
                    .w_full()
                    .child(rich(&detail.skill.body, theme, &self.selection.pen(1))),
            ),
        };
        let tools = match &detail.edit {
            None => div()
                .child(
                    icon_button(
                        "skill-copy",
                        if detail.copied { CHECK_ICON } else { COPY_ICON },
                        said.copy,
                        theme,
                    )
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| view.copy(cx))),
                )
                .child(
                    icon_button("skill-edit", PENCIL_ICON, said.edit, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| view.begin_edit(cx))),
                ),
            Some(_) => div()
                .child(
                    icon_button("skill-save", CHECK_ICON, said.save, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| view.save(cx))),
                )
                .child(
                    icon_button("skill-cancel", CLOSE_ICON, said.cancel, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| view.leave(AfterEdit::Read, cx))),
                ),
        };
        let tools = pinned(
            &self.page,
            div().flex().justify_end().pr_0p5().child(
                tools
                    .debug_selector(|| "skill-tools".to_owned())
                    .block_mouse_except_scroll()
                    .flex()
                    .items_center()
                    .gap_1()
                    .h(pt(BODY_HEAD))
                    .pl_1()
                    .rounded_md()
                    .bg(theme.surface),
            ),
        )
        .absolute()
        .inset_0();
        let label = |text: &'static str| {
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted)
                .child(text)
        };
        let files = self.files(detail, theme, cx);
        div()
            .flex()
            .flex_col()
            .gap(pt(SECTION_GAP))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .text_size(pt(14.))
                            .line_height(pt(21.))
                            .child(description),
                    )
                    .children(site),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .h(pt(BODY_HEAD))
                            .child(label(said.body_title)),
                    )
                    .child(body)
                    .child(tools),
            )
            .children(files)
    }

    fn editor(&self, edit: &Edit, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let focus = edit.field.focus_handle(cx);
        let ring: Option<Hsla> = if edit.refused.is_some() {
            Some(theme.danger.into())
        } else {
            (focus.is_focused(window) && window.is_window_active()).then(|| theme.primary.into())
        };
        let field = div()
            .debug_selector(|| "skill-field".to_owned())
            .w_full()
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus);
                cx.stop_propagation();
            })
            .on_action(cx.listener(|view, _: &Submit, window, cx| {
                if let Some(edit) = view.open.as_ref().and_then(|detail| detail.edit.as_ref()) {
                    edit.field
                        .update(cx, |field, cx| field.line_break(window, cx));
                }
            }))
            .on_action(cx.listener(|view, _: &Save, _, cx| view.save(cx)))
            .on_action(cx.listener(|view, _: &Cancel, _, cx| {
                let composing = view
                    .open
                    .as_ref()
                    .and_then(|detail| detail.edit.as_ref())
                    .is_some_and(|edit| edit.field.read(cx).composing());
                if !composing {
                    view.leave(AfterEdit::Read, cx);
                }
            }))
            .child(edit.field.clone());
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(body_box(theme, ring, window, field))
            .children(edit.refused.as_ref().map(|refused| {
                div()
                    .debug_selector(|| "skill-refused".to_owned())
                    .text_xs()
                    .text_color(theme.danger)
                    .child(prose(refused))
            }))
    }

    fn files(&self, detail: &Detail, theme: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let others: Vec<(usize, &Entry)> = detail
            .skill
            .files
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.path != skills::MAIN)
            .collect();
        if others.is_empty() {
            return None;
        }
        let rows = others
            .into_iter()
            .map(|(n, entry)| {
                let path = entry.path.clone();
                let viewed = detail.viewing.find(&path, cx);
                let text = |_: &()| {
                    div().child(
                        div()
                            .debug_selector(move || format!("skill-file-text-{n}"))
                            .rounded_lg()
                            .bg(theme.canvas)
                            .px_4()
                            .py_3()
                            .font_family(MONO)
                            .text_size(pt(12.5))
                            .line_height(pt(19.))
                            .child(prose_in(&entry.text, Some(&self.selection.pen(2 + n)))),
                    )
                };
                Row::new(
                    format!("skill-file-{n}"),
                    vec![
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(MONO)
                            .text_size(pt(12.5))
                            .child(line(SharedString::from(path.clone())).elide(Elide::Path))
                            .into_any_element(),
                    ],
                )
                .opens(cx.listener(move |view, _, _, cx| view.view_file(&path, cx)))
                .folds(viewed, text)
            })
            .collect();
        Some(div().child(table(
            theme,
            &[Column {
                name: words().skills.files_title,
                width: Width::Rest,
            }],
            rows,
        )))
    }
}

fn save_body(
    store: &Skills,
    vault: &Vault,
    name: &str,
    base: &str,
    description: &str,
    mut files: Vec<Entry>,
    body: &str,
) -> Result<Skill, Refusal> {
    let format = |why: String| Refusal::new(Trouble::Format, why);
    let main = files
        .iter_mut()
        .find(|entry| entry.path == skills::MAIN)
        .ok_or_else(|| format(format!("there is no {}", skills::MAIN)))?;
    main.text = skills::rewritten(&main.text, description, body).map_err(format)?;
    let skill = skills::parse(name, files)?;
    skill_secrets::check(vault, &skill.files)?;
    store.keep(&skill, Some(base), now_ms())?;
    Ok(skill)
}

fn body_box(theme: &Theme, ring: Option<Hsla>, window: &Window, inner: impl IntoElement) -> Div {
    let width = hairline(window);
    framed(
        ring,
        BODY_RADIUS - width,
        width,
        div()
            .rounded(pt(BODY_RADIUS) - px(width))
            .bg(theme.canvas)
            .px_4()
            .py_3()
            .child(inner),
    )
}

fn site_cell(theme: &Theme, mark: &Mark, host: &str) -> gpui::AnyElement {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap_3()
        .child(table::mark_tile(theme, mark))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(pt(13.))
                .child(line(host.to_owned())),
        )
        .into_any_element()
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
