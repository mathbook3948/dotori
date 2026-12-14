use super::*;

#[test]
fn the_acorn_fills_the_middle_and_leaves_the_corners_clear() {
    let side = 32;
    let pixels = acorn(side);

    assert_eq!(pixels.dimensions(), (side, side));
    assert_eq!(pixels.get_pixel(0, 0).0[3], 0, "a corner stays clear");
    assert!(
        pixels.pixels().filter(|pixel| pixel.0[3] > 200).count() > (side * side / 5) as usize,
        "the acorn covers the middle"
    );
}

#[test]
fn the_dock_shows_the_acorn_on_a_tile_inside_the_grid_margin() {
    let side = 256;
    let icon = dock(side);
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
    let path = std::env::temp_dir().join(format!("dotori-icon-{}.png", std::process::id()));

    write_png(64, &path).expect("written");

    let icon = image::open(&path).expect("a picture").into_rgba8();
    let _ = std::fs::remove_file(&path);
    assert_eq!(icon.dimensions(), (64, 64));
    assert!(
        icon.pixels().any(|pixel| pixel.0[3] == 255),
        "something is drawn"
    );
}
