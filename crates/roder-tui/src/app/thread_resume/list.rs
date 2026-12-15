use std::cmp::Reverse;
use std::collections::HashSet;
use std::path::Path;

use roder_protocol::{JsonRpcRequest, Thread, ThreadListParams, ThreadListResult};

use crate::app::{AppClient, decode_response};

/// A daemon may share its thread store with several projects. A project can
/// have no hits on the first page even though it has older conversations.
pub(in crate::app) async fn threads_list(
    client: &impl AppClient,
    project: Option<&str>,
) -> anyhow::Result<Vec<Thread>> {
    list_pages(client, project, project.is_some()).await
}

pub(in crate::app) async fn all_threads(client: &impl AppClient) -> anyhow::Result<Vec<Thread>> {
    list_pages(client, None, true).await
}

async fn list_pages(
    client: &impl AppClient,
    project: Option<&str>,
    paginate: bool,
) -> anyhow::Result<Vec<Thread>> {
    let mut cursor = None;
    let mut seen = HashSet::new();
    let mut threads = Vec::new();
    loop {
        let response = client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(serde_json::json!("thread/list")),
                method: "thread/list".into(),
                params: Some(serde_json::to_value(ThreadListParams {
                    limit: Some(100),
                    cursor,
                })?),
            })
            .await;
        let page = decode_response::<ThreadListResult>(response)?;
        threads.extend(
            page.data
                .into_iter()
                .filter(|thread| visible(thread, project)),
        );
        // The terminal's unscoped recent-thread picker uses one page.
        let Some(next) = page.next_cursor.filter(|_| paginate) else {
            break;
        };
        anyhow::ensure!(seen.insert(next.clone()), "thread/list repeated its cursor");
        cursor = Some(next);
    }
    threads.sort_by_key(|thread| Reverse(thread.updated_at));
    // Offset-based pages can overlap if a thread changes while loading.
    seen.clear();
    threads.retain(|thread| seen.insert(thread.id.clone()));
    Ok(threads)
}

fn visible(thread: &Thread, project: Option<&str>) -> bool {
    if project.is_some_and(|cwd| Path::new(cwd) != Path::new(&thread.cwd)) {
        return false;
    }
    let named = thread
        .name
        .as_deref()
        .is_some_and(|name| !name.trim().is_empty());
    let preview = thread.preview.trim();
    // New threads start out with an automatically generated placeholder.
    // The workspace already shows these as live threads while they're open.
    if project.is_some()
        && !named
        && thread.message_count == Some(0)
        && thread.status.active_turn_id.is_none()
        && preview == "Untitled thread"
    {
        return false;
    }
    named || !preview.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::test_thread_with_items;

    #[test]
    fn filters_by_exact_project_path_and_skips_blank_stubs() {
        let mut thread = test_thread_with_items("test", vec![]);
        thread.cwd = "/repo/a/".into();
        thread.preview = "Untitled thread".into();
        thread.message_count = Some(0);
        assert!(!visible(&thread, Some("/repo/a")));
        assert!(visible(&thread, None));
        thread.message_count = Some(1);
        assert!(visible(&thread, Some("/repo/a")));
        assert!(!visible(&thread, Some("/repo")));
        assert!(!visible(&thread, Some("/other/a")));
        assert!(!visible(&thread, Some("/repo/ab")));
    }
}
