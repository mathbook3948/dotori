use std::io::Cursor;
use std::io::Write;

use super::*;

fn kind(bytes: &[u8]) -> Kind {
    sniff(&mut Cursor::new(bytes)).expect("sniffed")
}

fn zipped(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, content) in entries {
        writer.start_file(*name, stored).expect("started");
        writer.write_all(content).expect("wrote");
    }
    writer.finish().expect("finished").into_inner()
}

#[test]
fn a_pdf_is_known_by_its_header_even_after_leading_bytes() {
    assert_eq!(kind(b"%PDF-1.7\n"), Kind::Document(Format::Pdf));
    assert_eq!(kind(b"\r\n  %PDF-1.4"), Kind::Document(Format::Pdf));
    assert_eq!(kind(b"\x00\x01junk%PDF-1.4"), Kind::Document(Format::Pdf));
    assert_eq!(
        kind(include_bytes!("../fixtures/three.pdf")),
        Kind::Document(Format::Pdf)
    );
}

#[test]
fn text_that_mentions_a_pdf_header_is_not_a_pdf() {
    assert_eq!(kind(b"Notes: a file starts with %PDF-1.7\n"), Kind::Unknown);
}

#[test]
fn a_docx_is_known_by_its_word_parts_whatever_comes_first() {
    assert_eq!(
        kind(include_bytes!("../fixtures/plain.docx")),
        Kind::Document(Format::Docx)
    );
    assert_eq!(
        kind(&zipped(&[("a.txt", b"x"), ("word/document.xml", b"<w/>")])),
        Kind::Document(Format::Docx)
    );
}

#[test]
fn an_hwpx_is_known_by_its_mimetype_or_its_contents_folder() {
    assert_eq!(
        kind(include_bytes!("../fixtures/sample.hwpx")),
        Kind::Document(Format::Hwpx)
    );
    assert_eq!(
        kind(&zipped(&[
            ("mimetype", b"application/hwp+zip"),
            ("Contents/section0.xml", b"")
        ])),
        Kind::Document(Format::Hwpx)
    );
    assert_eq!(
        kind(&zipped(&[
            ("Contents/section0.xml", b""),
            ("mimetype", b"application/hwp+zip")
        ])),
        Kind::Document(Format::Hwpx)
    );
}

#[test]
fn other_office_and_zip_files_are_named_but_not_read() {
    assert_eq!(
        kind(&zipped(&[("xl/workbook.xml", b"")])),
        Kind::Other("an Excel workbook (XLSX)")
    );
    assert_eq!(
        kind(&zipped(&[("ppt/presentation.xml", b"")])),
        Kind::Other("a PowerPoint presentation (PPTX)")
    );
    assert_eq!(
        kind(&zipped(&[("mimetype", b"application/epub+zip")])),
        Kind::Other("an EPUB e-book")
    );
    assert_eq!(
        kind(&zipped(&[("notes.txt", b"hi")])),
        Kind::Other("a ZIP archive")
    );
}

#[test]
fn a_zip_whose_directory_is_cut_off_is_only_a_zip() {
    let mut bytes = zipped(&[("word/document.xml", b"<w/>")]);
    bytes.truncate(40);
    assert_eq!(kind(&bytes), Kind::Other("a ZIP archive"));
}

#[test]
fn an_ole_file_is_told_from_its_streams() {
    assert_eq!(
        kind(include_bytes!("../fixtures/pages.doc")),
        Kind::Document(Format::Doc)
    );
    assert_eq!(
        kind(include_bytes!("../fixtures/hello.hwp")),
        Kind::Document(Format::Hwp)
    );
    assert_eq!(
        kind(include_bytes!("../fixtures/sheet.xls")),
        Kind::Other("an old Excel workbook (XLS)")
    );
}

#[test]
fn a_damaged_ole_header_is_only_an_ole_file() {
    let mut bytes = include_bytes!("../fixtures/pages.doc").to_vec();
    bytes[0x30..0x34].copy_from_slice(&0x00FF_FFFFu32.to_le_bytes());
    assert_eq!(
        kind(&bytes),
        Kind::Other("an OLE compound file, such as an old Office document")
    );
    bytes.truncate(600);
    assert_eq!(
        kind(&bytes),
        Kind::Other("an OLE compound file, such as an old Office document")
    );
}

#[test]
fn images_and_programs_are_named_and_text_is_unknown() {
    assert_eq!(kind(b"\x89PNG\r\n\x1a\nrest"), Kind::Other("a PNG image"));
    assert_eq!(kind(b"\xFF\xD8\xFF\xE0"), Kind::Other("a JPEG image"));
    assert_eq!(kind(b"RIFF\0\0\0\0WEBPVP8 "), Kind::Other("a WebP image"));
    assert_eq!(kind(b"\x7FELF\x02"), Kind::Other("a program"));
    assert_eq!(
        kind(b"HWP Document File V3.00 \x1A\x01\x02\x03\x04\x05"),
        Kind::Other("an HWP 3 document")
    );
    assert_eq!(kind(b"hello, world\n"), Kind::Unknown);
    assert_eq!(kind(b""), Kind::Unknown);
}

#[test]
fn sniffing_leaves_the_file_at_its_start() {
    let mut file = Cursor::new(include_bytes!("../fixtures/plain.docx").to_vec());
    sniff(&mut file).expect("sniffed");
    assert_eq!(file.position(), 0);
}
