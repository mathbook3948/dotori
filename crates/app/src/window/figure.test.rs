use super::*;
use crate::character::Paint;

fn drawn(path: &str) -> resvg::tiny_skia::Pixmap {
    let svg = piece(path).unwrap_or_else(|| panic!("{path} is a piece"));
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).expect("an SVG");
    let mut pixmap = resvg::tiny_skia::Pixmap::new(128, 128).expect("a pixmap");
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_row(0.25, 0., 0., 0.25, -MARGIN / 4., -MARGIN / 4.),
        &mut pixmap.as_mut(),
    );
    pixmap
}

fn covered(pixmap: &resvg::tiny_skia::Pixmap) -> usize {
    pixmap
        .pixels()
        .iter()
        .filter(|pixel| pixel.alpha() > 0)
        .count()
}

#[test]
fn every_kind_draws_its_top_body_and_eyes() {
    for kind in Kind::ALL {
        for part in ["top", "body", "eyes"] {
            let path = path_of(kind, part);
            assert!(covered(&drawn(&path)) > 20, "{path} draws something");
        }
    }
}

#[test]
fn every_kind_stands_on_the_same_line_and_its_eyes_sit_on_its_body() {
    for kind in Kind::ALL {
        let body = drawn(&path_of(kind, "body"));
        let lowest = (0..128)
            .rev()
            .find(|y| (0..128).any(|x| body.pixel(x, *y).expect("in").alpha() > 0))
            .expect("drawn");
        assert!(
            (lowest as f32 - FEET / 4.).abs() <= 1.5,
            "{kind:?} stands at {lowest}"
        );
        let eyes = drawn(&path_of(kind, "eyes"));
        for (eye, on_body) in eyes.pixels().iter().zip(body.pixels()) {
            assert!(
                eye.alpha() == 0 || on_body.alpha() > 0,
                "{kind:?} keeps its eyes on its body"
            );
        }
    }
}

#[test]
fn a_texture_stays_inside_the_body() {
    for kind in Kind::ALL {
        let body = drawn(&path_of(kind, "body"));
        for texture in Texture::ALL {
            let pattern = drawn(&path_of(kind, texture.name()));
            if texture != Texture::Plain {
                assert!(covered(&pattern) > 20, "{kind:?} wears {texture:?}");
            }
            for (dot, on_body) in pattern.pixels().iter().zip(body.pixels()) {
                assert!(
                    dot.alpha() == 0 || on_body.alpha() > 0,
                    "{kind:?} keeps {texture:?} on its body"
                );
            }
        }
    }
}

#[test]
fn only_known_pieces_are_drawn() {
    assert_eq!(piece("character/apple/top.svg"), None);
    assert_eq!(piece("character/acorn/hat.svg"), None);
    assert_eq!(piece("character/acorn/top.png"), None);
    assert_eq!(piece("icons/acorn/top.svg"), None);
}

#[test]
fn every_paint_has_a_token_in_design_md() {
    for paint in Paint::BODIES.into_iter().chain(Paint::TOPS) {
        assert!(
            PAINTS.iter().any(|(name, _, _)| *name == paint.name()),
            "{paint:?} has a token"
        );
    }
    assert_eq!(PAINTS.len(), Paint::BODIES.len() + Paint::TOPS.len());
}

#[test]
fn every_top_stands_apart_from_its_body() {
    for kind in Kind::ALL {
        let top = drawn(&path_of(kind, "top"));
        let body = drawn(&path_of(kind, "body"));
        let near = |x: u32, y: u32| {
            (x.saturating_sub(2)..=(x + 2).min(127)).any(|nx| {
                (y.saturating_sub(2)..=(y + 2).min(127))
                    .any(|ny| body.pixel(nx, ny).expect("in").alpha() > 0)
            })
        };
        for y in 0..128 {
            for x in 0..128 {
                if top.pixel(x, y).expect("in").alpha() > 0 {
                    assert!(!near(x, y), "{kind:?} touches its body at {x},{y}");
                }
            }
        }
    }
}

fn looks() -> impl Iterator<Item = Theme> {
    crate::window::themes::THEMES
        .iter()
        .flat_map(|(_, light, dark)| [*light, *dark])
}

#[test]
fn every_paint_shows_on_each_canvas_and_surface() {
    for theme in looks() {
        for (name, _, _) in PAINTS {
            let shown = paint(
                Paint::BODIES
                    .into_iter()
                    .chain(Paint::TOPS)
                    .find(|paint| paint.name() == name)
                    .expect("a paint"),
                &theme,
            );
            for ground in [theme.canvas, theme.surface] {
                assert!(
                    contrast(shown, ground) >= 1.5,
                    "{name} on {ground:?}: {}",
                    contrast(shown, ground)
                );
            }
        }
    }
}

#[test]
fn the_eyes_stand_out_from_every_body_on_every_ground() {
    for theme in looks() {
        for body in Paint::BODIES {
            let body = paint(body, &theme);
            for ground in [theme.canvas, theme.surface] {
                let eyes = eyes(body, ground, &theme);
                assert!(
                    contrast(eyes, body) >= 3.,
                    "{body:?} on {ground:?}: {}",
                    contrast(eyes, body)
                );
            }
        }
    }
}

#[test]
fn dotoris_own_eyes_are_holes_on_every_ground() {
    let own = crate::character::Character::default();
    for theme in looks() {
        let body = paint(own.body, &theme);
        for ground in [theme.canvas, theme.surface] {
            assert_eq!(eyes(body, ground, &theme), ground);
        }
    }
}

#[test]
fn every_kind_rests_on_a_rounded_bottom() {
    for kind in Kind::ALL {
        let body = drawn(&path_of(kind, "body"));
        let width = |y: u32| {
            (0..128)
                .filter(|x| body.pixel(*x, y).expect("in").alpha() > 127)
                .count()
        };
        let lowest = (0..128).rev().find(|y| width(*y) > 0).expect("drawn");
        assert!(
            width(lowest - 1) >= 10,
            "{kind:?} ends in a point {} wide",
            width(lowest - 1)
        );
    }
}

fn quoted(text: &str) -> String {
    if text.contains('"') {
        format!("'{text}'")
    } else {
        format!("\"{text}\"")
    }
}

fn key(name: &str) -> String {
    if name.contains('-') {
        quoted(name)
    } else {
        name.to_owned()
    }
}

fn phone_module() -> String {
    let shapes: String = Kind::ALL
        .into_iter()
        .map(|kind| {
            let shape = shape(kind);
            format!(
                "  {}: {{\n    top: {},\n    body: {},\n    mark: {},\n    eyes: {},\n    topFoot: {},\n    eyeMiddle: {},\n  }},\n",
                key(kind.name()),
                quoted(shape.top),
                quoted(shape.body),
                quoted(shape.marks),
                quoted(shape.eyes),
                shape.top_foot,
                shape.eye_middle,
            )
        })
        .collect();
    let textures: String = Texture::ALL
        .into_iter()
        .map(|texture| {
            format!(
                "  {}: {},\n",
                texture.name(),
                quoted(&pattern(texture).replace("\"black\"", "\"currentColor\""))
            )
        })
        .collect();
    let first = crate::character::PRESETS[0];
    format!(
        "export const FEET = {FEET};\n\nexport const shapes = {{\n{shapes}}} as const;\n\nexport const textures = {{\n{textures}}} as const;\n\nexport const FIRST = {{\n  kind: {},\n  texture: {},\n  body: {},\n  top: {},\n}} as const;\n",
        quoted(first.kind.name()),
        quoted(first.texture.name()),
        quoted(first.body.name()),
        quoted(first.top.name()),
    )
}

#[test]
fn the_phone_draws_the_same_character() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mobile/src/character.gen.ts");
    let fresh = phone_module();
    if std::env::var_os("DOTORI_WRITE_PHONE_CHARACTER").is_some() {
        std::fs::write(&path, &fresh).expect("the phone's character file is written");
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        kept == fresh,
        "mobile/src/character.gen.ts is stale: run this test with DOTORI_WRITE_PHONE_CHARACTER=1"
    );
}
