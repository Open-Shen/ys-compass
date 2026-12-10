//! The accent colour taken from the background art.

use std::fs;
use std::path::{Path, PathBuf};

use gpui_kit::{App, Global};
use image::DynamicImage;
use tracing::debug;

use crate::art;

/// Plenty for a histogram, and decoding stays quick on a 4K banner.
const THUMBNAIL: u32 = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rgb(pub(crate) u8, pub(crate) u8, pub(crate) u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Dark,
    Light,
}

/// The dominant colour of the art on show, once it has been read.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ArtColour(pub(crate) Option<Rgb>);

impl Global for ArtColour {}

pub(crate) fn art_colour(cx: &App) -> Option<Rgb> {
    cx.try_global::<ArtColour>().and_then(|colour| colour.0)
}

/// The dominant colour of decoded art, read from a thumbnail of it.
pub(crate) fn dominant_of(image: &DynamicImage) -> Option<Rgb> {
    dominant(image.thumbnail(THUMBNAIL, THUMBNAIL).to_rgba8().as_raw())
}

/// The dominant colour of a BGRA video frame.
pub(crate) fn dominant_of_bgra(bgra: &[u8]) -> Option<Rgb> {
    dominant(bgra).map(|Rgb(blue, green, red)| Rgb(red, green, blue))
}

/// The dominant colour saved for `art` in `cache_dir`, or `compute`'s, saved for next time.
///
/// A saved colour older than the art is recomputed.
pub(crate) fn cached_dominant(
    cache_dir: &Path,
    art: &Path,
    compute: impl FnOnce() -> Option<Rgb>,
) -> Option<Rgb> {
    let saved = saved_path(cache_dir, art);
    if let Some(colour) = read_saved(&saved, art) {
        return Some(colour);
    }

    let colour = compute()?;
    let Rgb(red, green, blue) = colour;
    // Written aside then renamed, so a reader never sees half a colour.
    let partial = art::partial_path(&saved);
    let written = fs::create_dir_all(cache_dir)
        .and_then(|()| fs::write(&partial, format!("{red:02x}{green:02x}{blue:02x}")))
        .and_then(|()| fs::rename(&partial, &saved));
    if let Err(error) = written {
        fs::remove_file(&partial).ok();
        debug!("can't save the accent in {}: {error}", saved.display());
    }

    Some(colour)
}

/// The colour in `saved`, unless the art changed after it was written.
fn read_saved(saved: &Path, art: &Path) -> Option<Rgb> {
    let saved_at = fs::metadata(saved).and_then(|meta| meta.modified()).ok()?;
    let art_at = fs::metadata(art).and_then(|meta| meta.modified()).ok()?;
    if art_at > saved_at {
        return None;
    }

    let text = fs::read_to_string(saved).ok()?;
    let text = text.trim();
    if text.len() != 6 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }

    let value = u32::from_str_radix(text, 16).ok()?;
    let [_, red, green, blue] = value.to_be_bytes();

    Some(Rgb(red, green, blue))
}

/// Has `art`'s colour been saved, so showing it builds no cache?
pub(crate) fn is_saved(cache_dir: &Path, art: &Path) -> bool {
    read_saved(&saved_path(cache_dir, art), art).is_some()
}

/// `<hash of the art's path>.accent`, which holds `rrggbb`.
fn saved_path(cache_dir: &Path, art: &Path) -> PathBuf {
    cache_dir.join(format!("{}.accent", art::hash_name(&art.to_string_lossy())))
}

/// Median cut over a 5-bit histogram of RGBA pixels.
///
/// The most populous box's average wins.
pub(crate) fn dominant(rgba: &[u8]) -> Option<Rgb> {
    let mut histogram = vec![0_u32; 1 << (3 * SIGNIFICANT_BITS)];
    for pixel in rgba.as_chunks::<4>().0 {
        if pixel[3] >= OPAQUE_ENOUGH {
            histogram[bucket(pixel[0] >> SHIFT, pixel[1] >> SHIFT, pixel[2] >> SHIFT)] += 1;
        }
    }

    let mut boxes = vec![ColourBox::around(&histogram)?];
    while boxes.len() < BOXES {
        let fullest = (0..boxes.len()).max_by_key(|&index| boxes[index].count)?;
        let Some((low, high)) = boxes[fullest].split(&histogram) else {
            break;
        };

        boxes[fullest] = low;
        boxes.push(high);
    }

    boxes
        .iter()
        .max_by_key(|colour_box| colour_box.count)
        .map(|colour_box| colour_box.average(&histogram))
}

/// Saturation x1.2, then Windows Forms' integer HLS lift (dark mode) or darkening (light).
pub(crate) fn accent(dominant: Rgb, mode: Mode) -> Rgb {
    let mut hls = Hls::from(dominant);
    hls.saturation = (hls.saturation * 6 / 5).min(HLS_MAX);

    let mut hls = Hls::from(hls.to_rgb());
    hls.luminosity = match mode {
        Mode::Dark => (hls.luminosity * 500 + LIGHTEST * 500) / 1000,
        Mode::Light => {
            let scaled = hls.luminosity * 667 / 1000;
            scaled - scaled * 3 / 10
        }
    };

    hls.to_rgb()
}

const SIGNIFICANT_BITS: u8 = 5;
const SHIFT: u8 = 8 - SIGNIFICANT_BITS;
const SIDE: u8 = 1 << SIGNIFICANT_BITS;
/// Pixels with less alpha than this aren't part of the picture.
const OPAQUE_ENOUGH: u8 = 125;
const BOXES: usize = 4;
const HLS_MAX: i32 = 240;
/// One past the top of the scale, which Windows Forms' `NewLuma` blends towards.
const LIGHTEST: i32 = 241;

fn bucket(red: u8, green: u8, blue: u8) -> usize {
    (usize::from(red) << (2 * SIGNIFICANT_BITS))
        | (usize::from(green) << SIGNIFICANT_BITS)
        | usize::from(blue)
}

/// An inclusive range of histogram buckets on each channel, and the pixels inside it.
#[derive(Clone, Copy, Debug)]
struct ColourBox {
    low: [u8; 3],
    high: [u8; 3],
    count: u32,
}

impl ColourBox {
    fn around(histogram: &[u32]) -> Option<Self> {
        let full = Self { low: [0; 3], high: [SIDE - 1; 3], count: 0 };
        let mut found: Option<Self> = None;
        for index in full.buckets().filter(|&index| histogram[index] > 0) {
            let at = [index >> 10, (index >> 5) & 31, index & 31]
                .map(|value| u8::try_from(value).expect("a bucket index holds 5-bit channels"));
            let colour_box = found.get_or_insert(Self { low: at, high: at, count: 0 });
            for channel in 0..3 {
                colour_box.low[channel] = colour_box.low[channel].min(at[channel]);
                colour_box.high[channel] = colour_box.high[channel].max(at[channel]);
            }

            colour_box.count += histogram[index];
        }

        found
    }

    fn with(mut self, channel: usize, low: u8, high: u8, histogram: &[u32]) -> Self {
        self.low[channel] = low;
        self.high[channel] = high;
        self.count = self.buckets().map(|index| histogram[index]).sum();

        self
    }

    fn buckets(&self) -> impl Iterator<Item = usize> + '_ {
        (self.low[0]..=self.high[0]).flat_map(move |red| {
            (self.low[1]..=self.high[1]).flat_map(move |green| {
                (self.low[2]..=self.high[2]).map(move |blue| bucket(red, green, blue))
            })
        })
    }

    /// Cuts the widest channel where half the pixels fall on each side.
    fn split(&self, histogram: &[u32]) -> Option<(Self, Self)> {
        let channel =
            (0..3).max_by_key(|&channel| (self.high[channel] - self.low[channel], 2 - channel))?;
        if self.low[channel] == self.high[channel] {
            return None;
        }

        let last = self.high[channel] - 1;
        let mut below = 0;
        let cut = (self.low[channel]..last)
            .find(|&cut| {
                below += self.with(channel, cut, cut, histogram).count;
                below * 2 >= self.count
            })
            .unwrap_or(last);

        Some((
            self.with(channel, self.low[channel], cut, histogram),
            self.with(channel, cut + 1, self.high[channel], histogram),
        ))
    }

    /// Each bucket counts at its centre, (value + 0.5) * 8, kept whole as (2 * value + 1) * 4.
    fn average(&self, histogram: &[u32]) -> Rgb {
        let mut sums = [0_u64; 3];
        let mut total = 0_u64;
        for index in self.buckets() {
            let count = u64::from(histogram[index]);
            let values = [index >> 10, (index >> 5) & 31, index & 31];
            for (sum, value) in sums.iter_mut().zip(values) {
                *sum += count * (value as u64 * 2 + 1);
            }

            total += count;
        }

        let centre = |sum: u64| {
            let value = sum * u64::from(1_u8 << SHIFT) / (2 * total.max(1));
            u8::try_from(value.min(255)).expect("clamped to a byte")
        };

        Rgb(centre(sums[0]), centre(sums[1]), centre(sums[2]))
    }
}

fn channel(value: i32) -> u8 {
    u8::try_from(value.clamp(0, 255)).expect("clamped to a byte")
}

/// Hue, luminosity and saturation, each from 0 to 240.
#[derive(Clone, Copy, Debug)]
struct Hls {
    hue: i32,
    luminosity: i32,
    saturation: i32,
}

impl From<Rgb> for Hls {
    fn from(Rgb(red, green, blue): Rgb) -> Self {
        let (red, green, blue) = (i32::from(red), i32::from(green), i32::from(blue));
        let max = red.max(green).max(blue);
        let min = red.min(green).min(blue);
        let sum = max + min;
        let luminosity = (sum * HLS_MAX + 255) / 510;
        let delta = max - min;
        if delta == 0 {
            return Self { hue: 160, luminosity, saturation: 0 };
        }

        let saturation = if luminosity <= HLS_MAX / 2 {
            (delta * HLS_MAX + sum / 2) / sum
        } else {
            (delta * HLS_MAX + (510 - sum) / 2) / (510 - sum)
        };
        let part = |value: i32| ((max - value) * 40 + delta / 2) / delta;
        let hue = if red == max {
            part(blue) - part(green)
        } else if green == max {
            80 + part(red) - part(blue)
        } else {
            160 + part(green) - part(red)
        };

        Self { hue: wrap_hue(hue), luminosity, saturation }
    }
}

impl Hls {
    fn to_rgb(self) -> Rgb {
        let Self { hue, luminosity, saturation } = self;
        if saturation == 0 {
            let grey = channel(luminosity * 255 / HLS_MAX);
            return Rgb(grey, grey, grey);
        }

        let high = if luminosity <= HLS_MAX / 2 {
            (luminosity * (HLS_MAX + saturation) + 120) / HLS_MAX
        } else {
            luminosity + saturation - (luminosity * saturation + 120) / HLS_MAX
        };
        let low = 2 * luminosity - high;
        let value = |hue| channel((hue_to_rgb(low, high, hue) * 255 + 120) / HLS_MAX);

        Rgb(value(hue + 80), value(hue), value(hue - 80))
    }
}

fn wrap_hue(hue: i32) -> i32 {
    if hue < 0 {
        hue + HLS_MAX
    } else if hue > HLS_MAX {
        hue - HLS_MAX
    } else {
        hue
    }
}

fn hue_to_rgb(low: i32, high: i32, hue: i32) -> i32 {
    match wrap_hue(hue) {
        hue @ ..40 => low + ((high - low) * hue + 20) / 40,
        40..120 => high,
        hue @ 120..160 => low + ((high - low) * (160 - hue) + 20) / 40,
        _ => low,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(pixels: &[(Rgb, usize)]) -> Vec<u8> {
        let mut rgba = Vec::new();
        for (Rgb(red, green, blue), count) in pixels {
            for _ in 0..*count {
                rgba.extend_from_slice(&[*red, *green, *blue, 255]);
            }
        }

        rgba
    }

    #[test]
    fn dark_mode_lifts_the_colour_halfway_to_white() {
        assert_eq!(
            accent(Rgb(0x50, 0x80, 0xC0), Mode::Dark),
            Rgb(0xA3, 0xBE, 0xE4),
            "blue"
        );
        assert_eq!(
            accent(Rgb(0x20, 0x60, 0x30), Mode::Dark),
            Rgb(0x66, 0xD9, 0x83),
            "green"
        );
    }

    #[test]
    fn light_mode_darkens_the_colour_to_under_half() {
        assert_eq!(
            accent(Rgb(0x50, 0x80, 0xC0), Mode::Light),
            Rgb(0x1C, 0x3A, 0x64),
            "blue"
        );
        assert_eq!(
            accent(Rgb(0x20, 0x60, 0x30), Mode::Light),
            Rgb(0x0C, 0x30, 0x15),
            "green"
        );
    }

    #[test]
    fn a_grey_stays_grey() {
        assert_eq!(
            accent(Rgb(0x80, 0x80, 0x80), Mode::Dark),
            Rgb(0xBF, 0xBF, 0xBF),
            "dark"
        );
        assert_eq!(
            accent(Rgb(0x80, 0x80, 0x80), Mode::Light),
            Rgb(0x3B, 0x3B, 0x3B),
            "light"
        );
    }

    #[test]
    fn a_fully_saturated_colour_stays_in_range() {
        assert_eq!(
            accent(Rgb(0xFF, 0, 0), Mode::Dark),
            Rgb(0xFF, 0x80, 0x80),
            "dark"
        );
        assert_eq!(
            accent(Rgb(0xFF, 0, 0), Mode::Light),
            Rgb(0x77, 0, 0),
            "light"
        );
    }

    #[test]
    fn the_most_common_colour_wins_at_its_bucket_centre() {
        let rgba = image(&[(Rgb(200, 40, 40), 300), (Rgb(40, 40, 200), 100)]);

        assert_eq!(dominant(&rgba), Some(Rgb(204, 44, 44)));
    }

    #[test]
    fn a_video_frame_is_read_in_bgra_order() {
        let bgra: Vec<u8> = std::iter::repeat_n([40, 200, 120, 255], 10)
            .flatten()
            .collect();

        assert_eq!(dominant_of_bgra(&bgra), Some(Rgb(124, 204, 44)));
    }

    #[test]
    fn a_saved_colour_is_read_back_without_computing() {
        let dir = tempfile::tempdir().unwrap();
        let art = dir.path().join("art.webp");
        fs::write(&art, b"not an image").unwrap();

        let first = cached_dominant(dir.path(), &art, || Some(Rgb(1, 2, 3)));
        let second = cached_dominant(dir.path(), &art, || panic!("recomputed"));

        assert_eq!(first, Some(Rgb(1, 2, 3)), "computed");
        assert_eq!(second, Some(Rgb(1, 2, 3)), "read back");
        assert_eq!(
            fs::read_to_string(saved_path(dir.path(), &art)).unwrap(),
            "010203",
            "saved as hex"
        );
    }

    #[test]
    fn a_missing_colour_is_computed_and_a_failed_one_saves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let art = dir.path().join("art.webp");
        fs::write(&art, b"webp").unwrap();

        let failed = cached_dominant(dir.path(), &art, || None);

        assert_eq!(failed, None, "nothing computed");
        assert!(!saved_path(dir.path(), &art).exists(), "nothing saved");
        assert_eq!(
            cached_dominant(dir.path(), &art, || Some(Rgb(9, 8, 7))),
            Some(Rgb(9, 8, 7)),
            "computed on a miss"
        );
    }

    #[test]
    fn a_saved_colour_that_isnt_six_hex_digits_is_computed_again() {
        let dir = tempfile::tempdir().unwrap();
        let art = dir.path().join("art.webp");
        fs::write(&art, b"webp").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        for cut_short in ["1a2", "", "+1a2b3", "zz0000"] {
            fs::write(saved_path(dir.path(), &art), cut_short).unwrap();
            fs::File::options()
                .write(true)
                .open(saved_path(dir.path(), &art))
                .unwrap()
                .set_modified(later)
                .unwrap();

            assert_eq!(
                cached_dominant(dir.path(), &art, || Some(Rgb(4, 5, 6))),
                Some(Rgb(4, 5, 6)),
                "{cut_short:?}"
            );
        }
    }

    #[test]
    fn art_newer_than_its_saved_colour_is_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let art = dir.path().join("custom.png");
        fs::write(&art, b"png").unwrap();
        cached_dominant(dir.path(), &art, || Some(Rgb(1, 1, 1)));

        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        fs::File::options()
            .write(true)
            .open(&art)
            .unwrap()
            .set_modified(later)
            .unwrap();

        assert_eq!(
            cached_dominant(dir.path(), &art, || Some(Rgb(2, 2, 2))),
            Some(Rgb(2, 2, 2)),
            "stale"
        );
    }

    #[test]
    fn transparent_pixels_are_ignored() {
        let mut rgba = image(&[(Rgb(40, 200, 40), 10)]);
        rgba.extend(std::iter::repeat_n([200, 40, 40, 0], 100).flatten());

        assert_eq!(dominant(&rgba), Some(Rgb(44, 204, 44)), "opaque wins");
        assert_eq!(dominant(&[200, 40, 40, 0]), None, "nothing opaque");
    }
}
