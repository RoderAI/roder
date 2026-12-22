//! Shared rules for handing a local video to ffmpeg.

use std::ffi::OsString;
use std::path::Path;

const EXTENSIONS: [&str; 7] = ["mp4", "m4v", "mov", "webm", "mkv", "avi", "3gp"];

/// Self-contained formats only. Playlists (HLS, concat) can name other files and URLs.
const FORMATS: &str = "mov,matroska,webm,avi,gif";

/// Shown when ffmpeg or ffprobe is not on `PATH`.
pub const FFMPEG_MISSING: &str = "install ffmpeg to view videos";

pub fn is_video_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// Input arguments for ffmpeg or ffprobe. Videos are untrusted, so only local files in known
/// container formats are opened. `path` must be absolute.
pub fn ffmpeg_input(path: &Path, start_seconds: Option<f64>) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["-protocol_whitelist", "file,pipe", "-format_whitelist"]
        .map(Into::into)
        .into();
    args.push(FORMATS.into());
    if let Some(start) = start_seconds {
        args.extend(["-ss".into(), format!("{start:.3}").into()]);
    }
    // The prefix stops a file name from being read as an option or another protocol.
    let mut input = OsString::from("file:");
    input.push(path);
    args.extend(["-i".into(), input]);
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn videos_are_recognized_by_extension() {
        for path in ["/a.mp4", "/a.MOV", "/a b.webm"] {
            assert!(is_video_path(Path::new(path)), "{path}");
        }
        for path in ["/a.png", "/a.gif", "/a.m3u8", "/mp4", "/a.mp4.txt"] {
            assert!(!is_video_path(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn input_is_restricted_before_the_file_is_named() {
        let args = ffmpeg_input(Path::new("/-i http.mp4"), Some(1.5));
        let text = args
            .iter()
            .map(|arg| arg.to_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            text,
            [
                "-protocol_whitelist",
                "file,pipe",
                "-format_whitelist",
                FORMATS,
                "-ss",
                "1.500",
                "-i",
                "file:/-i http.mp4"
            ]
        );
    }
}
