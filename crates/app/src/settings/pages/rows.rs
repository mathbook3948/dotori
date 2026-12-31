//! Making the rows of a settings page.

use dotori_link::window::Piece;
use dotori_link::window::SettingsOption;
use dotori_link::window::SettingsRow;
use dotori_link::window::SettingsValue;

use crate::settings::choices::Choice;
use crate::settings::choices::Choices;
use crate::words::Bit;

/// A row by itself, with nothing under its label.
pub(super) fn row(id: impl Into<String>, label: &str, value: SettingsValue) -> SettingsRow {
    SettingsRow {
        id: id.into(),
        label: label.to_owned(),
        under: None,
        group: String::new(),
        group_about: String::new(),
        hint: Vec::new(),
        status: None,
        value,
    }
}

pub(super) fn shown(text: impl Into<String>) -> SettingsValue {
    SettingsValue::Shown {
        text: text.into(),
        about: String::new(),
    }
}

/// Words of one line, at most `longest` characters.
pub(super) fn text(text: impl Into<String>, longest: u32, blank: &str) -> SettingsValue {
    SettingsValue::Text {
        text: text.into(),
        longest,
        lines: false,
        blank: blank.to_owned(),
        digits: false,
    }
}

/// A whole number, or `blank` while none is set.
pub(super) fn number(count: Option<u32>, blank: &str) -> SettingsValue {
    SettingsValue::Text {
        text: count.map(|count| count.to_string()).unwrap_or_default(),
        longest: 10,
        lines: false,
        blank: blank.to_owned(),
        digits: true,
    }
}

/// One of `choices`, or `blank` while none is chosen.
pub(super) fn choice(choices: Choices, blank: &str) -> SettingsValue {
    SettingsValue::Choice {
        blank: if choices.shown().is_some() {
            String::new()
        } else {
            blank.to_owned()
        },
        chosen: choices.chosen,
        options: options(choices.all),
        longest: None,
    }
}

/// One of `choices`, or other words of at most `typed_longest` characters that the owner types, with
/// `blank` in their place while there are none.
pub(super) fn choice_or_typed(choices: Choices, typed_longest: u32, blank: &str) -> SettingsValue {
    SettingsValue::Choice {
        chosen: choices.chosen,
        options: options(choices.all),
        blank: blank.to_owned(),
        longest: Some(typed_longest),
    }
}

fn options(choices: Vec<Choice>) -> Vec<SettingsOption> {
    choices
        .into_iter()
        .map(|choice| SettingsOption {
            usual: choice.default,
            ..option(&choice.value, &choice.label)
        })
        .collect()
}

pub(super) fn option(id: &str, label: &str) -> SettingsOption {
    SettingsOption {
        id: id.to_owned(),
        label: label.to_owned(),
        ..SettingsOption::default()
    }
}

/// `rows` standing together under `group`, which `about` says more of.
pub(super) fn grouped(
    group: &str,
    about: &str,
    rows: Vec<SettingsRow>,
) -> impl Iterator<Item = SettingsRow> {
    let (group, about) = (group.to_owned(), about.to_owned());
    rows.into_iter().map(move |row| SettingsRow {
        group: group.clone(),
        group_about: about.clone(),
        ..row
    })
}

/// `words` as the pieces another device draws them from.
pub(super) fn pieces(words: &[Bit]) -> Vec<Piece> {
    words
        .iter()
        .map(|bit| Piece {
            text: bit.shown().to_owned(),
            url: bit.page(),
        })
        .collect()
}
