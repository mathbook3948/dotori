//! How the app's icon is drawn, shared with the build script, which bakes the Windows icon into
//! the program. It needs nothing but resvg, so the build script can take it as it is.

use resvg::tiny_skia::Pixmap;
use resvg::tiny_skia::Transform;

/// The logo's colors, as CSS: the acorn's cap, its nut and the tile behind it.
#[derive(Clone, Copy)]
pub(crate) struct Colors<'a> {
    pub(crate) cap: &'a str,
    pub(crate) nut: &'a str,
    pub(crate) tile: &'a str,
}

/// How the tile sits on the canvas, in points of a 1024-point grid.
#[derive(Clone, Copy)]
pub(crate) struct Plate {
    /// How wide the tile is.
    pub(crate) body: f32,
    pub(crate) edge: Edge,
}

/// What sets the tile apart from what is around it.
#[derive(Clone, Copy)]
pub(crate) enum Edge {
    /// A shadow below, as tiles cast in the macOS Dock and on Linux.
    Shadow,
    /// A faint rim inside.
    Rim,
    /// Nothing: the tile keeps its corners, for a phone's home screen, which cuts them itself.
    Uncut,
}

/// macOS's icon grid, which GNOME's is close to: a tile 824 points across that casts a shadow.
pub(crate) const RAISED: Plate = Plate {
    body: 824.,
    edge: Edge::Shadow,
};

/// Windows sizes an icon by its whole canvas, 24 points on the taskbar, and adds no margin of its
/// own, so a tile that leaves one looks smaller than its neighbors. This one fills the canvas and
/// casts no shadow. A faint rim inside its edge keeps the light tile apart from a light taskbar
/// instead.
pub(crate) const FLAT: Plate = Plate {
    body: GRID,
    edge: Edge::Rim,
};

/// What a phone's home screen takes for a page in a browser.
pub(crate) const UNCUT: Plate = Plate {
    body: GRID,
    edge: Edge::Uncut,
};

/// The acorn alone, centered on a clear `side`-pixel square canvas at `share` of its height.
pub(crate) fn acorn(side: u32, share: f32, colors: Colors) -> Pixmap {
    drawn(&acorn_svg(side as f32 * share, colors), side)
}

/// The acorn on the logo's tile, `side` pixels square.
pub(crate) fn tiled(side: u32, plate: Plate, colors: Colors) -> Pixmap {
    let scale = side as f32 / GRID;
    let mut icon = drawn(&tile_svg(side, plate, colors.tile), side);
    let acorn = drawn(&acorn_svg(plate.body * scale * ACORN_SHARE, colors), side);
    icon.draw_pixmap(
        0,
        0,
        acorn.as_ref(),
        &Default::default(),
        Transform::identity(),
        None,
    );
    icon
}

const GRID: f32 = 1024.;
const ACORN_SHARE: f32 = 0.84;
const SHAPE_EXPONENT: f32 = 5.;
const SHAPE_POINTS: usize = 256;
const RIM: f32 = 32.;
const ACORN: &str = include_str!("../acorn.svg");
const ACORN_WIDTH: f32 = 350.;
const ACORN_HEIGHT: f32 = 398.;

fn acorn_svg(height: f32, colors: Colors) -> String {
    ACORN
        .replace(
            "{width}",
            &format!("{}", height * ACORN_WIDTH / ACORN_HEIGHT),
        )
        .replace("{height}", &format!("{height}"))
        .replace("{cap}", colors.cap)
        .replace("{nut}", colors.nut)
}

fn tile_svg(side: u32, plate: Plate, fill: &str) -> String {
    let tile = rounded_square(plate.body);
    let drawing = match plate.edge {
        Edge::Shadow => format!(
            r##"<defs><filter id="s" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="0" dy="10" stdDeviation="12" flood-color="#000000" flood-opacity="0.28"/></filter></defs><path d="{tile}" fill="{fill}" filter="url(#s)"/>"##
        ),
        Edge::Rim => {
            let rim = rounded_square(plate.body - RIM);
            format!(
                r##"<path d="{tile}" fill="{fill}"/><path d="{rim}" fill="none" stroke="#000000" stroke-opacity="0.16" stroke-width="{RIM}"/>"##
            )
        }
        Edge::Uncut => format!(r#"<rect width="{GRID}" height="{GRID}" fill="{fill}"/>"#),
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {GRID} {GRID}" width="{side}" height="{side}">{drawing}</svg>"#
    )
}

fn rounded_square(body: f32) -> String {
    let middle = GRID / 2.;
    let half = body / 2.;
    let bend = 2. / SHAPE_EXPONENT;
    let mut path = String::new();
    for point in 0..SHAPE_POINTS {
        let turn = std::f32::consts::TAU * point as f32 / SHAPE_POINTS as f32;
        let (sin, cos) = turn.sin_cos();
        let x = middle + half * cos.abs().powf(bend).copysign(cos);
        let y = middle + half * sin.abs().powf(bend).copysign(sin);
        let step = if point == 0 { 'M' } else { 'L' };
        path.push_str(&format!("{step}{x:.2} {y:.2} "));
    }
    path.push('Z');
    path
}

fn drawn(svg: &str, side: u32) -> Pixmap {
    let mut pixmap = Pixmap::new(side.max(1), side.max(1)).expect("a canvas of at least a pixel");
    let Ok(tree) = resvg::usvg::Tree::from_str(svg, &Default::default()) else {
        return pixmap;
    };
    let size = tree.size();
    let dx = (side as f32 - size.width()) / 2.;
    let dy = (side as f32 - size.height()) / 2.;
    resvg::render(
        &tree,
        Transform::from_translate(dx, dy),
        &mut pixmap.as_mut(),
    );
    pixmap
}
