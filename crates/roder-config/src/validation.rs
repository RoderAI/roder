use crate::Config;

pub fn validate_media_config(config: &Config) -> anyhow::Result<()> {
    let Some(image_generation) = config
        .media
        .as_ref()
        .and_then(|media| media.image_generation.as_ref())
    else {
        return Ok(());
    };
    if let Some(max_outputs) = image_generation.max_outputs
        && max_outputs == 0
    {
        anyhow::bail!("media.image_generation.max_outputs must be at least 1");
    }
    if let Some(provider) = image_generation.default_provider.as_deref()
        && provider.trim().is_empty()
    {
        anyhow::bail!("media.image_generation.default_provider must not be empty");
    }
    for (provider_id, provider) in &image_generation.providers {
        if provider_id.trim().is_empty() {
            anyhow::bail!("media.image_generation.providers keys must not be empty");
        }
        if let Some(api_key_env) = provider.api_key_env.as_deref()
            && api_key_env.trim().is_empty()
        {
            anyhow::bail!(
                "media.image_generation.providers.{provider_id}.api_key_env must not be empty"
            );
        }
        // Validate model ids for the built-in catalog providers; custom
        // providers may register models Roder does not know about.
        if let Some(model) = provider.default_model.as_deref()
            && roder_api::catalog::lookup_image_provider(provider_id).is_some()
            && roder_api::catalog::lookup_image_model(provider_id, model).is_none()
        {
            anyhow::bail!(
                "media.image_generation.providers.{provider_id}.default_model {model:?} is not a known image model; known models: {}",
                roder_api::catalog::image_models_for_provider(provider_id)
                    .iter()
                    .map(|entry| entry.id)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
    if let (Some(provider_id), Some(model)) = (
        image_generation.default_provider.as_deref(),
        image_generation.default_model.as_deref(),
    ) && roder_api::catalog::lookup_image_provider(provider_id).is_some()
        && roder_api::catalog::lookup_image_model(provider_id, model).is_none()
    {
        anyhow::bail!(
            "media.image_generation.default_model {model:?} is not a known {provider_id} image model"
        );
    }
    Ok(())
}
