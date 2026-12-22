//! What an owner typed on a phone for the parts that are kept only once they are whole, such as
//! an API that needs both its address and its model. A draft stays until this PC's settings
//! change under it, so going back and forth between two choices loses nothing, as in the settings
//! window.

use std::collections::HashMap;

use super::DictationSettings;
use super::EmbeddingSettings;
use super::Form;
use super::MemorySettings;
use super::ModelSettings;
use super::Provider;
use super::TranscriptionSettings;

/// A draft of the settings `T` as the fields `D`, begun when they were `basis`.
#[derive(Clone, Debug, Default)]
struct Draft<T, D> {
    basis: Option<T>,
    fields: D,
}

impl<T: Clone + PartialEq, D: Clone> Draft<T, D> {
    /// The fields as last typed while the settings are still what they were begun on, and `fresh`
    /// ones otherwise.
    fn fields(&self, now: &T, fresh: impl FnOnce() -> D) -> D {
        if self.basis.as_ref() == Some(now) {
            self.fields.clone()
        } else {
            fresh()
        }
    }

    fn keep(&mut self, now: T, fields: D) {
        self.basis = Some(now);
        self.fields = fields;
    }
}

/// The model fields: the ones of the provider chosen, and those typed for the others.
#[derive(Clone, Debug, Default)]
pub(crate) struct ModelFields {
    pub(crate) form: Form,
    hidden: HashMap<Provider, Form>,
}

impl ModelFields {
    /// Chooses `provider`, with the fields typed for it before.
    pub(crate) fn choose(&mut self, provider: Provider) {
        if self.form.provider == provider {
            return;
        }
        let next = self.hidden.remove(&provider).unwrap_or(Form {
            provider,
            ..Form::default()
        });
        let left = std::mem::replace(&mut self.form, next);
        self.hidden.insert(left.provider, left);
    }

    /// Whether every field the provider needs is there, so the settings can be kept.
    pub(crate) fn whole(&self) -> bool {
        let provider = self.form.provider;
        (provider.knows_models() || self.form.model.is_some())
            && (!provider.needs_address() || self.form.base_url.is_some())
    }
}

/// The fields of an API used in place of a model on this PC, and whether it is chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ApiFields {
    pub(crate) on: bool,
    pub(crate) base_url: String,
    pub(crate) model: String,
    pub(crate) dimensions: Option<u32>,
}

impl ApiFields {
    /// Whether the model on this PC is chosen, or the API has both an address and a model.
    pub(crate) fn whole(&self) -> bool {
        !self.on || !(self.base_url.is_empty() || self.model.is_empty())
    }

    fn of_memory(memory: Option<&MemorySettings>) -> Self {
        memory
            .and_then(|memory| memory.embeddings.as_ref())
            .map(|api| Self {
                on: true,
                base_url: api.base_url.clone(),
                model: api.model.clone(),
                dimensions: api.dimensions,
            })
            .unwrap_or_default()
    }

    fn of_dictation(dictation: Option<&DictationSettings>) -> Self {
        dictation
            .and_then(|dictation| dictation.api.as_ref())
            .map(|api| Self {
                on: true,
                base_url: api.base_url.clone(),
                model: api.model.clone(),
                dimensions: None,
            })
            .unwrap_or_default()
    }

    /// The memory part these fields ask for: none for the model on this PC.
    pub(crate) fn memory(&self) -> Option<MemorySettings> {
        self.on.then(|| MemorySettings {
            embeddings: Some(EmbeddingSettings {
                base_url: self.base_url.clone(),
                model: self.model.clone(),
                dimensions: self.dimensions,
            }),
        })
    }

    /// The dictation part these fields ask for: none for the model on this PC.
    pub(crate) fn dictation(&self) -> Option<DictationSettings> {
        self.on.then(|| DictationSettings {
            api: Some(TranscriptionSettings {
                base_url: self.base_url.clone(),
                model: self.model.clone(),
            }),
        })
    }
}

/// Every draft of one PC's settings.
#[derive(Debug, Default)]
pub(crate) struct Drafts {
    model: Draft<ModelSettings, ModelFields>,
    memory: Draft<Option<MemorySettings>, ApiFields>,
    dictation: Draft<Option<DictationSettings>, ApiFields>,
}

impl Drafts {
    pub(crate) fn model(&self, now: &ModelSettings) -> ModelFields {
        self.model.fields(now, || ModelFields {
            form: Form::of(now),
            hidden: HashMap::new(),
        })
    }

    pub(crate) fn keep_model(&mut self, now: ModelSettings, fields: ModelFields) {
        self.model.keep(now, fields);
    }

    pub(crate) fn memory(&self, now: &Option<MemorySettings>) -> ApiFields {
        self.memory
            .fields(now, || ApiFields::of_memory(now.as_ref()))
    }

    pub(crate) fn keep_memory(&mut self, now: Option<MemorySettings>, fields: ApiFields) {
        self.memory.keep(now, fields);
    }

    pub(crate) fn dictation(&self, now: &Option<DictationSettings>) -> ApiFields {
        self.dictation
            .fields(now, || ApiFields::of_dictation(now.as_ref()))
    }

    pub(crate) fn keep_dictation(&mut self, now: Option<DictationSettings>, fields: ApiFields) {
        self.dictation.keep(now, fields);
    }
}
