use std::fs;

use super::*;

fn scratch(name: &str) -> PathBuf {
    dotori_testing::folder(&format!("pick-{name}"))
}

#[test]
fn a_file_opens_the_picker_in_its_folder_with_it_chosen() {
    let root = scratch("file");
    let file = root.join("browser");
    fs::write(&file, b"").expect("a file");
    assert_eq!(
        start_at(&file),
        Some(Start {
            folder: root.clone(),
            file: Some(String::from("browser")),
        })
    );
}

#[test]
fn a_folder_opens_the_picker_in_itself() {
    let root = scratch("folder");
    assert_eq!(
        start_at(&root),
        Some(Start {
            folder: root.clone(),
            file: None,
        })
    );
}

#[test]
fn a_path_that_is_gone_opens_the_nearest_folder_still_there() {
    let root = scratch("gone");
    let gone = root.join("old").join("browser.exe");
    assert_eq!(
        start_at(&gone),
        Some(Start {
            folder: root.clone(),
            file: None,
        })
    );
}

#[test]
fn a_path_inside_an_app_opens_beside_the_app_with_it_chosen() {
    let root = scratch("app");
    let program = root
        .join("Google Chrome.app")
        .join("Contents")
        .join("MacOS")
        .join("Google Chrome");
    fs::create_dir_all(program.parent().expect("a folder")).expect("a bundle");
    fs::write(&program, b"").expect("a program");
    assert_eq!(
        start_at(&program),
        Some(Start {
            folder: root.clone(),
            file: Some(String::from("Google Chrome.app")),
        })
    );
}

#[test]
fn a_bare_name_names_no_folder() {
    assert_eq!(start_at(Path::new("chrome")), None);
    assert_eq!(start_at(Path::new("")), None);
}
