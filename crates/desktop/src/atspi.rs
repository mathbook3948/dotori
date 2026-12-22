use std::path::PathBuf;
use std::time::Duration;

use atspi_common::CoordType;
use atspi_common::Interface;
use atspi_common::Role as AtspiRole;
use atspi_common::State;
use atspi_proxies::accessible::AccessibleProxyBlocking;
use atspi_proxies::action::ActionProxyBlocking;
use atspi_proxies::bus::BusProxyBlocking;
use atspi_proxies::component::ComponentProxyBlocking;
use atspi_proxies::device_event_controller::DeviceEventControllerProxyBlocking;
use atspi_proxies::device_event_controller::KeySynthType;
use atspi_proxies::editable_text::EditableTextProxyBlocking;
use atspi_proxies::text::TextProxyBlocking;
use atspi_proxies::value::ValueProxyBlocking;
use dotori_native::desktop::Ends;
use dotori_native::desktop::Pixels;
use dotori_native::desktop::Text;
use zbus::blocking::Connection;
use zbus::blocking::fdo::DBusProxy;
use zbus::names::BusName;

use crate::Desktop;
use crate::act;
use crate::blocked::Program;
use crate::model::Action;
use crate::model::Frame;
use crate::model::Key;
use crate::model::Limit;
use crate::model::Node;
use crate::model::Role;
use crate::model::States;
use crate::model::Target;
use crate::model::Window;
use crate::protocol::Failure;
use crate::walk;
use crate::walk::Budget;
use crate::walk::Hands;
use crate::walk::Source;
use crate::walk::Wall;
use crate::x11;

const REGISTRY: &str = "org.a11y.atspi.Registry";
const ROOT: &str = "/org/a11y/atspi/accessible/root";
const CALL_TIMEOUT: Duration = Duration::from_secs(2);
const KEY_LOOKS: usize = 20;
const KEY_LOOK_EVERY: Duration = Duration::from_millis(25);
const PRESSES: [&str; 6] = ["click", "press", "activate", "toggle", "jump", "open"];
const OPENS: [&str; 5] = [
    "open",
    "double click",
    "double-click",
    "doubleclick",
    "activate",
];

/// The windows on a Linux desktop, read through AT-SPI on the accessibility bus.
#[derive(Default)]
pub(crate) struct Atspi {
    bus: Option<Connection>,
}

impl Atspi {
    fn bus(&mut self) -> Result<Connection, Failure> {
        if let Some(bus) = &self.bus {
            return Ok(bus.clone());
        }
        let address = match std::env::var("AT_SPI_BUS_ADDRESS") {
            Ok(address) if !address.is_empty() => address,
            _ => {
                let session = Connection::session().map_err(|error| {
                    Failure::Other(format!("the session bus cannot be reached: {error}"))
                })?;
                BusProxyBlocking::new(&session)
                    .and_then(|bus| bus.get_address())
                    .map_err(|error| {
                        Failure::Other(format!("the accessibility bus cannot be found: {error}"))
                    })?
            }
        };
        let bus = zbus::blocking::connection::Builder::address(address.as_str())
            .map(|builder| builder.method_timeout(CALL_TIMEOUT))
            .and_then(|builder| builder.build())
            .map_err(|error| {
                Failure::Other(format!("the accessibility bus cannot be reached: {error}"))
            })?;
        self.bus = Some(bus.clone());
        Ok(bus)
    }
}

impl Desktop for Atspi {
    fn windows(&mut self) -> Result<Vec<(Window, Program)>, Failure> {
        let bus = self.bus()?;
        let registry = accessible(&bus, REGISTRY, ROOT)
            .ok_or_else(|| Failure::Other(String::from("the accessibility registry is gone")))?;
        let apps = registry.get_children().map_err(|error| {
            Failure::Other(format!(
                "the accessibility registry did not answer: {error}"
            ))
        })?;
        let daemon = DBusProxy::new(&bus).ok();
        let mut found = Vec::new();
        for app in apps {
            let Some(name) = app.name_as_str().map(str::to_owned) else {
                continue;
            };
            let Some(proxy) = accessible(&bus, &name, app.path_as_str()) else {
                continue;
            };
            let pid = daemon
                .as_ref()
                .and_then(|daemon| {
                    BusName::try_from(name.as_str())
                        .ok()
                        .and_then(|bus_name| daemon.get_connection_unix_process_id(bus_name).ok())
                })
                .unwrap_or(0);
            let executable = (pid != 0)
                .then(|| std::fs::read_link(format!("/proc/{pid}/exe")).ok())
                .flatten();
            let app_name = proxy
                .name()
                .ok()
                .filter(|app_name| !app_name.is_empty())
                .or_else(|| executable_name(executable.as_ref()))
                .unwrap_or_default();
            let Ok(windows) = proxy.get_children() else {
                continue;
            };
            for window in windows {
                let path = window.path_as_str().to_owned();
                let Some(window) = accessible(&bus, &name, &path) else {
                    continue;
                };
                let states = window.get_state().unwrap_or_default();
                if !states.contains(State::Visible) && !states.contains(State::Showing) {
                    continue;
                }
                let program = Program {
                    executable: executable.clone(),
                    bundle: None,
                };
                found.push((
                    Window {
                        id: format!("{name}{path}"),
                        app: app_name.clone(),
                        program: program.name(),
                        pid,
                        title: window.name().unwrap_or_default(),
                        focused: states.contains(State::Active),
                    },
                    program,
                ));
            }
        }
        Ok(found)
    }

    fn read(&mut self, id: &str, budget: Budget) -> Result<(Node, Vec<Limit>), Failure> {
        let mut clock = Wall::start();
        let bus = self.bus()?;
        let at = id.find('/').ok_or(Failure::Gone)?;
        let root = (id[..at].to_owned(), id[at..].to_owned());
        let mut tree = Tree { bus };
        walk::read(&mut tree, &root, budget, &mut clock)
    }

    fn capture(&mut self, window: &Window) -> Result<Pixels, Failure> {
        let on_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty());
        let on_x = std::env::var_os("DISPLAY").is_some_and(|name| !name.is_empty());
        if on_wayland || !on_x {
            return Err(Failure::NoCapture);
        }
        if window.pid == 0 {
            return Err(Failure::Other(String::from(
                "which program shows this window is unknown, so its picture is not taken",
            )));
        }
        let bus = self.bus()?;
        let at = window.id.find('/').ok_or(Failure::Gone)?;
        let extents = proxy(
            ComponentProxyBlocking::builder(&bus),
            &window.id[..at],
            &window.id[at..],
        )
        .and_then(|component| component.get_extents(CoordType::Screen).ok());
        x11::capture(window.pid, &window.title, extents)
    }

    fn runs_above(&mut self, _window: &Window) -> bool {
        false
    }

    fn owner_using(&mut self) -> bool {
        std::env::var_os("DISPLAY").is_some_and(|name| !name.is_empty()) && x11::held()
    }

    fn frame(&mut self, _window: &Window) -> Result<Frame, Failure> {
        Err(Failure::NoAction(String::from(
            "on Linux dotori never moves the mouse, so it clicks only numbered elements; read the \
             window and act on an element instead",
        )))
    }

    fn click(&mut self, window: &Window, _at: (i32, i32), _times: usize) -> Result<(), Failure> {
        self.frame(window).map(|_| ())
    }

    fn act(&mut self, id: &str, target: &Target, action: &Action) -> Result<(), Failure> {
        let bus = self.bus()?;
        let at = id.find('/').ok_or(Failure::Gone)?;
        let root = (id[..at].to_owned(), id[at..].to_owned());
        act::act(&mut Tree { bus }, &root, target, action)?;
        std::thread::sleep(act::AFTER);
        Ok(())
    }
}

fn executable_name(executable: Option<&PathBuf>) -> Option<String> {
    executable
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
}

fn accessible<'a>(bus: &Connection, name: &str, path: &str) -> Option<AccessibleProxyBlocking<'a>> {
    proxy(AccessibleProxyBlocking::builder(bus), name, path)
}

struct Tree {
    bus: Connection,
}

impl Source for Tree {
    type Element = (String, String);
    type Error = Failure;

    fn node(&mut self, (name, path): &Self::Element, keep: Ends) -> Result<Node, Failure> {
        let element = accessible(&self.bus, name, path).ok_or(Failure::Gone)?;
        let role = element.get_role().map_err(|error| missed(&error))?;
        let states = answered(element.get_state())?.unwrap_or_default();
        let interfaces = answered(element.get_interfaces())?.unwrap_or_default();
        let secret = role == AtspiRole::PasswordText;
        let checkable = matches!(
            role,
            AtspiRole::CheckBox
                | AtspiRole::CheckMenuItem
                | AtspiRole::RadioButton
                | AtspiRole::RadioMenuItem
                | AtspiRole::ToggleButton
        ) || states.contains(State::Checkable);
        let mut label = answered(element.name())?.unwrap_or_default();
        let mut value = None;
        if !secret && interfaces.contains(Interface::Text) && holds_text(role) {
            let names = role_of(role) == Role::Text && label.is_empty();
            let keep = if names { walk::VALUE } else { keep };
            let text = match proxy(TextProxyBlocking::builder(&self.bus), name, path) {
                Some(text) => ends(&text, keep)?,
                None => None,
            }
            .map(walk::shown)
            .filter(|text| !text.is_empty());
            if names {
                label = text.unwrap_or_default();
            } else {
                value = text;
            }
        } else if interfaces.contains(Interface::Value) {
            value = match proxy(ValueProxyBlocking::builder(&self.bus), name, path) {
                Some(value) => answered(value.current_value())?.map(|value| value.to_string()),
                None => None,
            };
        }
        Ok(Node {
            role: role_of(role),
            name: label,
            value,
            states: States {
                focused: states.contains(State::Focused),
                disabled: !states.contains(State::Enabled) && !states.contains(State::Sensitive),
                selected: states.contains(State::Selected),
                checked: checkable.then(|| states.contains(State::Checked)),
                expanded: states
                    .contains(State::Expandable)
                    .then(|| states.contains(State::Expanded)),
                secret,
            },
            children: Vec::new(),
        })
    }

    fn children(
        &mut self,
        (name, path): &Self::Element,
        most: usize,
    ) -> Result<Vec<Self::Element>, Failure> {
        let Some(proxy) = accessible(&self.bus, name, path) else {
            return Ok(Vec::new());
        };
        let count = answered(proxy.child_count())?
            .and_then(|count| usize::try_from(count).ok())
            .unwrap_or(0);
        let mut children = Vec::new();
        for index in 0..count.min(most) {
            let Ok(index) = i32::try_from(index) else {
                break;
            };
            if let Some(child) = answered(proxy.get_child_at_index(index))?
                && let Some(name) = child.name_as_str()
            {
                children.push((name.to_owned(), child.path_as_str().to_owned()));
            }
        }
        Ok(children)
    }
}

impl Hands for Tree {
    fn act(&mut self, (name, path): &Self::Element, action: &Action) -> Result<(), Failure> {
        if let Some(component) = proxy(ComponentProxyBlocking::builder(&self.bus), name, path) {
            let _ = component.scroll_to(atspi_common::ScrollType::Anywhere);
        }
        let done = match action {
            Action::Press => self.perform(name, path, &PRESSES, "the element cannot be pressed")?,
            Action::DoubleClick => self.perform(
                name,
                path,
                &OPENS,
                "the app offers no way to open the element, and on Linux dotori never clicks \
                 with the mouse",
            )?,
            Action::SetText(text) => {
                proxy(EditableTextProxyBlocking::builder(&self.bus), name, path)
                    .ok_or_else(|| no_action("the element takes no text"))?
                    .set_text_contents(text)
                    .map_err(|error| failed("the text", &error))?
            }
            Action::Focus => proxy(ComponentProxyBlocking::builder(&self.bus), name, path)
                .ok_or_else(|| no_action("the element cannot take the keyboard"))?
                .grab_focus()
                .map_err(|error| failed("the focus", &error))?,
            Action::PressKey(key) => self.press_key(name, path, *key)?,
        };
        if done {
            Ok(())
        } else {
            Err(no_action("the app did not do it"))
        }
    }
}

impl Tree {
    fn press_key(&self, name: &str, path: &str, key: Key) -> Result<bool, Failure> {
        let _ = proxy(ComponentProxyBlocking::builder(&self.bus), name, path)
            .ok_or_else(|| no_action("the element cannot take the keyboard"))?
            .grab_focus();
        let focused = || {
            proxy(AccessibleProxyBlocking::builder(&self.bus), name, path)
                .and_then(|element| element.get_state().ok())
                .is_some_and(|states| states.contains(State::Focused))
        };
        let settled = (0..KEY_LOOKS).any(|_| {
            focused() || {
                std::thread::sleep(KEY_LOOK_EVERY);
                false
            }
        }) || focused();
        if !settled {
            return Err(no_action(
                "the keyboard could not be moved to the element, as when its window is behind \
                 another, so no key was pressed",
            ));
        }
        DeviceEventControllerProxyBlocking::new(&self.bus)
            .map_err(|error| failed("the keyboard", &error))?
            .generate_keyboard_event(key_sym(key), "", KeySynthType::Sym)
            .map_err(|error| failed("the key", &error))?;
        Ok(true)
    }

    fn perform(
        &self,
        name: &str,
        path: &str,
        wanted: &[&str],
        none: &str,
    ) -> Result<bool, Failure> {
        let acting = proxy(ActionProxyBlocking::builder(&self.bus), name, path)
            .ok_or_else(|| no_action(none))?;
        let names: Vec<String> = acting
            .get_actions()
            .map_err(|error| failed("its actions", &error))?
            .into_iter()
            .map(|action| action.name.to_lowercase())
            .collect();
        let index = wanted
            .iter()
            .find_map(|want| names.iter().position(|name| name == want))
            .ok_or_else(|| no_action(none))?;
        acting
            .do_action(i32::try_from(index).unwrap_or(i32::MAX))
            .map_err(|error| failed("the action", &error))
    }
}

fn key_sym(key: Key) -> i32 {
    match key {
        Key::Enter => 0xff0d,
        Key::Tab => 0xff09,
        Key::Escape => 0xff1b,
        Key::Backspace => 0xff08,
        Key::Delete => 0xffff,
        Key::Space => 0x20,
        Key::Up => 0xff52,
        Key::Down => 0xff54,
        Key::Left => 0xff51,
        Key::Right => 0xff53,
        Key::Home => 0xff50,
        Key::End => 0xff57,
        Key::PageUp => 0xff55,
        Key::PageDown => 0xff56,
    }
}

fn proxy<'a, P>(builder: zbus::blocking::proxy::Builder<'a, P>, name: &str, path: &str) -> Option<P>
where
    P: From<zbus::Proxy<'a>>,
{
    builder
        .destination(name.to_owned())
        .ok()?
        .path(path.to_owned())
        .ok()?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .ok()
}

fn no_action(why: &str) -> Failure {
    Failure::NoAction(String::from(why))
}

fn timed_out(error: &zbus::Error) -> bool {
    matches!(error, zbus::Error::InputOutput(io) if io.kind() == std::io::ErrorKind::TimedOut)
}

fn answered<T>(asked: zbus::Result<T>) -> Result<Option<T>, Failure> {
    match asked {
        Ok(found) => Ok(Some(found)),
        Err(error) if timed_out(&error) => Err(Failure::Busy),
        Err(_) => Ok(None),
    }
}

fn missed(error: &zbus::Error) -> Failure {
    if timed_out(error) {
        Failure::Busy
    } else {
        Failure::Gone
    }
}

fn failed(what: &str, error: &zbus::Error) -> Failure {
    match error {
        error if timed_out(error) => Failure::Unanswered,
        zbus::Error::MethodError(name, ..) if name.as_str().ends_with("UnknownMethod") => {
            no_action("the element cannot take this action")
        }
        _ => Failure::Other(format!("the app did not take {what}: {error}")),
    }
}

fn ends(text: &TextProxyBlocking<'_>, keep: Ends) -> Result<Option<Text>, Failure> {
    let (Ok(head), Ok(tail)) = (i32::try_from(keep.head), i32::try_from(keep.tail)) else {
        return Ok(None);
    };
    let Some(count) = answered(text.character_count())?.filter(|count| *count > 0) else {
        return Ok(None);
    };
    if count <= head.saturating_add(tail) {
        return Ok(answered(text.get_text(0, count))?.map(Text::Whole));
    }
    let Some(head_text) = answered(text.get_text(0, head))? else {
        return Ok(None);
    };
    Ok(Some(Text::Ends {
        head: head_text,
        cut: usize::try_from(count - head - tail).ok(),
        tail: answered(text.get_text(count - tail, count))?.unwrap_or_default(),
    }))
}

fn holds_text(role: AtspiRole) -> bool {
    matches!(
        role,
        AtspiRole::Text
            | AtspiRole::Entry
            | AtspiRole::Terminal
            | AtspiRole::Paragraph
            | AtspiRole::Label
            | AtspiRole::Static
            | AtspiRole::DocumentText
            | AtspiRole::SpinButton
            | AtspiRole::Caption
    )
}

fn role_of(role: AtspiRole) -> Role {
    match role {
        AtspiRole::Button | AtspiRole::ToggleButton | AtspiRole::PushButtonMenu => Role::Button,
        AtspiRole::Link => Role::Link,
        AtspiRole::Text
        | AtspiRole::Entry
        | AtspiRole::PasswordText
        | AtspiRole::Terminal
        | AtspiRole::SpinButton
        | AtspiRole::DateEditor
        | AtspiRole::Editbar => Role::TextField,
        AtspiRole::CheckBox | AtspiRole::CheckMenuItem => Role::CheckBox,
        AtspiRole::RadioButton | AtspiRole::RadioMenuItem => Role::RadioButton,
        AtspiRole::ComboBox => Role::ComboBox,
        AtspiRole::MenuItem | AtspiRole::Menu | AtspiRole::TearoffMenuItem => Role::MenuItem,
        AtspiRole::PageTab => Role::Tab,
        AtspiRole::ListItem => Role::ListItem,
        AtspiRole::TreeItem => Role::TreeItem,
        AtspiRole::TableCell
        | AtspiRole::ColumnHeader
        | AtspiRole::RowHeader
        | AtspiRole::TableColumnHeader
        | AtspiRole::TableRowHeader => Role::Cell,
        AtspiRole::Slider | AtspiRole::Dial => Role::Slider,
        AtspiRole::Heading => Role::Heading,
        AtspiRole::Label
        | AtspiRole::Static
        | AtspiRole::Paragraph
        | AtspiRole::Caption
        | AtspiRole::DocumentText
        | AtspiRole::ToolTip => Role::Text,
        AtspiRole::Image | AtspiRole::Icon => Role::Image,
        AtspiRole::Separator
        | AtspiRole::Filler
        | AtspiRole::RedundantObject
        | AtspiRole::ScrollBar => Role::Other,
        _ => Role::Group,
    }
}

#[cfg(test)]
#[path = "atspi.test.rs"]
mod tests;
