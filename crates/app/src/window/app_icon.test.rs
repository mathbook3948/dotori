use super::*;

#[test]
fn the_tray_shows_the_acorn_alone_in_the_middle() {
    let side = 32;
    let pixels = tray(side);

    assert_eq!(pixels.dimensions(), (side, side));
    assert_eq!(pixels.get_pixel(0, 0).0[3], 0, "a corner stays clear");
    assert!(
        pixels.pixels().filter(|pixel| pixel.0[3] > 200).count() > (side * side / 5) as usize,
        "the acorn covers the middle"
    );
}

#[test]
fn the_menu_bar_template_is_the_acorn_in_black_alone() {
    let side = 44;
    let pixels = template(side);

    assert_eq!(pixels.dimensions(), (side, side));
    assert!(
        pixels
            .pixels()
            .all(|pixel| pixel.0[3] == 0 || pixel.0[..3] == [0, 0, 0]),
        "only the shape carries, in black"
    );
    let drawn = |image: &RgbaImage| image.pixels().filter(|pixel| pixel.0[3] > 200).count();
    assert!(
        drawn(&pixels) > (side * side / 8) as usize,
        "the acorn covers the middle"
    );
    assert!(
        drawn(&pixels) < drawn(&tray(side)),
        "the menu bar template leaves room around the acorn"
    );
}

#[test]
fn the_menu_bar_template_sits_inset_inside_the_bar_height() {
    let side = 44;
    let pixels = template(side);
    let mut top = side;
    let mut bottom = 0;
    for (_, y, pixel) in pixels.enumerate_pixels() {
        if pixel.0[3] > 128 {
            top = top.min(y);
            bottom = bottom.max(y);
        }
    }
    assert!(top < bottom, "the acorn is drawn");
    let height = bottom - top + 1;
    let top_margin = top;
    let bottom_margin = side - 1 - bottom;
    assert!(
        top_margin >= 5 && bottom_margin >= 5,
        "the acorn leaves clear top and bottom margins inside the 22pt bar: top={top_margin}, bottom={bottom_margin}"
    );
    assert!(
        (24..=32).contains(&height),
        "the acorn sits near 16pt (32px at 2x) inside the 44px canvas: height={height}"
    );
    assert!(
        top_margin.abs_diff(bottom_margin) <= 2,
        "the acorn stays centered vertically: top={top_margin}, bottom={bottom_margin}"
    );
}

#[test]
fn the_acorn_logo_cuts_out_its_eyes_through_the_nut() {
    let side = 128;
    let pixels = tray(side);
    let mut holes = 0;
    for y in (side / 2)..(side * 4 / 5) {
        let mut inside_nut = false;
        let mut crossed_hole = false;
        for x in 0..side {
            let opaque = pixels.get_pixel(x, y).0[3] > 200;
            if opaque {
                if crossed_hole {
                    holes += 1;
                    crossed_hole = false;
                }
                inside_nut = true;
            } else if inside_nut {
                crossed_hole = true;
            }
        }
    }
    assert!(holes >= 20, "the nut shows two cutout eye holes: {holes}");
}

#[test]
fn the_raised_tile_sits_inside_the_grid_margin() {
    let side = 256;
    let icon = image(
        in_logo_colors(|colors| art::tiled(side, art::RAISED, colors)),
        side,
    );
    let inset = (100. * side as f32 / 1024.) as u32;
    let tile = [0xF7, 0xF3, 0xEE, 255];

    assert_eq!(icon.dimensions(), (side, side));
    assert_eq!(
        icon.get_pixel(0, 0).0[3],
        0,
        "the corner of the canvas stays clear"
    );
    assert!(
        icon.get_pixel(inset / 2, side / 2).0[3] < 40,
        "the margin beside the tile stays nearly clear"
    );
    assert_eq!(
        icon.get_pixel(inset + 3, side / 2).0,
        tile,
        "the tile fills to its edge"
    );
    assert_ne!(
        icon.get_pixel(inset + 6, inset + 6).0,
        tile,
        "the tile's corner is rounded away"
    );
    assert!(
        icon.pixels()
            .filter(|pixel| pixel.0 != tile && pixel.0[3] == 255)
            .count()
            > (side * side / 20) as usize,
        "the acorn is drawn on the tile"
    );
}

#[test]
fn the_icon_file_is_a_png_of_the_side_asked_for() {
    let path = dotori_testing::folder("icon").join("icon.png");

    write_png(64, &path).expect("written");

    let icon = image::open(&path).expect("a picture").into_rgba8();
    let _ = std::fs::remove_file(&path);
    assert_eq!(icon.dimensions(), (64, 64));
    assert!(
        icon.pixels().any(|pixel| pixel.0[3] == 255),
        "something is drawn"
    );
}

#[test]
fn the_flat_tile_fills_the_canvas_at_every_size() {
    for side in (16..=96).chain([128, 256]) {
        let icon = flat(side);
        let (middle, last) = (side / 2, side - 1);

        for (x, y) in [(0, middle), (last, middle), (middle, 0), (middle, last)] {
            assert_eq!(
                icon.get_pixel(x, y).0[3],
                255,
                "the tile is solid to the edge at {x}, {y} of {side}"
            );
        }
        assert!(
            icon.get_pixel(0, 0).0[3] < 128,
            "the corner is rounded away at {side}"
        );
    }
}

#[test]
fn a_faint_darker_rim_edges_the_flat_tile() {
    let side = 256;
    let icon = flat(side);
    let tile = [0xF7, 0xF3, 0xEE, 255];

    let rim = icon.get_pixel(2, side / 2).0;
    assert!(
        rim[3] == 255 && rim[0] < tile[0] - 20,
        "the rim is darker than the tile"
    );
    assert_eq!(
        icon.get_pixel(12, side / 2).0,
        tile,
        "the tile's color fills inside the rim"
    );
}

fn flat(side: u32) -> RgbaImage {
    image(
        in_logo_colors(|colors| art::tiled(side, art::FLAT, colors)),
        side,
    )
}

#[test]
fn the_program_icon_takes_the_logo_colors() {
    let build = include_str!("../../build.rs");

    for color in [LOGO.0.cap, LOGO.0.nut, LOGO.0.tile] {
        assert!(
            build.contains(&format!("\"{}\"", css(color))),
            "the build script draws with {}",
            css(color)
        );
    }
}

#[test]
fn the_page_carries_the_icons_drawn_here() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("icons");
    for side in [180, 192, 512] {
        let file = format!("page-{side}.png");
        let kept = image::open(folder.join(&file)).expect("kept").into_rgba8();
        let drawn = on(art::UNCUT, side);
        assert_eq!(kept.dimensions(), (side, side), "{file}");
        assert!(drawn.pixels().all(|pixel| pixel.0[3] == 255), "{file}");
        let same = kept
            .as_raw()
            .iter()
            .zip(drawn.as_raw())
            .all(|(kept, drawn)| kept.abs_diff(*drawn) <= 2);
        assert!(
            same,
            "{file} is out of date: run `dotori page-icon {side} crates/app/icons/{file}`"
        );
    }
}
