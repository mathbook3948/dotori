//! The values a script hands to the host and back. Objects the browser owns are `Native` and only
//! the host knows how to use them.

use std::fmt::Write as _;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex;

use serde_json::Value as Json;
use serde_json::json;

pub(crate) type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

const SHOWN: usize = 4000;

#[derive(Clone)]
pub(crate) enum Value {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    Str(Arc<str>),
    Array(Arc<Mutex<Vec<Value>>>),
    Object(Arc<Mutex<Vec<(String, Value)>>>),
    Regex(Arc<(String, String)>),
    Native(Native),
    /// A function's source text, such as the one passed to `page.evaluate`.
    Function(Arc<str>),
}

impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&shown(self))
    }
}

/// Something only the host knows how to use, such as the page or a locator. `data` is the host's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Native {
    pub(crate) kind: &'static str,
    pub(crate) data: Json,
}

/// The browser side of a script: what calls on `page`, locators and the like do.
pub(crate) trait Host: Send + Sync {
    fn call<'a>(
        &'a self,
        this: &'a Native,
        method: &'a str,
        args: Vec<Value>,
    ) -> BoxFuture<'a, Result<Value, String>>;

    fn property(&self, this: &Native, name: &str) -> Option<Value>;

    /// Whether `method` answers at once in Playwright, as `page.url()` and `page.locator()` do,
    /// instead of returning a promise.
    fn at_once(&self, this: &Native, method: &str) -> bool;
}

#[derive(Debug, PartialEq)]
pub(crate) struct Outcome {
    pub(crate) logs: Vec<String>,
    pub(crate) value: Option<String>,
}

pub(crate) fn object(fields: Vec<(String, Value)>) -> Value {
    Value::Object(Arc::new(Mutex::new(fields)))
}

pub(crate) fn array(items: Vec<Value>) -> Value {
    Value::Array(Arc::new(Mutex::new(items)))
}

pub(crate) fn truthy(value: &Value) -> bool {
    match value {
        Value::Undefined | Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => *n != 0.0 && !n.is_nan(),
        Value::Str(s) => !s.is_empty(),
        _ => true,
    }
}

pub(crate) fn number(value: &Value) -> f64 {
    match value {
        Value::Undefined => f64::NAN,
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Number(n) => *n,
        Value::Str(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                0.0
            } else {
                trimmed.parse().unwrap_or(f64::NAN)
            }
        }
        _ => f64::NAN,
    }
}

pub(crate) fn string(value: &Value) -> String {
    match value {
        Value::Undefined => String::from("undefined"),
        Value::Null => String::from("null"),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => number_text(*n),
        Value::Str(s) => s.to_string(),
        Value::Array(items) => items
            .lock()
            .expect("unpoisoned")
            .iter()
            .map(|item| match item {
                Value::Undefined | Value::Null => String::new(),
                other => string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => match message_field(value) {
            Some(message) => format!("Error: {message}"),
            None => String::from("[object Object]"),
        },
        Value::Function(source) => source.to_string(),
        Value::Regex(regex) => format!("/{}/{}", regex.0, regex.1),
        Value::Native(native) => format!("[{}]", native.kind),
    }
}

pub(crate) fn number_text(n: f64) -> String {
    if n.is_nan() {
        return String::from("NaN");
    }
    if n.is_infinite() {
        return String::from(if n > 0.0 { "Infinity" } else { "-Infinity" });
    }
    if n == n.trunc() && n.abs() < 1e21 {
        return format!("{}", n as i128);
    }
    let mut shown = String::new();
    let _ = write!(shown, "{n}");
    shown
}

fn message_field(value: &Value) -> Option<String> {
    let Value::Object(fields) = value else {
        return None;
    };
    let fields = fields.lock().expect("unpoisoned");
    let is_error = fields.iter().any(|(name, value)| {
        name == "name" && matches!(value, Value::Str(s) if s.ends_with("Error"))
    });
    if !is_error {
        return None;
    }
    fields
        .iter()
        .find(|(name, _)| name == "message")
        .map(|(_, value)| string(value))
}

/// How a value reads in logs and results: strings quoted inside arrays and objects, the rest as
/// JSON where it can be.
pub(crate) fn shown(value: &Value) -> String {
    match value {
        Value::Str(s) => s.to_string(),
        Value::Array(_) | Value::Object(_) => {
            if let Some(message) = message_field(value) {
                return format!("Error: {message}");
            }
            to_json(value).to_string()
        }
        other => string(other),
    }
}

pub(crate) fn cut(text: &str) -> String {
    if text.chars().count() <= SHOWN {
        return text.to_owned();
    }
    let kept: String = text.chars().take(SHOWN).collect();
    format!("{kept}... ({} characters in all)", text.chars().count())
}

/// The value as JSON for the page or the result. Functions become their source text.
pub(crate) fn to_json(value: &Value) -> Json {
    fn inner(value: &Value, depth: usize) -> Json {
        if depth > 32 {
            return Json::Null;
        }
        match value {
            Value::Undefined | Value::Null => Json::Null,
            Value::Bool(b) => json!(b),
            Value::Number(n) if n.is_finite() => {
                if *n == n.trunc() && n.abs() < 9e15 {
                    json!(*n as i64)
                } else {
                    json!(n)
                }
            }
            Value::Number(_) => Json::Null,
            Value::Str(s) => json!(s.as_ref()),
            Value::Array(items) => Json::Array(
                items
                    .lock()
                    .expect("unpoisoned")
                    .iter()
                    .map(|item| inner(item, depth + 1))
                    .collect(),
            ),
            Value::Object(fields) => Json::Object(
                fields
                    .lock()
                    .expect("unpoisoned")
                    .iter()
                    .filter(|(_, value)| !matches!(value, Value::Undefined))
                    .map(|(name, value)| (name.clone(), inner(value, depth + 1)))
                    .collect(),
            ),
            other => json!(string(other)),
        }
    }
    inner(value, 0)
}

pub(crate) fn from_json(json: &Json) -> Value {
    match json {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => Value::Number(n.as_f64().unwrap_or(f64::NAN)),
        Json::String(s) => Value::Str(Arc::from(s.as_str())),
        Json::Array(items) => array(items.iter().map(from_json).collect()),
        Json::Object(fields) => object(
            fields
                .iter()
                .map(|(name, value)| (name.clone(), from_json(value)))
                .collect(),
        ),
    }
}

/// The source of a function passed to the host, such as to `page.evaluate`.
pub(crate) fn function_source(value: &Value) -> Option<String> {
    match value {
        Value::Function(source) => Some(source.to_string()),
        _ => None,
    }
}
