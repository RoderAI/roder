use std::sync::Arc;

use roder_api::knowledge::{
    KnowledgeKind, KnowledgeLinkRequest, KnowledgeSaveRequest, KnowledgeSource, KnowledgeStore,
    KnowledgeUpdateRequest,
};
use roder_api::tools::{ToolCall, ToolExecutionContext, ToolExecutor, ToolResult, ToolSpec};
use serde::Deserialize;
use serde_json::json;

use super::{parse, parse_link_type, parse_scope, parse_status, result};

#[derive(Debug, Deserialize)]
struct SaveArgs {
    kind: String,
    title: String,
    body: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UpdateArgs {
    id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    tags: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct IdArgs {
    id: String,
}

#[derive(Debug, Deserialize)]
struct LinkArgs {
    from: String,
    to: String,
    #[serde(rename = "type")]
    link_type: String,
    #[serde(default)]
    remove: bool,
}

pub(super) struct KnowledgeSaveTool {
    pub(super) store: Arc<dyn KnowledgeStore>,
}

pub(super) struct KnowledgeUpdateTool {
    pub(super) store: Arc<dyn KnowledgeStore>,
}

pub(super) struct KnowledgeDeleteTool {
    pub(super) store: Arc<dyn KnowledgeStore>,
}

pub(super) struct KnowledgeLinkTool {
    pub(super) store: Arc<dyn KnowledgeStore>,
}

#[async_trait::async_trait]
impl ToolExecutor for KnowledgeSaveTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "knowledge_save".to_string(),
            description: "Saves a new knowledge document (requirement, decision, research, runbook, memory narrative, artifact reference, or note).".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "description": "memory, requirement, decision, research, runbook, artifact, note, or a custom kind" },
                    "title": { "type": "string" },
                    "body": { "type": "string", "description": "Markdown body." },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "scope": { "type": "string", "description": "global, project, or project:<id>" }
                },
                "required": ["kind", "title", "body"],
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let args = parse::<SaveArgs>(&call)?;
        let doc = self
            .store
            .save(KnowledgeSaveRequest {
                scope: parse_scope(args.scope.as_deref(), &ctx),
                kind: KnowledgeKind::parse(&args.kind),
                title: args.title,
                tags: args.tags,
                body: args.body,
                source: KnowledgeSource::Agent,
            })
            .await?;
        Ok(result(
            call,
            format!("saved knowledge document {} ({})", doc.id, doc.slug),
            json!({ "document": doc.summary() }),
        ))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for KnowledgeUpdateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "knowledge_update".to_string(),
            description: "Updates a knowledge document; absent fields keep their current value. Writes a new revision.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "title": { "type": "string" },
                    "body": { "type": "string" },
                    "status": { "type": "string", "enum": ["active", "draft", "superseded", "archived"] },
                    "tags": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["id"],
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let args = parse::<UpdateArgs>(&call)?;
        let doc = self
            .store
            .update(KnowledgeUpdateRequest {
                id: args.id,
                title: args.title,
                body: args.body,
                status: args.status.as_deref().map(parse_status).transpose()?,
                tags: args.tags,
                source: KnowledgeSource::Agent,
            })
            .await?;
        Ok(result(
            call,
            format!(
                "updated knowledge document {} to revision {}",
                doc.id, doc.revision
            ),
            json!({ "document": doc.summary() }),
        ))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for KnowledgeDeleteTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "knowledge_delete".to_string(),
            description: "Archives a knowledge document. Archived documents leave lists and search but stay readable by id.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "id": { "type": "string" } },
                "required": ["id"],
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let args = parse::<IdArgs>(&call)?;
        let archived = self.store.archive(&args.id).await?;
        Ok(result(
            call,
            if archived {
                format!("archived knowledge document {}", args.id)
            } else {
                format!("knowledge document {} was not active", args.id)
            },
            json!({ "archived": archived }),
        ))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for KnowledgeLinkTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "knowledge_link".to_string(),
            description: "Adds or removes a typed link between two knowledge documents."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "from": { "type": "string" },
                    "to": { "type": "string" },
                    "type": { "type": "string", "enum": ["relates_to", "supersedes", "derived_from", "contradicts", "duplicates"] },
                    "remove": { "type": "boolean" }
                },
                "required": ["from", "to", "type"],
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let args = parse::<LinkArgs>(&call)?;
        let doc = self
            .store
            .set_link(KnowledgeLinkRequest {
                from: args.from.clone(),
                to: args.to.clone(),
                link_type: parse_link_type(&args.link_type)?,
                remove: args.remove,
            })
            .await?;
        Ok(result(
            call,
            format!(
                "{} link {} {} {}",
                if args.remove { "removed" } else { "set" },
                args.from,
                args.link_type,
                args.to
            ),
            json!({ "document": doc.summary() }),
        ))
    }
}
