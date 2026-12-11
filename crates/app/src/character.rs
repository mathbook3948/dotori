//! How the owner dressed dotori's character: which nut it is, the texture of its body and the
//! paints of its body and of its top. The settings keep the choice and every window draws it.

use serde::Deserialize;
use serde::Serialize;

/// The character as the owner dressed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Character {
    pub(crate) kind: Kind,
    pub(crate) texture: Texture,
    pub(crate) body: Paint,
    pub(crate) top: Paint,
}

impl Default for Character {
    fn default() -> Self {
        PRESETS[0]
    }
}

/// Which nut the character is. Each has its own outline, top and eyes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Kind {
    #[default]
    Acorn,
    Chestnut,
    Peanut,
    PineCone,
    Seed,
    Bean,
}

impl Kind {
    pub(crate) const ALL: [Kind; 6] = [
        Kind::Acorn,
        Kind::Chestnut,
        Kind::Peanut,
        Kind::PineCone,
        Kind::Seed,
        Kind::Bean,
    ];

    /// The kind's name in settings and in the names of its drawings.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::Acorn => "acorn",
            Kind::Chestnut => "chestnut",
            Kind::Peanut => "peanut",
            Kind::PineCone => "pine-cone",
            Kind::Seed => "seed",
            Kind::Bean => "bean",
        }
    }
}

/// The pattern on the character's body, drawn in a darker shade of the body's paint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Texture {
    #[default]
    Plain,
    Knit,
    Speckle,
    Stripe,
    Scale,
}

impl Texture {
    pub(crate) const ALL: [Texture; 5] = [
        Texture::Plain,
        Texture::Knit,
        Texture::Speckle,
        Texture::Stripe,
        Texture::Scale,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Texture::Plain => "plain",
            Texture::Knit => "knit",
            Texture::Speckle => "speckle",
            Texture::Stripe => "stripe",
            Texture::Scale => "scale",
        }
    }
}

/// A paint from the character's palette in DESIGN.md. Every paint has a light and a dark look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Paint {
    Acorn,
    Chestnut,
    Peanut,
    Honey,
    Maple,
    Sprout,
    Sky,
    Lavender,
    Stone,
    Charcoal,
    Bark,
    Soot,
    Moss,
    Navy,
    Plum,
    Brick,
    Mustard,
    Cream,
}

impl Paint {
    /// The paints the body is offered in.
    pub(crate) const BODIES: [Paint; 10] = [
        Paint::Acorn,
        Paint::Chestnut,
        Paint::Peanut,
        Paint::Honey,
        Paint::Maple,
        Paint::Sprout,
        Paint::Sky,
        Paint::Lavender,
        Paint::Stone,
        Paint::Charcoal,
    ];

    /// The paints the top is offered in.
    pub(crate) const TOPS: [Paint; 8] = [
        Paint::Bark,
        Paint::Soot,
        Paint::Moss,
        Paint::Navy,
        Paint::Plum,
        Paint::Brick,
        Paint::Mustard,
        Paint::Cream,
    ];

    /// The paint's token in DESIGN.md.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Paint::Acorn => "acorn",
            Paint::Chestnut => "chestnut",
            Paint::Peanut => "peanut",
            Paint::Honey => "honey",
            Paint::Maple => "maple",
            Paint::Sprout => "sprout",
            Paint::Sky => "sky",
            Paint::Lavender => "lavender",
            Paint::Stone => "stone",
            Paint::Charcoal => "charcoal",
            Paint::Bark => "bark",
            Paint::Soot => "soot",
            Paint::Moss => "moss",
            Paint::Navy => "navy",
            Paint::Plum => "plum",
            Paint::Brick => "brick",
            Paint::Mustard => "mustard",
            Paint::Cream => "cream",
        }
    }
}

const fn dressed(kind: Kind, texture: Texture, body: Paint, top: Paint) -> Character {
    Character {
        kind,
        texture,
        body,
        top,
    }
}

/// The finished characters the owner picks from before changing any one part. The first is
/// dotori's own, and each kind's first one is how that kind comes.
pub(crate) const PRESETS: [Character; 10] = [
    dressed(Kind::Acorn, Texture::Plain, Paint::Acorn, Paint::Bark),
    dressed(
        Kind::Chestnut,
        Texture::Plain,
        Paint::Chestnut,
        Paint::Cream,
    ),
    dressed(Kind::Peanut, Texture::Plain, Paint::Peanut, Paint::Moss),
    dressed(Kind::PineCone, Texture::Scale, Paint::Chestnut, Paint::Bark),
    dressed(Kind::Bean, Texture::Plain, Paint::Sprout, Paint::Moss),
    dressed(Kind::Acorn, Texture::Knit, Paint::Honey, Paint::Moss),
    dressed(Kind::Seed, Texture::Stripe, Paint::Charcoal, Paint::Soot),
    dressed(Kind::Acorn, Texture::Speckle, Paint::Sky, Paint::Navy),
    dressed(Kind::Peanut, Texture::Knit, Paint::Lavender, Paint::Plum),
    dressed(Kind::Chestnut, Texture::Stripe, Paint::Maple, Paint::Cream),
];

#[cfg(test)]
#[path = "character.test.rs"]
mod tests;
