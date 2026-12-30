//! Which of the owner's PCs a name the model gives in `pc` means.

use dotori_core::tool::Told;

use crate::main_session::Linked;

/// A PC a call works on: this one, or the linked PC with this key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Here,
    There(String),
}

impl Place {
    /// The key of the other PC, or nothing for this one.
    pub(crate) fn at(&self) -> Option<String> {
        match self {
            Self::Here => None,
            Self::There(key) => Some(key.clone()),
        }
    }
}

/// The PC named `pc`, which must be this one or one reached now.
pub(crate) fn named(linked: Option<&Linked>, pc: &str) -> Result<Place, String> {
    let pc = pc.trim();
    let Some(linked) = linked else {
        return Err(String::from("no other PC is linked; leave out `pc`"));
    };
    let named: Vec<String> = linked
        .hub
        .approved()
        .into_iter()
        .filter(|key| same_name(&linked.hub.name_of(key), pc))
        .collect();
    let here = same_name(&linked.hub.name_of(&linked.own), pc);
    match named.as_slice() {
        [] if here => Ok(Place::Here),
        [key] if !here && is_reached(linked, key) => Ok(Place::There(key.clone())),
        [_] if !here => Err(format!(
            "{pc} is not linked now, as when it is off or asleep; try again once it is on"
        )),
        [] => {
            let others = others(linked);
            Err(if others.is_empty() {
                format!("no PC is named `{pc}`, and no other PC is linked now")
            } else {
                format!(
                    "no PC is named `{pc}`; the PCs you can name are {}",
                    others.join(", ")
                )
            })
        }
        _ => Err(format!(
            "more than one PC is named `{pc}`, so none is taken; ask the owner to name one of them \
             differently in the settings"
        )),
    }
}

/// A PC of the owner's, by its key and what the owner calls it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Known {
    pub(crate) public_key: String,
    pub(crate) name: String,
}

/// The one PC of the owner's named `pc`, reached now or not.
pub(crate) fn known(linked: &Linked, pc: &str) -> Option<Known> {
    let mut named = linked
        .hub
        .approved()
        .into_iter()
        .chain([linked.own.clone()])
        .filter(|key| same_name(&linked.hub.name_of(key), pc));
    let key = named.next().filter(|_| named.next().is_none())?;
    let name = linked.hub.name_of(&key);
    Some(Known {
        public_key: key,
        name,
    })
}

/// Whether the PC with `key` is reached now.
pub(crate) fn is_reached(linked: &Linked, key: &str) -> bool {
    linked.hub.linked().iter().any(|(linked, _)| linked == key)
}

/// The names of the other PCs reached now, sorted.
pub(crate) fn others(linked: &Linked) -> Vec<String> {
    let mut names: Vec<String> = linked
        .hub
        .linked()
        .into_iter()
        .map(|(key, _)| linked.hub.name_of(&key))
        .collect();
    names.sort();
    names
}

/// What a call that must say which PC it is for hears when it does not.
pub(crate) fn unsaid(linked: &Linked) -> Told {
    Told::happened(
        "Nothing was done, because the owner has more than one PC and the call does not say which \
         one it is for.",
    )
    .next(format!(
        "Name in `pc` the PC that has what the owner is talking about, most often the one they \
         typed on or the one this conversation already worked on. The PCs are {}.",
        listed(linked)
    ))
}

/// Every PC of the owner's by name, sorted, with those not reached now marked.
pub(crate) fn listed(linked: &Linked) -> String {
    let mut names: Vec<String> = linked
        .hub
        .approved()
        .iter()
        .map(|key| {
            let name = linked.hub.name_of(key);
            if is_reached(linked, key) {
                name
            } else {
                format!("{name} (off or asleep now)")
            }
        })
        .chain([linked.hub.name_of(&linked.own)])
        .collect();
    names.sort();
    names.join(", ")
}

/// Whether two names mean the same PC.
pub(crate) fn same_name(one: &str, other: &str) -> bool {
    one.trim().to_lowercase() == other.trim().to_lowercase()
}
