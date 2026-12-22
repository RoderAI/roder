//! Silent inline video playback. ffmpeg decodes; frames are painted as ordinary Kitty images.
//!
//! Frames are streamed through a short queue, so memory stays small and pausing stops decoding.

use std::{
    cell::Cell,
    ffi::OsString,
    fs::File,
    io::{Read, Seek},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

use image::{DynamicImage, RgbImage};
use ratatui::layout::Size;
use ratatui_image::picker::ProtocolType;
use roder_api::media::video::{FFMPEG_MISSING, ffmpeg_input, is_video_path};

use super::image::{LoadedImage, TerminalImages};

const FPS: u32 = 15;
const FRAME_TIME: Duration = Duration::from_nanos(1_000_000_000 / FPS as u64);
/// The terminal scales frames up to their cells. Larger ones cost several MB/s of output.
const MAX_FRAME_WIDTH: u32 = 640;
const QUEUE: usize = 2;
const POSTER_TIMEOUT: Duration = Duration::from_secs(10);

/// Files shown with a player. GIFs are animations, though the model sees them as images.
pub(super) fn is_playable(path: &Path) -> bool {
    is_video_path(path)
        || path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("gif"))
}

/// Playback needs flicker-free image replacement, which Sixel cannot do.
pub(super) fn can_play(terminal: TerminalImages) -> bool {
    terminal.protocol == ProtocolType::Kitty
}

/// A representative early frame and the duration in seconds. Runs on the preview worker.
pub(super) fn poster(path: &Path) -> Result<(DynamicImage, Option<f64>), String> {
    let path = std::path::absolute(path).map_err(|_| "file unavailable")?;
    if !path.is_file() {
        return Err("file unavailable".into());
    }
    let mut args = strings(&["-v", "error", "-nostdin"]);
    args.extend(ffmpeg_input(&path, None));
    // Square the pixels, then keep decoding cheap for large videos.
    args.extend(strings(&[
        "-map",
        "0:v:0",
        "-vf",
        "thumbnail=24,scale=trunc(iw*sar/2)*2:ih,setsar=1,scale='min(1280,iw)':-2",
        "-frames:v",
        "1",
        "-f",
        "image2pipe",
        "-c:v",
        "png",
        "pipe:1",
    ]));
    let png = run("ffmpeg", args)?;
    let image = image::load_from_memory(&png).map_err(|_| "video could not be decoded")?;

    let mut args = strings(&[
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "csv=p=0",
    ]);
    args.extend(ffmpeg_input(&path, None));
    // Only the time display needs this, so a missing duration is not an error.
    let seconds = run("ffprobe", args)
        .ok()
        .and_then(|output| String::from_utf8(output).ok()?.trim().parse().ok())
        .filter(|seconds: &f64| seconds.is_finite() && *seconds > 0.0);
    Ok((image, seconds))
}

fn strings(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

/// Output goes to a file so a stalled program can be timed out without a reader thread.
fn run(program: &str, args: Vec<OsString>) -> Result<Vec<u8>, String> {
    let failed = |_| format!("{program} failed");
    let mut output: File = tempfile::tempfile().map_err(failed)?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(output.try_clone().map_err(failed)?)
        .stderr(Stdio::null())
        .spawn()
        .map_err(start_error)?;
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < POSTER_TIMEOUT => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} timed out"));
            }
        }
    };
    if !status.success() {
        return Err("video could not be decoded".into());
    }
    let mut bytes = Vec::new();
    output.rewind().map_err(failed)?;
    output.read_to_end(&mut bytes).map_err(failed)?;
    Ok(bytes)
}

fn start_error(error: std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        FFMPEG_MISSING.into()
    } else {
        "ffmpeg could not start".into()
    }
}

struct Stream {
    child: Child,
    frames: Receiver<LoadedImage>,
}

impl Stream {
    fn start(
        path: &Path,
        position: f64,
        size: Size,
        terminal: TerminalImages,
    ) -> std::io::Result<Self> {
        let (width, height) = frame_pixels(size, terminal);
        let mut args = strings(&["-v", "error", "-nostdin"]);
        args.extend(ffmpeg_input(&std::path::absolute(path)?, Some(position)));
        args.extend(strings(&["-map", "0:v:0", "-an", "-vf"]));
        args.push(format!("fps={FPS},scale={width}:{height},setsar=1").into());
        args.extend(strings(&["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"]));
        let mut child = Command::new("ffmpeg")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (sender, frames) = mpsc::sync_channel(QUEUE);
        let mut stdout = child.stdout.take().expect("stdout is piped");
        // From here Drop stops ffmpeg, which ends the read and then the thread.
        let stream = Self { child, frames };
        std::thread::Builder::new()
            .name("transcript-video".into())
            .spawn(move || {
                loop {
                    let mut pixels = vec![0; width as usize * height as usize * 3];
                    if stdout.read_exact(&mut pixels).is_err() {
                        break;
                    }
                    let Some(frame) = RgbImage::from_raw(width, height, pixels) else {
                        break;
                    };
                    let Ok(frame) = LoadedImage::kitty(&frame.into(), size, terminal.tmux) else {
                        break;
                    };
                    if sender.send(frame).is_err() {
                        break;
                    }
                }
            })?;
        Ok(stream)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn frame_pixels(size: Size, terminal: TerminalImages) -> (u32, u32) {
    let width = u32::from(size.width) * u32::from(terminal.cell.width);
    let height = u32::from(size.height) * u32::from(terminal.cell.height);
    let scaled = width.min(MAX_FRAME_WIDTH);
    (scaled.max(1), (height * scaled / width.max(1)).max(1))
}

pub(super) struct Video {
    duration: Option<f64>,
    position: f64,
    playing: bool,
    failed: bool,
    /// Set while painting. A video scrolled out of view waits instead of playing unseen.
    on_screen: Cell<bool>,
    stream: Option<Stream>,
    frame: Option<LoadedImage>,
    /// Still on screen until `frame` is painted. Dropping it any earlier would flicker.
    previous: Option<LoadedImage>,
    due: Instant,
}

impl Video {
    pub fn new() -> Self {
        Self {
            duration: None,
            position: 0.0,
            playing: false,
            failed: false,
            on_screen: Cell::new(false),
            stream: None,
            frame: None,
            previous: None,
            due: Instant::now(),
        }
    }

    pub fn playing(&self) -> bool {
        self.playing
    }

    pub fn frame(&self) -> Option<&LoadedImage> {
        self.frame.as_ref()
    }

    pub fn set_on_screen(&self, on_screen: bool) {
        self.on_screen.set(on_screen);
    }

    pub fn status(&self) -> String {
        if self.failed {
            return "cannot play this video".into();
        }
        let position = clock(self.position);
        match self.duration {
            Some(duration) => format!("{position} / {}", clock(duration)),
            None => position,
        }
    }

    /// The poster is ready: at first, or again after the pixels were discarded mid-playback.
    pub fn poster_loaded(
        &mut self,
        path: &Path,
        poster: &LoadedImage,
        terminal: TerminalImages,
        now: Instant,
    ) {
        self.duration = poster.duration;
        if self.playing {
            self.play(path, poster.size, terminal, now);
        }
    }

    pub fn play(&mut self, path: &Path, size: Size, terminal: TerminalImages, now: Instant) {
        self.due = now;
        match Stream::start(path, self.position, size, terminal) {
            Ok(stream) => {
                self.stream = Some(stream);
                self.playing = true;
                self.failed = false;
            }
            Err(_) => {
                self.playing = false;
                self.failed = true;
            }
        }
    }

    /// Keeps the current frame and position but stops ffmpeg.
    pub fn pause(&mut self) {
        self.playing = false;
        self.stream = None;
    }

    /// Drop pixels the terminal may no longer hold. Playback resumes with the next poster.
    pub fn discard_pixels(&mut self) -> bool {
        self.stream = None;
        self.previous = None;
        self.frame.take().is_some()
    }

    /// Take the frame that is due. Returns true when the screen must be redrawn.
    pub fn advance(&mut self, now: Instant) -> bool {
        if !self.playing || !self.on_screen.get() || now < self.due {
            return false;
        }
        let Some(stream) = &self.stream else {
            return false;
        };
        // After a stall, carry on from here instead of rushing to catch up.
        if now.duration_since(self.due) > FRAME_TIME * 4 {
            self.due = now;
        }
        let mut latest = None;
        let mut ended = false;
        while self.due <= now {
            match stream.frames.try_recv() {
                Ok(frame) => {
                    self.position += 1.0 / f64::from(FPS);
                    self.due += FRAME_TIME;
                    latest = Some(frame);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    ended = true;
                    break;
                }
            }
        }
        if ended {
            // No frame at all from the start means ffmpeg could not decode it.
            self.failed = self.position == 0.0;
            self.position = 0.0;
            self.pause();
        }
        let changed = latest.is_some() || ended;
        if let Some(frame) = latest {
            self.previous = self.frame.replace(frame);
        }
        changed
    }

    /// Time until [`Self::advance`] has work, or `None` when nothing is playing in view.
    pub fn next_frame_in(&self, now: Instant) -> Option<Duration> {
        (self.playing && self.on_screen.get() && self.stream.is_some()).then(|| {
            self.due
                .saturating_duration_since(now)
                .max(Duration::from_millis(5))
        })
    }
}

fn clock(seconds: f64) -> String {
    let seconds = seconds as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
#[path = "video_tests.rs"]
mod tests;
