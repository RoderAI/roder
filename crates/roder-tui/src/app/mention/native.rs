use std::cmp::Reverse;
use std::collections::HashSet;

use roder_api::marketplace::MarketplaceInstallState;
use roder_protocol::{JsonRpcRequest, PluginListInstalledResult};

use super::{
    AppClient, MAX_NATIVE_MENTIONS, MentionCandidate, MentionKind, MentionMatch, MentionState,
    TuiApp, candidate_matches, matching,
};

impl<C: AppClient> TuiApp<C> {
    /// Read the connected server's catalog once when a new @ picker opens.
    /// A failed plugin request must leave file completions available.
    pub(super) async fn installed_plugin_mentions(&self) -> Vec<MentionCandidate> {
        let response = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(serde_json::json!("plugins/list_installed")),
                method: "plugins/list_installed".into(),
                params: None,
            })
            .await;
        let Ok(result) = crate::app::decode_response::<PluginListInstalledResult>(response) else {
            return Vec::new();
        };
        plugin_candidates(result)
    }
}

pub(super) fn plugin_candidates(result: PluginListInstalledResult) -> Vec<MentionCandidate> {
    let mut seen = HashSet::new();
    result
        .plugins
        .into_iter()
        .filter(|p| p.state == MarketplaceInstallState::Installed && !p.plugin_id.is_empty())
        .filter(|p| seen.insert(p.plugin_id.clone()))
        .map(|p| MentionCandidate {
            insert: format!("@{}", p.plugin_id),
            haystacks: vec![p.plugin_id.to_ascii_lowercase()],
            title: p.plugin_id,
            subtitle: Some(format!("Plugin · {}", p.marketplace_id)),
        })
        .collect()
}

impl MentionState {
    pub(super) fn reference_rows(
        &self,
        query: &str,
        files: Vec<MentionMatch>,
    ) -> Vec<MentionMatch> {
        let mut rows = candidate_matches(&self.plugins, query, MAX_NATIVE_MENTIONS);
        rows.extend(files);
        // Plugins lead on an empty query. Otherwise exact file hits should
        // outrank fuzzy plugin hits and vice versa. Preserve ties within groups.
        if !query.is_empty() {
            rows.sort_by_cached_key(|row| Reverse(matching::file_score(&row.title, query)));
        }
        let mut seen = HashSet::new();
        rows.retain(|row| seen.insert(row.insert.clone()));
        rows.truncate(MAX_NATIVE_MENTIONS);
        rows
    }
}

impl MentionMatch {
    pub(in crate::app) fn native_label(&self, kind: MentionKind) -> String {
        let (name, detail) = match (kind, &self.subtitle) {
            (MentionKind::File, None) => {
                let path = &self.title;
                let name = path.rsplit('/').next().unwrap_or(path);
                return format!("@{name}\nFile · {path}");
            }
            (_, Some(text)) => (self.title.as_str(), text.as_str()),
            (MentionKind::Skill, None) => (self.title.as_str(), "Skill"),
        };
        let detail = detail.split_whitespace().collect::<Vec<_>>().join(" ");
        format!("{}{name}\n{detail}", kind.sigil())
    }
}
