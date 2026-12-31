use super::*;

#[test]
fn a_picture_is_told_by_its_name() {
    for (name, picture) in [
        ("/a/shot.PNG", true),
        ("/a/photo.jpeg", true),
        ("/a/photo.jpg", true),
        ("/a/move.gif", true),
        ("/a/s.webp", true),
        ("/a/report.pdf", false),
        ("/a/README", false),
        ("/a/drawing.svg", false),
    ] {
        assert_eq!(is_picture(Path::new(name)), picture, "{name}");
    }
}

#[test]
fn a_small_thumbnail_is_the_middle_square_and_a_large_one_keeps_the_shape() {
    let dir = dotori_testing::folder("thumb");
    let wide = dir.join("wide.png");
    let mut picture = image::RgbaImage::from_pixel(300, 100, image::Rgba([0, 0, 255, 255]));
    for y in 0..100 {
        for x in 100..200 {
            picture.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
        }
    }
    picture.save(&wide).expect("saved");
    let thumb = thumbnail(&wide, Size::Small).expect("a thumbnail");
    let size = thumb.size(0);
    assert_eq!((size.width.0, size.height.0), (168, 168));
    let bgra = thumb.as_bytes(0).expect("pixels");
    assert_eq!(&bgra[..4], [0, 0, 255, 255], "red, written blue first");

    let thumb = thumbnail(&wide, Size::Large).expect("a thumbnail");
    let size = thumb.size(0);
    assert_eq!((size.width.0, size.height.0), (720, 400), "its sides cut");

    let fake = dir.join("fake.png");
    std::fs::write(&fake, b"not a picture").expect("written");
    assert!(thumbnail(&fake, Size::Small).is_none());
}

#[test]
fn a_large_picture_keeps_its_shape_within_the_widest_and_narrowest() {
    assert_eq!(sides(1., Size::Large), (200., 200.));
    assert_eq!(sides(0.5, Size::Large), (100., 200.), "a phone screen");
    assert_eq!(sides(10., Size::Large), (360., 200.));
    assert_eq!(sides(0.1, Size::Large), (56., 200.));
}

#[test]
fn pictures_sent_together_are_even_squares_and_one_alone_keeps_its_shape() {
    let among = |files: &[&str]| {
        let files: Vec<String> = files.iter().map(|&file| file.to_owned()).collect();
        Size::among(&files)
    };
    assert_eq!(among(&["/a/one.png", "/a/plan.pdf"]), Size::Large);
    assert_eq!(among(&["/a/one.png", "/a/two.jpg"]), Size::Tile);
    for ratio in [0.1, 1., 10.] {
        assert_eq!(sides(ratio, Size::Tile), (200., 200.));
    }
}

#[test]
fn a_pasted_picture_keeps_its_format_in_its_name() {
    assert_eq!(extension(ImageFormat::Png), "png");
    assert_eq!(extension(ImageFormat::Jpeg), "jpg");
    assert_eq!(extension(ImageFormat::Tiff), "tiff");
}

fn held_sideways(path: &Path, width: u32, height: u32) {
    use image::ImageEncoder;
    let exif = [
        b"II*\0".as_slice(),
        &8u32.to_le_bytes(),
        &1u16.to_le_bytes(),
        &0x0112u16.to_le_bytes(),
        &3u16.to_le_bytes(),
        &1u32.to_le_bytes(),
        &6u32.to_le_bytes(),
        &0u32.to_le_bytes(),
    ]
    .concat();
    let pixels = image::RgbImage::from_pixel(width, height, image::Rgb([40, 120, 200]));
    let mut encoder =
        image::codecs::jpeg::JpegEncoder::new(std::fs::File::create(path).expect("created"));
    encoder.set_exif_metadata(exif).expect("exif");
    encoder
        .write_image(&pixels, width, height, image::ExtendedColorType::Rgb8)
        .expect("written");
}

#[test]
fn a_picture_its_camera_held_sideways_is_shown_upright() {
    let dir = dotori_testing::folder("held");
    let photo = dir.join("photo.jpg");
    held_sideways(&photo, 300, 100);

    let whole = whole(&photo).expect("the picture");

    let size = whole.size(0);
    assert_eq!((size.width.0, size.height.0), (100, 300));
    assert!(thumbnail(&photo, Size::Small).is_some());
}

#[test]
fn a_picture_looked_at_large_is_scaled_down_to_the_most_a_side_may_be() {
    let dir = dotori_testing::folder("whole");
    let wide = dir.join("wide.png");
    image::GrayImage::new(WHOLE_MOST * 2, 100)
        .save(&wide)
        .expect("saved");
    let small = dir.join("small.png");
    image::GrayImage::new(120, 80).save(&small).expect("saved");

    let size = whole(&wide).expect("the wide one").size(0);
    assert_eq!((size.width.0, size.height.0), (WHOLE_MOST as i32, 50));
    let size = whole(&small).expect("the small one").size(0);
    assert_eq!((size.width.0, size.height.0), (120, 80));
}

#[test]
fn a_picture_that_would_take_more_memory_than_allowed_is_not_decoded() {
    let dir = dotori_testing::folder("huge");
    let huge = dir.join("huge.png");
    image::GrayImage::new(24_000, 24_000)
        .save(&huge)
        .expect("saved");
    assert!(std::fs::metadata(&huge).expect("there").len() < MOST_ON_DISK);

    assert!(whole(&huge).is_none());
    assert!(thumbnail(&huge, Size::Small).is_none());
}
