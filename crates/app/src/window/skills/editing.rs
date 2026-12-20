//! Editing a skill's instructions: starting an edit, saving it, and leaving or discarding it.

use dotori_core::clock::now_ms;
use dotori_mcp::skills;
use dotori_mcp::skills::Entry;
use dotori_mcp::skills::Refusal;
use dotori_mcp::skills::Skill;
use dotori_mcp::skills::Trouble;
use gpui::Context;
use gpui::Div;
use gpui::Focusable;
use gpui::Hsla;
use gpui::MouseButton;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;

use crate::skill_secrets;
use crate::skills::Skills;
use crate::vault::Vault;
use crate::window::input::Cancel;
use crate::window::input::Save;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::parts::prose;
use crate::window::theme::Theme;
use crate::words::words;

use super::AfterEdit;
use super::DiscardEdit;
use super::Edit;
use super::Shelf;
use super::SkillsView;
use super::body_box;

struct Sent {
    edit: u64,
    text: String,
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
    main.text = skills::rewritten(&main.text, description, body)
        .and_then(|text| skills::without_metadata(&text, skills::UNCONFIRMED_KEY))
        .map_err(format)?;
    let skill = skills::parse(name, files)?;
    skill_secrets::check(vault, &skill.files)?;
    store.keep(&skill, Some(base), now_ms())?;
    Ok(skill)
}

impl SkillsView {
    /// Whether the text being changed differs from the skill's.
    pub(crate) fn changed(&self, cx: &gpui::App) -> bool {
        self.open.as_ref().is_some_and(|detail| {
            detail
                .edit
                .as_ref()
                .is_some_and(|edit| edit.field.read(cx).text() != detail.skill.body)
        })
    }

    pub(super) fn leave(&mut self, then: AfterEdit, cx: &mut Context<Self>) {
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

    pub(super) fn begin_edit(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn editor(
        &self,
        edit: &Edit,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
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
}
