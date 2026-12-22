use super::*;

#[test]
fn the_parser_versions_kept_with_cached_pages_are_the_ones_built_in() {
    let lock = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock"))
        .expect("Cargo.lock");
    let version = |name: &str| {
        let start = lock
            .find(&format!("name = \"{name}\"\nversion = \""))
            .unwrap_or_else(|| panic!("{name} is not in Cargo.lock"));
        let rest = &lock[start..];
        let rest = &rest[rest.find("version = \"").expect("version") + 11..];
        rest[..rest.find('"').expect("closing quote")].to_owned()
    };
    assert_eq!(
        PARSERS,
        format!(
            "pdfleaf {} with ocrleaf {}, docxleaf {}, hwpleaf {}",
            version("pdfleaf"),
            version("ocrleaf"),
            version("docxleaf"),
            version("hwpleaf")
        )
    );
}

#[test]
fn each_format_has_its_own_code() {
    for format in Format::ALL {
        assert_eq!(Format::from_code(format.code()), Some(format));
    }
    assert_eq!(Format::from_code(b'z'), None);
}

#[test]
fn the_formats_are_listed_by_name() {
    assert_eq!(Format::listed(), "PDF, DOCX, DOC, HWP, or HWPX");
}
