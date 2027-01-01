//! The models an agent offers when it opens a session. The settings list and the picking of a
//! model for a session both read them here, so a model the owner can choose is one that runs.

use serde_json::Value;
use serde_json::json;

/// A model an agent offers, by the id it takes and the name it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedModel {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PickedBy<'a> {
    Option(&'a str),
    Method,
}

struct Offer<'a> {
    id: &'a str,
    name: &'a str,
    by: PickedBy<'a>,
}

/// Why no model could be picked for a session.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Unpicked {
    /// The agent lets no client pick one.
    Fixed,
    /// The agent offers models, and not this one.
    Missing,
}

/// The models in `opened`, the agent's answer to a new session, for the owner to choose from. An
/// agent may offer the same models twice, as Antigravity does: each with its thinking level in
/// one list, and without it in the other. Only the first list is for choosing, and
/// [`picking`] takes the ids of both.
pub fn offered_models(opened: &Value) -> Vec<OfferedModel> {
    let offers = offers(opened);
    let Some(first) = offers.first().map(|offer| offer.by) else {
        return Vec::new();
    };
    let mut models: Vec<OfferedModel> = Vec::new();
    for offer in offers.iter().filter(|offer| offer.by == first) {
        if models.iter().all(|kept| kept.id != offer.id) {
            models.push(OfferedModel {
                id: offer.id.to_owned(),
                name: offer.name.to_owned(),
            });
        }
    }
    models
}

/// The request that picks `model` for `session`, whose answer on opening was `opened`. Each list
/// has its own request, and an id goes back by the one of the list it came from.
pub(super) fn picking(
    opened: &Value,
    session: &str,
    model: &str,
) -> Result<(&'static str, Value), Unpicked> {
    let offers = offers(opened);
    if offers.is_empty() {
        return Err(Unpicked::Fixed);
    }
    let offer = offers
        .iter()
        .rfind(|offer| offer.id == model)
        .ok_or(Unpicked::Missing)?;
    Ok(match offer.by {
        PickedBy::Option(option) => (
            "session/set_config_option",
            json!({ "sessionId": session, "configId": option, "value": model }),
        ),
        PickedBy::Method => (
            "session/set_model",
            json!({ "sessionId": session, "modelId": model }),
        ),
    })
}

fn offers(opened: &Value) -> Vec<Offer<'_>> {
    let listed = rows(opened.pointer("/models/availableModels"))
        .filter_map(|row| offer(row, "modelId", PickedBy::Method));
    let option = rows(opened.get("configOptions"))
        .find(|option| option.get("category").and_then(Value::as_str) == Some("model"));
    let by = option
        .and_then(|option| option.get("id"))
        .and_then(Value::as_str)
        .map(PickedBy::Option);
    let values = rows(option.and_then(|option| option.get("options")))
        .flat_map(|entry| match entry.get("options") {
            Some(Value::Array(grouped)) => grouped.as_slice(),
            _ => std::slice::from_ref(entry),
        })
        .filter_map(|row| offer(row, "value", by?));
    listed.chain(values).collect()
}

fn rows(list: Option<&Value>) -> impl Iterator<Item = &Value> {
    list.and_then(Value::as_array).into_iter().flatten()
}

fn offer<'a>(row: &'a Value, id: &str, by: PickedBy<'a>) -> Option<Offer<'a>> {
    let text = |key: &str| {
        row.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    };
    let id = text(id)?;
    Some(Offer {
        id,
        name: text("name").unwrap_or(id),
        by,
    })
}

#[cfg(test)]
#[path = "models.test.rs"]
mod tests;
