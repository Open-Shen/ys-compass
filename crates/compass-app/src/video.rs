//! Video backgrounds, decoded by the user's `ffmpeg` executable into raw frames.

use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead as _, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::RenderImage;
use image::RgbaImage;
use tokio::sync::mpsc;
use tracing::debug;

#[cfg(windows)]
const FFMPEG: &str = "ffmpeg.exe";
#[cfg(not(windows))]
const FFMPEG: &str = "ffmpeg";

/// The video formats Collapse accepts for a custom background.
const VIDEO_EXTENSIONS: [&str; 24] = [
    "3gp", "3gp2", "asf", "wmv", "avi", "flv", "f4v", "mp4", "m4v", "mov", "movie", "qt", "webm",
    "mpg", "mpeg", "ts", "tsv", "ps", "m2ts", "mts", "vob", "ogv", "mkv", "mks",
];

/// Windows' process creation flag, or `ffmpeg` flashes a console over the launcher.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Until `ffmpeg` names the stream's rate.
const DEFAULT_FPS: f32 = 30.;
const PAUSE_POLL: Duration = Duration::from_millis(100);

/// The largest frame decoded, so a huge window can't ask for gigabytes a second.
pub(crate) const MAX_WIDTH: f32 = 3840.;
pub(crate) const MAX_HEIGHT: f32 = 2160.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FrameSize {
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl FrameSize {
    pub(crate) fn bytes(self) -> usize {
        self.width as usize * self.height as usize * 4
    }
}

/// Decoded frames, each already in GPUI's BGRA order.
pub(crate) type Frames = mpsc::Receiver<Arc<RenderImage>>;

/// A running `ffmpeg`, paced at the stream's frame rate.
#[derive(Debug)]
pub(crate) struct Player {
    paused: Arc<AtomicBool>,
}

impl Player {
    /// Starts `ffmpeg` on `input`, stopped once the returned frames are dropped.
    pub(crate) fn start(
        ffmpeg: &Path,
        input: &Path,
        size: FrameSize,
    ) -> io::Result<(Self, Frames)> {
        let mut command = Command::new(ffmpeg);
        command
            .args(ffmpeg_args(input, size))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);

        let mut child = command.spawn()?;
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");
        let fps = Arc::new(AtomicU32::new(0));
        let paused = Arc::new(AtomicBool::new(false));
        let (sender, frames) = mpsc::channel(1);

        let read_fps = Arc::clone(&fps);
        thread::Builder::new()
            .name("ffmpeg-log".to_owned())
            .spawn(move || watch_log(stderr, &read_fps))?;
        let decoder = Decoder {
            child,
            stdout,
            size,
            fps,
            paused: Arc::clone(&paused),
            sender,
        };
        thread::Builder::new()
            .name("video".to_owned())
            .spawn(move || decoder.run())?;

        Ok((Self { paused }, frames))
    }

    pub(crate) fn pause(&self) {
        self.paused.store(true, Ordering::Relaxed);
    }

    pub(crate) fn resume(&self) {
        self.paused.store(false, Ordering::Relaxed);
    }
}

struct Decoder {
    child: Child,
    stdout: ChildStdout,
    size: FrameSize,
    /// An `f32`'s bits, 0 until `ffmpeg` names the rate.
    fps: Arc<AtomicU32>,
    paused: Arc<AtomicBool>,
    sender: mpsc::Sender<Arc<RenderImage>>,
}

impl Decoder {
    /// Reads, paces and sends frames until `ffmpeg` stops or the receiver is dropped.
    fn run(mut self) {
        let mut due = Instant::now();
        loop {
            let mut buffer = vec![0; self.size.bytes()];
            if let Err(error) = self.stdout.read_exact(&mut buffer) {
                debug!("the video ended: {error}");
                break;
            }

            while self.paused.load(Ordering::Relaxed) && !self.sender.is_closed() {
                thread::sleep(PAUSE_POLL);
                due = Instant::now();
            }

            let fps = match f32::from_bits(self.fps.load(Ordering::Relaxed)) {
                fps if fps > 0. => fps,
                _ => DEFAULT_FPS,
            };
            due += Duration::from_secs_f32(1. / fps);
            let now = Instant::now();
            if due > now {
                thread::sleep(due - now);
            } else {
                due = now;
            }

            let image = RgbaImage::from_raw(self.size.width, self.size.height, buffer)
                .expect("the buffer holds one frame");
            let frame = Arc::new(RenderImage::new(vec![image::Frame::new(image)]));
            if self.sender.blocking_send(frame).is_err() {
                break;
            }
        }

        // It may already be gone, which is fine.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Drains `ffmpeg`'s log to its end, so it never blocks on a full pipe, and reads the frame rate.
///
/// Lines needn't be UTF-8: a Latin-1 metadata tag mustn't stop the draining.
fn watch_log(stderr: impl Read, fps: &AtomicU32) {
    let mut reader = BufReader::new(stderr);
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match reader.read_until(b'\n', &mut bytes) {
            Ok(0) => return,
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                debug!("can't read ffmpeg's log: {error}");
                return;
            }
        }

        let line = String::from_utf8_lossy(&bytes);
        let line = line.trim_end();
        if let Some(rate) = parse_fps(line) {
            #[expect(clippy::cast_possible_truncation, reason = "a frame rate fits an f32")]
            fps.compare_exchange(
                0,
                (rate as f32).to_bits(),
                Ordering::Relaxed,
                Ordering::Relaxed,
            )
            .ok();
        } else {
            debug!("ffmpeg: {line}");
        }
    }
}

pub(crate) fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            VIDEO_EXTENSIONS
                .iter()
                .any(|video| video.eq_ignore_ascii_case(extension))
        })
}

/// `ffmpeg` in the located folder or its `bin`, then on `PATH`.
pub(crate) fn find_ffmpeg(folder: Option<&Path>, path_var: Option<&OsStr>) -> Option<PathBuf> {
    let located = folder
        .into_iter()
        .flat_map(|folder| [folder.to_owned(), folder.join("bin")]);
    let on_path = path_var.into_iter().flat_map(std::env::split_paths);

    located
        .chain(on_path)
        .map(|dir| dir.join(FFMPEG))
        .find(|candidate| candidate.is_file())
}

/// The window's size in device pixels, made even and kept within 4K.
pub(crate) fn frame_size(width: f32, height: f32) -> FrameSize {
    let scale = (MAX_WIDTH / width).min(MAX_HEIGHT / height).min(1.);
    let even = |side: f32| {
        // Clamped to 2..=4K first, so the cast can't truncate or lose a sign.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped"
        )]
        let side = (side * scale).round().clamp(2., MAX_WIDTH) as u32;
        side & !1
    };

    FrameSize { width: even(width), height: even(height) }
}

/// Loops `input` forever as raw BGRA, scaled to cover `size` and cropped to it.
pub(crate) fn ffmpeg_args(input: &Path, size: FrameSize) -> Vec<OsString> {
    let FrameSize { width, height } = size;
    let cover = format!(
        "scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height}"
    );
    let mut args: Vec<OsString> = ["-hide_banner", "-nostdin", "-nostats", "-loglevel", "info"]
        .into_iter()
        .chain(["-stream_loop", "-1", "-i"])
        .map(OsString::from)
        .collect();
    args.push(input.into());
    args.extend(
        [
            "-an", "-sn", "-vf", &cover, "-pix_fmt", "bgra", "-f", "rawvideo", "-",
        ]
        .map(OsString::from),
    );

    args
}

/// The frame rate from `ffmpeg`'s description of a video stream.
///
/// `Stream #0:0: Video: vp9, yuv420p(tv), 1280x720, SAR 1:1 DAR 16:9, 30 fps, 30 tbr, 1k tbn`
pub(crate) fn parse_fps(line: &str) -> Option<f64> {
    let (_, details) = line.split_once("Video:")?;
    let rate = |unit: &str| {
        details.split(',').find_map(|part| {
            let number = part.trim().strip_suffix(unit)?.trim_end();
            number.parse::<f64>().ok().filter(|rate| *rate > 0.)
        })
    };

    rate(" fps").or_else(|| rate(" tbr"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn video_files_are_told_apart_by_extension() {
        assert!(is_video(Path::new("/art/bg.webm")), "webm");
        assert!(is_video(Path::new("/art/BG.MP4")), "upper case");
        assert!(!is_video(Path::new("/art/bg.webp")), "image");
        assert!(!is_video(Path::new("/art/bg")), "no extension");
    }

    #[test]
    fn the_located_folder_wins_over_path() {
        let located = tempfile::tempdir().unwrap();
        let on_path = tempfile::tempdir().unwrap();
        fs::create_dir(located.path().join("bin")).unwrap();
        fs::write(located.path().join("bin").join(FFMPEG), "").unwrap();
        fs::write(on_path.path().join(FFMPEG), "").unwrap();
        let path_var = std::env::join_paths([Path::new("/nowhere"), on_path.path()]).unwrap();

        assert_eq!(
            find_ffmpeg(Some(located.path()), Some(&path_var)),
            Some(located.path().join("bin").join(FFMPEG)),
            "located"
        );
        assert_eq!(
            find_ffmpeg(Some(Path::new("/nowhere")), Some(&path_var)),
            Some(on_path.path().join(FFMPEG)),
            "an empty folder falls back to PATH"
        );
        assert_eq!(
            find_ffmpeg(None, Some(OsStr::new("/nowhere"))),
            None,
            "nowhere"
        );
        assert_eq!(find_ffmpeg(None, None), None, "no PATH");
    }

    #[test]
    fn frames_are_even_and_capped_at_4k() {
        assert_eq!(
            frame_size(1280., 720.),
            FrameSize { width: 1280, height: 720 },
            "as is"
        );
        assert_eq!(
            frame_size(1281.4, 720.6),
            FrameSize { width: 1280, height: 720 },
            "rounded to even"
        );
        assert_eq!(
            frame_size(5120., 2880.),
            FrameSize { width: 3840, height: 2160 },
            "scaled into 4K"
        );
        assert_eq!(
            frame_size(0., 0.),
            FrameSize { width: 2, height: 2 },
            "never empty"
        );
    }

    #[test]
    fn ffmpeg_loops_the_input_as_bgra_covering_the_frame() {
        let args = ffmpeg_args(
            Path::new("/art/bg.webm"),
            FrameSize { width: 640, height: 360 },
        );
        let args: Vec<_> = args.iter().map(|arg| arg.to_string_lossy()).collect();
        let at = |flag: &str| args.iter().position(|arg| arg == flag).unwrap();

        assert_eq!(args[at("-stream_loop") + 1], "-1", "loops");
        assert!(at("-stream_loop") < at("-i"), "loop applies to the input");
        assert_eq!(args[at("-i") + 1], "/art/bg.webm", "input");
        assert_eq!(
            args[at("-vf") + 1],
            "scale=640:360:force_original_aspect_ratio=increase,crop=640:360",
            "cover"
        );
        assert_eq!(args[at("-pix_fmt") + 1], "bgra", "GPUI's order");
        assert!(args.iter().any(|arg| arg == "-an"), "no audio");
        assert_eq!(args.last().unwrap(), "-", "to stdout");
    }

    #[test]
    fn a_log_line_that_isnt_utf8_doesnt_stop_the_reader() {
        let log: &[u8] =
            b"  title : caf\xe9\n  Stream #0:0: Video: vp9, yuv420p, 640x360, 25 fps\n";
        let fps = AtomicU32::new(0);

        watch_log(log, &fps);

        assert_eq!(f32::from_bits(fps.load(Ordering::Relaxed)), 25.);
    }

    #[test]
    fn the_frame_rate_comes_from_the_video_stream_line() {
        let line = "  Stream #0:0: Video: vp9 (Profile 0), yuv420p(tv, progressive), 1280x720, \
                    SAR 1:1 DAR 16:9, 29.97 fps, 29.97 tbr, 1k tbn";

        assert_eq!(parse_fps(line), Some(29.97), "fps");
        assert_eq!(
            parse_fps("Stream #0:0: Video: h264, yuv420p, 1920x1080, 1k fps, 25 tbr, 90k tbn"),
            Some(25.),
            "tbr when fps isn't a number"
        );
        assert_eq!(
            parse_fps("Stream #0:1: Audio: opus, 48000 Hz, stereo, fltp"),
            None,
            "audio"
        );
        assert_eq!(
            parse_fps("Duration: 00:00:05.00, start: 0.000000"),
            None,
            "other"
        );
    }
}
