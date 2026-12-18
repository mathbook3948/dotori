use super::*;

fn within_bounds((width, height): (u32, u32)) {
    assert!(
        width.max(height) <= LONG_EDGE,
        "{width}x{height} is too long"
    );
    assert!(
        tokens(width, height) <= MOST_TOKENS,
        "{width}x{height} costs {} tokens",
        tokens(width, height)
    );
}

#[test]
fn a_big_window_is_scaled_down_within_the_token_bound_keeping_its_shape() {
    let (width, height) = fit(3840, 2160);
    within_bounds((width, height));
    assert!(
        tokens(width, height) > MOST_TOKENS * 9 / 10,
        "not shrunk more than it must"
    );
    let shape = f64::from(width) / f64::from(height);
    assert!((shape - 3840.0 / 2160.0).abs() < 0.01, "{width}x{height}");
}

#[test]
fn a_tall_window_keeps_its_long_side_within_the_bound() {
    let (width, height) = fit(800, 6000);
    within_bounds((width, height));
    assert_eq!(height, LONG_EDGE);
    assert_eq!(width, 194);
}

#[test]
fn a_square_window_is_held_by_the_tokens_before_the_long_side() {
    let (width, height) = fit(2000, 2000);
    within_bounds((width, height));
    assert!(width < LONG_EDGE);
    assert_eq!(tokens(width, height), MOST_TOKENS);
}

#[test]
fn a_small_window_keeps_its_size() {
    assert_eq!(fit(40, 20), (40, 20));
    assert_eq!(fit(1, 1), (1, 1));
    assert_eq!(fit(1120, 1120), (1120, 1120));
}

#[test]
fn a_window_that_is_long_and_thin_still_has_a_pixel_across() {
    let (width, height) = fit(20_000, 3);
    within_bounds((width, height));
    assert_eq!((width, height), (LONG_EDGE, 1));
}

fn noise(width: u32, height: u32) -> Pixels {
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    let rgba = (0..width as usize * height as usize * 4)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect();
    Pixels {
        width,
        height,
        rgba,
        frame: dotori_native::desktop::Frame::default(),
    }
}

fn flat(width: u32, height: u32) -> Pixels {
    Pixels {
        width,
        height,
        rgba: [250, 250, 250, 255].repeat(width as usize * height as usize),
        frame: dotori_native::desktop::Frame::default(),
    }
}

#[test]
fn a_picture_is_scaled_and_encoded_as_the_smaller_of_png_and_jpeg() {
    let shot = shot(flat(2560, 1440)).expect("encoded");
    assert_eq!((shot.width, shot.height), fit(2560, 1440));
    assert_eq!(shot.format, Format::Png, "a flat window packs best as PNG");
    let decoded = image::load_from_memory(&shot.bytes).expect("decodes");
    assert_eq!(
        (decoded.width(), decoded.height()),
        (shot.width, shot.height)
    );

    let shot = shot_of_noise();
    assert_eq!(shot.format, Format::Jpeg, "noise packs best as JPEG");
}

fn shot_of_noise() -> Shot {
    shot(noise(1456, 1100)).expect("encoded")
}

#[test]
fn the_worst_picture_fits_in_one_message_of_the_helper() {
    let shot = shot_of_noise();
    assert!(shot.bytes.len() <= MOST_BYTES, "{} bytes", shot.bytes.len());
    let answer = crate::Answer::Captured {
        window: crate::Window {
            id: String::from("1"),
            app: String::from("Paint"),
            program: String::from("/usr/bin/paint"),
            pid: 1,
            title: "t".repeat(2000),
            focused: true,
        },
        picture: shot,
    };
    let mut wire = Vec::new();
    crate::write_message(&mut wire, &answer).expect("written");
    assert!(
        wire.len() as u64 <= crate::MAX_MESSAGE,
        "{} bytes",
        wire.len()
    );
    let read: crate::Answer =
        crate::read_message(&mut std::io::Cursor::new(wire)).expect("read back");
    assert_eq!(read, answer);
}

#[test]
fn pixels_that_do_not_fill_the_size_are_refused() {
    let mut pixels = flat(10, 10);
    pixels.rgba.truncate(12);
    assert!(matches!(shot(pixels), Err(Failure::Other(_))));
}

fn around_of(pixels: &RgbImage) -> Shot {
    Shot {
        format: Format::Png,
        width: pixels.width(),
        height: pixels.height(),
        bytes: png(pixels).expect("encodes"),
        frame: Frame::default(),
    }
}

fn fresh(pixels: &RgbImage) -> Pixels {
    Pixels {
        width: pixels.width(),
        height: pixels.height(),
        rgba: DynamicImage::ImageRgb8(pixels.clone())
            .into_rgba8()
            .into_raw(),
        frame: dotori_native::desktop::Frame::default(),
    }
}

fn spot_in(picture: &Shot, x: u32, y: u32) -> Spot {
    Spot {
        frame: picture.frame,
        width: picture.width,
        height: picture.height,
        x,
        y,
    }
}

#[test]
fn the_part_around_a_point_stays_inside_the_picture() {
    let pixels = RgbImage::from_pixel(1000, 600, image::Rgb([90, 160, 210]));
    let picture = around_of(&pixels);
    let middle = around(&picture, 500, 300).expect("around");
    assert_eq!((middle.left, middle.top), (320, 190));
    let corner = around(&picture, 995, 2).expect("around");
    assert_eq!((corner.left, corner.top), (1000 - AROUND.0, 0));
    assert_eq!(around(&picture, 1000, 2), None);
}

#[test]
fn a_caret_blinking_is_no_change_but_a_scrolled_list_is() {
    let mut pixels = RgbImage::from_pixel(800, 500, image::Rgb([250, 250, 250]));
    for row in (0..500).step_by(40) {
        for y in row..row + 20 {
            for x in 100..700 {
                pixels.put_pixel(x, y, image::Rgb([30, 30, 30]));
            }
        }
    }
    let picture = around_of(&pixels);
    let spot = spot_in(&picture, 400, 250);
    let seen = around(&picture, 400, 250).expect("around");
    assert!(!redrawn(fresh(&pixels), &spot, &seen).expect("compared"));

    let mut caret = pixels.clone();
    for y in 240..258 {
        caret.put_pixel(402, y, image::Rgb([0, 0, 0]));
    }
    assert!(!redrawn(fresh(&caret), &spot, &seen).expect("compared"));

    let mut scrolled = RgbImage::from_pixel(800, 500, image::Rgb([250, 250, 250]));
    image::imageops::overlay(&mut scrolled, &pixels, 0, 20);
    assert!(redrawn(fresh(&scrolled), &spot, &seen).expect("compared"));
}

#[test]
fn a_fresh_picture_taken_larger_is_scaled_to_the_picture_aimed_in() {
    let pixels = RgbImage::from_pixel(600, 400, image::Rgb([90, 160, 210]));
    let picture = around_of(&pixels);
    let spot = spot_in(&picture, 300, 200);
    let seen = around(&picture, 300, 200).expect("around");
    let larger = RgbImage::from_pixel(1200, 800, image::Rgb([90, 160, 210]));
    assert!(!redrawn(fresh(&larger), &spot, &seen).expect("compared"));
}
