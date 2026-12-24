//! `edit_memory`: the owner says what belongs to what in memory, and it is tied or untied
//! there. It states no new fact, and it names only what memory already holds.

use dotori_core::tool::ToolName;
use dotori_core::tool::ToolSpec;
use dotori_memory::Belonging;
use dotori_memory::Called;
use dotori_memory::GROUP;
use dotori_memory::Held;
use dotori_memory::Member;
use dotori_memory::NoBelonging;
use dotori_memory::Thing;
use serde_json::Value;
use serde_json::json;

use super::KIND_MEANING;
use super::KINDS;
use super::MAX_LENGTH;
use super::MAX_NAME;

pub(crate) const EDIT_MEMORY: &str = "edit_memory";

const DESCRIPTION: &str = "Changes what belongs to what in memory, without a new fact. Use it \
when the owner asks to tie or untie something in memory, and also when they only point out that \
something there is not tied to what it belongs to, or is tied to the wrong thing. Give `part` as \
the person, organization, place, thing or group that belongs to `of`, such as a team that is \
part of a company or a person in a group, or give `fact` instead, as the number of a fact or \
words from it, for a fact that is about `of`. Call it right away, before any other tool: after a \
search or any other result it changes nothing. Name what memory already holds: a name it lacks \
comes back with the names near it, and words no one fact holds come back with the facts they \
are in. Set `belongs` to false to take the tie away.";

pub(crate) fn spec() -> ToolSpec {
    let named = |about: &str| {
        let mut kinds: Vec<&str> = KINDS.to_vec();
        kinds.push(GROUP);
        json!({
            "type": "object",
            "description": about,
            "properties": {
                "name": { "type": "string", "maxLength": MAX_NAME },
                "kind": {
                    "enum": kinds,
                    "description": format!(
                        "Only when the name alone is more than one thing's; {KIND_MEANING}"
                    )
                }
            },
            "required": ["name"]
        })
    };
    ToolSpec {
        name: ToolName::own(EDIT_MEMORY),
        description: String::from(DESCRIPTION),
        input_schema: json!({
            "type": "object",
            "properties": {
                "part": named("What belongs to `of`. Leave it out when you give `fact`."),
                "fact": { "type": "string", "maxLength": MAX_LENGTH },
                "of": named("What it belongs to."),
                "belongs": { "type": "boolean" }
            },
            "required": ["of", "belongs"]
        })
        .to_string(),
    }
}

fn called(input: &Value, key: &str) -> Result<Option<Called>, String> {
    let Some(named) = input.get(key).filter(|named| !named.is_null()) else {
        return Ok(None);
    };
    let field = |field: &str| named.get(field).and_then(Value::as_str).map(str::trim);
    let name = field("name")
        .filter(|name| !name.is_empty() && name.chars().count() <= MAX_NAME)
        .ok_or_else(|| format!("`{key}` needs a `name` of at most {MAX_NAME} characters"))?;
    let kind = match field("kind") {
        None => None,
        Some(kind) if kind == GROUP || KINDS.contains(&kind) => Some(kind.to_owned()),
        Some(_) => {
            return Err(format!(
                "the `kind` of `{key}` is one of {}, {GROUP}",
                KINDS.join(", ")
            ));
        }
    };
    Ok(Some(Called {
        kind,
        name: name.to_owned(),
    }))
}

/// What the model asked to tie or untie.
pub(crate) fn asked(input: &Value) -> Result<(Member, Called, bool), String> {
    let of = called(input, "of")?.ok_or("`of` is required")?;
    let belongs = input
        .get("belongs")
        .and_then(Value::as_bool)
        .ok_or("`belongs` is true or false")?;
    let fact = input
        .get("fact")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|fact| !fact.is_empty());
    let member = match (called(input, "part")?, fact) {
        (Some(part), None) => Member::Called(part),
        (None, Some(fact)) => Member::Fact(fact.to_owned()),
        _ => return Err(String::from("give one of `part` and `fact`")),
    };
    Ok((member, of, belongs))
}

fn shown(thing: &Thing) -> String {
    format!("{} ({})", thing.name(), thing.kind())
}

fn listed(things: &[Thing]) -> String {
    things.iter().map(shown).collect::<Vec<_>>().join(", ")
}

/// What became of the tie, for the model.
pub(crate) fn told(done: Result<Belonging, NoBelonging>, belongs: bool) -> Result<String, String> {
    let tie = done.map_err(|none| match none {
        NoBelonging::Unknown { name, near } if near.is_empty() => format!(
            "memory holds nothing called `{name}` and nothing near that name, so nothing changed; \
             it comes into memory with the first fact the owner states about it"
        ),
        NoBelonging::Unknown { name, near } => format!(
            "memory holds nothing called `{name}`, so nothing changed; the names near it are {}. \
             Call again with the one the owner means",
            listed(&near)
        ),
        NoBelonging::Several { name, found } => format!(
            "`{name}` is the name of {}, so nothing changed; call again with its `kind`",
            listed(&found)
        ),
        NoBelonging::NoFact { fact, near } if near.is_empty() => format!(
            "no fact memory holds has the words `{fact}`, so nothing changed; give words the \
             fact has"
        ),
        NoBelonging::NoFact { fact, near } => format!(
            "more than one fact has the words `{fact}`, so nothing changed: {}. Call again with \
             the whole words of the one the owner means",
            near.iter()
                .map(|text| format!("`{text}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        NoBelonging::Itself(thing) => format!(
            "both names are {}, which cannot belong to itself, so nothing changed",
            shown(&thing)
        ),
        NoBelonging::Circle(pair) => format!(
            "{} is already a part of {}, so the other way round cannot hold too; nothing changed",
            shown(&pair.1),
            shown(&pair.0)
        ),
        NoBelonging::GroupInGroup => String::from(
            "a group is not put inside a group, so nothing changed; put its people, places or \
             things in the other group one by one",
        ),
        NoBelonging::FactInGroup => String::from(
            "a fact is about people, organizations, places and things, not about a group, so \
             nothing changed",
        ),
    })?;
    let part = match &tie.part {
        Held::Fact { id, .. } => format!("Fact {id}"),
        Held::Thing(thing) => shown(thing),
    };
    let tied = match (&tie.part, &tie.of) {
        (Held::Fact { .. }, _) => "about",
        (_, Thing::Group { .. }) => "in the group",
        _ => "a part of",
    };
    let of = match &tie.of {
        Thing::Group { name, .. } => name.clone(),
        thing @ Thing::Entity { .. } => shown(thing),
    };
    Ok(match (tie.changed, belongs) {
        (true, true) => format!("{part} is now {tied} {of}."),
        (true, false) => format!("{part} is no longer {tied} {of}."),
        (false, true) => format!("{part} already was {tied} {of}, so nothing changed."),
        (false, false) => format!("{part} was not {tied} {of}, so nothing changed."),
    })
}
