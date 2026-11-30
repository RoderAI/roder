mod server;

use roder_api::memory::{MemoryQuery, MemoryRecord, MemoryScope, MemoryStore};
use roder_ext_honcho::{HonchoMemoryConfig, HonchoMemoryStore};
use serde_json::json;
use time::OffsetDateTime;

use server::spawn_mock;

fn record(text: &str, scope: MemoryScope) -> MemoryRecord {
    MemoryRecord {
        id: None,
        scope,
        text: text.to_string(),
        content_hash: None,
        metadata: json!({ "origin": "mock-test" }),
        usage: None,
        deleted: false,
        created_at: OffsetDateTime::now_utc(),
        updated_at: OffsetDateTime::now_utc(),
    }
}

fn query(text: &str, scope: Option<MemoryScope>, include_global: bool) -> MemoryQuery {
    MemoryQuery {
        scope,
        text: text.to_string(),
        limit: 5,
        include_global,
        provider_id: None,
        model: None,
    }
}

fn store_config(base_url: String, peer_id: &str, session_id: Option<&str>) -> HonchoMemoryConfig {
    HonchoMemoryConfig {
        api_key: "test-key".to_string(),
        base_url,
        workspace_id: "ws-test".to_string(),
        peer_id: peer_id.to_string(),
        session_id: session_id.map(str::to_string),
    }
}

#[tokio::test]
async fn honcho_store_lifecycle_against_mock_server() {
    let (base_url, _state, server) = spawn_mock().await;
    let store = HonchoMemoryStore::new(store_config(base_url, "roder-memory", None));
    let workspace_scope = MemoryScope::Workspace("w1".to_string());

    let global_id = store
        .put(record(
            "global fact about gravel cycling",
            MemoryScope::Global,
        ))
        .await
        .unwrap();
    let alpha_id = store
        .put(record("alpha deadline is friday", workspace_scope.clone()))
        .await
        .unwrap();
    store
        .put(record("note about lunch", workspace_scope.clone()))
        .await
        .unwrap();
    assert!(global_id.starts_with("roder-memory-global/"));
    assert!(alpha_id.starts_with("roder-memory-workspace-w1/"));

    let fetched = store.get(&alpha_id).await.unwrap().unwrap();
    assert_eq!(fetched.text, "alpha deadline is friday");
    assert_eq!(fetched.scope, workspace_scope);
    assert_eq!(fetched.metadata, json!({ "origin": "mock-test" }));

    let results = store
        .search(query("deadline", Some(workspace_scope.clone()), false))
        .await
        .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].record.id.as_deref(), Some(alpha_id.as_str()));
    assert!(results[0].citation.is_some());

    let results = store
        .search(query("gravel", Some(workspace_scope.clone()), true))
        .await
        .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].record.scope, MemoryScope::Global);

    let mut updated = record("alpha deadline moved to monday", workspace_scope.clone());
    updated.id = Some(alpha_id.clone());
    let new_id = store.put(updated).await.unwrap();
    assert_ne!(new_id, alpha_id);
    let via_old_id = store.get(&alpha_id).await.unwrap().unwrap();
    assert_eq!(via_old_id.text, "alpha deadline moved to monday");
    assert!(!via_old_id.deleted);
    assert_eq!(via_old_id.id.as_deref(), Some(new_id.as_str()));

    let results = store
        .search(query("deadline", Some(workspace_scope.clone()), false))
        .await
        .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].record.id.as_deref(), Some(new_id.as_str()));

    store.delete(&alpha_id).await.unwrap();
    assert!(
        store
            .search(query("deadline", Some(workspace_scope.clone()), false))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(store.get(&new_id).await.unwrap().unwrap().deleted);

    let listed = store.list(Some(workspace_scope.clone()), 10).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].text, "note about lunch");

    let all = store.list(None, 10).await.unwrap();
    let texts: Vec<&str> = all.iter().map(|record| record.text.as_str()).collect();
    assert_eq!(all.len(), 2);
    assert!(texts.contains(&"note about lunch"));
    assert!(texts.contains(&"global fact about gravel cycling"));

    let results = store
        .search(query("", Some(workspace_scope), true))
        .await
        .unwrap();
    let texts: Vec<&str> = results
        .iter()
        .map(|result| result.record.text.as_str())
        .collect();
    assert_eq!(results.len(), 2);
    assert!(texts.contains(&"note about lunch"));
    assert!(texts.contains(&"global fact about gravel cycling"));

    server.abort();
}

#[tokio::test]
async fn peers_sharing_a_workspace_do_not_read_each_other() {
    let (base_url, _state, server) = spawn_mock().await;
    let store_a = HonchoMemoryStore::new(store_config(base_url.clone(), "peer-a", None));
    let store_b = HonchoMemoryStore::new(store_config(base_url, "peer-b", None));
    let scope = MemoryScope::Project("project".to_string());

    let a_id = store_a
        .put(record("peer a launch checklist", scope.clone()))
        .await
        .unwrap();

    assert!(
        store_b
            .search(query("launch", Some(scope.clone()), false))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        store_b
            .list(Some(scope.clone()), 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(store_b.get(&a_id).await.unwrap().is_none());

    assert_eq!(
        store_a
            .search(query("launch", Some(scope.clone()), false))
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(store_a.list(Some(scope), 10).await.unwrap().len(), 1);
    assert!(store_a.get(&a_id).await.unwrap().is_some());

    server.abort();
}

#[tokio::test]
async fn peer_isolation_holds_when_server_ignores_peer_filter() {
    let (base_url, state, server) = spawn_mock().await;
    state.lock().unwrap().ignore_peer_filter = true;
    let store_a = HonchoMemoryStore::new(store_config(base_url.clone(), "peer-a", None));
    let store_b = HonchoMemoryStore::new(store_config(base_url, "peer-b", None));
    let scope = MemoryScope::Project("project".to_string());

    let a_id = store_a
        .put(record("peer a launch checklist", scope.clone()))
        .await
        .unwrap();

    assert!(
        store_b
            .search(query("launch", Some(scope.clone()), false))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        store_b
            .list(Some(scope.clone()), 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(store_b.list(None, 10).await.unwrap().is_empty());
    assert!(
        store_b
            .search(query("", Some(scope.clone()), true))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(store_b.get(&a_id).await.unwrap().is_none());

    assert_eq!(
        store_a
            .search(query("launch", Some(scope.clone()), false))
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(store_a.list(Some(scope), 10).await.unwrap().len(), 1);

    server.abort();
}

#[tokio::test]
async fn pinned_session_routes_all_scopes_to_one_session() {
    let (base_url, state, server) = spawn_mock().await;
    let store = HonchoMemoryStore::new(store_config(
        base_url,
        "roder-memory",
        Some("pinned-session"),
    ));

    let global_id = store
        .put(record("pinned global", MemoryScope::Global))
        .await
        .unwrap();
    let thread_id = store
        .put(record(
            "pinned thread",
            MemoryScope::Thread("t1".to_string()),
        ))
        .await
        .unwrap();
    assert!(global_id.starts_with("pinned-session/"));
    assert!(thread_id.starts_with("pinned-session/"));
    {
        let sessions = &state.lock().unwrap().sessions;
        assert_eq!(sessions.len(), 1);
        assert!(sessions.contains_key("pinned-session"));
    }

    let results = store
        .search(query(
            "pinned",
            Some(MemoryScope::Thread("t1".to_string())),
            false,
        ))
        .await
        .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].record.id.as_deref(), Some(thread_id.as_str()));
    assert_eq!(store.list(None, 10).await.unwrap().len(), 2);

    server.abort();
}
