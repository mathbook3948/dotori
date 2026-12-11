use super::*;
use crate::character::Paint;

fn drawn(path: &str) -> resvg::tiny_skia::Pixmap {
    let svg = piece(path).unwrap_or_else(|| panic!("{path} is a piece"));
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).expect("an SVG");
    let mut pixmap = resvg::tiny_skia::Pixmap::new(128, 128).expect("a pixmap");
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(0.25, 0.25),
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
