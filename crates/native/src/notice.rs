//! Desktop notifications: a toast on Windows, a user notification on macOS, and a freedesktop
//! notification over D-Bus on Linux, behind one safe type. A notification has a tag, and showing
//! another with the same tag replaces the first. Clicking one calls back with its tag.

use std::fmt;
use std::sync::Arc;

#[cfg(target_os = "linux")]
mod linux_bus;
#[cfg(target_os = "macos")]
mod macos_center;
#[cfg(target_os = "windows")]
mod windows_toast;

const MAX_TAG: usize = 256;
const MAX_TITLE: usize = 256;
const MAX_BODY: usize = 1024;
const ELLIPSIS: char = '…';

type Clicked = Arc<dyn Fn(String) + Send + Sync>;

#[cfg(target_os = "linux")]
type Platform = linux_bus::Bus;
#[cfg(target_os = "macos")]
type Platform = macos_center::Center;
#[cfg(target_os = "windows")]
type Platform = windows_toast::Toasts;

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
enum Platform {}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
impl Platform {
    fn new(_: &str, _: &str, _: Clicked) -> Result<Self, String> {
        Err(String::from(
            "this system has no desktop notifications dotori can use",
        ))
    }

    fn show(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
        match *self {}
    }

    fn withdraw(&self, _: &str) -> Result<(), String> {
        match *self {}
    }

    fn withdraw_all(&self) -> Result<(), String> {
        match *self {}
    }
}

/// The desktop's notifications for this app.
pub struct Notifier {
    platform: Platform,
}

impl fmt::Debug for Notifier {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Notifier").finish_non_exhaustive()
    }
}

impl Notifier {
    /// Connects to the desktop's notifications for the app Windows knows by `app_id`, the id of
    /// the Start menu shortcut that carries it. `clicked` hears the tag of
    /// each notification the owner clicks, on a thread of the desktop's choosing. It fails where
    /// the desktop has nothing to show notifications, as on macOS outside an app bundle or on
    /// Linux with no notification service, and the caller may try again later.
    pub fn new(
        app_id: &str,
        clicked: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let app_id = plain_name(app_id, "the app id")?;
        Platform::new(app_id, Arc::new(clicked)).map(|platform| Self { platform })
    }

    #[cfg(all(test, target_os = "linux"))]
    fn on_bus(
        address: &str,
        clicked: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        Platform::at(address, Arc::new(clicked)).map(|platform| Self { platform })
    }

    /// Shows a notification tagged `tag`, in place of the one with that tag if it is still shown.
    /// `app_name` is what the desktop says it came from, where the notification itself carries
    /// that, as on Linux.
    /// A title or body too long for a notification is cut.
    pub fn show(&self, app_name: &str, tag: &str, title: &str, body: &str) -> Result<(), String> {
        let app_name = plain_name(app_name, "the app name")?;
        let tag = checked_tag(tag)?;
        self.platform.show(
            app_name,
            tag,
            &capped(title, MAX_TITLE),
            &capped(body, MAX_BODY),
        )
    }

    /// Takes back the notification tagged `tag`, if it is still shown.
    pub fn withdraw(&self, tag: &str) -> Result<(), String> {
        self.platform.withdraw(checked_tag(tag)?)
    }

    /// Takes back every notification this app still shows.
    pub fn withdraw_all(&self) -> Result<(), String> {
        self.platform.withdraw_all()
    }
}

fn checked_tag(tag: &str) -> Result<&str, String> {
    if tag.is_empty() || tag.len() > MAX_TAG || tag.chars().any(char::is_control) {
        return Err(String::from(
            "a notification tag is 1 to 256 bytes with no control characters",
        ));
    }
    Ok(tag)
}

fn plain_name<'a>(name: &'a str, what: &str) -> Result<&'a str, String> {
    if name.is_empty() || name.len() > MAX_TAG || name.chars().any(char::is_control) {
        return Err(format!(
            "{what} is 1 to 256 bytes with no control characters"
        ));
    }
    Ok(name)
}

fn capped(text: &str, limit: usize) -> String {
    let mut shown: String = text
        .chars()
        .map(|character| {
            if character.is_control() && character != '\n' {
                ' '
            } else {
                character
            }
        })
        .take(limit)
        .collect();
    if text.chars().count() > limit {
        shown.pop();
        shown.push(ELLIPSIS);
    }
    shown
}

#[cfg(test)]
#[path = "notice.test.rs"]
mod tests;
