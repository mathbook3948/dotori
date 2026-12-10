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
fn a_thumbnail_is_the_middle_square_at_three_pixels_a_point() {
    let dir = std::env::temp_dir().join(format!("dotori-thumb-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let wide = dir.join("wide.png");
    let mut picture = image::RgbaImage::from_pixel(300, 100, image::Rgba([0, 0, 255, 255]));
    for y in 0..100 {
        for x in 100..200 {
            picture.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
        }
    }
    picture.save(&wide).expect("saved");
    let thumb = thumbnail(&wide).expect("a thumbnail");
    let size = thumb.size(0);
    assert_eq!((size.width.0, size.height.0), (168, 168));
    let bgra = thumb.as_bytes(0).expect("pixels");
    assert_eq!(&bgra[..4], [0, 0, 255, 255], "red, written blue first");

    let fake = dir.join("fake.png");
    std::fs::write(&fake, b"not a picture").expect("written");
    assert!(thumbnail(&fake).is_none());
}

#[test]
fn a_pasted_picture_keeps_its_format_in_its_name() {
    assert_eq!(extension(ImageFormat::Png), "png");
    assert_eq!(extension(ImageFormat::Jpeg), "jpg");
    assert_eq!(extension(ImageFormat::Tiff), "tiff");
}
