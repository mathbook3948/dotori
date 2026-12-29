//! What the dotori phone app calls in Rust. The phone joins the owner's PCs with an invite code,
//! then opens a line to one PC and talks to it as one of that PC's chat windows. Window lines
//! cross as JSON text, the same lines a chat window on a PC reads and writes.

use std::sync::Arc;

use dotori_core::markdown;
use dotori_core::markdown::Align;
use dotori_core::markdown::Block;
use dotori_core::markdown::Cell;
use dotori_core::markdown::Word;

use dotori_link::Code;
use dotori_link::Identity;
use dotori_link::KEY;
use dotori_link::away;
use dotori_link::hex;
use dotori_link::notice;
use dotori_link::seal;
use dotori_link::unhex;
use dotori_link::window::FromWindow;
use dotori_link::wire::Hello;
use dotori_link::wire::Refused;
use dotori_secret::Secret;
use serde_json::Value;
use serde_json::json;

uniffi::setup_scaffolding!();

/// Why a call into the link failed.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
pub enum LinkError {
    /// The text given is not what it should be: a device key, a code or a PC's key.
    Unreadable { what: String },
    /// The PC runs another version of dotori.
    OtherVersion,
    /// The owner took this phone away on a PC.
    Removed,
    /// The PC was not reached, or it refused.
    Refused { reason: String },
    /// This phone could not do its part, such as making a key.
    Failed { reason: String },
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable { what } => write!(formatter, "not a {what}"),
            Self::Removed => formatter.write_str("the owner took this phone away"),
            Self::OtherVersion => formatter.write_str("the PC runs another version of dotori"),
            Self::Refused { reason } | Self::Failed { reason } => formatter.write_str(reason),
        }
    }
}

impl std::error::Error for LinkError {}

impl From<Refused> for LinkError {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::OtherVersion { .. } => Self::OtherVersion,
            Refused::Removed => Self::Removed,
            Refused::Failed(reason) => Self::Refused { reason },
        }
    }
}

/// This phone's key pair as text, to keep where only the owner can read it.
#[derive(Clone, Debug)]
pub struct DeviceKey(Secret<String>);

uniffi::custom_type!(DeviceKey, String, {
    lower: |key| key.0.expose().clone(),
    try_lift: |text| Ok(DeviceKey(Secret::new(text))),
});

/// How this phone is known to the PCs: its key pair, its device id and the name the owner sees.
#[derive(Clone, Debug, uniffi::Record)]
pub struct Device {
    pub key: DeviceKey,
    pub device: String,
    pub name: String,
}

/// The PC a phone joined, and the address that reached it.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct JoinedPc {
    pub public_key: String,
    pub device: String,
    pub name: String,
    pub address: String,
}

const DEVICE_BYTES: usize = 8;

/// This phone as it joins the owner's PCs: a new key pair, a device id taken from its public key,
/// and `name`. Made for each join, since a key the owner took away is never approved again.
#[uniffi::export]
pub fn new_device(name: String) -> Result<Device, LinkError> {
    let identity = Identity::generate().map_err(|reason| LinkError::Failed { reason })?;
    Ok(Device {
        key: DeviceKey(identity.written()),
        device: format!("phone-{}", hex(&identity.public[..DEVICE_BYTES])),
        name,
    })
}

/// The addresses an invite code leads to, to show before joining.
#[uniffi::export]
pub fn code_addresses(code: String) -> Result<Vec<String>, LinkError> {
    read_code(&code).map(|code| code.addresses)
}

/// Joins the owner's PCs with the invite `code`, trying the addresses it carries in turn. The
/// PC that handed it out approves this phone as a window.
#[uniffi::export(async_runtime = "tokio")]
pub async fn join(device: Device, code: String) -> Result<JoinedPc, LinkError> {
    let identity = read_key(&device.key)?;
    let code = read_code(&code)?;
    let mut failed = LinkError::Refused {
        reason: String::from("the code names no address"),
    };
    for address in &code.addresses {
        match away::join(&identity, &hello(&device), &code, address).await {
            Ok(joined) => {
                return Ok(JoinedPc {
                    public_key: hex(&joined.public_key),
                    device: joined.hello.device,
                    name: joined.hello.name,
                    address: address.clone(),
                });
            }
            Err(refused) => failed = refused.into(),
        }
    }
    Err(failed)
}

/// Opens a line to the PC with `pc_key`, which approved this phone, at whichever of `addresses`
/// leads to it first.
#[uniffi::export(async_runtime = "tokio")]
pub async fn open(
    device: Device,
    pc_key: String,
    addresses: Vec<String>,
) -> Result<Arc<WindowLine>, LinkError> {
    let identity = read_key(&device.key)?;
    let pc = unhex(&pc_key)
        .and_then(|key| <[u8; KEY]>::try_from(key).ok())
        .ok_or_else(|| LinkError::Unreadable {
            what: String::from("PC key"),
        })?;
    let window = away::open(&identity, &hello(&device), &pc, &addresses).await?;
    Ok(Arc::new(WindowLine { window }))
}

/// An open line from this phone to one PC.
#[derive(Debug, uniffi::Object)]
pub struct WindowLine {
    window: away::Window,
}

#[uniffi::export(async_runtime = "tokio")]
impl WindowLine {
    /// Sends `line`, a message a chat window sends, as JSON. Says whether it was sent: false
    /// when it is not such a message or the line is gone.
    pub fn say(&self, line: String) -> bool {
        serde_json::from_str::<FromWindow>(&line).is_ok_and(|said| self.window.say(&said))
    }

    /// The address that led to the PC.
    pub fn address(&self) -> String {
        self.window.address().to_owned()
    }

    /// Ends the line at once. A call waiting on `next` gets nothing.
    pub fn close(&self) {
        self.window.close();
    }

    /// The next line the PC sends a chat window, as JSON, or nothing once the line is gone.
    pub async fn next(&self) -> Option<String> {
        let line = self.window.next().await?;
        serde_json::to_string(&line).ok()
    }
}

/// A new key to seal words with, in base64: one for the PC to seal this phone's notifications,
/// and one for the conversation the phone keeps. Each is made once and kept with the phone's key.
#[uniffi::export]
pub fn new_seal() -> Result<String, LinkError> {
    seal::new_seal()
        .map(Secret::into_inner)
        .map_err(|reason| LinkError::Failed { reason })
}

/// The notification a push carried, as JSON with its `tag`, `title` and `body`, opened with the
/// key [`new_seal`] made. `None` when `sealed` was not sealed with it.
#[uniffi::export]
pub fn open_notice(seal: String, sealed: String) -> Option<String> {
    let preview = notice::open(&Secret::new(seal), &sealed)?;
    serde_json::to_string(&preview).ok()
}

/// `words` sealed with a key [`new_seal`] made, for this phone to keep in the file
/// named `place`. `None` when
/// `seal` is not such a key.
#[uniffi::export]
pub fn seal_words(seal: String, place: String, words: String) -> Option<String> {
    seal::seal(&Secret::new(seal), place.as_bytes(), words.as_bytes())
}

/// The words [`seal_words`] sealed. `None` when `sealed` was not sealed with `seal` for `place`.
#[uniffi::export]
pub fn open_words(seal: String, place: String, sealed: String) -> Option<String> {
    String::from_utf8(seal::open(&Secret::new(seal), place.as_bytes(), &sealed)?).ok()
}

/// The blocks of a reply as JSON, read by the same rules a chat window on a PC draws it by.
#[uniffi::export]
pub fn blocks(text: String) -> String {
    Value::Array(markdown::blocks(&text).iter().map(block).collect()).to_string()
}

/// The lines of a message a person typed as JSON blocks, every mark as typed and only its
/// addresses links, read by the same rules a chat window on a PC draws it by.
#[uniffi::export]
pub fn typed(text: String) -> String {
    let lines = markdown::typed(&text);
    Value::Array(
        lines
            .iter()
            .map(|line| json!({ "kind": "line", "words": words(line) }))
            .collect(),
    )
    .to_string()
}

fn block(block: &Block) -> Value {
    match block {
        Block::Gap => json!({ "kind": "gap" }),
        Block::Line(said) => json!({ "kind": "line", "words": words(said) }),
        Block::Heading(said) => json!({ "kind": "heading", "words": words(said) }),
        Block::Item {
            depth,
            mark,
            words: said,
        } => {
            json!({ "kind": "item", "depth": depth, "mark": mark, "words": words(said) })
        }
        Block::Code(lines) => json!({ "kind": "code", "lines": lines }),
        Block::Table {
            columns,
            head,
            rows,
        } => json!({
            "kind": "table",
            "columns": columns.iter().map(|align| match align {
                Align::Start => "start",
                Align::Center => "center",
                Align::End => "end",
            }).collect::<Vec<_>>(),
            "head": cells(head),
            "rows": rows.iter().map(|row| cells(row)).collect::<Vec<_>>(),
        }),
    }
}

fn cells(cells: &[Cell]) -> Value {
    Value::Array(cells.iter().map(|cell| words(cell)).collect())
}

fn words(words: &[Word]) -> Value {
    Value::Array(
        words
            .iter()
            .map(|word| {
                Value::Array(
                    word.iter()
                        .map(|run| {
                            json!({
                                "text": run.text,
                                "bold": run.bold,
                                "italic": run.italic,
                                "strike": run.strike,
                                "code": run.code,
                                "link": run.link,
                            })
                        })
                        .collect(),
                )
            })
            .collect(),
    )
}

fn hello(device: &Device) -> Hello {
    Hello {
        device: device.device.clone(),
        name: device.name.clone(),
        address: None,
        window: true,
    }
}

fn read_key(key: &DeviceKey) -> Result<Identity, LinkError> {
    Identity::read(key.0.expose()).ok_or_else(|| LinkError::Unreadable {
        what: String::from("device key"),
    })
}

fn read_code(code: &str) -> Result<Code, LinkError> {
    Code::read(code).ok_or_else(|| LinkError::Unreadable {
        what: String::from("code"),
    })
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
