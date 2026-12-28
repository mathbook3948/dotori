//! `read_memory` and `edit_memory`: what memory holds about one thing, and the owner's word on
//! how things there hang together: what belongs to what, which two are one, and what one is
//! called. Neither states a new fact, and both name only what memory already holds.

use dotori_core::tool::ToolName;
use dotori_core::tool::ToolSpec;
use dotori_memory::Belonging;
use dotori_memory::Called;
use dotori_memory::GROUP;
use dotori_memory::Held;
use dotori_memory::Known;
use dotori_memory::Member;
use dotori_memory::Named;
use dotori_memory::NoBelonging;
use dotori_memory::Thing;
use serde_json::Value;
use serde_json::json;

use super::KIND_MEANING;
use super::KINDS;
use super::MAX_LENGTH;
use super::MAX_NAME;

pub(crate) const EDIT_MEMORY: &str = "edit_memory";
pub(crate) const READ_MEMORY: &str = "read_memory";

const EDIT: &str = "Changes how things in memory hang together, without a new fact. Use it when \
the owner asks to tidy, tie, join, move or rename something in memory, and also when they only \
point out that something there is not tied to what it belongs to, is tied to the wrong thing, or \
is there twice. `tie` makes `thing` belong to `of`, such as a team that is part of a company or a \
person in a group, or makes `fact` about `of`; `untie` takes that away, so moving something is an \
`untie` and a `tie`. `join` makes `thing` and `of` one when they are two names of the same thing, \
such as a general word and the real name: `of` keeps its name, takes everything tied to `thing`, \
and `thing` becomes another name of it. `rename` calls `thing` by `name`. Name what memory already \
holds, which read_memory shows; a name it lacks comes back with the names near it. One request \
of the owner's covers every step it needs, so make them all without asking again. Never add a \
fact that says two names are the same, or erase and add facts again, in place of these.";

const READ: &str = "Shows what memory holds about one person, organization, place, thing or \
group, by its name: its other names, what it belongs to, what belongs to it, and its facts with \
their numbers. Use it to see how things in memory hang together before you change that with \
edit_memory or remove_memory.";

/// What the owner says of how things in memory hang together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Belongs {
        member: Member,
        of: Called,
        belongs: bool,
    },
    Join {
        thing: Called,
        of: Called,
    },
    Rename {
        thing: Called,
        name: String,
    },
}

fn fields() -> Value {
    let mut kinds: Vec<&str> = KINDS.to_vec();
    kinds.push(GROUP);
    json!({
        "name": { "type": "string", "maxLength": MAX_NAME },
        "kind": {
            "enum": kinds,
            "description": format!(
                "Only when the name alone is more than one thing's; {KIND_MEANING}"
            )
        }
    })
}

pub(crate) fn specs() -> [ToolSpec; 2] {
    let named = |about: &str| {
        json!({
            "type": "object",
            "description": about,
            "properties": fields(),
            "required": ["name"]
        })
    };
    [
        ToolSpec {
            name: ToolName::own(READ_MEMORY),
            description: String::from(READ),
            input_schema: json!({
                "type": "object",
                "properties": fields(),
                "required": ["name"]
            })
            .to_string(),
        },
        ToolSpec {
            name: ToolName::own(EDIT_MEMORY),
            description: String::from(EDIT),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "change": { "enum": ["tie", "untie", "join", "rename"] },
                    "thing": named("What changes. Leave it out when you give `fact`."),
                    "fact": {
                        "type": "string",
                        "maxLength": MAX_LENGTH,
                        "description": "For `tie` and `untie`: the number of a fact, or words from it."
                    },
                    "of": named("For `tie`, `untie` and `join`: the other thing."),
                    "name": {
                        "type": "string",
                        "maxLength": MAX_NAME,
                        "description": "For `rename`: the new name."
                    }
                },
                "required": ["change"]
            })
            .to_string(),
        },
    ]
}

fn text<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn name(input: &Value) -> Result<String, String> {
    text(input, "name")
        .filter(|name| name.chars().count() <= MAX_NAME)
        .map(str::to_owned)
        .ok_or_else(|| format!("a `name` of at most {MAX_NAME} characters is required"))
}

/// The thing the model named with a `name` and maybe a `kind`.
pub(crate) fn called(named: &Value) -> Result<Called, String> {
    let kind = match named.get("kind").and_then(Value::as_str) {
        None => None,
        Some(kind) if kind == GROUP || KINDS.contains(&kind) => Some(kind.to_owned()),
        Some(_) => {
            return Err(format!("a `kind` is one of {}, {GROUP}", KINDS.join(", ")));
        }
    };
    Ok(Called {
        kind,
        name: name(named)?,
    })
}

/// What the model asked to change.
pub(crate) fn asked(input: &Value) -> Result<Change, String> {
    let thing = |key: &str| {
        let named = input
            .get(key)
            .filter(|named| !named.is_null())
            .ok_or_else(|| format!("`{key}` is required"))?;
        called(named).map_err(|error| format!("`{key}`: {error}"))
    };
    match input.get("change").and_then(Value::as_str) {
        Some(change @ ("tie" | "untie")) => {
            let has_thing = input.get("thing").is_some_and(|thing| !thing.is_null());
            let member = match (has_thing, text(input, "fact")) {
                (true, None) => Member::Called(thing("thing")?),
                (false, Some(fact)) => Member::Fact(fact.to_owned()),
                _ => return Err(String::from("give one of `thing` and `fact`")),
            };
            Ok(Change::Belongs {
                member,
                of: thing("of")?,
                belongs: change == "tie",
            })
        }
        Some("join") => Ok(Change::Join {
            thing: thing("thing")?,
            of: thing("of")?,
        }),
        Some("rename") => Ok(Change::Rename {
            thing: thing("thing")?,
            name: name(input)?,
        }),
        _ => Err(String::from(
            "`change` is one of tie, untie, join and rename",
        )),
    }
}

fn shown(thing: &Thing) -> String {
    format!("{} ({})", thing.name(), thing.kind())
}

fn listed(things: &[Thing]) -> String {
    things.iter().map(shown).collect::<Vec<_>>().join(", ")
}

/// Why memory did nothing with a name, for the model.
pub(crate) fn refused(none: NoBelonging) -> String {
    match none {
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
        NoBelonging::GroupAndThing(pair) => format!(
            "{} and {} are not joined, since only one of them is a group, so nothing changed; \
             tie the group to the other, or its members one by one",
            shown(&pair.0),
            shown(&pair.1)
        ),
        NoBelonging::Taken(thing) => format!(
            "{} already goes by that name, so nothing changed; if the two are the same, `join` \
             them instead",
            shown(&thing)
        ),
    }
}

/// What became of two names that are one, or of a new name, for the model.
pub(crate) fn told_name(done: Named) -> String {
    let (was, now) = (shown(&done.was), shown(&done.now));
    if done.changed {
        format!(
            "{was} is now {now}, with everything tied to it, and `{}` still finds it.",
            done.was.name()
        )
    } else {
        format!("{was} already is {now}, so nothing changed.")
    }
}

/// What memory holds about one thing, for the model.
pub(crate) fn told_known(known: &Known) -> String {
    let mut lines = vec![shown(&known.thing)];
    let mut line = |label: &str, held: String| {
        if !held.is_empty() {
            lines.push(format!("{label}: {held}"));
        }
    };
    line("Other names", known.names.join(", "));
    line("Belongs to", listed(&known.of));
    line("Belonging to it", listed(&known.parts));
    if known.facts.is_empty() {
        lines.push(String::from("No fact is about it."));
    }
    lines.extend(
        known
            .facts
            .iter()
            .map(|(id, text)| format!("[fact {id}] {}", text.replace('\n', " "))),
    );
    lines.join("\n")
}

/// What became of the tie, for the model.
pub(crate) fn told(tie: &Belonging, belongs: bool) -> String {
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
    match (tie.changed, belongs) {
        (true, true) => format!("{part} is now {tied} {of}."),
        (true, false) => format!("{part} is no longer {tied} {of}."),
        (false, true) => format!("{part} already was {tied} {of}, so nothing changed."),
        (false, false) => format!("{part} was not {tied} {of}, so nothing changed."),
    }
}
