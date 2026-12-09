use std::io;
use std::io::Read;
use std::io::Write;

use crate::Format;

/// The largest file the parser takes, in bytes.
pub const MAX_FILE: u64 = 64 * 1024 * 1024;
/// The most text one answer from the parser may carry, in bytes.
pub const MAX_TEXT: u64 = 64 * 1024 * 1024;

const OPENED: u8 = b'O';
const PAGE: u8 = b'P';
const FAILED: u8 = b'F';

/// What the parser process answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The file opened, with this many pages.
    Opened(u32),
    /// The Markdown of the page asked for, without a page marker.
    Page(String),
    /// The file or the page could not be read, and why.
    Failed(String),
}

/// Sends the parser the file to read: its format, its length, and its bytes.
pub fn send_file(to: &mut impl Write, format: Format, bytes: &[u8]) -> io::Result<()> {
    to.write_all(&[format.code()])?;
    to.write_all(&(bytes.len() as u64).to_le_bytes())?;
    to.write_all(bytes)?;
    to.flush()
}

/// Asks the parser for page `number`, counted from 1.
pub fn ask_page(to: &mut impl Write, number: u32) -> io::Result<()> {
    to.write_all(&number.to_le_bytes())?;
    to.flush()
}

/// Reads the parser's next answer, refusing one that claims more than [`MAX_TEXT`] bytes.
pub fn read_answer(from: &mut impl Read) -> io::Result<Answer> {
    let mut tag = [0u8; 1];
    from.read_exact(&mut tag)?;
    let length = read_u64(from)?;
    if length > MAX_TEXT {
        return Err(invalid(format!(
            "the parser sent {length} bytes, more than {MAX_TEXT}"
        )));
    }
    let mut payload = Vec::new();
    from.take(length).read_to_end(&mut payload)?;
    if payload.len() as u64 != length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    match tag[0] {
        OPENED => {
            let count: [u8; 4] = payload
                .as_slice()
                .try_into()
                .map_err(|_| invalid(String::from("a page count is four bytes")))?;
            Ok(Answer::Opened(u32::from_le_bytes(count)))
        }
        PAGE => Ok(Answer::Page(utf8(payload)?)),
        FAILED => Ok(Answer::Failed(utf8(payload)?)),
        other => Err(invalid(format!(
            "the parser sent an unknown answer {other}"
        ))),
    }
}

pub(crate) fn read_file(from: &mut impl Read) -> io::Result<(Format, Vec<u8>)> {
    let mut code = [0u8; 1];
    from.read_exact(&mut code)?;
    let format = Format::from_code(code[0])
        .ok_or_else(|| invalid(format!("no format has the code {}", code[0])))?;
    let length = read_u64(from)?;
    if length > MAX_FILE {
        return Err(invalid(format!(
            "the file is {length} bytes, more than {MAX_FILE}"
        )));
    }
    let mut bytes = Vec::new();
    from.take(length).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok((format, bytes))
}

pub(crate) fn read_request(from: &mut impl Read) -> io::Result<Option<u32>> {
    let mut number = [0u8; 4];
    match from.read_exact(&mut number) {
        Ok(()) => Ok(Some(u32::from_le_bytes(number))),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn write_answer(to: &mut impl Write, answer: &Answer) -> io::Result<()> {
    match answer {
        Answer::Opened(count) => frame(to, OPENED, &count.to_le_bytes()),
        Answer::Page(text) => frame(to, PAGE, text.as_bytes()),
        Answer::Failed(why) => frame(to, FAILED, why.as_bytes()),
    }
}

fn frame(to: &mut impl Write, tag: u8, payload: &[u8]) -> io::Result<()> {
    to.write_all(&[tag])?;
    to.write_all(&(payload.len() as u64).to_le_bytes())?;
    to.write_all(payload)?;
    to.flush()
}

fn utf8(payload: Vec<u8>) -> io::Result<String> {
    String::from_utf8(payload).map_err(|error| invalid(error.to_string()))
}

fn read_u64(from: &mut impl Read) -> io::Result<u64> {
    let mut length = [0u8; 8];
    from.read_exact(&mut length)?;
    Ok(u64::from_le_bytes(length))
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
#[path = "protocol.test.rs"]
mod tests;
