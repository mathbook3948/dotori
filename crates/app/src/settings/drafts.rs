//! What an owner typed on a phone for the parts that are kept only once they are whole, such as
//! an API that needs both its address and its model. A draft stays until this PC's settings
//! change under it, so going back and forth between two choices loses nothing, as in the settings
//! window.

use std::collections::BTreeMap;
use std::collections::HashMap;

use dotori_secret::Secret;

use super::EmbeddingSettings;
use super::Form;
use super::MemorySettings;
use super::ModelSettings;
use super::Provider;
use super::messenger::Messenger;

#[derive(Clone, Debug, Default)]
struct Draft<T, D> {
    basis: Option<T>,
    fields: D,
}

impl<T: Clone + PartialEq, D: Clone> Draft<T, D> {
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
}

/// The fields of one messenger. Its tokens wait here while it is off or lacks something, since
/// the vault keeps none that nothing reads.
#[derive(Clone, Debug, Default)]
pub(crate) struct MessengerFields {
    pub(crate) on: bool,
    pub(crate) owner: String,
    pub(crate) tokens: BTreeMap<&'static str, Secret<String>>,
}

impl MessengerFields {
    fn of(kept: Option<&String>) -> Self {
        Self {
            on: kept.is_some(),
            owner: kept.cloned().unwrap_or_default(),
            tokens: BTreeMap::new(),
        }
    }
}

/// Every draft of one PC's settings.
#[derive(Debug, Default)]
pub(crate) struct Drafts {
    model: Draft<ModelSettings, ModelFields>,
    memory: Draft<Option<MemorySettings>, ApiFields>,
    messengers: HashMap<Messenger, Draft<Option<String>, MessengerFields>>,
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

    /// The fields of `messenger`, which `now` says the owner of while it is on.
    pub(crate) fn messenger(&self, messenger: Messenger, now: &Option<String>) -> MessengerFields {
        let fresh = || MessengerFields::of(now.as_ref());
        self.messengers
            .get(&messenger)
            .map_or_else(fresh, |draft| draft.fields(now, fresh))
    }

    pub(crate) fn keep_messenger(
        &mut self,
        messenger: Messenger,
        now: Option<String>,
        fields: MessengerFields,
    ) {
        self.messengers
            .entry(messenger)
            .or_default()
            .keep(now, fields);
    }
}
