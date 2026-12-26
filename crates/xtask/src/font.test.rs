use super::*;

const STEPS: u32 = 16;

fn folder() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(FOLDER)
}

fn source_of(face: &Face) -> Vec<u8> {
    std::fs::read(folder().join(face.source)).expect("the source font is in the repository")
}

fn midway(a: Dot, b: Dot) -> Dot {
    Dot {
        x: f64::midpoint(a.x, b.x),
        y: f64::midpoint(a.y, b.y),
    }
}

fn traced(contour: &[CurvePoint]) -> Vec<Dot> {
    let count = contour.len();
    let on = |at: usize| {
        let point = contour[at % count];
        Dot {
            x: f64::from(point.x),
            y: f64::from(point.y),
        }
    };
    let mut outline = Vec::new();
    for at in 0..count {
        if contour[at].on_curve {
            outline.push(on(at));
            continue;
        }
        let ends = [(at + count - 1) % count, (at + 1) % count].map(|near| {
            if contour[near].on_curve {
                on(near)
            } else {
                midway(on(near), on(at))
            }
        });
        for step in 1..STEPS {
            let along = f64::from(step) / f64::from(STEPS);
            let (start, bend, end) = (1.0 - along, on(at), along);
            outline.push(Dot {
                x: start * start * ends[0].x + 2.0 * start * end * bend.x + end * end * ends[1].x,
                y: start * start * ends[0].y + 2.0 * start * end * bend.y + end * end * ends[1].y,
            });
        }
    }
    outline
}

fn thickness_from_ink_and_edge(contours: &[Vec<CurvePoint>]) -> f64 {
    let outlines: Vec<Vec<Dot>> = contours.iter().map(|contour| traced(contour)).collect();
    let edge: f64 = outlines
        .iter()
        .flat_map(|outline| sides(outline))
        .map(|(from, to)| (to.x - from.x).hypot(to.y - from.y))
        .sum();
    let ink: f64 = (0..outlines.len())
        .map(|at| {
            let covered = sides(&outlines[at])
                .map(|(from, to)| from.x * to.y - to.x * from.y)
                .sum::<f64>()
                .abs()
                / 2.0;
            let around: i32 = (0..outlines.len())
                .filter(|other| *other != at)
                .map(|other| winds_around(&outlines[other], outlines[at][0]))
                .sum();
            if around != 0 && (around > 0) != turns_left(&outlines[at]) {
                -covered
            } else {
                covered
            }
        })
        .sum();
    (edge - (edge * edge - 16.0 * ink).max(0.0).sqrt()) / 4.0
}

fn square(low: f64, high: f64, left: bool) -> Vec<Dot> {
    let corners = vec![
        Dot { x: low, y: low },
        Dot { x: high, y: low },
        Dot { x: high, y: high },
        Dot { x: low, y: high },
    ];
    if left {
        corners
    } else {
        corners.into_iter().rev().collect()
    }
}

fn span(contour: &[Dot]) -> (f64, f64) {
    let across = contour.iter().map(|dot| dot.x);
    (
        across.clone().fold(f64::MAX, f64::min),
        across.fold(f64::MIN, f64::max),
    )
}

#[test]
fn a_ring_grows_thicker_on_both_edges_whichever_way_its_outline_runs() {
    let grow = Dot { x: 10.0, y: 10.0 };
    for outline_left in [true, false] {
        let ring = [
            square(0.0, 300.0, outline_left),
            square(100.0, 200.0, !outline_left),
        ];
        let thick = thickened(&ring, grow);
        assert_eq!(span(&thick[0]), (-10.0, 310.0), "outline, {outline_left}");
        assert_eq!(span(&thick[1]), (110.0, 190.0), "hole, {outline_left}");
    }
}

#[test]
fn two_strokes_that_run_the_same_way_both_grow_though_one_starts_inside_the_other() {
    let grow = Dot { x: 10.0, y: 10.0 };
    let crossed = [square(0.0, 300.0, true), square(100.0, 400.0, true)];
    let thick = thickened(&crossed, grow);
    assert_eq!(span(&thick[0]), (-10.0, 310.0));
    assert_eq!(span(&thick[1]), (90.0, 410.0));
}

#[test]
fn a_fitted_bar_and_post_are_as_thick_as_the_source_drew_them() {
    let fit = Fit::new(72.0, 84.0, Dot { x: 460.0, y: 362.0 });
    let bar = vec![
        Dot { x: 44.0, y: 342.0 },
        Dot { x: 44.0, y: 414.0 },
        Dot { x: 876.0, y: 414.0 },
        Dot { x: 876.0, y: 342.0 },
    ];
    let fitted = &fit.fitted(&[bar])[0];
    let heights = fitted.iter().map(|dot| dot.y);
    let thick = heights.clone().fold(f64::MIN, f64::max) - heights.fold(f64::MAX, f64::min);
    assert!((thick - 72.0).abs() < 1e-9, "{thick}");
    let (left, right) = span(fitted);
    assert!(((left + right) / 2.0 - f64::from(ADVANCE) / 2.0).abs() < 1e-9);
    assert!((right - left - (832.0 + 21.0) * SCALE).abs() < 1e-9);
}

#[test]
fn every_stand_alone_jamo_is_smaller_with_strokes_as_thick_as_before() {
    for face in &FACES {
        if face.italic {
            continue;
        }
        let bytes = source_of(face);
        let made = made(&bytes, face.style, face.italic).expect("made");
        let (before, after) = (
            Source::new(&bytes).expect("source"),
            Source::new(&made).expect("made font"),
        );
        for character in JAMO {
            let jamo = char::from_u32(character).expect("a jamo");
            let glyph = before.glyph_of(character).expect("in the source");
            assert_eq!(after.glyph_of(character).expect("in the made font"), glyph);
            let (was, is) = (
                before.contours(glyph).expect("source outline"),
                after.contours(glyph).expect("made outline"),
            );
            let (was_low, was_high) = before.size(character).expect("source size");
            let (low, high) = after.size(character).expect("made size");
            let shrank = |was: f64, is: f64| is / was > SCALE - 0.01 && is / was < SCALE + 0.06;
            assert!(
                shrank(was_high.x - was_low.x, high.x - low.x)
                    || shrank(was_high.y - was_low.y, high.y - low.y),
                "{} {jamo} did not shrink",
                face.style
            );
            let kept = thickness_from_ink_and_edge(&is) / thickness_from_ink_and_edge(&was);
            assert!(
                (0.95..1.05).contains(&kept),
                "{} {jamo} strokes are {kept:.3} of what they were",
                face.style
            );
            let advance = after.font.hmtx().expect("hmtx").advance(glyph);
            assert_eq!(advance, Some(ADVANCE), "{} {jamo}", face.style);
        }
    }
}

#[test]
fn nothing_but_the_stand_alone_jamo_and_the_name_changes() {
    for face in FACES.iter().filter(|face| !face.italic) {
        let bytes = source_of(face);
        let made = made(&bytes, face.style, false).expect("made");
        let (before, after) = (
            Source::new(&bytes).expect("source"),
            Source::new(&made).expect("made font"),
        );
        let jamo: Vec<usize> = JAMO
            .map(|character| before.glyph_of(character).expect("a jamo").to_u32() as usize)
            .collect();
        assert_eq!(before.offsets.len(), after.offsets.len());
        for at in 0..before.offsets.len() - 1 {
            if jamo.contains(&at) {
                continue;
            }
            let was = &before.glyf[before.offsets[at]..before.offsets[at + 1]];
            let is = &after.glyf[after.offsets[at]..after.offsets[at + 1]];
            assert_eq!(was, &is[..was.len()], "glyph {at} of {}", face.style);
            let glyph = GlyphId::new(u32::try_from(at).expect("a glyph id"));
            assert_eq!(
                before.font.hmtx().expect("hmtx").advance(glyph),
                after.font.hmtx().expect("hmtx").advance(glyph),
            );
        }
        for record in before.font.table_directory().table_records() {
            let tag = record.tag();
            if [b"glyf", b"loca", b"hmtx", b"name", b"head"].contains(&&tag.to_be_bytes()) {
                continue;
            }
            assert_eq!(
                before
                    .font
                    .table_data(tag)
                    .map(|data| data.as_bytes().to_vec()),
                after
                    .font
                    .table_data(tag)
                    .map(|data| data.as_bytes().to_vec()),
                "{tag} of {}",
                face.style
            );
        }
        let name = after.font.name().expect("name");
        let said = |id: u16| {
            name.name_record()
                .iter()
                .find(|record| record.name_id().to_u16() == id)
                .and_then(|record| record.string(name.string_data()).ok())
                .map(|text| text.chars().collect::<String>())
        };
        assert_eq!(said(FAMILY_NAME).as_deref(), Some(FAMILY));
        assert_eq!(said(SUBFAMILY_NAME).as_deref(), Some(face.style));
        assert_eq!(said(0), {
            let name = before.font.name().expect("name");
            name.name_record()
                .iter()
                .find(|record| record.platform_id() == WINDOWS && record.name_id().to_u16() == 0)
                .and_then(|record| record.string(name.string_data()).ok())
                .map(|text| text.chars().collect::<String>())
        });
    }
}

#[test]
fn italic_faces_carry_italic_metadata_and_slant_their_glyphs_forward() {
    for face in FACES.iter().filter(|face| face.italic) {
        let bytes = source_of(face);
        let made = made(&bytes, face.style, true).expect("made");
        let (before, after) = (
            Source::new(&bytes).expect("source"),
            Source::new(&made).expect("made font"),
        );
        assert!(
            after
                .font
                .head()
                .expect("head")
                .mac_style()
                .contains(MacStyle::ITALIC)
        );
        let selection = after.font.os2().expect("os2").fs_selection();
        assert!(selection.contains(SelectionFlags::ITALIC));
        assert!(!selection.contains(SelectionFlags::REGULAR));
        assert_eq!(
            after.font.post().expect("post").italic_angle(),
            Fixed::from_f64(-SLANT_DEGREES)
        );
        let name = after.font.name().expect("name");
        let said = |id: u16| {
            name.name_record()
                .iter()
                .find(|record| record.name_id().to_u16() == id)
                .and_then(|record| record.string(name.string_data()).ok())
                .map(|text| text.chars().collect::<String>())
        };
        assert_eq!(said(FAMILY_NAME).as_deref(), Some(FAMILY));
        assert_eq!(said(SUBFAMILY_NAME).as_deref(), Some(face.style));
        let (_, was_h) = before.size(u32::from('H')).expect("H before");
        let (_, now_h) = after.size(u32::from('H')).expect("H after");
        assert!(
            now_h.x > was_h.x + 100.0,
            "{} H did not lean forward",
            face.style
        );
        let glyph_ga = before.glyph_of(u32::from('가')).expect("가");
        assert_eq!(
            before.font.hmtx().expect("hmtx").advance(glyph_ga),
            after.font.hmtx().expect("hmtx").advance(glyph_ga),
        );
    }
}

#[test]
fn the_fonts_in_the_repository_are_what_the_sources_make() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert_eq!(check(&root).expect("checked"), Vec::<String>::new());
}

#[test]
fn the_windows_ask_for_the_family_the_made_fonts_carry() {
    let parts = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/src/window/parts.rs"),
    )
    .expect("the windows' parts");
    assert!(parts.contains(&format!("const FONT: &str = \"{FAMILY}\";")));
}
