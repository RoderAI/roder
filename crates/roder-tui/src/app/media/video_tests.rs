use ratatui_image::FontSize;

use super::*;

fn terminal() -> TerminalImages {
    TerminalImages {
        protocol: ProtocolType::Kitty,
        cell: FontSize::new(8, 16),
        tmux: false,
    }
}

fn frame() -> LoadedImage {
    LoadedImage::kitty(&RgbImage::new(4, 4).into(), Size::new(1, 1), false).unwrap()
}

/// A playing video fed by the test instead of ffmpeg.
fn playing() -> (Video, mpsc::SyncSender<LoadedImage>, Instant) {
    let (sender, frames) = mpsc::sync_channel(8);
    let child = Command::new(std::env::current_exe().unwrap())
        .arg("--list")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut video = Video::new();
    let now = Instant::now();
    video.stream = Some(Stream { child, frames });
    video.playing = true;
    video.due = now;
    video.set_on_screen(true);
    (video, sender, now)
}

#[test]
fn frames_follow_the_clock_and_the_old_one_outlives_its_replacement() {
    let (mut video, sender, now) = playing();
    for _ in 0..4 {
        sender.send(frame()).unwrap();
    }
    assert!(video.advance(now));
    assert!(!video.advance(now), "the next frame is not due yet");
    assert!(video.previous.is_none());
    assert!(video.advance(now + FRAME_TIME));
    assert!(video.previous.is_some());
    // Two frames are due, so the first of them is skipped.
    assert!(video.advance(now + FRAME_TIME * 3));
    assert!((video.position - 4.0 / f64::from(FPS)).abs() < 1e-9);
}

#[test]
fn a_video_out_of_view_waits_and_does_not_wake_the_ui() {
    let (mut video, sender, now) = playing();
    sender.send(frame()).unwrap();
    video.set_on_screen(false);
    assert!(video.next_frame_in(now).is_none());
    assert!(!video.advance(now));
    video.set_on_screen(true);
    let later = now + Duration::from_secs(60);
    assert!(video.advance(later));
    assert!(video.due > later, "no rush to catch up after the wait");
}

#[test]
fn the_end_rewinds_and_keeps_the_last_frame() {
    let (mut video, sender, now) = playing();
    sender.send(frame()).unwrap();
    drop(sender);
    assert!(video.advance(now));
    assert!(video.advance(now + FRAME_TIME));
    assert!(!video.playing() && !video.failed);
    assert_eq!(video.position, 0.0);
    assert!(video.frame().is_some());

    let (mut broken, sender, now) = playing();
    drop(sender);
    assert!(broken.advance(now));
    assert_eq!(broken.status(), "cannot play this video");
}

#[test]
fn discarding_pixels_stops_decoding_but_remembers_playback() {
    let (mut video, sender, now) = playing();
    sender.send(frame()).unwrap();
    video.advance(now);
    let position = video.position;
    assert!(video.discard_pixels());
    assert!(video.playing() && video.stream.is_none());
    assert_eq!(video.position, position);
    assert!(sender.send(frame()).is_err());
}

#[test]
fn frames_are_capped_and_keep_their_shape() {
    assert_eq!(frame_pixels(Size::new(10, 5), terminal()), (80, 80));
    assert_eq!(frame_pixels(Size::new(160, 20), terminal()), (640, 160));
    assert_eq!(clock(125.9), "2:05");
}

/// Needs ffmpeg, which CI images do not have.
#[test]
#[ignore = "requires ffmpeg"]
fn a_real_video_plays_to_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clip one.mp4");
    let made = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .arg("testsrc=duration=1:size=320x180:rate=30")
        .arg(&path)
        .status()
        .unwrap();
    assert!(made.success());
    let (image, seconds) = poster(&path).unwrap();
    assert_eq!((image.width(), image.height()), (320, 180));
    assert!((seconds.unwrap() - 1.0).abs() < 0.1);

    let mut video = Video::new();
    let mut now = Instant::now();
    video.set_on_screen(true);
    video.play(&path, Size::new(40, 11), terminal(), now);
    let mut shown = 0;
    let deadline = Instant::now() + Duration::from_secs(10);
    while video.playing() && Instant::now() < deadline {
        if video.advance(now) && video.playing() {
            shown += 1;
        }
        now += FRAME_TIME;
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!video.playing() && !video.failed);
    assert!((14..=16).contains(&shown), "{shown} frames");
}
