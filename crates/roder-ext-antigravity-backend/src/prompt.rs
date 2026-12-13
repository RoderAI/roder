//! ACP `session/prompt` content blocks for Roder user messages.
use anyhow::{Context, ensure};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use roder_api::transcript::{InputImage, UserMessage};
use serde_json::{Value, json};

/// Whether the agent's `initialize` response accepts image prompt blocks.
pub(crate) fn supports_images(capabilities: &Value) -> bool {
    capabilities.pointer("/agentCapabilities/promptCapabilities/image") == Some(&json!(true))
}

pub(crate) fn blocks(message: &UserMessage) -> anyhow::Result<Vec<Value>> {
    let mut blocks = Vec::with_capacity(message.images.len() + 1);
    if !message.text.is_empty() || message.images.is_empty() {
        blocks.push(json!({"type": "text", "text": message.text}));
    }
    for image in &message.images {
        let (mime, data) = image
            .image_url
            .strip_prefix("data:")
            .and_then(|url| url.split_once(";base64,"))
            .context("Antigravity images must be inline base64 data URLs")?;
        ensure!(valid_mime(mime), "invalid Antigravity image MIME type");
        ensure!(
            !data.is_empty() && STANDARD.decode(data).is_ok(),
            "invalid Antigravity image base64"
        );
        blocks.push(json!({"type": "image", "mimeType": mime, "data": data}));
    }
    Ok(blocks)
}

pub(crate) fn valid_mime(mime: &str) -> bool {
    mime.starts_with("image/")
        && mime.len() > "image/".len()
        && mime
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/+.-".contains(&byte))
}

/// Inverse of [`blocks`] for a replayed ACP `image` content block.
pub(crate) fn image_from_block(block: &Value) -> Option<InputImage> {
    if block["type"] != "image" {
        return None;
    }
    let mime = block["mimeType"].as_str().filter(|mime| valid_mime(mime))?;
    let data = block["data"].as_str().filter(|data| !data.is_empty())?;
    Some(InputImage {
        image_url: format!("data:{mime};base64,{data}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replayed_image_blocks_round_trip_to_data_urls() {
        let block = json!({"type": "image", "mimeType": "image/png", "data": "aGVsbG8="});
        assert_eq!(
            image_from_block(&block).unwrap().image_url,
            "data:image/png;base64,aGVsbG8="
        );
        assert!(image_from_block(&json!({"type": "text", "text": "x"})).is_none());
        assert!(
            image_from_block(&json!({"type": "image", "mimeType": "text/html", "data": "x"}))
                .is_none()
        );
    }

    #[test]
    fn maps_text_and_inline_images_to_acp_blocks() {
        let message = UserMessage::with_images(
            "what is this?",
            vec![InputImage {
                image_url: "data:image/png;base64,aGVsbG8=".into(),
            }],
        );
        assert_eq!(
            blocks(&message).unwrap(),
            [
                json!({"type": "text", "text": "what is this?"}),
                json!({"type": "image", "mimeType": "image/png", "data": "aGVsbG8="}),
            ]
        );
    }

    #[test]
    fn image_only_messages_skip_the_empty_text_block() {
        let message = UserMessage::with_images(
            "",
            vec![InputImage {
                image_url: "data:image/jpeg;base64,aGVsbG8=".into(),
            }],
        );
        assert_eq!(blocks(&message).unwrap().len(), 1);
        assert_eq!(
            blocks(&UserMessage::text("")).unwrap(),
            [json!({"type": "text", "text": ""})]
        );
    }

    #[test]
    fn rejects_remote_urls_and_bad_payloads() {
        let image = |url: &str| {
            UserMessage::with_images(
                "x",
                vec![InputImage {
                    image_url: url.into(),
                }],
            )
        };
        assert!(blocks(&image("https://example.com/a.png")).is_err());
        assert!(blocks(&image("data:text/plain;base64,aGVsbG8=")).is_err());
        assert!(blocks(&image("data:image/png;base64,!!!")).is_err());
    }

    #[test]
    fn reads_image_prompt_capability() {
        assert!(supports_images(
            &json!({"agentCapabilities": {"promptCapabilities": {"image": true}}})
        ));
        assert!(!supports_images(
            &json!({"agentCapabilities": {"promptCapabilities": {"image": false}}})
        ));
        assert!(!supports_images(&json!({})));
    }
}
