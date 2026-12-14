//! dotori's character as the owner dressed it, drawn as four pieces that can each move: its top,
//! its body, the texture on its body and its eyes. Every kind is drawn on a 512 square and stands
//! on the same line, so the motions of `head.rs` fit each of them. Each piece is an SVG in one
//! color that GPUI tints, so a paint never needs a drawing of its own.

use gpui::Div;
use gpui::Hsla;
use gpui::Rgba;
use gpui::Transformation;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::character::Character;
use crate::character::Kind;
use crate::character::Paint;
use crate::character::Texture;
use crate::window::theme::Theme;
use crate::window::themes::PAINTS;

/// Where a kind's pieces are, in the units of its 512 square.
pub(crate) struct Shape {
    top: &'static str,
    body: &'static str,
    marks: &'static str,
    eyes: &'static str,
    /// Where the top sits on the body, which it tilts about.
    pub(crate) top_foot: f32,
    /// The height of the middle of the eyes, which they close toward.
    pub(crate) eye_middle: f32,
}

/// The line every kind stands on.
pub(crate) const FEET: f32 = 450.;

/// How `kind` is drawn.
pub(crate) fn shape(kind: Kind) -> &'static Shape {
    match kind {
        Kind::Acorn => &ACORN,
        Kind::Chestnut => &CHESTNUT,
        Kind::Peanut => &PEANUT,
        Kind::PineCone => &PINE_CONE,
        Kind::Seed => &SEED,
        Kind::Bean => &BEAN,
    }
}

const ACORN: Shape = Shape {
    top: r#"<rect x="242" y="62" width="30" height="64" rx="15" transform="rotate(14 257 94)"/><path d="M96 192 A80 80 0 0 1 176 112 H336 A80 80 0 0 1 416 192 V196 Q416 212 400 212 H112 Q96 212 96 196 Z"/>"#,
    body: "M153.5 232 H358.5 Q382.5 232 382.5 244.6 C396.1 303.4 388.3 370.5 322.2 420.9 C314.4 427.3 307.1 432.6 300.3 437.3 C276 454.2 236 454.2 211.7 437.3 C204.9 432.6 197.6 427.3 189.8 420.9 C123.7 370.5 115.9 303.4 129.5 244.6 Q129.5 232 153.5 232 Z",
    marks: "",
    eyes: r#"<rect x="190" y="287" width="38" height="62" rx="19"/><rect x="290" y="287" width="38" height="62" rx="19"/>"#,
    top_foot: 212.,
    eye_middle: 318.,
};

const CHESTNUT: Shape = Shape {
    top: r#"<path d="M256 74 C268 90 282 106 300 118 C276 128 236 128 212 118 C230 106 244 90 256 74 Z"/>"#,
    body: "M256 138 C318 164 410 230 410 330 C410 404 344 450 256 450 C168 450 102 404 102 330 C102 230 194 164 256 138 Z",
    marks: r#"<path d="M120 392 C170 420 342 420 392 392 C372 432 320 450 256 450 C192 450 140 432 120 392 Z"/>"#,
    eyes: r#"<rect x="187" y="287" width="38" height="62" rx="19"/><rect x="287" y="287" width="38" height="62" rx="19"/>"#,
    top_foot: 124.,
    eye_middle: 318.,
};

const PEANUT: Shape = Shape {
    top: r#"<path d="M256 130 C250 100 236 80 210 72 C204 98 222 120 256 130 Z"/><path d="M256 130 C262 96 282 76 316 72 C320 104 292 126 256 130 Z"/>"#,
    body: "M256 146 C330 146 362 196 362 244 C362 284 342 300 342 320 C342 342 370 360 370 396 C370 432 320 450 256 450 C192 450 142 432 142 396 C142 360 170 342 170 320 C170 300 150 284 150 244 C150 196 182 146 256 146 Z",
    marks: "",
    eyes: r#"<rect x="195" y="221" width="34" height="54" rx="17"/><rect x="283" y="221" width="34" height="54" rx="17"/>"#,
    top_foot: 130.,
    eye_middle: 248.,
};

const PINE_CONE: Shape = Shape {
    top: r#"<rect x="242" y="62" width="28" height="66" rx="14" transform="rotate(-10 256 95)"/>"#,
    body: "M256 142 C330 142 392 200 392 290 C392 372 330 438 256 450 C182 438 120 372 120 290 C120 200 182 142 256 142 Z",
    marks: "",
    eyes: r#"<rect x="187" y="269" width="38" height="62" rx="19"/><rect x="287" y="269" width="38" height="62" rx="19"/>"#,
    top_foot: 128.,
    eye_middle: 300.,
};

const SEED: Shape = Shape {
    top: r#"<path d="M236 88 C240 68 272 68 276 88 L268 114 H244 Z"/>"#,
    body: "M256 128 C322 150 372 230 372 316 C372 396 320 450 256 450 C192 450 140 396 140 316 C140 230 190 150 256 128 Z",
    marks: "",
    eyes: r#"<rect x="191" y="289" width="38" height="62" rx="19"/><rect x="283" y="289" width="38" height="62" rx="19"/>"#,
    top_foot: 114.,
    eye_middle: 320.,
};

const BEAN: Shape = Shape {
    top: r#"<path d="M262 196 C254 160 270 126 306 112 C318 146 304 180 262 196 Z"/><rect x="250" y="176" width="20" height="38" rx="10"/>"#,
    body: "M104 296 C104 232 160 206 212 222 C240 231 272 231 300 222 C352 206 408 232 408 296 C408 386 340 450 256 450 C172 450 104 386 104 296 Z",
    marks: "",
    eyes: r#"<rect x="187" y="295" width="38" height="62" rx="19"/><rect x="287" y="295" width="38" height="62" rx="19"/>"#,
    top_foot: 214.,
    eye_middle: 326.,
};

const TEXTURE_SHADE: f32 = 0.2;
const EYE_CONTRAST: f32 = 3.;

const ROOT: &str = "character";

fn open(inner: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">{inner}</svg>"#)
}

/// The SVG of the piece at `path`, such as `character/acorn/top.svg` or
/// `character/acorn/knit.svg`, black on nothing.
pub(crate) fn piece(path: &str) -> Option<String> {
    let rest = path.strip_prefix(ROOT)?.strip_prefix('/')?;
    let (kind, piece) = rest.split_once('/')?;
    let kind = Kind::ALL.into_iter().find(|known| known.name() == kind)?;
    let shape = shape(kind);
    let inner = match piece.strip_suffix(".svg")? {
        "top" => shape.top.to_owned(),
        "body" => format!(r#"<path d="{}"/>"#, shape.body),
        "eyes" => shape.eyes.to_owned(),
        texture => {
            let texture = Texture::ALL
                .into_iter()
                .find(|known| known.name() == texture)?;
            format!(
                r#"<defs><clipPath id="body"><path d="{}"/></clipPath></defs><g clip-path="url(#body)">{}{}</g>"#,
                shape.body,
                shape.marks,
                pattern(texture)
            )
        }
    };
    Some(open(&inner))
}

fn path_of(kind: Kind, piece: &str) -> String {
    format!("{ROOT}/{}/{piece}.svg", kind.name())
}

fn pattern(texture: Texture) -> String {
    match texture {
        Texture::Plain => String::new(),
        Texture::Knit => strokes(
            (0..11).flat_map(|column| (0..12).map(move |row| (column, row))),
            |(column, row)| {
                let (x, y) = (76 + column * 36, 110 + row * 30);
                format!("M{} {y} L{x} {} L{} {y}", x - 13, y + 16, x + 13)
            },
            7,
        ),
        Texture::Speckle => (0..9)
            .flat_map(|row| (0..9).map(move |column| (column, row)))
            .map(|(column, row): (i32, i32)| {
                let x = 70 + column * 46 + if row % 2 == 1 { 23 } else { 0 };
                let y = 130 + row * 40;
                let wobble = (column * 7 + row * 13) % 11 - 5;
                let radius = 6 + (column * 5 + row * 3) % 5;
                format!(
                    r#"<circle cx="{}" cy="{}" r="{radius}"/>"#,
                    x + wobble,
                    y - wobble
                )
            })
            .collect(),
        Texture::Stripe => (0..8)
            .map(|at| {
                format!(
                    r#"<rect x="{}" y="100" width="18" height="380" rx="9"/>"#,
                    96 + at * 44
                )
            })
            .collect(),
        Texture::Scale => strokes(
            (0..9).flat_map(|row| (0..9).map(move |column| (column, row))),
            |(column, row)| {
                let x = 72 + column * 46 + if row % 2 == 1 { 23 } else { 0 };
                let y = 150 + row * 36;
                format!("M{} {y} Q{x} {} {} {y}", x - 23, y + 36, x + 23)
            },
            8,
        ),
    }
}

fn strokes(
    at: impl Iterator<Item = (i32, i32)>,
    line: impl Fn((i32, i32)) -> String,
    width: u32,
) -> String {
    let lines: String = at.map(|at| format!("{} ", line(at))).collect();
    format!(
        r#"<path d="{}" fill="none" stroke="black" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round"/>"#,
        lines.trim_end()
    )
}

/// `paint` in the look of `theme`.
pub(crate) fn paint(paint: Paint, theme: &Theme) -> Rgba {
    let (light, dark) = PAINTS
        .iter()
        .find(|(name, _, _)| *name == paint.name())
        .map(|(_, light, dark)| (*light, *dark))
        .unwrap_or((theme.text, theme.text));
    if theme.is_dark() { dark } else { light }
}

fn shaded(color: Rgba) -> Rgba {
    let keep = 1. - TEXTURE_SHADE;
    Rgba {
        r: color.r * keep,
        g: color.g * keep,
        b: color.b * keep,
        a: color.a,
    }
}

/// How each piece is moved from where it is drawn.
#[derive(Clone, Copy)]
pub(crate) struct Moves {
    pub(crate) body: Transformation,
    pub(crate) top: Transformation,
    pub(crate) eyes: Transformation,
}

impl Moves {
    /// Every piece where it is drawn.
    pub(crate) fn still() -> Self {
        Self {
            body: Transformation::default(),
            top: Transformation::default(),
            eyes: Transformation::default(),
        }
    }
}

/// The color of the eyes of a character whose body is `body`, standing on `ground`: holes that
/// show the ground where they stand out from the body, and the theme's text where they would not.
pub(crate) fn eyes(body: Rgba, ground: Rgba, theme: &Theme) -> Rgba {
    if contrast(body, ground) >= EYE_CONTRAST {
        ground
    } else {
        theme.text
    }
}

/// The WCAG contrast ratio between `one` and `other`.
pub(crate) fn contrast(one: Rgba, other: Rgba) -> f32 {
    let luminance = |color: Rgba| {
        let linear = |channel: f32| {
            if channel <= 0.039_28 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
    };
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// `character` in the look of `theme`, `side` points square, standing on `ground`.
pub(crate) fn figure(
    character: Character,
    theme: &Theme,
    side: f32,
    ground: Rgba,
    moves: Moves,
) -> Div {
    let kind = character.kind;
    let body = paint(character.body, theme);
    let eyes = Hsla::from(eyes(body, ground, theme));
    let has_texture = character.texture != Texture::Plain || !shape(kind).marks.is_empty();
    let pieces = [
        Some((
            path_of(kind, "top"),
            Hsla::from(paint(character.top, theme)),
            moves.top,
        )),
        Some((path_of(kind, "body"), Hsla::from(body), moves.body)),
        has_texture.then(|| {
            (
                path_of(kind, character.texture.name()),
                Hsla::from(shaded(body)),
                moves.body,
            )
        }),
        Some((path_of(kind, "eyes"), eyes, moves.eyes)),
    ];
    div()
        .absolute()
        .top_0()
        .left_0()
        .size(px(side))
        .children(pieces.into_iter().flatten().map(|(path, color, moved)| {
            svg()
                .path(path)
                .absolute()
                .top_0()
                .left_0()
                .size(px(side))
                .text_color(color)
                .with_transformation(moved)
        }))
}

#[cfg(test)]
#[path = "figure.test.rs"]
mod tests;
