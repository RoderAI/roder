pub mod adc;
use std::sync::Arc;

use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};

mod payload;
mod provider;

pub use provider::{GOOGLE_SPEECH_PROVIDER_ID, GoogleSpeechConfig, GoogleSpeechTranscriber};

#[derive(Debug, Clone)]
pub struct GoogleSpeechExtension {
    config: GoogleSpeechConfig,
}

impl GoogleSpeechExtension {
    pub fn new(config: GoogleSpeechConfig) -> Self {
        Self { config }
    }
}

impl RoderExtension for GoogleSpeechExtension {
    fn manifest(&self) -> ExtensionManifest {
        let mut builder = ExtensionManifest::builder(
            "roder-ext-google-speech",
            "Google Speech",
            env!("CARGO_PKG_VERSION"),
        )
        .description("Google Cloud Speech-to-Text transcription provider")
        .provides(ProvidedService::SpeechTranscriber(
            GOOGLE_SPEECH_PROVIDER_ID.to_string(),
        ))
        .network_capability("speech.googleapis.com");
        if self.config.access_token.is_some() {
            builder = builder.secret_capability("RODER_GOOGLE_SPEECH_ACCESS_TOKEN");
        }
        if self.config.api_key.is_some() {
            builder = builder.secret_capability("google_api_key");
        }
        builder.build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.speech_transcriber(Arc::new(GoogleSpeechTranscriber::new(self.config.clone())));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use roder_api::extension::RoderExtension;

    use super::*;

    #[test]
    fn manifest_exposes_google_speech_transcriber_without_credentials() {
        let manifest = GoogleSpeechExtension::new(GoogleSpeechConfig::default()).manifest();

        assert_eq!(
            manifest.provides,
            vec![ProvidedService::SpeechTranscriber(
                GOOGLE_SPEECH_PROVIDER_ID.to_string()
            )]
        );
        assert!(
            !manifest
                .required_capabilities
                .iter()
                .any(|capability| capability.id == "secret.read.RODER_GOOGLE_SPEECH_ACCESS_TOKEN")
        );
    }

    #[test]
    fn manifest_tracks_google_speech_api_key_secret() {
        let manifest = GoogleSpeechExtension::new(GoogleSpeechConfig {
            api_key: Some("key".to_string()),
            ..GoogleSpeechConfig::default()
        })
        .manifest();

        assert!(
            manifest
                .required_capabilities
                .iter()
                .any(|capability| capability.id == "secret.read.google_api_key")
        );
    }
}
