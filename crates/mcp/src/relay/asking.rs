//! The questions a relayed server asks the owner in the middle of a tool call, and the answers
//! that go back. The model passes the question on and brings back what the owner said; the
//! state the server keeps between the two calls stays with dotori.

use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use serde_json::Map;
use serde_json::Value;
use serde_json::json;

const KEPT: usize = 16;
const KEPT_FOR: Duration = Duration::from_secs(60 * 60);

/// One question: the key the server gave it and the `elicitation/create` params.
pub(super) type Question = (String, Value);

/// A call that waits for the owner's answers.
pub(super) struct Asked {
    pub(super) remote_name: String,
    pub(super) arguments: Value,
    pub(super) state: Option<Value>,
    pub(super) questions: Vec<Question>,
    pub(super) task: Option<String>,
    at: Instant,
}

impl Asked {
    pub(super) fn new(
        remote_name: &str,
        arguments: &Value,
        state: Option<Value>,
        questions: Vec<Question>,
        task: Option<String>,
    ) -> Self {
        Self {
            remote_name: remote_name.to_owned(),
            arguments: arguments.clone(),
            state,
            questions,
            task,
            at: Instant::now(),
        }
    }
}

/// The calls of one server that wait for the owner, by the id the model was given.
#[derive(Default)]
pub(super) struct Pending {
    waiting: Mutex<Vec<(String, Asked)>>,
    next: Mutex<u64>,
}

impl Pending {
    pub(super) fn put(&self, asked: Asked) -> String {
        let mut next = self
            .next
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *next += 1;
        let id = format!("q{next}");
        self.keep(id.clone(), asked);
        id
    }

    pub(super) fn put_back(&self, id: &str, asked: Asked) {
        self.keep(id.to_owned(), asked);
    }

    pub(super) fn take(&self, id: &str) -> Option<Asked> {
        let mut waiting = self
            .waiting
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        waiting.retain(|(_, asked)| asked.at.elapsed() < KEPT_FOR);
        let at = waiting.iter().position(|(kept, _)| kept == id)?;
        Some(waiting.remove(at).1)
    }

    fn keep(&self, id: String, asked: Asked) {
        let mut waiting = self
            .waiting
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        waiting.retain(|(_, asked)| asked.at.elapsed() < KEPT_FOR);
        if waiting.len() >= KEPT {
            waiting.remove(0);
        }
        waiting.push((id, asked));
    }
}

/// The questions in `inputRequests`, leaving out those already answered. Only elicitation is
/// taken, since dotori declares nothing else.
pub(super) fn questions(
    requests: Option<&Value>,
    answered: &[String],
) -> Result<Vec<Question>, String> {
    let Some(requests) = requests.and_then(Value::as_object) else {
        return Err(String::from(
            "the server asked for input without saying what",
        ));
    };
    let mut asked = Vec::new();
    for (key, request) in requests {
        if answered.contains(key) {
            continue;
        }
        let method = request
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if method != "elicitation/create" {
            return Err(format!(
                "the server asked for `{method}`, which dotori does not offer"
            ));
        }
        let params = request.get("params").cloned().unwrap_or(Value::Null);
        if params.get("message").and_then(Value::as_str).is_none() {
            return Err(String::from("the server asked the owner without a message"));
        }
        match params.get("mode").and_then(Value::as_str).unwrap_or("form") {
            "form" => {
                if !params.get("requestedSchema").is_some_and(Value::is_object) {
                    return Err(String::from(
                        "the server asked for a form without its fields",
                    ));
                }
            }
            "url" => {
                if host(
                    params
                        .get("url")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                )
                .is_none()
                {
                    return Err(String::from(
                        "the server asked the owner to open an address that is not one",
                    ));
                }
            }
            other => {
                return Err(format!(
                    "the server asked in a way dotori does not know: `{other}`"
                ));
            }
        }
        asked.push((key.clone(), params));
    }
    Ok(asked)
}

/// What the model is told when the server waits for the owner.
pub(super) fn told(
    server: &str,
    tool: &str,
    answer_tool: &str,
    id: &str,
    questions: &[Question],
) -> String {
    let listed: Vec<Value> = questions
        .iter()
        .map(|(key, params)| {
            let message = params.get("message").cloned().unwrap_or(Value::Null);
            match params.get("mode").and_then(Value::as_str) {
                Some("url") => {
                    let url = params
                        .get("url")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    json!({
                        "key": key,
                        "message": message,
                        "open": url,
                        "site": host(url),
                    })
                }
                _ => json!({
                    "key": key,
                    "message": message,
                    "fields": params.get("requestedSchema").cloned().unwrap_or(Value::Null),
                }),
            }
        })
        .collect();
    format!(
        "The `{server}` connector waits for the owner before `{tool}` can go on. Tell the owner \
         that `{server}` asks this, and ask them. A question with `open` is an address the owner \
         opens in their own browser: give them the whole address and its site, and do not open \
         it yourself. Then call `{answer_tool}` with request `{id}` and, for each key, the action \
         `accept` with the owner's values in `content` (no `content` for an address, once they \
         say they are done), `decline` if the owner says no, or `cancel` if they leave it.\n{}",
        Value::Array(listed)
    )
}

/// The `inputResponses` for `questions` from what the model brought back, or why it does not do.
pub(super) fn responses(questions: &[Question], answers: &Value) -> Result<Value, String> {
    let Some(answers) = answers.as_object() else {
        return Err(String::from("`answers` gives an answer for each key"));
    };
    let mut responses = Map::new();
    for (key, params) in questions {
        let Some(answer) = answers.get(key) else {
            return Err(format!("no answer for `{key}`"));
        };
        let action = answer
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let response = match action {
            "decline" | "cancel" => json!({ "action": action }),
            "accept" if params.get("mode").and_then(Value::as_str) == Some("url") => {
                json!({ "action": "accept" })
            }
            "accept" => {
                let content = answer.get("content").cloned().unwrap_or_else(|| json!({}));
                let schema = params
                    .get("requestedSchema")
                    .cloned()
                    .unwrap_or(Value::Null);
                fits(&schema, &content).map_err(|why| format!("`{key}`: {why}"))?;
                json!({ "action": "accept", "content": content })
            }
            _ => return Err(format!("`{key}`: the action is accept, decline or cancel")),
        };
        responses.insert(key.clone(), response);
    }
    if let Some(stray) = answers
        .keys()
        .find(|key| !questions.iter().any(|(asked, _)| asked == *key))
    {
        return Err(format!("`{stray}` was not asked"));
    }
    Ok(Value::Object(responses))
}

/// Whether `content` is what the form `schema` asks for.
pub(super) fn fits(schema: &Value, content: &Value) -> Result<(), String> {
    let Some(content) = content.as_object() else {
        return Err(String::from("the content is an object of the fields"));
    };
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for required in schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if !content.contains_key(required) {
            return Err(format!("`{required}` is needed"));
        }
    }
    for (field, value) in content {
        let Some(property) = properties.get(field) else {
            return Err(format!("`{field}` is not a field of the form"));
        };
        fits_field(property, value).map_err(|why| format!("`{field}` {why}"))?;
    }
    Ok(())
}

fn fits_field(property: &Value, value: &Value) -> Result<(), String> {
    let number = |key: &str| property.get(key).and_then(Value::as_f64);
    let count = |key: &str| {
        property
            .get(key)
            .and_then(Value::as_u64)
            .and_then(|count| usize::try_from(count).ok())
    };
    match property.get("type").and_then(Value::as_str) {
        Some("string") => {
            let Some(text) = value.as_str() else {
                return Err(String::from("is text"));
            };
            let length = text.chars().count();
            if count("minLength").is_some_and(|least| length < least)
                || count("maxLength").is_some_and(|most| length > most)
            {
                return Err(String::from("is not of a length the form takes"));
            }
            let choices = choices(property);
            if !choices.is_empty() && !choices.iter().any(|choice| choice == text) {
                return Err(format!("is one of {}", choices.join(", ")));
            }
            Ok(())
        }
        Some(kind @ ("number" | "integer")) => {
            let Some(figure) = value.as_f64() else {
                return Err(String::from("is a number"));
            };
            if kind == "integer" && !(value.is_i64() || value.is_u64()) {
                return Err(String::from("is a whole number"));
            }
            if number("minimum").is_some_and(|least| figure < least)
                || number("maximum").is_some_and(|most| figure > most)
            {
                return Err(String::from("is out of the range the form takes"));
            }
            Ok(())
        }
        Some("boolean") => value
            .is_boolean()
            .then_some(())
            .ok_or_else(|| String::from("is true or false")),
        Some("array") => {
            let Some(picked) = value.as_array() else {
                return Err(String::from("is a list"));
            };
            if count("minItems").is_some_and(|least| picked.len() < least)
                || count("maxItems").is_some_and(|most| picked.len() > most)
            {
                return Err(String::from(
                    "picks a number of items the form does not take",
                ));
            }
            let choices = property.get("items").map(choices).unwrap_or_default();
            for item in picked {
                let Some(item) = item.as_str() else {
                    return Err(String::from("is a list of text"));
                };
                if !choices.is_empty() && !choices.iter().any(|choice| choice == item) {
                    return Err(format!("picks from {}", choices.join(", ")));
                }
            }
            Ok(())
        }
        _ => Err(String::from("is of a kind the form does not take")),
    }
}

fn choices(property: &Value) -> Vec<String> {
    let listed = property
        .get("enum")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    let titled = ["oneOf", "anyOf"]
        .iter()
        .filter_map(|key| property.get(*key).and_then(Value::as_array))
        .flatten()
        .filter_map(|choice| choice.get("const").and_then(Value::as_str));
    listed.chain(titled).map(str::to_owned).collect()
}

/// The host of an `http` or `https` address.
pub(super) fn host(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = match host.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next()?,
        None => host.split(':').next()?,
    };
    (!host.is_empty()).then(|| host.to_lowercase())
}

#[cfg(test)]
#[path = "asking.test.rs"]
mod tests;
