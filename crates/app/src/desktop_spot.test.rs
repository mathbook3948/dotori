use dotori_desktop::Format;
use dotori_desktop::Frame;
use image::ImageEncoder;
use image::codecs::png::PngEncoder;

use super::*;

fn picture(width: u32, height: u32) -> Shot {
    let pixels = RgbImage::from_pixel(width, height, Rgb([90, 160, 210]));
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(&pixels, width, height, image::ExtendedColorType::Rgb8)
        .expect("encodes");
    Shot {
        format: Format::Png,
        width,
        height,
        bytes,
        frame: Frame::default(),
    }
}

fn near(pixel: [u8; 4], color: Rgb<u8>) -> bool {
    pixel[..3]
        .iter()
        .zip(color.0)
        .all(|(got, wanted)| got.abs_diff(wanted) <= 40)
}

#[test]
fn the_part_around_the_point_is_cut_out_with_a_ring_around_it() {
    let part = unmarked(&marked(&picture(1200, 800), 600, 400).expect("marked")).expect("read");
    assert_eq!(part.dimensions(), SHOWN);
    let (middle_x, middle_y) = (SHOWN.0 / 2, SHOWN.1 / 2);
    assert!(!near(part.get_pixel(middle_x, middle_y).0, LIGHT));
    assert!(near(part.get_pixel(middle_x + 16, middle_y).0, LIGHT));
    assert!(near(part.get_pixel(middle_x, middle_y + 18).0, DARK));
}

#[test]
fn a_point_near_the_edge_keeps_the_part_inside_the_picture_and_marks_it_where_it_is() {
    let part = unmarked(&marked(&picture(1200, 800), 3, 790).expect("marked")).expect("read");
    assert_eq!(part.dimensions(), SHOWN);
    assert!(near(part.get_pixel(3 + 16, SHOWN.1 - 10).0, LIGHT));
}

#[test]
fn a_small_picture_is_shown_whole_and_a_point_outside_it_marks_nothing() {
    let part = unmarked(&marked(&picture(100, 60), 50, 30).expect("marked")).expect("read");
    assert_eq!(part.dimensions(), (100, 60));
    assert_eq!(marked(&picture(100, 60), 100, 30), None);
}
