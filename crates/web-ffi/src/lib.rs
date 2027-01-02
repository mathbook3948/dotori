//! What the dotori page in a browser calls in Rust, built to WebAssembly. The page joins the
//! owner's PCs with an invite code and talks to one as one of that PC's chat windows, as the phone
//! app does, and carries the line's bytes over a WebSocket itself. Window lines cross as JSON text.

use dotori_link::Code;
use dotori_link::Identity;
use dotori_link::KEY;
use dotori_link::drawn;
use dotori_link::hex;
use dotori_link::page;
use dotori_link::seal;
use dotori_link::talk::Hello;
use dotori_link::talk::Refused;
use dotori_link::talk::Start;
use dotori_link::unhex;
use dotori_secret::Secret;
use wasm_bindgen::prelude::wasm_bindgen;

const DEVICE_BYTES: usize = 8;
const UNREADABLE: &str = "Unreadable";
const FAILED: &str = "Failed";

fn failure(refused: &Refused) -> String {
    String::from(match refused {
        Refused::OtherVersion { .. } => "OtherVersion",
        Refused::Removed => "Removed",
        Refused::Failed(_) => "Refused",
    })
}

/// A new key pair for this page as text, to keep where only the page can read it. Made for each
/// join, since a key the owner took away is never approved again.
#[wasm_bindgen(js_name = newKey)]
pub fn new_key() -> Result<String, String> {
    Identity::generate()
        .map(|identity| identity.written().into_inner())
        .map_err(|_| String::from(FAILED))
}

/// The device id of the page with `key`, taken from its public half.
#[wasm_bindgen(js_name = deviceOf)]
pub fn device_of(key: &str) -> Result<String, String> {
    let identity = Identity::read(key).ok_or(UNREADABLE)?;
    Ok(format!(
        "{}{}",
        page::PAGE_DEVICE,
        hex(&identity.public[..DEVICE_BYTES])
    ))
}

/// The key of the PC that handed out the invite `code`.
#[wasm_bindgen(js_name = codeKey)]
pub fn code_key(code: &str) -> Result<String, String> {
    Ok(hex(&Code::read(code).ok_or(UNREADABLE)?.public_key))
}

/// A line from this page to one PC. The page sends what [`PageLine::take`] gives, gives what
/// arrives to [`PageLine::hear`], and does both again until the line ends. Failures are the names
/// the phone app's link gives them.
#[wasm_bindgen]
#[derive(Debug)]
pub struct PageLine {
    window: page::Window,
}

#[wasm_bindgen]
impl PageLine {
    /// Starts a line to the PC with `pc_key`, which approved the page with `key`.
    pub fn open(key: &str, name: &str, pc_key: &str) -> Result<PageLine, String> {
        let pc = unhex(pc_key)
            .and_then(|key| <[u8; KEY]>::try_from(key).ok())
            .ok_or(UNREADABLE)?;
        Self::start(key, name, &pc, Start::Link)
    }

    /// Joins the owner's PCs with the invite `code`. The PC hangs up once it approved the page.
    pub fn join(key: &str, name: &str, code: &str) -> Result<PageLine, String> {
        let code = Code::read(code).ok_or(UNREADABLE)?;
        Self::start(key, name, &code.public_key, Start::Join(code.secret))
    }

    fn start(key: &str, name: &str, pc: &[u8; KEY], start: Start) -> Result<PageLine, String> {
        let identity = Identity::read(key).ok_or(UNREADABLE)?;
        let hello = Hello {
            device: device_of(key)?,
            name: name.to_owned(),
            address: None,
            window: true,
            generation: None,
        };
        let window =
            page::Window::start(&identity, &hello, pc, start).map_err(|error| failure(&error))?;
        Ok(Self { window })
    }

    /// The bytes to send now. Each is given once.
    pub fn take(&mut self) -> Vec<u8> {
        self.window.take()
    }

    /// Takes bytes that arrived, and gives the lines they complete.
    pub fn hear(&mut self, bytes: &[u8]) -> Result<Vec<String>, String> {
        let lines = self.window.hear(bytes).map_err(|error| failure(&error))?;
        Ok(lines
            .iter()
            .filter_map(|line| serde_json::to_string(line).ok())
            .collect())
    }

    /// The name of the PC, once the line is open.
    #[wasm_bindgen(js_name = pcName)]
    pub fn pc_name(&self) -> Option<String> {
        self.window.answered().map(|pc| pc.name.clone())
    }

    /// Says `line`, a message a chat window sends, as JSON. Says whether it goes out: false when
    /// it is not such a message or the line is not open.
    pub fn say(&mut self, line: &str) -> bool {
        serde_json::from_str(line).is_ok_and(|line| self.window.say(&line))
    }

    /// Tells the PC the page is still there, which a quiet line needs before the PC closes it.
    pub fn ping(&mut self) -> bool {
        self.window.ping()
    }
}

/// A new key to seal the conversation the page keeps, in base64.
#[wasm_bindgen(js_name = newSeal)]
pub fn new_seal() -> Result<String, String> {
    seal::new_seal()
        .map(Secret::into_inner)
        .map_err(|_| String::from(FAILED))
}

/// `words` sealed with a key [`new_seal`] made, to keep under the name `place`. `None` when
/// `seal` is not such a key.
#[wasm_bindgen(js_name = sealWords)]
pub fn seal_words(seal: String, place: &str, words: &str) -> Option<String> {
    seal::seal(&Secret::new(seal), place.as_bytes(), words.as_bytes())
}

/// The words [`seal_words`] sealed. `None` when `sealed` was not sealed with `seal` for `place`.
#[wasm_bindgen(js_name = openWords)]
pub fn open_words(seal: String, place: &str, sealed: &str) -> Option<String> {
    String::from_utf8(seal::open(&Secret::new(seal), place.as_bytes(), sealed)?).ok()
}

/// The blocks of a reply as JSON, read by the same rules a chat window on a PC draws it by.
#[wasm_bindgen]
pub fn blocks(text: &str) -> String {
    drawn::blocks(text)
}

/// The lines of a message a person typed as JSON blocks, every mark as typed and only its
/// addresses links.
#[wasm_bindgen]
pub fn typed(text: &str) -> String {
    drawn::typed(text)
}
