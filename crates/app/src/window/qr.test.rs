use super::*;
use crate::window::themes::THEMES;

const CODE: &str = "dotori://100.101.102.103:47821,192.168.0.12:47821,[fd7a:115c:a1e0::1]:47821#Qk9PS19PRl9USEVfTk9JU0VfS0VZX0ZPUl9URVNUU19PTkxZX0FfVkVSWV9MT05HX1NFQ1JFVF8xMjM0NTY3ODkw";

fn read_back(modules: &Modules) -> String {
    let side = module_side(modules.width).expect("fits") as usize;
    let whole = side * (modules.width + 2 * QUIET);
    let image = rqrr::PreparedImage::prepare_from_greyscale(whole, whole, |x, y| {
        let (mx, my) = (x / side, y / side);
        let inside = (QUIET..QUIET + modules.width).contains(&mx)
            && (QUIET..QUIET + modules.width).contains(&my);
        let dark = inside && modules.is_dark(mx - QUIET, my - QUIET);
        if dark { 20 } else { 235 }
    });
    let mut image = image;
    let found = image.detect_grids();
    assert_eq!(found.len(), 1, "one code on the tile");
    found[0].decode().expect("the code reads").1
}

#[test]
fn a_camera_reads_the_code_back_from_the_tile() {
    let modules = Modules::of(CODE).expect("a code this long fits");
    assert_eq!(read_back(&modules), CODE);
}

#[test]
fn the_code_and_its_quiet_zone_fit_the_tile_in_whole_pixels() {
    let modules = Modules::of(CODE).expect("a code");
    let side = module_side(modules.width).expect("modules a camera can tell apart");
    assert_eq!(side, side.floor());
    assert!(side * (modules.width + 2 * QUIET) as f32 <= QR);
}

#[test]
fn the_modules_take_the_darker_ink_in_every_theme_and_look() {
    for (name, light, dark) in THEMES {
        for theme in [light, dark] {
            let (ink, paper) = inks(&theme);
            assert!(
                luminance(ink) < luminance(paper),
                "{name}: modules darker than their tile"
            );
            assert!([theme.text, theme.canvas].contains(&ink));
            assert!([theme.text, theme.canvas].contains(&paper));
        }
    }
}

#[test]
fn a_code_too_long_for_the_tile_draws_no_picture() {
    let long = "x".repeat(1500);
    let modules = Modules::of(&long).expect("still a QR code");
    assert_eq!(module_side(modules.width), None);
    let (_, light, _) = THEMES[0];
    assert!(picture(&light, &long).is_none());
}
