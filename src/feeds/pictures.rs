//! Reading pictures from outside: with limits, and made small enough to show.

use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;
use std::time::{Duration, SystemTime};

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, RgbImage};

/// For one picture as it comes from outside.
pub const MAX_BYTES: u64 = 20 * 1024 * 1024;
const MAX_SIDE: u32 = 12_000;
const MAX_MEMORY: u64 = 200 * 1024 * 1024;
/// Graphics cards take no more than 8192, and nothing we show is this high.
const MAX_HEIGHT: u32 = 4096;
const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Some months of news.
const KEEP_AT_MOST: usize = 300;

/// Reads a JPG, PNG or WebP, upright, and not wider than `max_width` or higher
/// than `MAX_HEIGHT`. `None` when it is something else, damaged, or absurdly large.
pub fn read(bytes: &[u8], max_width: u32) -> Option<RgbImage> {
    read_within(bytes, max_width, MAX_MEMORY)
}

fn read_within(bytes: &[u8], max_width: u32, max_memory: u64) -> Option<RgbImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(max_memory);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    // `limits` alone doesn't cover the finished picture.
    if decoder.total_bytes() > max_memory {
        return None;
    }
    let turned = decoder.orientation().ok()?;
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(turned);
    if picture.width() > max_width || picture.height() > MAX_HEIGHT {
        picture = picture.thumbnail(max_width, MAX_HEIGHT);
    }
    Some(over_black(&picture))
}

fn over_black(picture: &DynamicImage) -> RgbImage {
    if !picture.color().has_alpha() {
        return picture.to_rgb8();
    }
    let rgba = picture.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let mix = |c: u8| (u16::from(c) * u16::from(a) / 255) as u8;
        image::Rgb([mix(r), mix(g), mix(b)])
    })
}

pub fn to_jpeg(picture: &RgbImage) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 88)
        .encode_image(picture)
        .ok()?;
    out.flush().ok()?;
    Some(out)
}

/// Removes kept pictures that were saved long ago, and the oldest when there
/// are many.
pub fn remove_old(dir: &Path, now: SystemTime) {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut kept: Vec<_> = entries
        .filter_map(|e| Some((e.metadata().and_then(|m| m.modified()).ok()?, e.path())))
        .collect();
    kept.sort_unstable_by(|a, b| b.cmp(a));
    for (at, (saved, path)) in kept.iter().enumerate() {
        let is_old = now.duration_since(*saved).is_ok_and(|age| age > KEEP);
        if is_old || at >= KEEP_AT_MOST {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(picture: DynamicImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn wide_pictures_shrink_and_small_ones_stay() {
        let wide = png(DynamicImage::new_rgb8(400, 100));
        assert_eq!(read(&wide, 200).unwrap().dimensions(), (200, 50));
        assert_eq!(read(&wide, 1000).unwrap().dimensions(), (400, 100));
    }

    #[test]
    fn high_pictures_shrink_too() {
        let tower = png(DynamicImage::new_luma8(100, MAX_HEIGHT * 2));
        let read = read(&tower, 2560).unwrap();
        assert_eq!(read.dimensions(), (50, MAX_HEIGHT));
    }

    #[test]
    fn a_small_file_that_needs_much_memory_is_refused() {
        let picture = png(DynamicImage::new_rgb8(400, 400));
        let needs = 400 * 400 * 3;
        assert!(picture.len() < needs as usize / 4);
        assert!(read_within(&picture, 100, needs - 1).is_none());
        assert!(read_within(&picture, 100, needs).is_some());
    }

    #[test]
    fn see_through_parts_become_black() {
        let clear = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 255, 255, 0]));
        let picture = read(&png(clear.into()), 10).unwrap();
        assert_eq!(picture.get_pixel(0, 0).0, [0, 0, 0]);
    }

    #[test]
    fn rubbish_and_giants_are_refused() {
        let mut cut = png(DynamicImage::new_rgb8(50, 50));
        cut.truncate(40);
        let giant = png(DynamicImage::new_luma8(MAX_SIDE + 1, 1));
        for bytes in [&b""[..], b"<svg/>", b"GIF89a", &cut, &giant] {
            assert!(read(bytes, 100).is_none());
        }
    }

    #[test]
    fn saved_copy_can_be_read_again() {
        let jpeg = to_jpeg(&RgbImage::new(30, 20)).unwrap();
        assert_eq!(read(&jpeg, 100).unwrap().dimensions(), (30, 20));
    }

    #[test]
    fn only_old_pictures_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jpg");
        fs::write(&path, "x").unwrap();
        let now = SystemTime::now();
        remove_old(dir.path(), now);
        assert!(path.exists());
        remove_old(dir.path(), now + KEEP + Duration::from_secs(60));
        assert!(!path.exists());
        remove_old(&dir.path().join("missing"), now);

        // The oldest go first when there are too many.
        for n in 0..KEEP_AT_MOST + 2 {
            let file = fs::File::create(dir.path().join(n.to_string())).unwrap();
            let age = Duration::from_secs(n as u64 * 60);
            file.set_modified(now - age).unwrap();
        }
        remove_old(dir.path(), now);
        let left = |n: usize| dir.path().join(n.to_string()).exists();
        assert!(left(0) && left(KEEP_AT_MOST - 1));
        assert!(!left(KEEP_AT_MOST) && !left(KEEP_AT_MOST + 1));
    }
}
