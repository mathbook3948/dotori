use std::path::PathBuf;

use super::*;

fn folders(name: &str) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!(
        "dotori-worded-skills-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let (skills, icons) = (root.join("skills"), root.join("icons"));
    std::fs::create_dir_all(&skills).expect("the skills");
    std::fs::create_dir_all(&icons).expect("the icons");
    (skills, icons)
}

fn bind(skills: &Path, name: &str, origin: Option<&str>) {
    let site = origin
        .map(|origin| format!("metadata:\n  dotori-origin: {origin}\n"))
        .unwrap_or_default();
    let folder = skills.join(name);
    std::fs::create_dir_all(&folder).expect("a skill");
    std::fs::write(
        folder.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Does a thing.\n{site}---\n\nSteps.\n"),
    )
    .expect("written");
}

fn keep(icons: &Path, origin: &str, png: &[u8]) {
    let path = site_icons::path(icons, &Source::Site(origin.to_owned())).expect("a file");
    std::fs::write(path, png).expect("kept");
}

#[test]
fn each_site_of_the_page_says_its_kept_icon_or_that_it_is_still_asked_for() {
    let (skills, icons) = folders("kept");
    bind(&skills, "orders", Some("https://shop.example.com"));
    bind(&skills, "returns", Some("https://shop.example.com"));
    bind(&skills, "tickets", Some("https://rail.example.com"));
    bind(&skills, "posts", Some("https://plain.example.com"));
    bind(&skills, "notes", None);
    keep(&icons, "https://shop.example.com", b"png");
    keep(&icons, "https://plain.example.com", b"");

    assert_eq!(
        super::icons(&skills, &icons),
        [
            SiteIcon {
                site: String::from("plain.example.com"),
                picture: None,
                reading: false,
            },
            SiteIcon {
                site: String::from("rail.example.com"),
                picture: None,
                reading: true,
            },
            SiteIcon {
                site: String::from("shop.example.com"),
                picture: Some(String::from("cG5n")),
                reading: false,
            },
        ]
    );
}

#[test]
fn a_page_with_no_site_names_no_icon() {
    let (skills, icons) = folders("none");
    bind(&skills, "notes", None);

    assert!(super::icons(&skills, &icons).is_empty());
}
