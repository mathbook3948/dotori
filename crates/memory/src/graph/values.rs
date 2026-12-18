//! Building query parameters and reading values back out of query results.

use rhizodb::QueryResult;
use rhizodb::Value;

pub(crate) fn fail(error: rhizodb::Error) -> String {
    format!("the memory graph: {error}")
}

pub(crate) fn map<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    Value::Map(
        pairs
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

pub(crate) fn optional(value: Option<&str>) -> Value {
    value.map_or(Value::Null, Value::from)
}

macro_rules! live {
    () => {
        "f.valid_to_ms IS NULL AND NOT coalesce(f.ends_ms <= $now, false)"
    };
}
pub(crate) use live;

/// The parameter `$now` that the condition `live!()` reads: a fact holds while it has not
/// ended and the day it held until has not passed, even before
/// [`super::super::Memory::end_passed_facts`] ends it. Every read of the facts that hold uses it.
pub(crate) fn now() -> (&'static str, Value) {
    ("now", Value::from(super::super::facts::now_ms()))
}

pub(crate) fn strings(values: &[String]) -> Value {
    Value::List(
        values
            .iter()
            .map(|value| Value::from(value.as_str()))
            .collect(),
    )
}

pub(crate) fn vector_value(vector: &[f32]) -> Value {
    Value::List(
        vector
            .iter()
            .map(|value| Value::Float(f64::from(*value)))
            .collect(),
    )
}

pub(crate) fn count_value(count: impl TryInto<i64>) -> Value {
    Value::from(count.try_into().unwrap_or(i64::MAX))
}

pub(crate) fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        _ => None,
    }
}

pub(crate) fn int(value: &Value) -> Option<i64> {
    match value {
        Value::Integer(number) => Some(*number),
        _ => None,
    }
}

pub(crate) fn ids(found: &QueryResult) -> Result<Vec<String>, String> {
    Ok(found
        .rows()
        .iter()
        .filter_map(|row| text(&row[0]))
        .collect())
}
