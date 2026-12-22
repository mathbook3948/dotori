use serde_json::Value as Json;
use serde_json::json;

/// The key events for a key such as `Enter`, `a` or `Control+A`, down then up.
pub(crate) fn key_events(combo: &str) -> Result<Vec<Json>, String> {
    let parts: Vec<&str> = if combo == "+" {
        vec!["+"]
    } else {
        combo.split('+').collect()
    };
    let (key, held) = parts.split_last().ok_or("an empty key")?;
    let mut modifiers = 0;
    for name in held {
        modifiers |= match *name {
            "Alt" => 1,
            "Control" => 2,
            "Meta" => 4,
            "Shift" => 8,
            "ControlOrMeta" => {
                if cfg!(target_os = "macos") {
                    4
                } else {
                    2
                }
            }
            other => return Err(format!("unknown modifier `{other}`")),
        };
    }
    let named: Option<(&str, i64, &str)> = match *key {
        "Enter" => Some(("Enter", 13, "\r")),
        "Tab" => Some(("Tab", 9, "")),
        "Escape" => Some(("Escape", 27, "")),
        "Backspace" => Some(("Backspace", 8, "")),
        "Delete" => Some(("Delete", 46, "")),
        "ArrowUp" => Some(("ArrowUp", 38, "")),
        "ArrowDown" => Some(("ArrowDown", 40, "")),
        "ArrowLeft" => Some(("ArrowLeft", 37, "")),
        "ArrowRight" => Some(("ArrowRight", 39, "")),
        "Home" => Some(("Home", 36, "")),
        "End" => Some(("End", 35, "")),
        "PageUp" => Some(("PageUp", 33, "")),
        "PageDown" => Some(("PageDown", 34, "")),
        "Space" | " " => Some((" ", 32, " ")),
        _ => None,
    };
    let (key, code, typed) = match named {
        Some((key, code, typed)) => (key.to_owned(), code, typed.to_owned()),
        None => {
            let mut chars = key.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else {
                return Err(format!("unknown key `{key}`"));
            };
            let code = virtual_key(c);
            (c.to_string(), code, c.to_string())
        }
    };
    let typed = if modifiers & (1 | 2 | 4) != 0 {
        String::new()
    } else {
        typed
    };
    let mut down = json!({ "type": if typed.is_empty() { "rawKeyDown" } else { "keyDown" }, "key": key, "windowsVirtualKeyCode": code, "modifiers": modifiers });
    if !typed.is_empty() {
        down["text"] = json!(typed);
    }
    if key.len() == 1 && modifiers & 2 != 0 && key.eq_ignore_ascii_case("a") {
        down["commands"] = json!(["selectAll"]);
    }
    let up = json!({ "type": "keyUp", "key": key, "windowsVirtualKeyCode": code, "modifiers": modifiers });
    Ok(vec![down, up])
}

fn virtual_key(c: char) -> i64 {
    match c {
        'a'..='z' | 'A'..='Z' | '0'..='9' => i64::from(u32::from(c.to_ascii_uppercase())),
        ')' => 48,
        '!' => 49,
        '@' => 50,
        '#' => 51,
        '$' => 52,
        '%' => 53,
        '^' => 54,
        '&' => 55,
        '*' => 56,
        '(' => 57,
        ';' | ':' => 186,
        '=' | '+' => 187,
        ',' | '<' => 188,
        '-' | '_' => 189,
        '.' | '>' => 190,
        '/' | '?' => 191,
        '`' | '~' => 192,
        '[' | '{' => 219,
        '\\' | '|' => 220,
        ']' | '}' => 221,
        '\'' | '"' => 222,
        _ => 0,
    }
}
