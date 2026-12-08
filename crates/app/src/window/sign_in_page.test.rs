use super::*;

#[test]
fn both_pages_load_their_fonts_and_only_the_done_page_closes_itself() {
    let pages = pages();
    for page in [&pages.came_back, &pages.went_wrong] {
        assert!(page.starts_with("<!doctype html>"));
        for font in [REGULAR, BOLD] {
            assert!(page.contains(font), "{font}");
            assert!(pages.files.iter().any(|file| file.path == font));
        }
    }
    assert!(pages.came_back.contains("window.close()"));
    assert!(!pages.went_wrong.contains("window.close()"));
}

#[test]
fn a_page_in_the_system_look_carries_both_looks_and_a_fixed_look_only_its_own() {
    let (_, light, dark) = THEMES[0];
    let canvas = |theme: &Theme| format!("--canvas:{};", css(theme.canvas));
    let system = page(Look::System, (&light, &dark), "t", "m", true);
    assert!(system.contains(&canvas(&light)) && system.contains(&canvas(&dark)));
    assert!(system.contains("prefers-color-scheme:dark"));
    let fixed = page(Look::Dark, (&light, &dark), "t", "m", true);
    assert!(fixed.contains(&canvas(&dark)) && !fixed.contains(&canvas(&light)));
    assert!(!fixed.contains("prefers-color-scheme"));
}

#[test]
fn a_page_says_only_its_words_with_no_picture() {
    let (_, light, dark) = THEMES[0];
    let shown = page(Look::Light, (&light, &dark), "title", "more", false);
    assert!(shown.contains("<h1>title</h1><p>more</p>"));
    assert!(!shown.contains("<svg") && !shown.contains("<img"));
}
