//! agy's `session/load` replays only the text of past prompts. It keeps the
//! uploaded images in its per-session brain directory, so restore them from
//! there onto the replayed user messages.
use std::io::BufRead;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use roder_api::backend::{BackendHistoryItem, BackendThreadSnapshot};
use roder_api::transcript::InputImage;
use serde_json::Value;

use crate::prompt;

const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

pub(crate) fn brain_root() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(".gemini").join("antigravity-cli").join("brain"))
}

struct Upload {
    request: String,
    media: Vec<(String, PathBuf)>,
}

/// Best effort: a missing or unreadable transcript leaves the snapshot as is.
pub(crate) fn restore(snapshot: &mut BackendThreadSnapshot, root: &Path, session_id: &str) {
    if session_id.is_empty()
        || !session_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return;
    }
    let session = root.join(session_id);
    let Ok(allowed) = std::fs::canonicalize(session.join(".user_uploaded")) else {
        return;
    };
    let uploads = transcript_uploads(&session);
    let mut users = snapshot
        .turns
        .iter_mut()
        .flat_map(|turn| turn.items.iter_mut())
        .filter_map(|item| match item {
            BackendHistoryItem::User { text, images, .. } if images.is_empty() => {
                Some((text.trim().to_owned(), images))
            }
            _ => None,
        });
    // Uploads and replayed prompts share an order; match each upload to the
    // next prompt with the same text so skipped steps cannot shift images.
    for upload in uploads {
        let Some((_, images)) = users.find(|(text, _)| *text == upload.request) else {
            break;
        };
        images.extend(
            upload
                .media
                .iter()
                .filter_map(|(mime, path)| read_image(&allowed, mime, path)),
        );
    }
}

fn transcript_uploads(session: &Path) -> Vec<Upload> {
    let logs = session.join(".system_generated").join("logs");
    let Ok(file) = std::fs::File::open(logs.join("transcript_full.jsonl"))
        .or_else(|_| std::fs::File::open(logs.join("transcript.jsonl")))
    else {
        return Vec::new();
    };
    std::io::BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_str::<Value>(&line).ok())
        .filter(|step| step["type"] == "USER_INPUT")
        .filter_map(|step| {
            let media = step["media"]
                .as_array()?
                .iter()
                .filter_map(|media| {
                    Some((
                        media["mime_type"].as_str()?.to_owned(),
                        PathBuf::from(media["uri"].as_str()?),
                    ))
                })
                .collect::<Vec<_>>();
            if media.is_empty() {
                return None;
            }
            let content = step["content"].as_str()?;
            let request = content
                .split_once("<USER_REQUEST>")
                .and_then(|(_, rest)| rest.split_once("</USER_REQUEST>"))
                .map_or(content, |(request, _)| request);
            Some(Upload {
                request: request.trim().to_owned(),
                media,
            })
        })
        .collect()
}

fn read_image(allowed: &Path, mime: &str, path: &Path) -> Option<InputImage> {
    if !prompt::valid_mime(mime) {
        return None;
    }
    let path = std::fs::canonicalize(path).ok()?;
    let metadata = std::fs::metadata(&path).ok()?;
    if !path.starts_with(allowed) || !metadata.is_file() || metadata.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let data = STANDARD.encode(std::fs::read(&path).ok()?);
    Some(InputImage {
        image_url: format!("data:{mime};base64,{data}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_api::backend::BackendHistoryTurn;
    use serde_json::json;

    fn user(text: &str) -> BackendHistoryItem {
        BackendHistoryItem::User {
            id: text.into(),
            text: text.into(),
            images: Vec::new(),
        }
    }

    fn images(snapshot: &BackendThreadSnapshot) -> Vec<Vec<String>> {
        snapshot
            .turns
            .iter()
            .flat_map(|turn| &turn.items)
            .filter_map(|item| match item {
                BackendHistoryItem::User { images, .. } => {
                    Some(images.iter().map(|image| image.image_url.clone()).collect())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn restores_uploaded_images_onto_matching_replayed_prompts() {
        let root = tempfile::tempdir().unwrap();
        let session = root.path().join("abc-123");
        let uploaded = session.join(".user_uploaded");
        let logs = session.join(".system_generated").join("logs");
        std::fs::create_dir_all(&uploaded).unwrap();
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(uploaded.join("a.png"), b"hello").unwrap();
        let outside = root.path().join("secret.png");
        std::fs::write(&outside, b"secret").unwrap();
        let step = |request: &str, uri: &Path| {
            json!({
                "type": "USER_INPUT",
                "content": format!("<USER_REQUEST>\n{request}\n</USER_REQUEST>\n<ADDITIONAL_METADATA>x</ADDITIONAL_METADATA>"),
                "media": [{"mime_type": "image/png", "uri": uri}]
            })
            .to_string()
        };
        std::fs::write(
            logs.join("transcript.jsonl"),
            [
                json!({"type": "USER_INPUT", "content": "<USER_REQUEST>\nplain\n</USER_REQUEST>"})
                    .to_string(),
                json!({"type": "PLANNER_RESPONSE", "content": "ok"}).to_string(),
                step("what colour?", &uploaded.join("a.png")),
                step("leak", &outside),
            ]
            .join("\n"),
        )
        .unwrap();
        let mut snapshot = BackendThreadSnapshot::default();
        for text in ["plain", "what colour?", "leak"] {
            snapshot.turns.push(BackendHistoryTurn {
                usage: None,
                id: text.into(),
                status: "completed".into(),
                started_at: None,
                completed_at: None,
                items: vec![user(text)],
            });
        }
        restore(&mut snapshot, root.path(), "abc-123");
        assert_eq!(
            images(&snapshot),
            [
                vec![],
                vec!["data:image/png;base64,aGVsbG8=".to_owned()],
                vec![]
            ]
        );
        restore(&mut snapshot, root.path(), "../abc-123");
        restore(&mut snapshot, root.path(), "missing");
    }
}
