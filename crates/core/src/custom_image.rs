//! Covers and icons made from arbitrary images instead of GameTDB box art.

use crate::errors::{Error, Result};
use crate::image_processing::ImageProcessor;
use image::imageops::{overlay, FilterType};
use image::{DynamicImage, Rgba, RgbaImage};

/// Part of the 128×96 cover that Pico Launcher shows
const COVER_WIDTH: u32 = 106;
const COVER_HEIGHT: u32 = 96;
const ICON_SIZE: u32 = 32;
/// 16 palette entries, of which the first is transparent
const ICON_COLORS: usize = 15;

/// How an image is adapted to the cover's aspect ratio
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FitMode {
    /// Show the whole image, with black bars where needed
    #[default]
    Fit,
    /// Fill the cover and cut off what sticks out
    Crop,
    /// Fill the cover and ignore the aspect ratio
    Stretch,
}

/// Convert any image to an 8bpp Pico Launcher cover
pub fn create_cover(image_data: &[u8], mode: FitMode) -> Result<Vec<u8>> {
    let img = load(image_data)?;
    let filter = FilterType::Lanczos3;
    let scaled = match mode {
        FitMode::Fit => img.resize(COVER_WIDTH, COVER_HEIGHT, filter),
        FitMode::Crop => img.resize_to_fill(COVER_WIDTH, COVER_HEIGHT, filter),
        FitMode::Stretch => img.resize_exact(COVER_WIDTH, COVER_HEIGHT, filter),
    }
    .to_rgba8();

    let mut canvas = RgbaImage::from_pixel(COVER_WIDTH, COVER_HEIGHT, Rgba([0, 0, 0, 255]));
    let x = (COVER_WIDTH - scaled.width()) / 2;
    let y = (COVER_HEIGHT - scaled.height()) / 2;
    overlay(&mut canvas, &scaled, x.into(), y.into());

    ImageProcessor::convert_to_8bpp_bmp(
        &DynamicImage::ImageRgba8(canvas),
        COVER_WIDTH,
        COVER_HEIGHT,
        128,
        96,
    )
}

/// Convert any image to a 32×32 4bpp Pico Launcher icon.
/// The launcher treats palette entry 0 as transparent.
pub fn create_icon(image_data: &[u8]) -> Result<Vec<u8>> {
    let icon = load(image_data)?
        .resize_to_fill(ICON_SIZE, ICON_SIZE, FilterType::Lanczos3)
        .to_rgba8();

    let opaque: Vec<[u8; 3]> = icon
        .pixels()
        .filter(|p| p[3] >= 128)
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    let palette = median_cut(opaque, ICON_COLORS);

    let indices: Vec<u8> = icon
        .pixels()
        .map(|p| {
            if p[3] < 128 {
                0
            } else {
                nearest(&palette, [p[0], p[1], p[2]]) as u8 + 1
            }
        })
        .collect();

    Ok(write_icon_bmp(&palette, &indices))
}

fn load(image_data: &[u8]) -> Result<DynamicImage> {
    image::load_from_memory(image_data)
        .map_err(|e| Error::Image(format!("Failed to load image: {}", e)))
}

/// Split the colors into at most `max_colors` groups and return their averages
fn median_cut(colors: Vec<[u8; 3]>, max_colors: usize) -> Vec<[u8; 3]> {
    if colors.is_empty() {
        return Vec::new();
    }

    let mut groups = vec![colors];
    while groups.len() < max_colors {
        // Split the group with the widest range in any channel
        let Some((index, channel, range)) = groups
            .iter()
            .enumerate()
            .flat_map(|(i, group)| (0..3).map(move |c| (i, c, channel_range(group, c))))
            .max_by_key(|&(_, _, range)| range)
        else {
            break;
        };
        if range == 0 {
            break;
        }

        let mut group = groups.swap_remove(index);
        group.sort_unstable_by_key(|color| color[channel]);
        // Keep equal values together so that both halves are non-empty and distinct
        let median = group[group.len() / 2][channel];
        let mut split = group.partition_point(|color| color[channel] < median);
        if split == 0 {
            split = group.partition_point(|color| color[channel] <= median);
        }
        let upper = group.split_off(split);
        groups.push(group);
        groups.push(upper);
    }

    groups.iter().map(|group| average(group)).collect()
}

fn channel_range(colors: &[[u8; 3]], channel: usize) -> u8 {
    let values = colors.iter().map(|color| color[channel]);
    values.clone().max().unwrap_or(0) - values.min().unwrap_or(0)
}

fn average(colors: &[[u8; 3]]) -> [u8; 3] {
    let count = colors.len() as u32;
    [0, 1, 2].map(|c| {
        let sum: u32 = colors.iter().map(|color| u32::from(color[c])).sum();
        ((sum + count / 2) / count) as u8
    })
}

fn nearest(palette: &[[u8; 3]], color: [u8; 3]) -> usize {
    let distance = |entry: &[u8; 3]| -> u32 {
        (0..3)
            .map(|c| u32::from(entry[c].abs_diff(color[c])).pow(2))
            .sum()
    };
    (0..palette.len())
        .min_by_key(|&i| distance(&palette[i]))
        .unwrap_or(0)
}

fn write_icon_bmp(palette: &[[u8; 3]], indices: &[u8]) -> Vec<u8> {
    const HEADER_SIZE: u32 = 14 + 40 + 16 * 4;
    const PIXEL_SIZE: u32 = ICON_SIZE * ICON_SIZE / 2;

    let mut bmp = Vec::with_capacity((HEADER_SIZE + PIXEL_SIZE) as usize);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&(HEADER_SIZE + PIXEL_SIZE).to_le_bytes());
    bmp.extend_from_slice(&0_u32.to_le_bytes());
    bmp.extend_from_slice(&HEADER_SIZE.to_le_bytes());

    bmp.extend_from_slice(&40_u32.to_le_bytes());
    bmp.extend_from_slice(&ICON_SIZE.to_le_bytes());
    bmp.extend_from_slice(&ICON_SIZE.to_le_bytes());
    bmp.extend_from_slice(&1_u16.to_le_bytes()); // planes
    bmp.extend_from_slice(&4_u16.to_le_bytes()); // bits per pixel
    bmp.extend_from_slice(&0_u32.to_le_bytes()); // uncompressed
    bmp.extend_from_slice(&PIXEL_SIZE.to_le_bytes());
    bmp.extend_from_slice(&[0; 8]); // resolution
    bmp.extend_from_slice(&16_u32.to_le_bytes()); // colors used
    bmp.extend_from_slice(&0_u32.to_le_bytes());

    // Entry 0 is the transparent color, magenta by convention
    bmp.extend_from_slice(&[255, 0, 255, 0]);
    for i in 0..ICON_COLORS {
        let [r, g, b] = palette.get(i).copied().unwrap_or_default();
        bmp.extend_from_slice(&[b, g, r, 0]);
    }

    // Rows are stored bottom-up, with the left pixel in the high nibble
    for row in indices.chunks(ICON_SIZE as usize).rev() {
        bmp.extend(row.chunks(2).map(|pair| pair[0] << 4 | pair[1]));
    }

    bmp
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn png(img: RgbaImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn decode(bmp: &[u8]) -> image::RgbImage {
        image::load_from_memory(bmp).unwrap().to_rgb8()
    }

    fn is_close(a: &image::Rgb<u8>, b: [u8; 3]) -> bool {
        (0..3).all(|c| a[c].abs_diff(b[c]) < 24)
    }

    #[test]
    fn icon_has_the_header_pico_launcher_requires() {
        let bmp = create_icon(&png(RgbaImage::from_pixel(
            64,
            64,
            Rgba([200, 10, 10, 255]),
        )))
        .unwrap();

        assert_eq!(bmp.len(), 118 + 512);
        assert_eq!(&bmp[0x0E..0x12], &40_u32.to_le_bytes());
        assert_eq!(&bmp[0x12..0x16], &32_u32.to_le_bytes());
        assert_eq!(&bmp[0x16..0x1A], &32_u32.to_le_bytes());
        assert_eq!(&bmp[0x1C..0x1E], &4_u16.to_le_bytes());
        assert_eq!(&bmp[0x1E..0x22], &0_u32.to_le_bytes());
        assert_eq!(&bmp[0x2E..0x32], &16_u32.to_le_bytes());
    }

    #[test]
    fn icon_keeps_colors_and_orientation() {
        let source = RgbaImage::from_fn(64, 64, |x, y| match (x < 32, y < 32) {
            (true, true) => Rgba([255, 0, 0, 255]),
            (false, true) => Rgba([0, 255, 0, 255]),
            (true, false) => Rgba([0, 0, 255, 255]),
            (false, false) => Rgba([255, 255, 255, 255]),
        });
        let icon = decode(&create_icon(&png(source)).unwrap());

        assert!(is_close(icon.get_pixel(4, 4), [255, 0, 0]));
        assert!(is_close(icon.get_pixel(27, 4), [0, 255, 0]));
        assert!(is_close(icon.get_pixel(4, 27), [0, 0, 255]));
        assert!(is_close(icon.get_pixel(27, 27), [255, 255, 255]));
    }

    #[test]
    fn icon_uses_entry_zero_only_for_transparent_pixels() {
        let opaque =
            create_icon(&png(RgbaImage::from_pixel(32, 32, Rgba([0, 0, 0, 255])))).unwrap();
        assert!(opaque[118..].iter().all(|b| b >> 4 != 0 && b & 0xF != 0));

        let clear = create_icon(&png(RgbaImage::from_pixel(32, 32, Rgba([9, 9, 9, 0])))).unwrap();
        assert!(clear[118..].iter().all(|b| *b == 0));
    }

    #[test]
    fn custom_cover_respects_the_fit_mode() {
        // A tall white image on the 106×96 cover
        let source = png(RgbaImage::from_pixel(100, 400, Rgba([255, 255, 255, 255])));

        let fit = decode(&create_cover(&source, FitMode::Fit).unwrap());
        assert_eq!(fit.dimensions(), (128, 96));
        assert!(is_close(fit.get_pixel(5, 48), [0, 0, 0]));
        assert!(is_close(fit.get_pixel(53, 48), [255, 255, 255]));

        for mode in [FitMode::Crop, FitMode::Stretch] {
            let filled = decode(&create_cover(&source, mode).unwrap());
            assert!(is_close(filled.get_pixel(5, 48), [255, 255, 255]));
        }
    }

    #[test]
    fn invalid_image_is_an_error() {
        assert!(create_cover(b"not an image", FitMode::Fit).is_err());
        assert!(create_icon(b"not an image").is_err());
    }
}
