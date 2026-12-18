use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::thread;

use zbus::blocking::Connection;
use zbus::blocking::Proxy;
use zbus::blocking::proxy::SignalIterator;
use zbus::zvariant::Value;

use super::Clicked;

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const BODY_MARKUP: &str = "body-markup";
const DEFAULT_ACTION: &str = "default";
const DESKTOP_ENTRY: &str = "dotori";
const ICON: &str = "dotori";
const NORMAL_URGENCY: u8 = 1;
const SERVER_DEFAULT_TIMEOUT: i32 = -1;

type Shown = Arc<Mutex<HashMap<String, u32>>>;

pub(super) struct Bus {
    connection: Connection,
    proxy: Proxy<'static>,
    app_name: String,
    shown: Shown,
    markup: bool,
}

impl Bus {
    pub(super) fn new(_: &str, app_name: &str, clicked: Clicked) -> Result<Self, String> {
        let connection = Connection::session().map_err(|error| error.to_string())?;
        Self::over(connection, app_name, clicked)
    }

    #[cfg(test)]
    pub(super) fn at(address: &str, app_name: &str, clicked: Clicked) -> Result<Self, String> {
        let connection = zbus::blocking::connection::Builder::address(address)
            .and_then(zbus::blocking::connection::Builder::build)
            .map_err(|error| error.to_string())?;
        Self::over(connection, app_name, clicked)
    }

    fn over(connection: Connection, app_name: &str, clicked: Clicked) -> Result<Self, String> {
        let proxy =
            Proxy::new(&connection, SERVICE, PATH, SERVICE).map_err(|error| error.to_string())?;
        proxy
            .call_method("GetServerInformation", &())
            .map_err(|error| format!("no notification service answers: {error}"))?;
        let markup = proxy
            .call::<_, _, Vec<String>>("GetCapabilities", &())
            .is_ok_and(|capabilities| capabilities.iter().any(|name| name == BODY_MARKUP));
        let signals = proxy
            .receive_all_signals()
            .map_err(|error| error.to_string())?;
        let shown = Shown::default();
        let listening = Arc::clone(&shown);
        thread::Builder::new()
            .name(String::from("dotori-notice-signals"))
            .spawn(move || listen(signals, &clicked, &listening))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            connection,
            proxy,
            app_name: app_name.to_owned(),
            shown,
            markup,
        })
    }

    pub(super) fn show(&self, tag: &str, title: &str, body: &str) -> Result<(), String> {
        let replaces = lock(&self.shown).get(tag).copied().unwrap_or(0);
        let body = if self.markup {
            escaped(body)
        } else {
            body.to_owned()
        };
        let hints = HashMap::from([
            ("desktop-entry", Value::from(DESKTOP_ENTRY)),
            ("urgency", Value::U8(NORMAL_URGENCY)),
        ]);
        let id: u32 = self
            .proxy
            .call(
                "Notify",
                &(
                    self.app_name.as_str(),
                    replaces,
                    ICON,
                    title,
                    body,
                    vec![DEFAULT_ACTION, ""],
                    hints,
                    SERVER_DEFAULT_TIMEOUT,
                ),
            )
            .map_err(|error| error.to_string())?;
        lock(&self.shown).insert(tag.to_owned(), id);
        Ok(())
    }

    pub(super) fn withdraw(&self, tag: &str) -> Result<(), String> {
        let id = lock(&self.shown).remove(tag);
        id.map_or(Ok(()), |id| self.close(id))
    }

    pub(super) fn withdraw_all(&self) -> Result<(), String> {
        let ids: Vec<u32> = lock(&self.shown).drain().map(|(_, id)| id).collect();
        ids.into_iter().try_for_each(|id| self.close(id))
    }

    fn close(&self, id: u32) -> Result<(), String> {
        match self.proxy.call_method("CloseNotification", &(id,)) {
            Ok(_) | Err(zbus::Error::MethodError(..)) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.connection.clone().close();
    }
}

pub(super) fn escaped(text: &str) -> String {
    let mut markup = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => markup.push_str("&amp;"),
            '<' => markup.push_str("&lt;"),
            '>' => markup.push_str("&gt;"),
            other => markup.push(other),
        }
    }
    markup
}

fn lock(shown: &Shown) -> std::sync::MutexGuard<'_, HashMap<String, u32>> {
    shown.lock().unwrap_or_else(PoisonError::into_inner)
}

fn listen(signals: SignalIterator<'static>, clicked: &Clicked, shown: &Shown) {
    for signal in signals {
        let header = signal.header();
        let Some(member) = header.member() else {
            continue;
        };
        let body = signal.body();
        match member.as_str() {
            "ActionInvoked" => {
                let Ok((id, action)) = body.deserialize::<(u32, String)>() else {
                    continue;
                };
                let tag = lock(shown)
                    .iter()
                    .find_map(|(tag, shown)| (*shown == id).then(|| tag.clone()));
                if let Some(tag) = tag.filter(|_| action == DEFAULT_ACTION) {
                    clicked(tag);
                }
            }
            "NotificationClosed" => {
                if let Ok((id, _)) = body.deserialize::<(u32, u32)>() {
                    lock(shown).retain(|_, shown| *shown != id);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "linux_bus.test.rs"]
mod tests;
