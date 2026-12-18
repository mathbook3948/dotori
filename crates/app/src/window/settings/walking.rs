//! The onboarding walk through the settings: steps forward and back, the model check, the sandbox.

use dotori_core::llm::CheckError;
use gpui::App;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Entity;
use gpui::Focusable;
use gpui::SharedString;
use gpui::Window;

use crate::first_run;
use crate::first_run::FirstRun;
use crate::first_run::Step;
use crate::pc_store::PcStore;
use crate::settings::ModelSettings;
use crate::window::sandbox::SandboxSetup;
use crate::window::sandbox::State as SandboxState;
use crate::words::words;

use super::ModelForm;
use super::Note;
use super::SettingsView;
use super::TypedKey;
use super::providers::check_failed;

impl Step {
    pub(super) fn parts(self) -> &'static [&'static str] {
        match self {
            Step::Welcome => &[],
            Step::Key => &["model"],
            Step::Look => &["assistant"],
            Step::Elsewhere => &["slack", "telegram", "discord"],
            Step::Sandbox => &[],
        }
    }

    pub(super) fn label(self) -> Option<&'static str> {
        let words = &words().onboarding;
        match self {
            Step::Welcome => None,
            Step::Key => Some(words.key_step),
            Step::Look => Some(words.look_step),
            Step::Elsewhere => Some(words.elsewhere_step),
            Step::Sandbox => Some(words.sandbox_step),
        }
    }

    pub(super) fn action(self) -> &'static str {
        let words = &words().onboarding;
        match self {
            Step::Welcome => words.start,
            _ => words.next,
        }
    }
}

impl SettingsView {
    fn leave(
        &mut self,
        step: Step,
        model: Option<&ModelForm>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if step != Step::Welcome {
            match model {
                Some(model) => self.persist_with(model, step.parts(), cx)?,
                None => self.persist(cx)?,
            }
        }
        if step == Step::Key && self.model_key_missing() {
            return Err(String::from(words().settings.key_needed));
        }
        Ok(())
    }

    pub(super) fn advance(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(step) = self.walk else {
            return;
        };
        if self.held() {
            return;
        }
        if self.join.is_some() {
            self.join_advance(window, cx);
            return;
        }
        if step == Step::Sandbox {
            self.sandbox_advance(window, cx);
            return;
        }
        if self.walk_action(step, cx).is_none() {
            return;
        }
        if step == Step::Key {
            let model = self.model_form(cx);
            let checked = self
                .model_to_check(&model)
                .map(|(settings, typed)| (self.check)(self.home.clone(), settings, typed));
            match checked {
                Err(error) => self.note = Some(Note::Failed(SharedString::from(error))),
                Ok(checked) => {
                    self.note = None;
                    self.lock_model_fields(true, cx);
                    let provider = model.form.provider;
                    let moves = self.moves;
                    self.checking = Some(cx.spawn_in(window, async move |view, cx| {
                        let checked = checked.await.unwrap_or(Err(CheckError::NoAnswer));
                        let _ = view.update_in(cx, |view, window, cx| {
                            view.checking = None;
                            view.lock_model_fields(false, cx);
                            if view.walk != Some(step) || view.moves != moves {
                                return;
                            }
                            let passed = checked
                                .map_err(|error| check_failed(&error, provider))
                                .and_then(|()| view.leave(step, Some(&model), cx));
                            match passed {
                                Ok(()) => view.step_on(step, window, cx),
                                Err(error) => {
                                    view.note = Some(Note::Failed(SharedString::from(error)));
                                }
                            }
                            cx.notify();
                        });
                    }));
                }
            }
            cx.notify();
            return;
        }
        let gaps = self.gaps(step.parts(), cx);
        self.gaps.retain(|gap| !step.parts().contains(&gap.part));
        if !gaps.is_empty() {
            self.gaps.extend(gaps);
            cx.notify();
            return;
        }
        match self.leave(step, None, cx) {
            Err(error) => self.note = Some(Note::Failed(SharedString::from(error))),
            Ok(()) => self.step_on(step, window, cx),
        }
        cx.notify();
    }

    fn lock_model_fields(&self, locked: bool, cx: &mut Context<Self>) {
        for input in [
            &self.api_key,
            &self.base_url,
            &self.model,
            &self.summary_model,
            &self.effort,
        ] {
            input.update(cx, |input, cx| input.set_locked(locked, cx));
        }
    }

    fn model_to_check(&self, model: &ModelForm) -> Result<(ModelSettings, TypedKey), String> {
        let settings = model.form.clone().settings()?;
        let typed = !model.key.expose().is_empty();
        if !typed && self.model_key_missing() {
            return Err(String::from(words().settings.key_needed));
        }
        Ok((
            settings,
            typed.then(|| (model.key_name().to_owned(), model.key.clone())),
        ))
    }

    /// Whether the onboarding waits on something, a model check or the chat it turns into, and
    /// so takes no step.
    pub(super) fn held(&self) -> bool {
        self.checking() || self.chat_opening
    }

    /// Ends the onboarding by turning its window into the chat. The window stays as it is, the
    /// button showing it works, until the chat can show the conversation.
    pub(super) fn begin_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_opening = true;
        self.note = None;
        cx.notify();
        (self.open_chat)(window, cx);
    }

    pub(crate) fn watch_sandbox(&mut self, setup: Entity<SandboxSetup>, cx: &mut Context<Self>) {
        cx.observe(&setup, |_, _, cx| cx.notify()).detach();
        self.sandbox = Some(setup);
    }

    fn walks_sandbox(&self, cx: &App) -> Option<bool> {
        if self.walk == Some(Step::Sandbox) {
            return Some(true);
        }
        match &self.sandbox {
            Some(setup) => setup.read(cx).needed,
            None => Some(false),
        }
    }

    fn step_after(&self, step: Step, cx: &App) -> Option<Step> {
        step.next()
            .filter(|next| *next != Step::Sandbox || self.walks_sandbox(cx) == Some(true))
    }

    pub(super) fn walked_steps(&self, cx: &App) -> Vec<Step> {
        Step::ALL
            .into_iter()
            .filter(|step| *step != Step::Sandbox || self.walks_sandbox(cx) == Some(true))
            .collect()
    }

    pub(super) fn walk_action(&self, step: Step, cx: &App) -> Option<&'static str> {
        let words = &words().onboarding;
        if step != Step::Sandbox {
            if step.next() == Some(Step::Sandbox) && self.walks_sandbox(cx).is_none() {
                return None;
            }
            return Some(match self.step_after(step, cx) {
                None => words.begin_chat,
                Some(_) => step.action(),
            });
        }
        let state = self.sandbox.as_ref().map(|setup| setup.read(cx).state);
        match state {
            Some(SandboxState::Checking | SandboxState::Installing) => None,
            Some(SandboxState::Off) => Some(words.sandbox_install),
            Some(SandboxState::Failed(_)) => Some(words.sandbox_retry),
            Some(SandboxState::On | SandboxState::Blocked(_)) | None => Some(words.begin_chat),
        }
    }

    fn sandbox_advance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(setup) = self.sandbox.clone() else {
            self.step_on(Step::Sandbox, window, cx);
            return;
        };
        match setup.read(cx).state {
            SandboxState::Checking | SandboxState::Installing => {}
            SandboxState::Off | SandboxState::Failed(_) => {
                setup.update(cx, |setup, cx| setup.install(cx));
            }
            SandboxState::On | SandboxState::Blocked(_) => {
                self.step_on(Step::Sandbox, window, cx);
            }
        }
    }

    pub(super) fn step_on(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.step_after(step, cx);
        let reached = next.map_or(FirstRun::Done, FirstRun::At);
        let store = PcStore::new(&self.home);
        let recorded = reached == FirstRun::Done || first_run::read(&store) != FirstRun::Done;
        if recorded && let Err(error) = first_run::write(&store, reached) {
            self.note = Some(Note::Failed(SharedString::from(error)));
            return;
        }
        match next {
            Some(next) => {
                self.walk = Some(next);
                self.moves += 1;
                self.slides.clear();
                self.forward = true;
                self.note = None;
                if next == Step::Key {
                    window.focus(&self.api_key.focus_handle(cx));
                }
            }
            None => self.begin_chat(window, cx),
        }
    }

    pub(super) fn go_back(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.held() {
            return;
        }
        if self.join.is_some() {
            self.leave_join(cx);
            return;
        }
        if let Some(previous) = self.walk.and_then(Step::previous) {
            self.walk = Some(previous);
            self.moves += 1;
            self.slides.clear();
            self.forward = false;
            self.note = None;
            cx.notify();
        }
    }
}
