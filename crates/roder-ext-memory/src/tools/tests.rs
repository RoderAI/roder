use std::sync::Arc;

use roder_api::memory::{MemoryRecord, MemoryScope, MemoryStore};
use roder_api::tools::{ToolCall, ToolExecutionContext, ToolExecutor};
use serde_json::json;
use time::OffsetDateTime;

use crate::SqliteMemoryStore;

use super::{
    MAX_MEMORY_TEXT_BYTES, MemoryQueryTool, MemoryReadTool, MemorySaveTool, MemoryUpdateTool,
};

#[tokio::test]
async fn memory_query_response_format_includes_ids_and_bounds_text() {
    let store = Arc::new(test_store());
    let id = seed_memory(store.as_ref(), "sqlite memory ".repeat(80)).await;
    let tool = MemoryQueryTool {
        store,
        name: "memory_query",
    };

    let concise = tool
        .execute(
            context(),
            call("memory_query", json!({"query": "sqlite memory"})),
        )
        .await
        .unwrap();
    let detailed = tool
        .execute(
            context(),
            call(
                "memory_query",
                json!({"query": "sqlite memory", "response_format": "detailed"}),
            ),
        )
        .await
        .unwrap();

    assert_eq!(concise.data["response_format"], "concise");
    assert!(concise.text.contains(&id));
    assert!(concise.text.contains("..."));
    assert!(concise.text.len() < detailed.text.len());
    assert_eq!(detailed.data["response_format"], "detailed");
}

#[tokio::test]
async fn memory_read_response_format_controls_text() {
    let store = Arc::new(test_store());
    let id = seed_memory(store.as_ref(), "read memory ".repeat(80)).await;
    let tool = MemoryReadTool {
        store,
        name: "memory_read",
    };

    let concise = tool
        .execute(context(), call("memory_read", json!({"id": id})))
        .await
        .unwrap();
    let detailed = tool
        .execute(
            context(),
            call(
                "memory_read",
                json!({"id": id, "response_format": "detailed"}),
            ),
        )
        .await
        .unwrap();

    assert_eq!(concise.data["response_format"], "concise");
    assert!(concise.text.contains("..."));
    assert!(concise.text.len() < detailed.text.len());
    assert_eq!(detailed.data["response_format"], "detailed");
}

#[tokio::test]
async fn include_global_accepts_both_schema_and_legacy_camel_case_spelling() {
    let store = Arc::new(test_store());
    seed_global_memory(store.as_ref(), "the global launch codeword is heron").await;
    let tool = MemoryQueryTool {
        store,
        name: "memory_query",
    };

    for (label, arguments) in [
        (
            "include_global",
            json!({"query": "launch codeword", "scope": "project:p", "include_global": true}),
        ),
        (
            "includeGlobal",
            json!({"query": "launch codeword", "scope": "project:p", "includeGlobal": true}),
        ),
    ] {
        let result = tool
            .execute(context(), call("memory_query", arguments))
            .await
            .unwrap();
        assert!(
            result.text.contains("heron"),
            "{label}: scoped query did not fold in the global record: {}",
            result.text
        );
    }
}

#[tokio::test]
async fn memory_save_rejects_oversized_text() {
    let store = Arc::new(test_store());
    let tool = MemorySaveTool {
        store,
        name: "memory_save",
    };

    let error = tool
        .execute(
            context(),
            call(
                "memory_save",
                json!({"text": "x".repeat(MAX_MEMORY_TEXT_BYTES + 1)}),
            ),
        )
        .await
        .unwrap_err();

    assert!(error.to_string().contains("store a shorter"));
}

#[tokio::test]
async fn memory_save_rejects_blank_text() {
    let tool = MemorySaveTool {
        store: Arc::new(test_store()),
        name: "memory_save",
    };

    let error = tool
        .execute(context(), call("memory_save", json!({"text": " \n"})))
        .await
        .unwrap_err();

    assert!(error.to_string().contains("must not be empty"));
}

#[tokio::test]
async fn memory_update_rejects_oversized_text() {
    let store = Arc::new(test_store());
    let id = seed_memory(store.as_ref(), "small note".to_string()).await;
    let tool = MemoryUpdateTool {
        store,
        name: "memory_update",
    };

    let error = tool
        .execute(
            context(),
            call(
                "memory_update",
                json!({"id": id, "text": "x".repeat(MAX_MEMORY_TEXT_BYTES + 1)}),
            ),
        )
        .await
        .unwrap_err();

    assert!(error.to_string().contains("store a shorter"));
}

async fn seed_global_memory(store: &SqliteMemoryStore, text: &str) {
    let now = OffsetDateTime::now_utc();
    store
        .put(MemoryRecord {
            id: None,
            scope: MemoryScope::Global,
            text: text.to_string(),
            content_hash: None,
            metadata: json!({}),
            usage: None,
            deleted: false,
            created_at: now,
            updated_at: now,
        })
        .await
        .unwrap();
}

async fn seed_memory(store: &SqliteMemoryStore, text: String) -> String {
    let now = OffsetDateTime::now_utc();
    store
        .put(MemoryRecord {
            id: None,
            scope: MemoryScope::Project("p".to_string()),
            text,
            content_hash: None,
            metadata: json!({}),
            usage: None,
            deleted: false,
            created_at: now,
            updated_at: now,
        })
        .await
        .unwrap()
}

fn test_store() -> SqliteMemoryStore {
    let path = std::env::temp_dir().join(format!("roder-memory-{}.sqlite3", uuid::Uuid::new_v4()));
    SqliteMemoryStore::open(path).unwrap()
}

fn context() -> ToolExecutionContext {
    ToolExecutionContext::new(
        "thread-a",
        "turn-a",
        roder_api::policy_mode::PolicyMode::Default,
    )
}

fn call(name: &str, arguments: serde_json::Value) -> ToolCall {
    ToolCall {
        id: format!("call-{name}"),
        name: name.to_string(),
        raw_arguments: arguments.to_string(),
        arguments,
        thread_id: "thread-a".to_string(),
        turn_id: "turn-a".to_string(),
    }
}
