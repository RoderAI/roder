use base64::Engine;
use roder_api::media::{
    MediaArtifact, MediaDimensions, MediaGenerationOutput, MediaGenerationResponse, MediaKind,
    data_url,
};
use roder_api::tools::{ToolCall, ToolExecutionContext, ToolExecutor, ToolResult, ToolSpec};
use serde::Deserialize;
use serde_json::json;
use time::OffsetDateTime;

use crate::registration::ToolRegistrar;

pub(crate) fn register(registrar: &mut ToolRegistrar<'_>) -> anyhow::Result<()> {
    registrar
        .register(GenerateImageTool)?
        .register(GenerateVideoTool)?
        .register(DescribeMediaTool)?
        .register(AttachMediaTool)?;
    Ok(())
}

#[derive(Debug)]
struct GenerateImageTool;

#[derive(Debug)]
struct GenerateVideoTool;

#[derive(Debug)]
struct DescribeMediaTool;

#[derive(Debug)]
struct AttachMediaTool;

#[derive(Debug, Deserialize)]
struct GenerateArgs {
    prompt: String,
    #[serde(default)]
    model: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ArtifactArg {
    artifact: MediaArtifact,
}

#[async_trait::async_trait]
impl ToolExecutor for GenerateImageTool {
    fn spec(&self) -> ToolSpec {
        media_tool_spec(
            "media_generate_image",
            "Generates a deterministic offline image artifact for tests.",
        )
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let args = parse::<GenerateArgs>(&call)?;
        let response = fake_response(
            &args.prompt,
            args.model.as_deref(),
            MediaKind::Image,
            "image/png",
            "iVBORw0KGgo=",
            Some(MediaDimensions {
                width: 1,
                height: 1,
            }),
            None,
        );
        Ok(result(call, response, "generated image artifact"))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for GenerateVideoTool {
    fn spec(&self) -> ToolSpec {
        media_tool_spec(
            "media_generate_video",
            "Generates a deterministic offline video artifact for tests.",
        )
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let args = parse::<GenerateArgs>(&call)?;
        let response = fake_response(
            &args.prompt,
            args.model.as_deref(),
            MediaKind::Video,
            "video/mp4",
            "AAAAHGZ0eXBtcDQy",
            None,
            Some(1_000),
        );
        Ok(result(call, response, "generated video artifact"))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for DescribeMediaTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "media_describe".to_string(),
            description: "Returns metadata for a media artifact.".to_string(),
            parameters: artifact_schema(),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let args = parse::<ArtifactArg>(&call)?;
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            text: format!(
                "{} {} {} bytes",
                args.artifact.id, args.artifact.mime_type, args.artifact.byte_size
            ),
            data: json!({ "artifact": args.artifact }),
            is_error: false,
        })
    }
}

#[async_trait::async_trait]
impl ToolExecutor for AttachMediaTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "media_attach".to_string(),
            description: "Re-attach media bytes produced by media_generate_* as a later-turn \
                payload. To view an existing image file on disk, use view_image(path) instead."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "artifact": { "type": "object" },
                    "bytesBase64": { "type": "string" }
                },
                "required": ["artifact"],
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Args {
            artifact: MediaArtifact,
            #[serde(default)]
            bytes_base64: Option<String>,
        }
        let args = parse::<Args>(&call)?;
        // Missing bytes is the common misuse (the model has no raw base64 to
        // supply). Return actionable guidance instead of a hard error so it
        // does not count against the consecutive-tool-failure budget; point at
        // view_image for the real "look at an image file" workflow.
        let Some(bytes_base64) = args.bytes_base64.filter(|bytes| !bytes.is_empty()) else {
            return Ok(ToolResult {
                id: call.id,
                name: call.name,
                text: "media_attach needs raw base64 bytes from a prior media_generate_* call. \
                    To view an image file on disk, call view_image with its path instead."
                    .to_string(),
                data: json!({ "artifactId": args.artifact.id }),
                is_error: false,
            });
        };
        let url = data_url(&args.artifact.mime_type, &bytes_base64);
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            text: format!("attached media {}", args.artifact.id),
            data: json!({
                "attachment": {
                    "artifactId": args.artifact.id,
                    "mimeType": args.artifact.mime_type,
                    "dataUrl": url
                }
            }),
            is_error: false,
        })
    }
}

fn media_tool_spec(name: &str, description: &str) -> ToolSpec {
    ToolSpec {
        name: name.to_string(),
        description: description.to_string(),
        parameters: json!({
            "type": "object",
            "properties": {
                "prompt": { "type": "string" },
                "model": { "type": "string" },
                "outputPath": { "type": "string" }
            },
            "required": ["prompt"],
            "additionalProperties": false
        }),
    }
}

fn artifact_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "artifact": { "type": "object" }
        },
        "required": ["artifact"],
        "additionalProperties": false
    })
}

fn fake_response(
    prompt: &str,
    model: Option<&str>,
    kind: MediaKind,
    mime_type: &str,
    bytes_base64: &str,
    dimensions: Option<MediaDimensions>,
    duration_millis: Option<u64>,
) -> MediaGenerationResponse {
    let artifact = MediaArtifact {
        id: format!("media-{}", stable_id(prompt, mime_type)),
        kind,
        mime_type: mime_type.to_string(),
        dimensions,
        duration_millis,
        byte_size: base64::engine::general_purpose::STANDARD
            .decode(bytes_base64)
            .map(|bytes| bytes.len() as u64)
            .unwrap_or(0),
        provider: "fake-media".to_string(),
        prompt_hash: stable_id(prompt, mime_type),
        store_path: format!("memory://{}", stable_id(prompt, mime_type)),
        thumbnail_path: None,
        generation: None,
        created_at: OffsetDateTime::UNIX_EPOCH,
        roder_owned: true,
    };
    let preview = roder_api::media::MediaPreview {
        artifact_id: artifact.id.clone(),
        strategy: if artifact.kind == MediaKind::Image {
            roder_api::media::MediaPreviewStrategy::InlineImage
        } else {
            roder_api::media::MediaPreviewStrategy::MetadataOnly
        },
        thumbnail_path: None,
        fallback_label: format!("{} {}", artifact.provider, artifact.mime_type),
        warning: None,
    };
    MediaGenerationResponse {
        provider: "fake-media".to_string(),
        model: model.map(str::to_string),
        outputs: vec![MediaGenerationOutput {
            artifact,
            preview,
            revised_prompt: None,
        }],
        revised_prompt: None,
        provider_response_id: None,
        usage: None,
        watermark: None,
        safety: None,
        output_errors: Vec::new(),
    }
}

fn result(call: ToolCall, response: MediaGenerationResponse, text: &str) -> ToolResult {
    let artifact_ids: Vec<&str> = response
        .outputs
        .iter()
        .map(|output| output.artifact.id.as_str())
        .collect();
    let artifacts: Vec<&MediaArtifact> = response
        .outputs
        .iter()
        .map(|output| &output.artifact)
        .collect();
    let previews: Vec<&roder_api::media::MediaPreview> = response
        .outputs
        .iter()
        .map(|output| &output.preview)
        .collect();
    ToolResult {
        id: call.id,
        name: call.name,
        text: format!("{text}: {}", artifact_ids.join(", ")),
        data: json!({
            "mediaArtifacts": artifacts,
            "mediaPreviews": previews,
            "mediaGeneration": response,
        }),
        is_error: false,
    }
}

fn stable_id(prompt: &str, mime_type: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    prompt.hash(&mut hasher);
    mime_type.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn parse<T: for<'de> Deserialize<'de>>(call: &ToolCall) -> anyhow::Result<T> {
    serde_json::from_value(call.arguments.clone()).map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_api::policy_mode::PolicyMode;

    #[tokio::test]
    async fn fake_image_tool_returns_media_artifact_payload() {
        let mut registry = roder_api::tools::ToolRegistry::default();
        register(&mut ToolRegistrar::new(&mut registry)).unwrap();
        let tool = registry.get("media_generate_image").unwrap();
        let result = tool
            .execute(
                ToolExecutionContext::new("thread", "turn", PolicyMode::Default),
                ToolCall {
                    id: "call".to_string(),
                    name: "media_generate_image".to_string(),
                    arguments: json!({ "prompt": "tiny" }),
                    raw_arguments: "{}".to_string(),
                    thread_id: "thread".to_string(),
                    turn_id: "turn".to_string(),
                },
            )
            .await
            .unwrap();

        assert_eq!(result.data["mediaArtifacts"][0]["kind"], "image");
        assert_eq!(result.data["mediaPreviews"][0]["strategy"], "inlineImage");
        assert_eq!(result.data["mediaGeneration"]["provider"], "fake-media");
    }

    async fn attach(arguments: serde_json::Value) -> ToolResult {
        AttachMediaTool
            .execute(
                ToolExecutionContext::new("thread", "turn", PolicyMode::Default),
                ToolCall {
                    id: "call".to_string(),
                    name: "media_attach".to_string(),
                    arguments,
                    raw_arguments: "{}".to_string(),
                    thread_id: "thread".to_string(),
                    turn_id: "turn".to_string(),
                },
            )
            .await
            .unwrap()
    }

    fn sample_artifact() -> serde_json::Value {
        json!({
            "id": "media-1",
            "kind": "image",
            "mimeType": "image/png",
            "byteSize": 0,
            "provider": "fake-media",
            "promptHash": "hash",
            "storePath": "memory://media-1",
            "createdAt": "1970-01-01T00:00:00Z"
        })
    }

    #[tokio::test]
    async fn media_attach_without_bytes_redirects_instead_of_failing() {
        // The documented failure trap: the model has no raw base64 to supply.
        // It must not count as a tool failure and should point at view_image.
        let result = attach(json!({ "artifact": sample_artifact() })).await;
        assert!(!result.is_error);
        assert!(result.text.contains("view_image"));
    }

    #[tokio::test]
    async fn media_attach_with_bytes_builds_data_url() {
        let result = attach(json!({
            "artifact": sample_artifact(),
            "bytesBase64": "aVZCT1J3MEtHZ28="
        }))
        .await;
        assert!(!result.is_error);
        assert!(
            result.data["attachment"]["dataUrl"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
    }
}
