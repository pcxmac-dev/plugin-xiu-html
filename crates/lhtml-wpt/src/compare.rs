//! Straight RGBA8 viewport screenshots and the pinned wptrunner pixel comparison.
use std::rc::Rc;

use crate::meta::{Fuzzy, Relation};

pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Adjacent identical rows share storage. This keeps cached 800×600 box pages small.
pub struct Screenshot {
    pub width: u32,
    pub height: u32,
    rows: Vec<Rc<[u8]>>,
}

impl Screenshot {
    pub fn rows(&self) -> impl Iterator<Item = &[u8]> {
        self.rows.iter().map(AsRef::as_ref)
    }
}

/// Crop/pad at the top-left and composite straight sRGB channels over opaque white.
pub fn normalise(image: Image, (width, height): (u32, u32)) -> Result<Screenshot, String> {
    let expected = (image.width as usize)
        .checked_mul(image.height as usize)
        .and_then(|n| n.checked_mul(4));
    // Both supported backends cap a screenshot at 32 Mpx. Reject oversized
    // metadata even when the engine has clamped its own display-list dimensions.
    if expected != Some(image.pixels.len())
        || width == 0
        || height == 0
        || u64::from(width) * u64::from(height) > 32 * 1024 * 1024
    {
        return Err("error:invalid-raster".into());
    }
    let mut rows: Vec<Rc<[u8]>> = Vec::with_capacity(height as usize);
    let mut previous = None;
    let stride = image.width as usize * 4;
    let copied = width.min(image.width) as usize * 4;
    for y in 0..height as usize {
        let source = if y < image.height as usize {
            &image.pixels[y * stride..y * stride + copied]
        } else {
            &[]
        };
        if previous == Some(source) {
            rows.push(Rc::clone(rows.last().unwrap()));
            continue;
        }
        let mut row = vec![255; width as usize * 4];
        for (src, dst) in source
            .as_chunks::<4>()
            .0
            .iter()
            .zip(row.as_chunks_mut::<4>().0.iter_mut())
        {
            let a = u16::from(src[3]);
            if a == 255 {
                dst.copy_from_slice(src);
            } else {
                for c in 0..3 {
                    dst[c] = (255 - ((255 - u16::from(src[c])) * a + 127) / 255) as u8;
                }
            }
        }
        rows.push(row.into());
        previous = Some(source);
    }
    Ok(Screenshot { width, height, rows })
}

/// None denotes different viewport dimensions, which cannot be fuzzy-equal.
pub fn differences(a: &Screenshot, b: &Screenshot) -> Option<(u8, u64)> {
    if (a.width, a.height) != (b.width, b.height) {
        return None;
    }
    let (mut max, mut pixels) = (0, 0);
    let mut last = None;
    for (left, right) in a.rows().zip(b.rows()) {
        let pair = (left.as_ptr(), right.as_ptr());
        let (row_max, count) = match last {
            Some((previous, stats)) if pair == previous => stats,
            _ if left == right => (0, 0),
            _ => {
                let (mut row_max, mut count) = (0, 0);
                for (p, q) in left.as_chunks::<4>().0.iter().zip(right.as_chunks::<4>().0.iter()) {
                    let (r, g, b) = (p[0].abs_diff(q[0]), p[1].abs_diff(q[1]), p[2].abs_diff(q[2]));
                    // base.py:501-523 uses PIL's RGB difference converted to an L mask.
                    let luminance = 19595 * u32::from(r) + 38470 * u32::from(g) + 7471 * u32::from(b);
                    if (luminance + 32768) >> 16 > 0 {
                        row_max = row_max.max(r.max(g).max(b));
                        count += 1;
                    }
                }
                (row_max, count)
            }
        };
        max = max.max(row_max);
        pixels += count;
        last = Some((pair, (row_max, count)));
    }
    Some((max, pixels))
}

pub fn equal_within(fuzzy: Option<Fuzzy>, stats: Option<(u8, u64)>) -> bool {
    let Some((max, pixels)) = stats else { return false };
    // tools/wptrunner/wptrunner/executors/base.py:485-495 (check_pass).
    let Some(((lo, hi), (min_pixels, max_pixels))) = fuzzy.filter(|&f| f != ((0, 0), (0, 0))) else {
        return pixels == 0 && max == 0;
    };
    (pixels == 0 && min_pixels == 0)
        || (max == 0 && lo == 0)
        || ((lo..=hi).contains(&u32::from(max)) && (u64::from(min_pixels)..=u64::from(max_pixels)).contains(&pixels))
}

pub fn relation_passes(relation: Relation, equal: bool) -> bool {
    match relation {
        Relation::Match => equal,
        Relation::Mismatch => !equal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(pixels: &[u8], width: u32, height: u32) -> Screenshot {
        normalise(
            Image {
                width: pixels.len() as u32 / 4,
                height: 1,
                pixels: pixels.to_vec(),
            },
            (width, height),
        )
        .unwrap()
    }

    #[test]
    fn pil_luminance_mask_and_extrema() {
        let black = shot(&[0, 0, 0, 255], 1, 1);
        for (rgb, stats) in [([1, 0, 0], (0, 0)), ([2, 0, 0], (2, 1)), ([1, 1, 1], (1, 1))] {
            let pixel = shot(&[rgb[0], rgb[1], rgb[2], 255], 1, 1);
            assert_eq!(differences(&black, &pixel), Some(stats));
        }
    }

    #[test]
    fn composites_crops_and_pads() {
        let pixels = [0, 0, 0, 0, 127, 255, 0, 128, 0, 0, 0, 255];
        let image = shot(&pixels, 2, 2);
        assert_eq!(image.rows[0].as_ref(), [255, 255, 255, 255, 191, 255, 127, 255]);
        assert_eq!(image.rows[1].as_ref(), [255; 8]);
        let wide = shot(&pixels, 4, 1);
        assert_eq!(&wide.rows[0][12..], [255; 4]);
        assert!(!equal_within(None, differences(&wide, &image)));
    }

    #[test]
    fn oversized_viewport_is_an_error_before_allocation() {
        let empty = Image {
            width: 0,
            height: 0,
            pixels: vec![],
        };
        assert!(normalise(empty, (u32::MAX, u32::MAX)).is_err());
    }

    #[test]
    fn positive_lower_bounds_on_identical_images() {
        let equal = equal_within(Some(((1, 2), (1, 5))), Some((0, 0)));
        assert!(!relation_passes(Relation::Match, equal));
        assert!(relation_passes(Relation::Mismatch, equal));
        assert!(equal_within(Some(((0, 2), (0, 0))), Some((0, 0))));
        assert!(!equal_within(Some(((0, 2), (0, 0))), Some((1, 1))));
        assert!(equal_within(Some(((0, 2), (1, 5))), Some((0, 0))));
        assert!(equal_within(Some(((1, 2), (0, 5))), Some((0, 0))));
    }
}
