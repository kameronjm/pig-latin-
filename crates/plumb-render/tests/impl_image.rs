//! Tests for the Image type and PNG output.

use plumb_render::{Image, HIGHLIGHT, LIGHT};

fn decode(bytes: &[u8]) -> (png::OutputInfo, Vec<u8>, png::ColorType, png::BitDepth) {
    let decoder = png::Decoder::new(bytes);
    let mut reader = decoder.read_info().expect("valid PNG header");
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).expect("decodes");
    let (ct, bd) = reader.output_color_type();
    buf.truncate(info.buffer_size());
    (info, buf, ct, bd)
}

#[test]
fn new_fills_with_background() {
    let img = Image::new(4, 3, [10, 20, 30]);
    assert_eq!(img.width, 4);
    assert_eq!(img.height, 3);
    assert_eq!(img.pixels.len(), 4 * 3 * 3);
    for y in 0..3 {
        for x in 0..4 {
            assert_eq!(img.get(x, y), [10, 20, 30]);
        }
    }
}

#[test]
fn put_then_get_round_trips_row_major_top_first() {
    let mut img = Image::new(3, 2, [0, 0, 0]);
    img.put(0, 0, [1, 2, 3]);
    img.put(2, 0, [4, 5, 6]);
    img.put(1, 1, [7, 8, 9]);
    assert_eq!(img.get(0, 0), [1, 2, 3]);
    assert_eq!(img.get(2, 0), [4, 5, 6]);
    assert_eq!(img.get(1, 1), [7, 8, 9]);
    // Row-major, top row first: pixel (2, 0) is bytes 6..9.
    assert_eq!(&img.pixels[6..9], &[4, 5, 6]);
    // Pixel (1, 1) is bytes (1 * 3 + 1) * 3 = 12..15.
    assert_eq!(&img.pixels[12..15], &[7, 8, 9]);
    assert_eq!(img.get(0, 1), [0, 0, 0]);
}

#[test]
fn out_of_range_access_is_safe() {
    let mut img = Image::new(2, 2, [5, 5, 5]);
    img.put(2, 0, [9, 9, 9]);
    img.put(0, 2, [9, 9, 9]);
    img.put(u32::MAX, u32::MAX, [9, 9, 9]);
    assert_eq!(img.pixels, vec![5u8; 2 * 2 * 3]);
    assert_eq!(img.get(2, 0), [0, 0, 0]);
    assert_eq!(img.get(0, 2), [0, 0, 0]);
    assert_eq!(img.get(u32::MAX, 0), [0, 0, 0]);
}

#[test]
fn zero_sized_image() {
    let img = Image::new(0, 7, [1, 1, 1]);
    assert!(img.pixels.is_empty());
    assert_eq!(img.get(0, 0), [0, 0, 0]);
    let img = Image::new(7, 0, [1, 1, 1]);
    assert!(img.pixels.is_empty());
    assert!(img.to_png().is_empty());
}

#[test]
fn huge_size_does_not_panic() {
    // Byte count overflows usize; must not panic.
    let img = Image::new(u32::MAX, u32::MAX, [1, 2, 3]);
    assert_eq!((img.width, img.height), (u32::MAX, u32::MAX));
    assert!(img.pixels.is_empty());
    assert_eq!(img.get(0, 0), [0, 0, 0]);
    assert!(img.to_png().is_empty());
}

#[test]
fn to_png_decodes_to_identical_pixels() {
    let mut img = Image::new(5, 3, [255, 255, 255]);
    let mut expected = Vec::new();
    for y in 0..3u32 {
        for x in 0..5u32 {
            let c = [(x * 50) as u8, (y * 100) as u8, ((x + y) * 17) as u8];
            img.put(x, y, c);
        }
    }
    for y in 0..3u32 {
        for x in 0..5u32 {
            expected.extend_from_slice(&img.get(x, y));
        }
    }
    let bytes = img.to_png();
    assert_eq!(
        &bytes[..8],
        &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
    );
    let (info, buf, ct, bd) = decode(&bytes);
    assert_eq!((info.width, info.height), (5, 3));
    assert_eq!(ct, png::ColorType::Rgb);
    assert_eq!(bd, png::BitDepth::Eight);
    assert_eq!(buf, expected);
    assert_eq!(buf, img.pixels);
}

#[test]
fn to_png_one_by_one() {
    let mut img = Image::new(1, 1, [0, 0, 0]);
    img.put(0, 0, HIGHLIGHT);
    let (info, buf, _, _) = decode(&img.to_png());
    assert_eq!((info.width, info.height), (1, 1));
    assert_eq!(buf, HIGHLIGHT.to_vec());
}

#[test]
fn to_png_tolerates_short_pixel_buffer() {
    // Public fields can be inconsistent; the encoder pads with zeros, no panic.
    let img = Image {
        width: 2,
        height: 2,
        pixels: vec![9, 9, 9],
    };
    let (info, buf, _, _) = decode(&img.to_png());
    assert_eq!((info.width, info.height), (2, 2));
    assert_eq!(&buf[..3], &[9, 9, 9]);
    assert!(buf[3..].iter().all(|&b| b == 0));
}

#[test]
fn to_png_ignores_extra_pixel_bytes() {
    let img = Image {
        width: 1,
        height: 1,
        pixels: vec![1, 2, 3, 4, 5, 6],
    };
    let (_, buf, _, _) = decode(&img.to_png());
    assert_eq!(buf, vec![1, 2, 3]);
}

#[test]
fn light_constant_is_contract_value() {
    assert_eq!(LIGHT, [0.4, -0.5, 0.75]);
    assert_eq!(HIGHLIGHT, [230, 40, 40]);
}
