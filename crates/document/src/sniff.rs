use std::io;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;

use crate::Format;

const HEAD: usize = 1024;
const PDF: &[u8] = b"%PDF-";
const ZIP_ENTRY: &[u8] = b"PK\x03\x04";
const ZIP_END: &[u8] = b"PK\x05\x06";
const ZIP_CENTRAL: &[u8] = b"PK\x01\x02";
const ZIP_END_LEN: usize = 22;
const ZIP_COMMENT: usize = 0xFFFF;
const ZIP_CENTRAL_LEN: usize = 46;
const ZIP_DIRECTORY: u64 = 4 * 1024 * 1024;
const ZIP_MIMETYPE: usize = 100;
const OLE: &[u8] = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1";
const HWPX_MIMETYPE: &[u8] = b"application/hwp+zip";
const OLE_FAT_IN_HEADER: usize = 109;
const OLE_END: u32 = 0xFFFF_FFFE;
const OLE_ENTRY: usize = 128;
const OLE_SECTORS: usize = 64;

/// What a file is, told from its content rather than its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A document dotori reads.
    Document(Format),
    /// A known kind of file dotori does not read, named for the model, such as "a PNG image".
    Other(&'static str),
    /// Nothing known: text, or data of no kind dotori knows.
    Unknown,
}

/// Tells what the file `from` holds by its first bytes and, for ZIP and OLE files, by the names
/// of the parts inside. It reads only a bounded part of the file and leaves it at its start.
pub fn sniff<R: Read + Seek>(from: &mut R) -> io::Result<Kind> {
    from.seek(SeekFrom::Start(0))?;
    let head = read_up_to(from, HEAD)?;
    let kind = if pdf(&head) {
        Kind::Document(Format::Pdf)
    } else if head.starts_with(ZIP_ENTRY) || head.starts_with(ZIP_END) {
        zip(from, &head)?
    } else if head.starts_with(OLE) {
        ole(from, &head)?
    } else {
        magic(&head)
    };
    from.seek(SeekFrom::Start(0))?;
    Ok(kind)
}

fn pdf(head: &[u8]) -> bool {
    let Some(at) = head.windows(PDF.len()).position(|window| window == PDF) else {
        return false;
    };
    let before = &head[..at];
    let text = std::str::from_utf8(before).is_ok_and(|text| {
        !text
            .chars()
            .any(|c| c.is_control() && !c.is_ascii_whitespace())
    });
    !text || before.iter().all(u8::is_ascii_whitespace)
}

fn magic(head: &[u8]) -> Kind {
    let at = |offset: usize, magic: &[u8]| {
        head.get(offset..offset + magic.len())
            .is_some_and(|bytes| bytes == magic)
    };
    let named = [
        (0, &b"\x89PNG\r\n\x1a\n"[..], "a PNG image"),
        (0, b"\xFF\xD8\xFF", "a JPEG image"),
        (0, b"GIF87a", "a GIF image"),
        (0, b"GIF89a", "a GIF image"),
        (8, b"WEBP", "a WebP image"),
        (4, b"ftyp", "a video or audio file"),
        (0, b"ID3", "an MP3 audio file"),
        (0, b"{\\rtf", "an RTF document"),
        (0, b"HWP Document File V3", "an HWP 3 document"),
        (0, b"\x1F\x8B", "a gzip archive"),
        (0, b"7z\xBC\xAF\x27\x1C", "a 7-Zip archive"),
        (0, b"Rar!\x1A\x07", "a RAR archive"),
        (0, b"\x7FELF", "a program"),
        (0, b"MZ", "a Windows program"),
        (0, b"\xCF\xFA\xED\xFE", "a program"),
        (0, b"SQLite format 3\0", "an SQLite database"),
    ];
    named
        .iter()
        .find(|(offset, magic, _)| at(*offset, magic))
        .map_or(Kind::Unknown, |(_, _, name)| Kind::Other(name))
}

fn zip<R: Read + Seek>(from: &mut R, head: &[u8]) -> io::Result<Kind> {
    if let Some(kind) = zip_mimetype(head) {
        return Ok(kind);
    }
    let Some(names) = zip_names(from)? else {
        return Ok(Kind::Other("a ZIP archive"));
    };
    let inside = |folder: &[u8]| names.iter().any(|name| name.starts_with(folder));
    Ok(if inside(b"word/") {
        Kind::Document(Format::Docx)
    } else if inside(b"xl/") {
        Kind::Other("an Excel workbook (XLSX)")
    } else if inside(b"ppt/") {
        Kind::Other("a PowerPoint presentation (PPTX)")
    } else if inside(b"Contents/") && names.iter().any(|name| name.as_slice() == b"mimetype") {
        Kind::Document(Format::Hwpx)
    } else {
        Kind::Other("a ZIP archive")
    })
}

fn zip_mimetype(head: &[u8]) -> Option<Kind> {
    let method = u16_at(head, 8)?;
    let stored = usize::try_from(u32_at(head, 18)?).ok()?;
    let name_len = usize::from(u16_at(head, 26)?);
    let extra_len = usize::from(u16_at(head, 28)?);
    if method != 0 || head.get(30..30 + name_len)? != b"mimetype" || stored > ZIP_MIMETYPE {
        return None;
    }
    let start = 30 + name_len + extra_len;
    let mime = head.get(start..start + stored)?;
    if mime == HWPX_MIMETYPE {
        return Some(Kind::Document(Format::Hwpx));
    }
    let name = match mime {
        b"application/epub+zip" => "an EPUB e-book",
        b"application/vnd.oasis.opendocument.text" => "an OpenDocument text document (ODT)",
        b"application/vnd.oasis.opendocument.spreadsheet" => "an OpenDocument spreadsheet (ODS)",
        b"application/vnd.oasis.opendocument.presentation" => "an OpenDocument presentation (ODP)",
        _ => return None,
    };
    Some(Kind::Other(name))
}

fn zip_names<R: Read + Seek>(from: &mut R) -> io::Result<Option<Vec<Vec<u8>>>> {
    let length = from.seek(SeekFrom::End(0))?;
    let tail_len = length.min((ZIP_END_LEN + ZIP_COMMENT) as u64);
    from.seek(SeekFrom::Start(length - tail_len))?;
    let tail = read_up_to(from, usize::try_from(tail_len).unwrap_or(usize::MAX))?;
    let Some(end) = tail
        .windows(ZIP_END.len())
        .rposition(|window| window == ZIP_END)
    else {
        return Ok(None);
    };
    let (Some(size), Some(offset)) = (u32_at(&tail, end + 12), u32_at(&tail, end + 16)) else {
        return Ok(None);
    };
    let (size, offset) = (u64::from(size), u64::from(offset));
    if size > ZIP_DIRECTORY || offset.saturating_add(size) > length {
        return Ok(None);
    }
    from.seek(SeekFrom::Start(offset))?;
    let directory = read_up_to(from, usize::try_from(size).unwrap_or(usize::MAX))?;
    let mut names = Vec::new();
    let mut at = 0;
    while directory.get(at..at + 4) == Some(ZIP_CENTRAL) {
        let (Some(name_len), Some(extra_len), Some(comment_len)) = (
            u16_at(&directory, at + 28),
            u16_at(&directory, at + 30),
            u16_at(&directory, at + 32),
        ) else {
            break;
        };
        let start = at + ZIP_CENTRAL_LEN;
        let Some(name) = directory.get(start..start + usize::from(name_len)) else {
            break;
        };
        names.push(name.to_vec());
        at = start + usize::from(name_len) + usize::from(extra_len) + usize::from(comment_len);
    }
    Ok(Some(names))
}

fn ole<R: Read + Seek>(from: &mut R, head: &[u8]) -> io::Result<Kind> {
    let generic = Kind::Other("an OLE compound file, such as an old Office document");
    let names = match ole_names(from, head)? {
        Some(names) if !names.is_empty() => names,
        _ => return Ok(generic),
    };
    let has = |wanted: &str| names.iter().any(|name| name == wanted);
    Ok(if has("FileHeader") && has("DocInfo") {
        Kind::Document(Format::Hwp)
    } else if has("EncryptedPackage") {
        Kind::Other("a password-protected Office document")
    } else if has("WordDocument") {
        Kind::Document(Format::Doc)
    } else if has("Workbook") || has("Book") {
        Kind::Other("an old Excel workbook (XLS)")
    } else if has("PowerPoint Document") {
        Kind::Other("an old PowerPoint presentation (PPT)")
    } else {
        generic
    })
}

fn ole_names<R: Read + Seek>(from: &mut R, head: &[u8]) -> io::Result<Option<Vec<String>>> {
    let (Some(shift), Some(first)) = (u16_at(head, 0x1E), u32_at(head, 0x30)) else {
        return Ok(None);
    };
    if !(9..=12).contains(&shift) {
        return Ok(None);
    }
    let sector = 1usize << shift;
    let per_fat = sector / 4;
    let fat: Vec<u32> = (0..OLE_FAT_IN_HEADER)
        .filter_map(|n| u32_at(head, 0x4C + 4 * n))
        .collect();
    let offset = |n: u32| (u64::from(n) + 1) * sector as u64;
    let mut names = Vec::new();
    let mut at = first;
    for _ in 0..OLE_SECTORS {
        if at >= OLE_END {
            break;
        }
        from.seek(SeekFrom::Start(offset(at)))?;
        let entries = read_up_to(from, sector)?;
        for entry in entries.as_chunks::<OLE_ENTRY>().0 {
            let Some(len) = u16_at(entry, 0x40).map(usize::from) else {
                continue;
            };
            let units: Vec<u16> = entry[..len.min(64)]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .take_while(|unit| *unit != 0)
                .collect();
            if !units.is_empty() {
                names.push(String::from_utf16_lossy(&units));
            }
        }
        let index = usize::try_from(at).unwrap_or(usize::MAX);
        let Some(&fat_sector) = fat.get(index / per_fat) else {
            break;
        };
        if fat_sector >= OLE_END {
            break;
        }
        from.seek(SeekFrom::Start(
            offset(fat_sector) + 4 * (index % per_fat) as u64,
        ))?;
        let next = read_up_to(from, 4)?;
        let Some(next) = u32_at(&next, 0) else {
            break;
        };
        at = next;
    }
    Ok(Some(names))
}

fn read_up_to<R: Read>(from: &mut R, most: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    from.take(most as u64).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let pair = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([pair[0], pair[1]]))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let quad = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([quad[0], quad[1], quad[2], quad[3]]))
}

#[cfg(test)]
#[path = "sniff.test.rs"]
mod tests;
