//! The models each AI service offers, read from its program and account in the background and
//! kept per service.

use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;

use gpui::App;
use gpui::Context;
use gpui::SharedString;
use gpui::prelude::*;

use crate::provider_status;
use crate::provider_status::Status as ProviderStatus;
use crate::settings::RunnerKind;
use crate::window::skeleton::Awaited;

use super::super::SettingsView;
use super::super::picker::runner_model_shown;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::window::settings) struct ModelsOf {
    pub(in crate::window::settings) kind: RunnerKind,
    pub(in crate::window::settings) program: Option<PathBuf>,
    pub(in crate::window::settings) account: Option<PathBuf>,
}

pub(in crate::window::settings) type ReadModels =
    fn(RunnerKind, Option<&Path>, Option<&Path>, &[String]) -> Vec<provider_status::Model>;

#[derive(Default)]
pub(in crate::window::settings) struct RunnerModels {
    pub(super) read: HashMap<ModelsOf, Vec<provider_status::Model>>,
    pub(in crate::window::settings) reading: HashSet<ModelsOf>,
}

impl RunnerModels {
    fn of(&self, of: &ModelsOf) -> Awaited<&[provider_status::Model]> {
        match self.read.get(of) {
            Some(models) => Awaited::Known(models.as_slice()),
            None if self.reading.contains(of) => Awaited::Reading,
            None => Awaited::Known(&[]),
        }
    }

    pub(in crate::window::settings) fn begin(&mut self, of: &ModelsOf) -> bool {
        self.reading.insert(of.clone())
    }

    pub(in crate::window::settings) fn end(
        &mut self,
        of: ModelsOf,
        models: Vec<provider_status::Model>,
    ) {
        self.reading.remove(&of);
        if models.is_empty() {
            self.read.remove(&of);
        } else {
            self.read.insert(of, models);
        }
    }
}

impl SettingsView {
    pub(in crate::window::settings) fn models_of(
        &self,
        kind: RunnerKind,
        command: &str,
        account: Option<&str>,
    ) -> ModelsOf {
        let typed = command.trim();
        ModelsOf {
            kind,
            program: (!typed.is_empty()).then(|| PathBuf::from(typed)),
            account: account.map(|id| self.home.account(id)),
        }
    }

    fn form_models_of(&self, cx: &App) -> Option<ModelsOf> {
        let form = self.provider_form.get()?;
        Some(self.models_of(
            form.kind,
            form.command.read(cx).text(),
            form.account.as_deref(),
        ))
    }

    pub(in crate::window::settings) fn form_models(
        &self,
        cx: &App,
    ) -> Awaited<&[provider_status::Model]> {
        self.form_models_of(cx)
            .map_or(Awaited::Known(&[]), |of| self.runner_models.of(&of))
    }

    pub(in crate::window::settings) fn runner_model_caption(
        &self,
        at: usize,
    ) -> Awaited<SharedString> {
        let Some(provider) = self.providers.get(at) else {
            return Awaited::Known(SharedString::default());
        };
        let of = self.models_of(
            provider.kind,
            &provider.command,
            provider.account.as_deref(),
        );
        let checking = matches!(self.provider_status.get(at), Some(ProviderStatus::Checking));
        let models = match self.runner_models.of(&of) {
            Awaited::Known([]) if checking => Awaited::Reading,
            models => models,
        };
        runner_model_shown(models, &provider.model)
    }

    pub(super) fn read_models(&mut self, cx: &mut Context<Self>) {
        if let Some(of) = self.form_models_of(cx) {
            self.read_models_of(of, cx);
        }
    }

    pub(super) fn read_models_of(&mut self, of: ModelsOf, cx: &mut Context<Self>) {
        if !self.runner_models.begin(&of) {
            return;
        }
        let hidden = self.earlier.secret_names();
        let read = self.read_runner_models;
        cx.spawn(async move |view, cx| {
            let asked = of.clone();
            let models = cx
                .background_spawn(async move {
                    read(
                        asked.kind,
                        asked.program.as_deref(),
                        asked.account.as_deref(),
                        &hidden,
                    )
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.runner_models.end(of, models);
                cx.notify();
            });
        })
        .detach();
    }
}
