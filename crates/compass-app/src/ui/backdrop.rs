//! The art behind every page: decoded stills and video frames, cross-faded as they change.

use std::collections::{HashMap, HashSet};
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use compass_core::hyp::Region;
use compass_core::settings::BackgroundSettings;
use gpui_kit::prelude::*;
use gpui_kit::{App, Global, RenderImage, Task, Window};
use image::imageops::FilterType;
use tracing::{debug, warn};

use super::accent::{self, Rgb};
use super::tokens::{ART_FADE, ART_FADE_DELAY};
use crate::news::BackgroundArt;
use crate::video::{self, FrameSize, Player};

/// The `ffmpeg` found, shared by the backdrop and App Settings so it's looked up once.
#[derive(Clone, Debug, Default)]
pub(crate) struct FfmpegStatus {
    pub(crate) path: Option<PathBuf>,
    /// The located folder searched before `PATH`.
    pub(crate) searched: Option<PathBuf>,
    /// A video is playing through it.
    pub(crate) in_use: bool,
}

impl Global for FfmpegStatus {}

pub(crate) fn ffmpeg_status(cx: &App) -> FfmpegStatus {
    cx.try_global::<FfmpegStatus>().cloned().unwrap_or_default()
}

/// What should be on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub(crate) source: Source,
    pub(crate) theme: Option<PathBuf>,
    /// The region's art behind a custom background, shown when the custom file can't be.
    pub(crate) fallback: Option<Box<Wanted>>,
    /// A video the user paused: its poster stands in, or without one its frame holds.
    pub(crate) paused: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Still(PathBuf),
    Video {
        file: PathBuf,
        ffmpeg: PathBuf,
        /// Shown instead when `ffmpeg` can't play the file.
        poster: Option<PathBuf>,
    },
}

/// The custom background if it can be shown, then `region`'s video or poster.
pub(crate) fn choose(
    art: Option<&BackgroundArt>,
    settings: &BackgroundSettings,
    ffmpeg: Option<&Path>,
    region: Region,
) -> Option<Wanted> {
    let ffmpeg = ffmpeg.filter(|_| settings.use_ffmpeg && !settings.force_static);
    let paused = settings.paused.contains(&region);
    let regional = art.map(|art| {
        let wanted = region_art(art, ffmpeg);
        Wanted {
            paused: paused && wanted.source.is_video(),
            ..wanted
        }
    });
    let custom = settings.custom_path.as_ref().filter(|_| settings.custom);
    if let Some(custom) = custom {
        let source = if video::is_video(custom) {
            ffmpeg.map(|ffmpeg| Source::Video {
                file: custom.clone(),
                ffmpeg: ffmpeg.to_owned(),
                poster: None,
            })
        } else {
            Some(Source::Still(custom.clone()))
        };
        if let Some(source) = source {
            return Some(Wanted {
                paused: paused && source.is_video(),
                source,
                theme: None,
                fallback: regional.map(Box::new),
            });
        }
    }

    regional
}

fn region_art(art: &BackgroundArt, ffmpeg: Option<&Path>) -> Wanted {
    let source = match (&art.video, ffmpeg) {
        (Some(file), Some(ffmpeg)) => Source::Video {
            file: file.clone(),
            ffmpeg: ffmpeg.to_owned(),
            poster: Some(art.image.clone()),
        },
        _ => Source::Still(art.image.clone()),
    };

    Wanted {
        source,
        theme: art.theme.clone(),
        fallback: None,
        paused: false,
    }
}

impl Source {
    fn is_video(&self) -> bool {
        matches!(self, Self::Video { .. })
    }
}

/// Opacities of the outgoing and incoming layers this long into a cross-fade.
pub(crate) fn fade(elapsed: Duration) -> (f32, f32) {
    let incoming = (elapsed.as_secs_f32() / ART_FADE.as_secs_f32()).min(1.);
    let outgoing = elapsed.saturating_sub(ART_FADE_DELAY).as_secs_f32() / ART_FADE.as_secs_f32();

    (1. - outgoing.min(1.), incoming)
}

/// One picture on screen, with the overlay drawn over it on Home.
#[derive(Clone)]
pub(crate) struct Layer {
    pub(crate) image: Arc<RenderImage>,
    pub(crate) theme: Option<PathBuf>,
    /// The still's path; `None` for a video frame, dropped from the atlas once it's replaced.
    still: Option<PathBuf>,
}

/// Decoded art and its dominant colour, kept so switching back to it is instant.
#[derive(Clone)]
struct Still {
    image: Arc<RenderImage>,
    dominant: Option<Rgb>,
}

/// Which part of the wanted art is on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Showing {
    Wanted,
    /// The custom background failed, so the region's art behind it.
    Fallback,
}

pub(crate) struct Backdrop {
    /// `cache/art/`, where accents are saved.
    cache_dir: PathBuf,
    wanted: Option<Wanted>,
    showing: Showing,
    /// The window's size in device pixels, which a video is decoded at.
    size: FrameSize,
    shown: Option<Layer>,
    /// The layer `shown` replaced, fading out under it.
    leaving: Option<Layer>,
    /// When `shown` started fading in.
    landed: Option<Instant>,
    /// The in-memory half of the accent cache, beside the decoded art.
    stills: HashMap<PathBuf, Still>,
    accent: Option<Rgb>,
    loading: bool,
    player: Option<Player>,
    /// The window is unfocused and Keep Play Video When Unfocused is off.
    held_unfocused: bool,
    /// The window is minimised or otherwise not drawn, so no video plays at all.
    hidden: bool,
    load: Option<Task<()>>,
    preload: Option<Task<()>>,
    fade_done: Option<Task<()>>,
}

impl Backdrop {
    pub(crate) fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            wanted: None,
            showing: Showing::Wanted,
            size: video::frame_size(0., 0.),
            shown: None,
            leaving: None,
            landed: None,
            stills: HashMap::new(),
            accent: None,
            loading: false,
            player: None,
            held_unfocused: false,
            hidden: false,
            load: None,
            preload: None,
            fade_done: None,
        }
    }

    /// The fading-out layer, the shown one, and when the shown one landed.
    pub(crate) fn layers(&self) -> (Option<&Layer>, Option<&Layer>, Option<Instant>) {
        (self.leaving.as_ref(), self.shown.as_ref(), self.landed)
    }

    pub(crate) fn accent(&self) -> Option<Rgb> {
        self.accent
    }

    /// Is art being read for the first time, before its accent is saved?
    pub(crate) fn loading(&self) -> bool {
        self.loading
    }

    pub(crate) fn has_art(&self) -> bool {
        self.shown.is_some()
    }

    /// Is a custom background on screen, rather than the region's art?
    pub(crate) fn showing_custom(&self) -> bool {
        self.wanted
            .as_ref()
            .is_some_and(|wanted| wanted.fallback.is_some() && self.showing == Showing::Wanted)
    }

    pub(crate) fn playing_video(&self) -> bool {
        self.player.is_some()
    }

    /// The video on screen, or paused to its poster: `Some(paused)`.
    pub(crate) fn video(&self) -> Option<bool> {
        self.on_screen()
            .filter(|wanted| wanted.source.is_video())
            .map(|wanted| wanted.paused)
    }

    fn on_screen(&self) -> Option<&Wanted> {
        let wanted = self.wanted.as_ref()?;
        match self.showing {
            Showing::Wanted => Some(wanted),
            Showing::Fallback => wanted.fallback.as_deref(),
        }
    }

    /// Holds the video while the window is unfocused, and stops it while the window is hidden.
    pub(crate) fn set_window(
        &mut self,
        window: &Window,
        settings: &BackgroundSettings,
        cx: &mut Context<'_, Self>,
    ) {
        self.held_unfocused = !window.is_window_active() && !settings.keep_playing_unfocused;
        let hidden = !window.is_visible();
        if hidden && !self.hidden && self.player.is_some() {
            self.player = None;
            self.load = None;
        }

        let restored = self.hidden && !hidden;
        self.hidden = hidden;
        let stopped = self
            .on_screen()
            .filter(|wanted| restored && wanted.source.is_video() && self.player.is_none())
            .cloned();
        if let Some(wanted) = stopped {
            self.display(wanted, cx);
        }

        self.apply_pause();
    }

    fn apply_pause(&self) {
        let paused = self.on_screen().is_some_and(|wanted| wanted.paused);
        match &self.player {
            Some(player) if paused || self.held_unfocused => player.pause(),
            Some(player) => player.resume(),
            None => {}
        }
    }

    /// Moves to `wanted` once it's ready, then decodes the region's other `posters` behind it.
    ///
    /// `None` keeps what's on screen.
    pub(crate) fn show(
        &mut self,
        wanted: Option<Wanted>,
        posters: Vec<PathBuf>,
        size: FrameSize,
        cx: &mut Context<'_, Self>,
    ) {
        let resized = size != self.size;
        self.size = size;
        let wanted = wanted.filter(|next| self.wanted.as_ref() != Some(next));
        if let Some(next) = wanted.as_ref().filter(|next| self.holds_frame(next)) {
            self.wanted = Some(next.clone());
            self.apply_pause();
        } else if let Some(next) = wanted {
            // A custom file that failed once isn't read again for every region art change.
            let failed = self.showing == Showing::Fallback
                && self
                    .wanted
                    .as_ref()
                    .is_some_and(|wanted| wanted.source == next.source);
            self.wanted = Some(next.clone());
            self.player = None;
            self.load = None;
            if let Some(fallback) = next.fallback.clone().filter(|_| failed) {
                self.display(*fallback, cx);
            } else {
                self.showing = Showing::Wanted;
                self.display(next, cx);
            }
        } else if let Some(playing) = self
            .on_screen()
            .filter(|_| resized && self.player.is_some())
            .cloned()
        {
            // Restarted, so the video is decoded at the window's new size.
            self.player = None;
            self.load = None;
            self.display(playing, cx);
        }

        self.forget_others(&posters, cx);
        self.preload(posters, cx);
        cx.notify();
    }

    /// Is `next` only a pause or play of the posterless video on screen, which holds its frame?
    fn holds_frame(&self, next: &Wanted) -> bool {
        let Some(current) = self.wanted.as_ref().filter(|_| self.player.is_some()) else {
            return false;
        };

        let posterless = matches!(next.source, Source::Video { poster: None, .. });
        let toggled = Wanted { paused: next.paused, ..current.clone() };

        posterless && self.showing == Showing::Wanted && toggled == *next
    }

    fn display(&mut self, wanted: Wanted, cx: &mut Context<'_, Self>) {
        match wanted.source {
            Source::Still(path) => self.show_still(path, wanted.theme, cx),
            Source::Video { poster: Some(poster), .. } if wanted.paused => {
                self.show_still(poster, wanted.theme, cx);
            }
            Source::Video { file, ffmpeg, poster } => {
                self.play(&file, &ffmpeg, poster, wanted.theme, cx);
            }
        }
    }

    fn show_still(&mut self, path: PathBuf, theme: Option<PathBuf>, cx: &mut Context<'_, Self>) {
        if let Some(still) = self.stills.get(&path).cloned() {
            self.land(
                Layer { image: still.image, theme, still: Some(path) },
                still.dominant,
                cx,
            );
            return;
        }

        // Art already read once decodes without the toast, as Collapse's does.
        self.loading = !accent::is_saved(&self.cache_dir, &path);
        let cache_dir = self.cache_dir.clone();
        let decode_path = path.clone();
        let decode = cx.background_spawn(async move { decode_still(&cache_dir, &decode_path) });
        self.load = Some(cx.spawn(async move |this, cx| {
            let decoded = decode.await;
            this.update(cx, |this, cx| match decoded {
                Ok(still) => {
                    this.stills.insert(path.clone(), still.clone());
                    let layer = Layer { image: still.image, theme, still: Some(path) };
                    this.land(layer, still.dominant, cx);
                }
                Err(error) => {
                    warn!("can't show the background: {error:#}");
                    this.fail(cx);
                }
            })
            .ok();
        }));
    }

    /// Starts `ffmpeg`, landing its first frame; the poster stands in if no frame comes.
    fn play(
        &mut self,
        file: &Path,
        ffmpeg: &Path,
        poster: Option<PathBuf>,
        theme: Option<PathBuf>,
        cx: &mut Context<'_, Self>,
    ) {
        // Started once the window is shown again.
        if self.hidden {
            return;
        }

        let (player, mut frames) = match Player::start(ffmpeg, file, self.size) {
            Ok(started) => started,
            Err(error) => {
                warn!("can't start {}: {error}", ffmpeg.display());
                self.fall_back(poster, theme, cx);
                return;
            }
        };

        self.player = Some(player);
        self.apply_pause();
        self.loading = !accent::is_saved(&self.cache_dir, file);
        let cache_dir = self.cache_dir.clone();
        let file = file.to_owned();
        self.load = Some(cx.spawn(async move |this, cx| {
            let Some(first) = frames.recv().await else {
                this.update(cx, |this, cx| {
                    warn!("FFmpeg sent no frame of {}", file.display());
                    this.player = None;
                    this.fall_back(poster, theme, cx);
                })
                .ok();
                return;
            };

            let frame = Arc::clone(&first);
            let dominant = cx
                .background_spawn(async move {
                    accent::cached_dominant(&cache_dir, &file, || {
                        accent::dominant_of_bgra(frame.as_bytes(0).unwrap_or_default())
                    })
                })
                .await;
            let layer = Layer { image: first, theme, still: None };
            if this
                .update(cx, |this, cx| this.land(layer, dominant, cx))
                .is_err()
            {
                return;
            }

            while let Some(frame) = frames.recv().await {
                if this
                    .update(cx, |this, cx| this.next_frame(frame, cx))
                    .is_err()
                {
                    return;
                }
            }
        }));
    }

    fn fall_back(
        &mut self,
        poster: Option<PathBuf>,
        theme: Option<PathBuf>,
        cx: &mut Context<'_, Self>,
    ) {
        match poster {
            Some(poster) => self.show_still(poster, theme, cx),
            None => self.fail(cx),
        }
    }

    /// Shows the custom background's fallback, once, when the custom file can't be shown.
    fn fail(&mut self, cx: &mut Context<'_, Self>) {
        self.loading = false;
        let fallback = self
            .wanted
            .as_ref()
            .and_then(|wanted| wanted.fallback.clone())
            .filter(|_| self.showing == Showing::Wanted);
        match fallback {
            Some(fallback) => {
                self.showing = Showing::Fallback;
                self.display(*fallback, cx);
            }
            None => cx.notify(),
        }
    }

    /// Puts `layer` on screen, cross-fading from the one before, with its accent.
    fn land(&mut self, layer: Layer, dominant: Option<Rgb>, cx: &mut Context<'_, Self>) {
        if let Some(old) = self.leaving.take() {
            release_frame(old, cx);
        }

        self.leaving = self.shown.replace(layer);
        self.landed = Some(Instant::now());
        if dominant.is_some() {
            self.accent = dominant;
        }

        self.loading = false;
        self.fade_done = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(ART_FADE_DELAY + ART_FADE)
                .await;
            this.update(cx, |this, cx| {
                if let Some(old) = this.leaving.take() {
                    release_frame(old, cx);
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn next_frame(&mut self, frame: Arc<RenderImage>, cx: &mut Context<'_, Self>) {
        let Some(shown) = self.shown.as_mut().filter(|shown| shown.still.is_none()) else {
            return;
        };

        let old = mem::replace(&mut shown.image, frame);
        release(old, cx);
        cx.notify();
    }

    /// Drops decoded stills that aren't the region's, on screen or wanted.
    fn forget_others(&mut self, posters: &[PathBuf], cx: &mut Context<'_, Self>) {
        let mut keep: HashSet<&Path> = posters.iter().map(PathBuf::as_path).collect();
        let on_screen = [&self.shown, &self.leaving];
        keep.extend(
            on_screen
                .into_iter()
                .flatten()
                .filter_map(|layer| layer.still.as_deref()),
        );
        keep.extend(self.wanted_still());

        let forgotten: Vec<PathBuf> = self
            .stills
            .keys()
            .filter(|path| !keep.contains(path.as_path()))
            .cloned()
            .collect();
        for path in forgotten {
            if let Some(still) = self.stills.remove(&path) {
                release(still.image, cx);
            }
        }
    }

    /// The still the wanted art shows, or would fall back to.
    fn wanted_still(&self) -> Option<&Path> {
        match &self.wanted.as_ref()?.source {
            Source::Still(path) | Source::Video { poster: Some(path), .. } => Some(path),
            Source::Video { poster: None, .. } => None,
        }
    }

    /// Decodes each poster not decoded yet, one at a time, so a later switch is instant.
    fn preload(&mut self, posters: Vec<PathBuf>, cx: &mut Context<'_, Self>) {
        // The wanted one is decoding already, or the poster of a playing video.
        let wanted = self.wanted_still().map(Path::to_owned);
        let missing: Vec<PathBuf> = posters
            .into_iter()
            .filter(|path| !self.stills.contains_key(path) && wanted.as_ref() != Some(path))
            .collect();
        if missing.is_empty() {
            self.preload = None;
            return;
        }

        let cache_dir = self.cache_dir.clone();
        self.preload = Some(cx.spawn(async move |this, cx| {
            for path in missing {
                let (dir, decode_path) = (cache_dir.clone(), path.clone());
                let decoded = cx
                    .background_spawn(async move { decode_still(&dir, &decode_path) })
                    .await;
                let still = match decoded {
                    Ok(still) => still,
                    Err(error) => {
                        warn!("can't preload a background: {error:#}");
                        continue;
                    }
                };

                let kept = this.update(cx, |this, _| {
                    this.stills.entry(path).or_insert(still);
                });
                if kept.is_err() {
                    return;
                }
            }
        }));
    }
}

/// Drops a video frame from the sprite atlas; a still stays decoded for the next switch.
fn release_frame(layer: Layer, cx: &mut App) {
    if layer.still.is_none() {
        release(layer.image, cx);
    }
}

/// Deferred, since a window being drawn isn't reachable to drop it from.
fn release(image: Arc<RenderImage>, cx: &mut App) {
    cx.defer(move |cx| cx.drop_image(image, None));
}

/// Decodes the art into GPUI's BGRA order and reads its accent, from the cache when saved.
fn decode_still(cache_dir: &Path, path: &Path) -> anyhow::Result<Still> {
    let started = Instant::now();
    let mut image =
        image::open(path).with_context(|| format!("can't decode {}", path.display()))?;
    // A texture past the GPU's limit fails on every paint, so a huge custom image shrinks first.
    if let Some((width, height)) = still_size(image.width(), image.height()) {
        image = image.resize_exact(width, height, FilterType::Triangle);
    }

    let dominant = accent::cached_dominant(cache_dir, path, || accent::dominant_of(&image));
    let mut pixels = image.into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }

    let image = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
    debug!("decoded {} in {:?}", path.display(), started.elapsed());

    Ok(Still { image, dominant })
}

/// The size a still shrinks to: just covering 4K, no side past 4K's width; `None` keeps it.
fn still_size(width: u32, height: u32) -> Option<(u32, u32)> {
    let (width, height) = (f64::from(width), f64::from(height));
    let (max_width, max_height) = (f64::from(video::MAX_WIDTH), f64::from(video::MAX_HEIGHT));
    let cover = (max_width / width).max(max_height / height);
    let scale = cover.min(max_width / width.max(height));
    if scale >= 1. {
        return None;
    }

    // Scaled below the source's own u32 sides, so the casts can't truncate or lose a sign.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "scaled down"
    )]
    let side = |length: f64| ((length * scale).round() as u32).max(1);

    Some((side(width), side(height)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn art(video: Option<&str>) -> BackgroundArt {
        BackgroundArt {
            video_url: None,
            image: PathBuf::from("/art/poster.webp"),
            video: video.map(PathBuf::from),
            theme: Some(PathBuf::from("/art/theme.webp")),
        }
    }

    fn still(path: &str) -> Source {
        Source::Still(PathBuf::from(path))
    }

    fn ffmpeg() -> &'static Path {
        Path::new("/usr/bin/ffmpeg")
    }

    #[test]
    fn a_video_background_plays_only_when_ffmpeg_can_and_may() {
        let settings = BackgroundSettings::default();
        let forced = BackgroundSettings {
            force_static: true,
            ..BackgroundSettings::default()
        };
        let no_ffmpeg = BackgroundSettings { use_ffmpeg: false, ..BackgroundSettings::default() };
        let video = art(Some("/art/video.webm"));
        let source = |art: &BackgroundArt, settings, ffmpeg| {
            choose(Some(art), settings, ffmpeg, Region::Global)
                .unwrap()
                .source
        };

        assert_eq!(
            source(&video, &settings, Some(ffmpeg())),
            Source::Video {
                file: PathBuf::from("/art/video.webm"),
                ffmpeg: PathBuf::from("/usr/bin/ffmpeg"),
                poster: Some(PathBuf::from("/art/poster.webp")),
            },
            "plays"
        );
        assert_eq!(
            source(&video, &settings, None),
            still("/art/poster.webp"),
            "no ffmpeg"
        );
        assert_eq!(
            source(&video, &forced, Some(ffmpeg())),
            still("/art/poster.webp"),
            "forced static"
        );
        assert_eq!(
            source(&video, &no_ffmpeg, Some(ffmpeg())),
            still("/art/poster.webp"),
            "FFmpeg off"
        );
        assert_eq!(
            source(&art(None), &settings, Some(ffmpeg())),
            still("/art/poster.webp"),
            "an image background"
        );
    }

    #[test]
    fn the_region_theme_rides_on_its_art() {
        let wanted = choose(
            Some(&art(None)),
            &BackgroundSettings::default(),
            None,
            Region::Global,
        );

        assert_eq!(
            wanted.and_then(|wanted| wanted.theme),
            Some(PathBuf::from("/art/theme.webp"))
        );
    }

    #[test]
    fn a_custom_background_replaces_the_region_art_when_it_can() {
        let custom = |path: &str| BackgroundSettings {
            custom: true,
            custom_path: Some(PathBuf::from(path)),
            ..BackgroundSettings::default()
        };
        let pick = |settings: &BackgroundSettings, ffmpeg| {
            choose(Some(&art(None)), settings, ffmpeg, Region::Global)
        };

        assert_eq!(
            pick(&custom("/me/bg.png"), None),
            Some(Wanted {
                source: still("/me/bg.png"),
                theme: None,
                paused: false,
                fallback: choose(
                    Some(&art(None)),
                    &BackgroundSettings::default(),
                    None,
                    Region::Global
                )
                .map(Box::new),
            }),
            "image, over the region's art"
        );
        assert_eq!(
            pick(&custom("/me/bg.webm"), Some(ffmpeg())).map(|wanted| wanted.source),
            Some(Source::Video {
                file: PathBuf::from("/me/bg.webm"),
                ffmpeg: PathBuf::from("/usr/bin/ffmpeg"),
                poster: None,
            }),
            "video"
        );
        assert_eq!(
            pick(&custom("/me/bg.webm"), None).map(|wanted| wanted.source),
            Some(still("/art/poster.webp")),
            "an unplayable video falls back to the region"
        );
        assert_eq!(
            pick(
                &BackgroundSettings { custom: false, ..custom("/me/bg.png") },
                None
            )
            .map(|wanted| wanted.source),
            Some(still("/art/poster.webp")),
            "switched off"
        );
        assert_eq!(
            choose(None, &custom("/me/bg.png"), None, Region::Global).map(|wanted| wanted.source),
            Some(still("/me/bg.png")),
            "before the region's art arrives"
        );
        assert_eq!(
            choose(None, &BackgroundSettings::default(), None, Region::Global),
            None,
            "nothing yet"
        );
    }

    #[test]
    fn a_pause_rides_only_on_a_video() {
        let settings = BackgroundSettings {
            paused: vec![Region::Global],
            ..BackgroundSettings::default()
        };
        let custom_video = BackgroundSettings {
            custom: true,
            custom_path: Some(PathBuf::from("/me/bg.webm")),
            ..settings.clone()
        };
        let paused = |art: &BackgroundArt, settings| {
            choose(Some(art), settings, Some(ffmpeg()), Region::Global).map(|wanted| wanted.paused)
        };

        assert_eq!(
            paused(&art(Some("/art/video.webm")), &settings),
            Some(true),
            "region video"
        );
        assert_eq!(paused(&art(None), &settings), Some(false), "still");
        assert_eq!(
            paused(&art(None), &custom_video),
            Some(true),
            "custom video"
        );
        assert_eq!(
            choose(
                Some(&art(Some("/art/video.webm"))),
                &settings,
                Some(ffmpeg()),
                Region::Cn
            )
            .map(|wanted| wanted.paused),
            Some(false),
            "another region plays"
        );
    }

    #[test]
    fn a_still_past_4k_shrinks_to_cover_it_and_no_side_passes_4k() {
        assert_eq!(still_size(2560, 1440), None, "under 4K");
        assert_eq!(still_size(7680, 4320), Some((3840, 2160)), "8K");
        assert_eq!(still_size(10_000, 2000), Some((3840, 768)), "panorama");
        assert_eq!(still_size(2000, 10_000), Some((768, 3840)), "tall");
        assert_eq!(still_size(8000, 8000), Some((3840, 3840)), "square");
    }

    #[test]
    fn the_new_layer_fades_in_while_the_old_waits_then_fades_out() {
        let at = |ms| fade(Duration::from_millis(ms));

        assert_eq!(at(0), (1., 0.), "start");
        assert_eq!(at(125), (1., 0.5), "old still waiting");
        assert_eq!(at(250), (0.5, 1.), "new in");
        assert_eq!(at(375), (0., 1.), "old out");
        assert_eq!(at(1000), (0., 1.), "done");
    }
}
