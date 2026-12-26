use std::error::Error;
use std::ops::RangeInclusive;
use std::path::Path;

use write_fonts::FontBuilder;
use write_fonts::dump_table;
use write_fonts::from_obj::ToOwnedTable;
use write_fonts::read::FontRef;
use write_fonts::read::TableProvider;
use write_fonts::read::tables::glyf::CurvePoint;
use write_fonts::read::tables::glyf::Glyph;
use write_fonts::read::tables::head::MacStyle;
use write_fonts::read::tables::os2::SelectionFlags;
use write_fonts::read::types::FWord;
use write_fonts::read::types::Fixed;
use write_fonts::read::types::GlyphId;
use write_fonts::read::types::Tag;
use write_fonts::tables::glyf::Anchor;
use write_fonts::tables::glyf::Bbox;
use write_fonts::tables::glyf::Component;
use write_fonts::tables::glyf::CompositeGlyph;
use write_fonts::tables::glyf::Contour;
use write_fonts::tables::glyf::SimpleGlyph;
use write_fonts::tables::head::Head;
use write_fonts::tables::hhea::Hhea;
use write_fonts::tables::loca::Loca;
use write_fonts::tables::os2::Os2;
use write_fonts::tables::post::Post;

const FOLDER: &str = "crates/app/fonts";

/// The family name of the font made here. It is not the source's name, so a copy of the source
/// installed on the PC never stands in for it.
pub const FAMILY: &str = "Dotori Sans";

pub struct Face {
    pub style: &'static str,
    pub source: &'static str,
    pub made: &'static str,
    pub italic: bool,
}

pub const FACES: [Face; 4] = [
    Face {
        style: "Regular",
        source: "source/KakaoSmallSans-Regular.ttf",
        made: "DotoriSans-Regular.ttf",
        italic: false,
    },
    Face {
        style: "Bold",
        source: "source/KakaoSmallSans-Bold.ttf",
        made: "DotoriSans-Bold.ttf",
        italic: false,
    },
    Face {
        style: "Italic",
        source: "source/KakaoSmallSans-Regular.ttf",
        made: "DotoriSans-Italic.ttf",
        italic: true,
    },
    Face {
        style: "Bold Italic",
        source: "source/KakaoSmallSans-Bold.ttf",
        made: "DotoriSans-BoldItalic.ttf",
        italic: true,
    },
];

/// Forward slant of the oblique faces, in degrees.
pub const SLANT_DEGREES: f64 = 11.0;

/// The jamo that stand alone, ㄱ to ㅣ. The source draws them nearly as large as a whole
/// syllable, so a line of ㅋㅋㅋ towers over the words around it.
pub const JAMO: RangeInclusive<u32> = 0x3131..=0x3163;

/// How large a stand-alone jamo is drawn, against the source.
pub const SCALE: f64 = 0.8;

/// How far a stand-alone jamo moves the pen, in font units. The source moves it 920.
pub const ADVANCE: u16 = 850;

const KIYEOK: u32 = 0x3131;
const EU: u32 = 0x3161;
const I: u32 = 0x3163;
const WINDOWS: u16 = 3;
const UNICODE_BMP: u16 = 1;
const ENGLISH: u16 = 0x409;
const FAMILY_NAME: u16 = 1;
const SUBFAMILY_NAME: u16 = 2;
const UNIQUE_NAME: u16 = 3;
const FULL_NAME: u16 = 4;
const POSTSCRIPT_NAME: u16 = 6;
const LONG_METRIC: usize = 4;
const SHARPEST: f64 = 0.25;
const CARET_RISE: i16 = 1000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
}

/// What every stand-alone jamo of one face goes through: its strokes grow by `grow` on each
/// side, then it shrinks by [`SCALE`] around `middle`, so the strokes end as thick as they were.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub grow: Dot,
    pub middle: Dot,
}

impl Fit {
    /// `across` is how thick the source draws a stroke that runs across, and `down` one that
    /// runs down. `middle` is where the source's jamo are centred.
    pub fn new(across: f64, down: f64, middle: Dot) -> Self {
        let each_side = (1.0 - SCALE) / (2.0 * SCALE);
        Self {
            grow: Dot {
                x: down * each_side,
                y: across * each_side,
            },
            middle,
        }
    }

    pub fn fitted(&self, contours: &[Vec<Dot>]) -> Vec<Vec<Dot>> {
        thickened(contours, self.grow)
            .into_iter()
            .map(|contour| {
                contour
                    .into_iter()
                    .map(|dot| Dot {
                        x: (dot.x - self.middle.x) * SCALE + f64::from(ADVANCE) / 2.0,
                        y: (dot.y - self.middle.y) * SCALE + self.middle.y,
                    })
                    .collect()
            })
            .collect()
    }
}

fn left_of(from: Dot, to: Dot) -> Option<Dot> {
    let (x, y) = (to.x - from.x, to.y - from.y);
    let length = x.hypot(y);
    (length > 0.0).then(|| Dot {
        x: -y / length,
        y: x / length,
    })
}

fn sides(contour: &[Dot]) -> impl Iterator<Item = (Dot, Dot)> + '_ {
    contour
        .iter()
        .zip(contour.iter().cycle().skip(1))
        .map(|(from, to)| (*from, *to))
}

fn turns_left(contour: &[Dot]) -> bool {
    sides(contour)
        .map(|(from, to)| from.x * to.y - to.x * from.y)
        .sum::<f64>()
        > 0.0
}

fn winds_around(contour: &[Dot], dot: Dot) -> i32 {
    sides(contour)
        .map(|(from, to)| {
            let left = (to.x - from.x) * (dot.y - from.y) - (dot.x - from.x) * (to.y - from.y);
            match (from.y <= dot.y, to.y > dot.y) {
                (true, true) if left > 0.0 => 1,
                (false, false) if left < 0.0 => -1,
                _ => 0,
            }
        })
        .sum()
}

fn ink_on_right(contours: &[Vec<Dot>], at: usize) -> bool {
    let around: i32 = contours
        .iter()
        .enumerate()
        .filter(|(other, _)| *other != at)
        .map(|(_, other)| winds_around(other, contours[at][0]))
        .sum();
    let left = turns_left(&contours[at]);
    let hole = around != 0 && (around > 0) != left;
    left == hole
}

/// The same outlines with every stroke `grow` thicker on each side: each point moves away from
/// the ink, and a corner moves along both of its sides. The source draws some outlines clockwise
/// and some the other way, and a hole runs against the outline around it, so the side the ink
/// lies on is found for each outline.
pub fn thickened(contours: &[Vec<Dot>], grow: Dot) -> Vec<Vec<Dot>> {
    contours
        .iter()
        .enumerate()
        .map(|(at, contour)| {
            let toward = if ink_on_right(contours, at) {
                1.0
            } else {
                -1.0
            };
            let count = contour.len();
            (0..count)
                .map(|at| {
                    let before = (1..count)
                        .find_map(|far| left_of(contour[(at + count - far) % count], contour[at]));
                    let after = (1..count)
                        .find_map(|far| left_of(contour[at], contour[(at + far) % count]));
                    let (Some(before), Some(after)) = (before, after) else {
                        return contour[at];
                    };
                    let turn = (1.0 + before.x * after.x + before.y * after.y).max(SHARPEST);
                    Dot {
                        x: contour[at].x + toward * (before.x + after.x) / turn * grow.x,
                        y: contour[at].y + toward * (before.y + after.y) / turn * grow.y,
                    }
                })
                .collect()
        })
        .collect()
}

struct Source<'a> {
    font: FontRef<'a>,
    glyf: &'a [u8],
    offsets: Vec<usize>,
}

impl<'a> Source<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self, Box<dyn Error>> {
        let font = FontRef::new(bytes)?;
        let glyf = font
            .table_data(Tag::new(b"glyf"))
            .ok_or("the font has no glyf table")?
            .as_bytes();
        let loca = font.loca(None)?;
        let offsets = (0..=loca.len())
            .map(|at| loca.get_raw(at).map(|offset| offset as usize))
            .collect::<Option<Vec<_>>>()
            .ok_or("the font's loca table is cut short")?;
        Ok(Self {
            font,
            glyf,
            offsets,
        })
    }

    fn glyph_of(&self, character: u32) -> Result<GlyphId, Box<dyn Error>> {
        Ok(self
            .font
            .cmap()?
            .map_codepoint(character)
            .ok_or_else(|| format!("the font has no U+{character:04X}"))?)
    }

    fn contours(&self, glyph: GlyphId) -> Result<Vec<Vec<CurvePoint>>, Box<dyn Error>> {
        let found = self.font.loca(None)?.get_glyf(glyph, &self.font.glyf()?)?;
        let Some(Glyph::Simple(simple)) = found else {
            return Err(format!("glyph {glyph} is not a simple outline").into());
        };
        if !simple.instructions().is_empty() {
            return Err(
                format!("glyph {glyph} carries hinting that a new size would break").into(),
            );
        }
        let owned: SimpleGlyph = simple.to_owned_table();
        Ok(owned.contours.into_iter().map(Vec::from).collect())
    }

    fn size(&self, character: u32) -> Result<(Dot, Dot), Box<dyn Error>> {
        let dots = self
            .contours(self.glyph_of(character)?)?
            .into_iter()
            .flatten()
            .map(|point| (f64::from(point.x), f64::from(point.y)));
        let low = dots.clone().fold((f64::MAX, f64::MAX), |low, dot| {
            (low.0.min(dot.0), low.1.min(dot.1))
        });
        let high = dots.fold((f64::MIN, f64::MIN), |high, dot| {
            (high.0.max(dot.0), high.1.max(dot.1))
        });
        Ok((
            Dot { x: low.0, y: low.1 },
            Dot {
                x: high.0,
                y: high.1,
            },
        ))
    }

    fn fit(&self) -> Result<Fit, Box<dyn Error>> {
        let (bar_low, bar_high) = self.size(EU)?;
        let (post_low, post_high) = self.size(I)?;
        let (kiyeok_low, kiyeok_high) = self.size(KIYEOK)?;
        let advance = self.font.hmtx()?.advance(self.glyph_of(KIYEOK)?);
        Ok(Fit::new(
            bar_high.y - bar_low.y,
            post_high.x - post_low.x,
            Dot {
                x: f64::from(advance.ok_or("ㄱ has no advance")?) / 2.0,
                y: (kiyeok_low.y + kiyeok_high.y) / 2.0,
            },
        ))
    }
}

fn whole(value: f64) -> Result<i16, Box<dyn Error>> {
    let rounded = value.round();
    if rounded < f64::from(i16::MIN) || rounded > f64::from(i16::MAX) {
        return Err(format!("{value} does not fit a font coordinate").into());
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the range was checked on the line above"
    )]
    Ok(rounded as i16)
}

fn smaller(contours: &[Vec<CurvePoint>], fit: &Fit) -> Result<SimpleGlyph, Box<dyn Error>> {
    let dots: Vec<Vec<Dot>> = contours
        .iter()
        .map(|contour| {
            contour
                .iter()
                .map(|point| Dot {
                    x: f64::from(point.x),
                    y: f64::from(point.y),
                })
                .collect()
        })
        .collect();
    let mut glyph = SimpleGlyph::default();
    for (fitted, contour) in fit.fitted(&dots).into_iter().zip(contours) {
        let points = fitted
            .into_iter()
            .zip(contour)
            .map(|(dot, point)| {
                Ok(CurvePoint::new(
                    whole(dot.x)?,
                    whole(dot.y)?,
                    point.on_curve,
                ))
            })
            .collect::<Result<Vec<_>, Box<dyn Error>>>()?;
        glyph.contours.push(Contour::from(points));
    }
    glyph.recompute_bounding_box();
    Ok(glyph)
}

fn names(source: &FontRef, style: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let name = source.name()?;
    let postscript = format!("{}-{}", FAMILY.replace(' ', ""), style.replace(' ', ""));
    let mut kept: Vec<(u16, u16, String)> = Vec::new();
    for record in name.name_record() {
        if record.platform_id() != WINDOWS || record.encoding_id() != UNICODE_BMP {
            continue;
        }
        let id = record.name_id().to_u16();
        let text = match id {
            FAMILY_NAME => FAMILY.to_owned(),
            SUBFAMILY_NAME => style.to_owned(),
            FULL_NAME => format!("{FAMILY} {style}"),
            UNIQUE_NAME | POSTSCRIPT_NAME => postscript.clone(),
            _ => record.string(name.string_data())?.chars().collect(),
        };
        if matches!(id, FAMILY_NAME | SUBFAMILY_NAME | FULL_NAME) && record.language_id() != ENGLISH
        {
            continue;
        }
        kept.push((record.language_id(), id, text));
    }
    kept.sort_by_key(|(language, id, _)| (*language, *id));
    let count = u16::try_from(kept.len())?;
    let mut table = Vec::new();
    let mut strings: Vec<u8> = Vec::new();
    table.extend(0u16.to_be_bytes());
    table.extend(count.to_be_bytes());
    table.extend((6 + 12 * count).to_be_bytes());
    for (language, id, text) in &kept {
        let encoded: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for field in [
            WINDOWS,
            UNICODE_BMP,
            *language,
            *id,
            u16::try_from(encoded.len())?,
            u16::try_from(strings.len())?,
        ] {
            table.extend(field.to_be_bytes());
        }
        strings.extend(encoded);
    }
    table.extend(strings);
    Ok(table)
}

fn slant_x(x: i16, y: i16, shear: f64) -> Result<i16, Box<dyn Error>> {
    whole(f64::from(x) + f64::from(y) * shear)
}

fn slanted_simple(mut glyph: SimpleGlyph, shear: f64) -> Result<SimpleGlyph, Box<dyn Error>> {
    for contour in &mut glyph.contours {
        let mut points: Vec<CurvePoint> = Vec::from(std::mem::take(contour));
        for point in &mut points {
            point.x = slant_x(point.x, point.y, shear)?;
        }
        *contour = Contour::from(points);
    }
    glyph.recompute_bounding_box();
    Ok(glyph)
}

fn resolve_composite(
    at: usize,
    composites: &std::collections::BTreeMap<usize, CompositeGlyph>,
    bboxes: &mut [Option<Bbox>],
    built: &mut [Option<Vec<u8>>],
    shear: f64,
) -> Result<Bbox, Box<dyn Error>> {
    if let Some(bbox) = bboxes[at] {
        return Ok(bbox);
    }
    let source = composites
        .get(&at)
        .ok_or_else(|| format!("composite glyph {at} references missing glyph"))?;
    let mut parts: Vec<(Component, Bbox)> = Vec::with_capacity(source.components().len());
    for component in source.components() {
        let Anchor::Offset { x, y } = component.anchor else {
            return Err(format!("composite glyph {at} uses point anchors").into());
        };
        let dx = slant_x(x, y, shear)?;
        let child_at = usize::from(component.glyph.to_u16());
        let child_box = match bboxes[child_at] {
            Some(bbox) => bbox,
            None => resolve_composite(child_at, composites, bboxes, built, shear)?,
        };
        let shifted = Bbox {
            x_min: child_box.x_min.saturating_add(dx),
            y_min: child_box.y_min.saturating_add(y),
            x_max: child_box.x_max.saturating_add(dx),
            y_max: child_box.y_max.saturating_add(y),
        };
        let updated = Component::new(
            component.glyph,
            Anchor::Offset { x: dx, y },
            component.transform,
            component.flags,
        );
        parts.push((updated, shifted));
    }
    let mut iter = parts.into_iter();
    let (first, first_box) = iter
        .next()
        .ok_or_else(|| format!("composite glyph {at} has no components"))?;
    let mut glyph = CompositeGlyph::new(first, first_box);
    for (component, bbox) in iter {
        glyph.add_component(component, bbox);
    }
    let bbox = glyph.bbox;
    bboxes[at] = Some(bbox);
    built[at] = Some(dump_table(&glyph)?);
    Ok(bbox)
}

/// The font the app draws with, made from the bytes of one face of the source: the same font
/// under [`FAMILY`], with each stand-alone jamo smaller and its strokes as thick as before, and
/// slanted forward when `italic` is set.
pub fn made(source: &[u8], style: &str, italic: bool) -> Result<Vec<u8>, Box<dyn Error>> {
    let source = Source::new(source)?;
    let fit = source.fit()?;
    let mut hmtx = source
        .font
        .table_data(Tag::new(b"hmtx"))
        .ok_or("the font has no hmtx table")?
        .as_bytes()
        .to_vec();
    let widths = usize::from(source.font.hhea()?.number_of_h_metrics());
    let mut jamo_glyphs: std::collections::BTreeMap<usize, SimpleGlyph> =
        std::collections::BTreeMap::new();
    for character in JAMO {
        let glyph = source.glyph_of(character)?;
        let at = glyph.to_u32() as usize;
        if at >= widths {
            return Err(format!("U+{character:04X} shares its advance with other glyphs").into());
        }
        let outline = smaller(&source.contours(glyph)?, &fit)?;
        hmtx[at * LONG_METRIC..at * LONG_METRIC + 2].copy_from_slice(&ADVANCE.to_be_bytes());
        jamo_glyphs.insert(at, outline);
    }

    if !italic {
        let mut drawn = std::collections::BTreeMap::new();
        for (at, outline) in jamo_glyphs {
            hmtx[at * LONG_METRIC + 2..(at + 1) * LONG_METRIC]
                .copy_from_slice(&outline.bbox.x_min.to_be_bytes());
            drawn.insert(at, dump_table(&outline)?);
        }
        let mut glyf = Vec::with_capacity(source.glyf.len());
        let mut offsets = Vec::with_capacity(source.offsets.len());
        for (at, span) in source.offsets.windows(2).enumerate() {
            offsets.push(u32::try_from(glyf.len())?);
            match drawn.get(&at) {
                Some(outline) => glyf.extend(outline),
                None => glyf.extend(
                    source
                        .glyf
                        .get(span[0]..span[1])
                        .ok_or("the font's glyf table is cut short")?,
                ),
            }
            glyf.resize(glyf.len().next_multiple_of(4), 0);
        }
        offsets.push(u32::try_from(glyf.len())?);
        let mut builder = FontBuilder::new();
        builder
            .add_raw(Tag::new(b"glyf"), glyf)
            .add_raw(Tag::new(b"loca"), dump_table(&Loca::new(offsets))?)
            .add_raw(Tag::new(b"hmtx"), hmtx)
            .add_raw(Tag::new(b"name"), names(&source.font, style)?)
            .copy_missing_tables(source.font.clone());
        return Ok(builder.build());
    }

    let shear = SLANT_DEGREES.to_radians().tan();
    let count = source.offsets.len().saturating_sub(1);
    let read_loca = source.font.loca(None)?;
    let read_glyf = source.font.glyf()?;
    let mut bboxes: Vec<Option<Bbox>> = vec![None; count];
    let mut built: Vec<Option<Vec<u8>>> = vec![None; count];
    let mut composites: std::collections::BTreeMap<usize, CompositeGlyph> =
        std::collections::BTreeMap::new();

    for at in 0..count {
        if let Some(jamo) = jamo_glyphs.remove(&at) {
            let outline = slanted_simple(jamo, shear)?;
            bboxes[at] = Some(outline.bbox);
            built[at] = Some(dump_table(&outline)?);
            continue;
        }
        let glyph_id = GlyphId::new(u32::try_from(at)?);
        let Some(glyph) = read_loca.get_glyf(glyph_id, &read_glyf)? else {
            continue;
        };
        match glyph {
            Glyph::Simple(simple) => {
                let outline = slanted_simple(simple.to_owned_table(), shear)?;
                bboxes[at] = Some(outline.bbox);
                built[at] = Some(dump_table(&outline)?);
            }
            Glyph::Composite(composite) => {
                composites.insert(at, composite.to_owned_table());
            }
        }
    }
    let composite_ids: Vec<usize> = composites.keys().copied().collect();
    for at in composite_ids {
        resolve_composite(at, &composites, &mut bboxes, &mut built, shear)?;
    }

    let mut font_x_min = i16::MAX;
    let mut font_y_min = i16::MAX;
    let mut font_x_max = i16::MIN;
    let mut font_y_max = i16::MIN;
    let mut min_lsb = i16::MAX;
    let mut min_rsb = i16::MAX;
    let mut x_max_extent = i16::MIN;
    let last_advance = u16::from_be_bytes([
        hmtx[(widths - 1) * LONG_METRIC],
        hmtx[(widths - 1) * LONG_METRIC + 1],
    ]);

    for (at, bbox) in bboxes.iter().enumerate() {
        let Some(bbox) = bbox else {
            continue;
        };
        let advance = if at < widths {
            hmtx[at * LONG_METRIC + 2..(at + 1) * LONG_METRIC]
                .copy_from_slice(&bbox.x_min.to_be_bytes());
            u16::from_be_bytes([hmtx[at * LONG_METRIC], hmtx[at * LONG_METRIC + 1]])
        } else {
            let lsb_at = widths * LONG_METRIC + (at - widths) * 2;
            hmtx[lsb_at..lsb_at + 2].copy_from_slice(&bbox.x_min.to_be_bytes());
            last_advance
        };
        let width = i32::from(bbox.x_max) - i32::from(bbox.x_min);
        let rsb = i32::from(advance) - (i32::from(bbox.x_min) + width);
        let extent = i32::from(bbox.x_min) + width;
        font_x_min = font_x_min.min(bbox.x_min);
        font_y_min = font_y_min.min(bbox.y_min);
        font_x_max = font_x_max.max(bbox.x_max);
        font_y_max = font_y_max.max(bbox.y_max);
        min_lsb = min_lsb.min(bbox.x_min);
        min_rsb = min_rsb.min(i16::try_from(
            rsb.clamp(i32::from(i16::MIN), i32::from(i16::MAX)),
        )?);
        x_max_extent = x_max_extent.max(i16::try_from(
            extent.clamp(i32::from(i16::MIN), i32::from(i16::MAX)),
        )?);
    }

    let mut glyf = Vec::with_capacity(source.glyf.len());
    let mut offsets = Vec::with_capacity(source.offsets.len());
    for bytes in built {
        offsets.push(u32::try_from(glyf.len())?);
        if let Some(bytes) = bytes {
            glyf.extend(bytes);
        }
        glyf.resize(glyf.len().next_multiple_of(4), 0);
    }
    offsets.push(u32::try_from(glyf.len())?);

    let mut head: Head = source.font.head()?.to_owned_table();
    head.mac_style |= MacStyle::ITALIC;
    head.x_min = font_x_min;
    head.y_min = font_y_min;
    head.x_max = font_x_max;
    head.y_max = font_y_max;

    let mut os2: Os2 = source.font.os2()?.to_owned_table();
    os2.fs_selection.remove(SelectionFlags::REGULAR);
    os2.fs_selection.insert(SelectionFlags::ITALIC);

    let mut post: Post = source.font.post()?.to_owned_table();
    post.italic_angle = Fixed::from_f64(-SLANT_DEGREES);

    let mut hhea: Hhea = source.font.hhea()?.to_owned_table();
    hhea.caret_slope_rise = CARET_RISE;
    hhea.caret_slope_run = whole(f64::from(CARET_RISE) * shear)?;
    hhea.min_left_side_bearing = FWord::new(min_lsb);
    hhea.min_right_side_bearing = FWord::new(min_rsb);
    hhea.x_max_extent = FWord::new(x_max_extent);

    let mut builder = FontBuilder::new();
    builder
        .add_raw(Tag::new(b"glyf"), glyf)
        .add_raw(Tag::new(b"loca"), dump_table(&Loca::new(offsets))?)
        .add_raw(Tag::new(b"hmtx"), hmtx)
        .add_raw(Tag::new(b"head"), dump_table(&head)?)
        .add_raw(Tag::new(b"OS/2"), dump_table(&os2)?)
        .add_raw(Tag::new(b"post"), dump_table(&post)?)
        .add_raw(Tag::new(b"hhea"), dump_table(&hhea)?)
        .add_raw(Tag::new(b"name"), names(&source.font, style)?)
        .copy_missing_tables(source.font.clone());
    Ok(builder.build())
}

fn wanted(workspace_root: &Path, face: &Face) -> Result<Vec<u8>, Box<dyn Error>> {
    let folder = workspace_root.join(FOLDER);
    made(
        &std::fs::read(folder.join(face.source))?,
        face.style,
        face.italic,
    )
}

pub fn check(workspace_root: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let mut violations = Vec::new();
    for face in &FACES {
        let kept = std::fs::read(workspace_root.join(FOLDER).join(face.made)).unwrap_or_default();
        if kept != wanted(workspace_root, face)? {
            violations.push(format!(
                "{FOLDER}/{} is not what {FOLDER}/{} makes; run `mise run font`",
                face.made, face.source
            ));
        }
    }
    Ok(violations)
}

pub fn write(workspace_root: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    for face in &FACES {
        std::fs::write(
            workspace_root.join(FOLDER).join(face.made),
            wanted(workspace_root, face)?,
        )?;
    }
    Ok(Vec::new())
}

#[cfg(test)]
#[path = "font.test.rs"]
mod tests;
