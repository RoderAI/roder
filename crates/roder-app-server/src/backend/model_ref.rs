use roder_api::backend::BackendModel;
use roder_api::catalog::{built_in_providers, normalize_provider_id};
use roder_api::{
    BACKEND_ANTIGRAVITY, BACKEND_CLAUDE_CODE, BACKEND_CODEX, BACKEND_PI, ModelRef,
    is_built_in_backend, normalize_backend_id,
};

pub(super) fn backend_name(id: &str) -> &str {
    match id {
        "codex" => "Codex",
        "claude-code" => "Claude Code",
        "antigravity" => "Antigravity",
        "pi" => "Pi",
        other => other,
    }
}

pub(super) fn provider_display_name(provider_id: &str) -> String {
    let normalized = normalize_provider_id(provider_id);
    if let Some(entry) = built_in_providers()
        .iter()
        .find(|entry| entry.id == normalized)
    {
        return entry.name.to_owned();
    }
    match normalized.as_str() {
        "google" => "Google".into(),
        "openai" => "OpenAI".into(),
        "anthropic" => "Anthropic".into(),
        _ => normalized,
    }
}

pub(super) fn infer_antigravity_provider(model_id: &str) -> &'static str {
    let lower = model_id.trim().to_ascii_lowercase();
    if lower.starts_with("claude-") || lower.starts_with("claude_") || lower == "claude" {
        "anthropic"
    } else if lower.starts_with("gpt-") || lower.starts_with("gpt_") {
        "openai"
    } else {
        "google"
    }
}

pub(super) fn split_backend_model(
    backend_id: &str,
    raw_model: &str,
    catalog: &[BackendModel],
) -> (String, String) {
    let normalized_backend = normalize_backend_id(backend_id);
    let trimmed = raw_model.trim();
    if let Ok(model_ref) = ModelRef::parse(trimmed)
        && model_ref.backend == normalized_backend
    {
        return (model_ref.provider, model_ref.model_id);
    }
    if normalized_backend == BACKEND_PI
        && let Some((provider, id)) = trimmed.split_once('/')
        && !provider.trim().is_empty()
        && !id.trim().is_empty()
    {
        return (normalize_provider_id(provider), id.trim().to_owned());
    }
    if let Some(found) = catalog.iter().find(|model| model.id == trimmed) {
        return (normalize_provider_id(&found.provider), found.id.clone());
    }
    if let Some((provider, id)) = trimmed.split_once('/') {
        let normalized_provider = normalize_provider_id(provider);
        let id_trimmed = id.trim();
        if let Some(found) = catalog.iter().find(|model| {
            normalize_provider_id(&model.provider) == normalized_provider && model.id == id_trimmed
        }) {
            return (normalized_provider, found.id.clone());
        }
    }
    let fallback_provider = match normalized_backend.as_str() {
        BACKEND_CODEX => "openai".to_owned(),
        BACKEND_CLAUDE_CODE => "anthropic".to_owned(),
        BACKEND_ANTIGRAVITY => infer_antigravity_provider(trimmed).to_owned(),
        _ => normalized_backend,
    };
    (fallback_provider, trimmed.to_owned())
}

pub(super) fn wire_model(backend_id: &str, provider: &str, model_id: &str) -> String {
    let normalized_backend = normalize_backend_id(backend_id);
    let trimmed_id = model_id.trim();
    if normalized_backend == BACKEND_PI {
        let normalized_provider = normalize_provider_id(provider);
        if !normalized_provider.is_empty() {
            return format!("{normalized_provider}/{trimmed_id}");
        }
    }
    trimmed_id.to_owned()
}

pub(super) fn parse_backend_selection(
    backend_id: &str,
    backend: Option<String>,
    provider: Option<String>,
    model: Option<String>,
) -> anyhow::Result<(Option<String>, Option<String>)> {
    let expected_backend = normalize_backend_id(backend_id);
    if let Some(requested_backend) = backend
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let normalized = normalize_backend_id(requested_backend);
        anyhow::ensure!(
            normalized == expected_backend,
            "selected backend must be {expected_backend}, got {normalized}"
        );
    }

    let provider = provider
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let model = model
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());

    if let Some(raw_model) = model.as_deref()
        && let Ok(model_ref) = ModelRef::parse(raw_model)
        && (is_built_in_backend(&model_ref.backend) || model_ref.backend == expected_backend)
    {
        anyhow::ensure!(
            model_ref.backend == expected_backend,
            "selected model belongs to backend {}, active backend is {expected_backend}",
            model_ref.backend
        );
        if let Some(requested_provider) = provider.as_deref() {
            let normalized_provider = normalize_provider_id(requested_provider);
            anyhow::ensure!(
                normalized_provider == model_ref.provider,
                "provider {normalized_provider:?} conflicts with model reference {model_ref}"
            );
        }
        return Ok((Some(model_ref.provider), Some(model_ref.model_id)));
    }

    if let Some(raw_provider) = provider.as_deref()
        && let Ok(model_ref) = ModelRef::parse(raw_provider)
        && (is_built_in_backend(&model_ref.backend) || model_ref.backend == expected_backend)
    {
        anyhow::ensure!(
            model_ref.backend == expected_backend,
            "selected model belongs to backend {}, active backend is {expected_backend}",
            model_ref.backend
        );
        if let Some(requested_model) = model.as_deref() {
            anyhow::ensure!(
                requested_model == model_ref.model_id,
                "model {requested_model:?} conflicts with model reference {model_ref}"
            );
        }
        return Ok((Some(model_ref.provider), Some(model_ref.model_id)));
    }

    if provider.is_none()
        && expected_backend == BACKEND_PI
        && let Some(raw_model) = model.as_deref()
        && let Some((parsed_provider, parsed_id)) = raw_model.split_once('/')
        && !parsed_provider.trim().is_empty()
        && !parsed_id.trim().is_empty()
    {
        return Ok((
            Some(normalize_provider_id(parsed_provider)),
            Some(parsed_id.trim().to_owned()),
        ));
    }

    Ok((provider.map(|value| normalize_provider_id(&value)), model))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_formats_backend_models_across_all_backends() {
        assert_eq!(
            split_backend_model("pi", "anthropic/claude-sonnet-4-5", &[]),
            ("anthropic".into(), "claude-sonnet-4-5".into())
        );
        assert_eq!(
            split_backend_model("pi", "example/org/alternate", &[]),
            ("example".into(), "org/alternate".into())
        );
        assert_eq!(
            split_backend_model("pi", "pi/example/org/alternate", &[]),
            ("example".into(), "org/alternate".into())
        );
        assert_eq!(
            split_backend_model("codex", "gpt-6.2-sol", &[]),
            ("openai".into(), "gpt-6.2-sol".into())
        );
        assert_eq!(
            split_backend_model("claude-code", "sonnet", &[]),
            ("anthropic".into(), "sonnet".into())
        );
        assert_eq!(
            split_backend_model("antigravity", "claude-sonnet-4-5", &[]),
            ("anthropic".into(), "claude-sonnet-4-5".into())
        );
        assert_eq!(
            split_backend_model("antigravity", "gpt-5.4", &[]),
            ("openai".into(), "gpt-5.4".into())
        );
        assert_eq!(
            split_backend_model("antigravity", "gemini-2.5-pro", &[]),
            ("google".into(), "gemini-2.5-pro".into())
        );

        assert_eq!(
            wire_model("pi", "example", "org/alternate"),
            "example/org/alternate"
        );
        assert_eq!(wire_model("codex", "openai", "gpt-6.2-sol"), "gpt-6.2-sol");
        assert_eq!(wire_model("claude-code", "anthropic", "opus"), "opus");
    }

    #[test]
    fn parses_backend_selection_pairs_and_canonical_refs() {
        assert_eq!(
            parse_backend_selection(
                "pi",
                Some("pi".into()),
                Some("example".into()),
                Some("org/alternate".into()),
            )
            .unwrap(),
            (Some("example".into()), Some("org/alternate".into()))
        );
        assert_eq!(
            parse_backend_selection("pi", None, None, Some("pi/example/org/alternate".into()),)
                .unwrap(),
            (Some("example".into()), Some("org/alternate".into()))
        );
        assert_eq!(
            parse_backend_selection("codex", None, Some("codex/openai/gpt-6.2-sol".into()), None,)
                .unwrap(),
            (Some("openai".into()), Some("gpt-6.2-sol".into()))
        );
        assert!(
            parse_backend_selection(
                "codex",
                Some("pi".into()),
                Some("openai".into()),
                Some("gpt-6.2-sol".into()),
            )
            .is_err()
        );
        assert!(
            parse_backend_selection(
                "pi",
                None,
                Some("openai".into()),
                Some("pi/anthropic/claude-sonnet-4-5".into()),
            )
            .is_err()
        );
    }
}
