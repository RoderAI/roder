//! Videos in `view_image`: the model receives a contact sheet of evenly spaced frames.

use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use roder_api::media::video::{FFMPEG_MISSING, ffmpeg_input};
use roder_api::tools::{ToolCall, ToolResult};
use serde::Deserialize;
use serde_json::json;
use tokio::process::Command;

use crate::backend::WorkspaceBackend;
use crate::files::result;
use crate::view_image::build_image_tool_result;

const TIMEOUT: Duration = Duration::from_secs(30);
const COLUMNS: usize = 3;
const FRAMES: usize = COLUMNS * COLUMNS;
/// Longest side of one frame in the sheet.
const FRAME_SIZE: usize = 480;

#[derive(Debug, Default)]
struct VideoInfo {
    seconds: f64,
    width: u32,
    height: u32,
}

pub(crate) async fn view_video(
    backend: &dyn WorkspaceBackend,
    call: ToolCall,
    path: &str,
) -> anyhow::Result<ToolResult> {
    let Some((display, file)) = backend.local_file(path).await? else {
        return Ok(failed(
            call,
            path,
            "videos can only be viewed on this machine",
        ));
    };
    let info = match probe(&file).await {
        Ok(info) => info,
        Err(error) => return Ok(failed(call, &display, &error.to_string())),
    };
    let times = sample_times(info.seconds);
    let sheet = match run("ffmpeg", sheet_args(&file, &times)).await {
        Ok(sheet) if !sheet.is_empty() => sheet,
        Ok(_) => return Ok(failed(call, &display, "no frames could be decoded")),
        Err(error) => return Ok(failed(call, &display, &error.to_string())),
    };
    let mut result = build_image_tool_result(call, display.clone(), &sheet, "image/jpeg");
    if !result.is_error {
        let times = times
            .iter()
            .map(|time| format!("{time:.1}"))
            .collect::<Vec<_>>()
            .join(", ");
        result.text = format!(
            "Viewing video {display} ({:.1} s, {}x{}). The attached \
             image is a contact sheet of its frames, left to right then top to bottom, at these \
             seconds: {times}.",
            info.seconds, info.width, info.height
        );
    }
    Ok(result)
}

fn failed(call: ToolCall, path: &str, reason: &str) -> ToolResult {
    result(
        call,
        format!("could not view video {path}: {reason}"),
        json!({ "path": path }),
        true,
    )
}

async fn probe(file: &Path) -> anyhow::Result<VideoInfo> {
    #[derive(Deserialize)]
    struct Probe {
        #[serde(default)]
        streams: Vec<Stream>,
        format: Option<Format>,
    }
    #[derive(Deserialize)]
    struct Stream {
        width: u32,
        height: u32,
    }
    #[derive(Deserialize)]
    struct Format {
        duration: Option<String>,
    }
    let mut args: Vec<OsString> = [
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=width,height:format=duration",
        "-of",
        "json",
    ]
    .map(Into::into)
    .into();
    args.extend(ffmpeg_input(file, None));
    let probe: Probe = serde_json::from_slice(&run("ffprobe", args).await?)?;
    let stream = probe
        .streams
        .first()
        .ok_or_else(|| anyhow::anyhow!("it has no video stream"))?;
    Ok(VideoInfo {
        seconds: probe
            .format
            .and_then(|format| format.duration?.parse().ok())
            .filter(|seconds: &f64| seconds.is_finite() && *seconds > 0.0)
            .unwrap_or_default(),
        width: stream.width,
        height: stream.height,
    })
}

/// Midpoints of equal slices, which avoids blank first frames and seeking past the end.
fn sample_times(seconds: f64) -> Vec<f64> {
    if seconds < 0.5 {
        return vec![0.0];
    }
    (0..FRAMES)
        .map(|index| (index as f64 + 0.5) * seconds / FRAMES as f64)
        .collect()
}

/// Opens the file once per frame and seeks, so a long video costs no more than a short one.
fn sheet_args(file: &Path, times: &[f64]) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["-v", "error", "-nostdin"].map(Into::into).into();
    let mut filter = String::new();
    for (index, time) in times.iter().enumerate() {
        args.extend(ffmpeg_input(file, Some(*time)));
        filter.push_str(&format!(
            "[{index}:v:0]trim=end_frame=1,setpts=PTS-STARTPTS,scale=trunc(iw*sar/2)*2:ih,\
             setsar=1,scale={FRAME_SIZE}:{FRAME_SIZE}:force_original_aspect_ratio=decrease:\
             force_divisible_by=2,format=yuvj420p[f{index}];"
        ));
    }
    for index in 0..times.len() {
        filter.push_str(&format!("[f{index}]"));
    }
    let columns = COLUMNS.min(times.len());
    let rows = times.len().div_ceil(COLUMNS);
    filter.push_str(&format!(
        "concat=n={},tile={columns}x{rows}:padding=4[sheet]",
        times.len()
    ));
    args.extend(["-filter_complex".into(), filter.into()]);
    args.extend(
        [
            "-map",
            "[sheet]",
            "-frames:v",
            "1",
            "-q:v",
            "4",
            "-f",
            "mjpeg",
            "pipe:1",
        ]
        .map(OsString::from),
    );
    args
}

async fn run(program: &str, args: Vec<OsString>) -> anyhow::Result<Vec<u8>> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(TIMEOUT, output)
        .await
        .map_err(|_| anyhow::anyhow!("{program} timed out"))?
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => anyhow::anyhow!(FFMPEG_MISSING),
            _ => anyhow::anyhow!("{program} failed to start: {error}"),
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = stderr.lines().last().unwrap_or("unknown error").trim();
        anyhow::bail!("{program}: {reason}");
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_spread_over_the_video_and_stay_inside_it() {
        assert_eq!(sample_times(0.0), [0.0]);
        let times = sample_times(9.0);
        assert_eq!(times.len(), FRAMES);
        assert_eq!((times[0], times[8]), (0.5, 8.5));
    }

    /// Needs ffmpeg, which CI images do not have.
    #[tokio::test]
    #[ignore = "requires ffmpeg"]
    async fn a_real_video_becomes_a_contact_sheet_and_a_playlist_is_refused() {
        let dir = std::env::temp_dir().join(format!("roder-view-video-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("clip one.mp4");
        let made = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc=duration=2:size=320x180:rate=10")
            .arg(&video)
            .status()
            .unwrap();
        assert!(made.success());

        let info = probe(&video).await.unwrap();
        assert_eq!((info.width, info.height), (320, 180));
        assert!((info.seconds - 2.0).abs() < 0.2);
        let sheet = run("ffmpeg", sheet_args(&video, &sample_times(info.seconds)))
            .await
            .unwrap();
        assert!(sheet.starts_with(&[0xFF, 0xD8]));

        let playlist = dir.join("disguised.mp4");
        std::fs::write(
            &playlist,
            "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\nclip one.mp4\n#EXT-X-ENDLIST\n",
        )
        .unwrap();
        assert!(probe(&playlist).await.is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
