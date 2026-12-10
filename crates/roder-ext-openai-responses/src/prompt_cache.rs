use roder_api::catalog::{PROVIDER_CODEX, PROVIDER_OPENAI};
use roder_api::inference::AgentInferenceRequest;
use std::time::Duration;

/// The early end of the documented retention range for this Responses route.
/// Older models may use in-memory retention depending on organization policy.
/// <https://developers.openai.com/api/docs/guides/prompt-caching>
pub fn prompt_cache_lifetime(provider: &str, request: &AgentInferenceRequest) -> Option<Duration> {
    if !matches!(provider, PROVIDER_OPENAI | PROVIDER_CODEX) {
        return None;
    }
    let model = request.model.model.as_str();
    let extended = model.starts_with("gpt-6")
        || model.starts_with("gpt-5.6")
        || model.starts_with("gpt-5.5")
        || (provider == PROVIDER_OPENAI
            && request.runtime.prompt_cache_retention.as_deref() == Some("24h"));
    Some(Duration::from_secs(if extended { 1800 } else { 300 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeout_tracks_model_and_forwarded_retention() {
        let mut request = crate::tests::request();
        for (model, provider, retention, seconds) in [
            ("gpt-5.4", "openai", None, Some(300)),
            ("gpt-5.4", "openai", Some("24h"), Some(1800)),
            ("gpt-5.4", "codex", Some("24h"), Some(300)),
            ("gpt-5.5", "openai", None, Some(1800)),
            ("gpt-6.2-sol", "codex", None, Some(1800)),
            ("gpt-6.2-sol", "custom", None, None),
        ] {
            request.model.model = model.into();
            request.runtime.prompt_cache_retention = retention.map(str::to_owned);
            assert_eq!(
                prompt_cache_lifetime(provider, &request).map(|d| d.as_secs()),
                seconds
            );
        }
    }
}
