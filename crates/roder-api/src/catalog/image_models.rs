//! Built-in image generation provider/model catalog.
//!
//! Image generation models are deliberately separate from the chat model
//! catalog so they never appear in chat model pickers; media-provider code
//! queries them through [`built_in_image_providers`] and
//! [`image_models_for_provider`].

use crate::media::ImageModelDescriptor;

pub const IMAGE_PROVIDER_OPENAI: &str = "openai";
pub const IMAGE_PROVIDER_GOOGLE: &str = "google";

#[derive(Debug, Clone, Copy)]
pub struct ImageProviderCatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub default_model: &'static str,
    pub base_url: &'static str,
    pub env_key: &'static str,
    pub env_aliases: &'static [&'static str],
    /// The inference provider whose saved API key this provider shares.
    pub key_provider: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct ImageModelCatalogEntry {
    pub id: &'static str,
    pub display_name: &'static str,
    pub provider: &'static str,
    pub is_default: bool,
    pub legacy: bool,
    pub supports_edit: bool,
    pub supports_multiple_outputs: bool,
    pub supported_aspect_ratios: &'static [&'static str],
    pub supported_sizes: &'static [&'static str],
    pub supported_image_sizes: &'static [&'static str],
    pub supports_transparent_background: bool,
    pub supports_partial_images: bool,
}

impl ImageModelCatalogEntry {
    pub fn descriptor(&self) -> ImageModelDescriptor {
        ImageModelDescriptor {
            id: self.id.to_string(),
            display_name: self.display_name.to_string(),
            provider: self.provider.to_string(),
            is_default: self.is_default,
            legacy: self.legacy,
            supports_edit: self.supports_edit,
            supports_multiple_outputs: self.supports_multiple_outputs,
            supported_aspect_ratios: to_strings(self.supported_aspect_ratios),
            supported_sizes: to_strings(self.supported_sizes),
            supported_image_sizes: to_strings(self.supported_image_sizes),
            supports_transparent_background: self.supports_transparent_background,
            supports_partial_images: self.supports_partial_images,
        }
    }
}

fn to_strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

const IMAGE_PROVIDERS: &[ImageProviderCatalogEntry] = &[
    ImageProviderCatalogEntry {
        id: IMAGE_PROVIDER_OPENAI,
        name: "OpenAI GPT Image",
        default_model: "gpt-image-2.6-flare",
        base_url: "https://api.openai.com/v1",
        env_key: "OPENAI_API_KEY",
        env_aliases: &[],
        key_provider: super::PROVIDER_OPENAI,
    },
    ImageProviderCatalogEntry {
        id: IMAGE_PROVIDER_GOOGLE,
        name: "Google Gemini Images",
        default_model: "gemini-nano-banana-3",
        base_url: "https://generativelanguage.googleapis.com/v1beta",
        env_key: "GEMINI_API_KEY",
        env_aliases: &["GEMINI_API_TOKEN", "GOOGLE_API_KEY"],
        key_provider: super::PROVIDER_GEMINI,
    },
];

const OPENAI_SIZES: &[&str] = &["auto", "1024x1024", "1536x1024", "1024x1536"];

const GOOGLE_ASPECT_RATIOS: &[&str] = &[
    "1:1", "2:3", "3:2", "3:4", "4:3", "4:5", "5:4", "9:16", "16:9", "21:9",
];

/// Nano Banana 2 and newer add the very wide and very tall ratios.
const GOOGLE_WIDE_ASPECT_RATIOS: &[&str] = &[
    "1:1", "1:4", "1:8", "2:3", "3:2", "3:4", "4:1", "4:3", "4:5", "5:4", "8:1", "9:16", "16:9",
    "21:9",
];

const IMAGE_MODELS: &[ImageModelCatalogEntry] = &[
    ImageModelCatalogEntry {
        id: "gpt-image-2.6-flare",
        display_name: "GPT Image 2.6 Flare",
        provider: IMAGE_PROVIDER_OPENAI,
        is_default: true,
        legacy: false,
        supports_edit: true,
        supports_multiple_outputs: true,
        supported_aspect_ratios: &[],
        supported_sizes: OPENAI_SIZES,
        supported_image_sizes: &[],
        supports_transparent_background: true,
        supports_partial_images: false,
    },
    ImageModelCatalogEntry {
        id: "gpt-image-2.6-sunburst",
        display_name: "GPT Image 2.6 Sunburst",
        provider: IMAGE_PROVIDER_OPENAI,
        is_default: false,
        legacy: false,
        supports_edit: true,
        supports_multiple_outputs: true,
        supported_aspect_ratios: &[],
        supported_sizes: OPENAI_SIZES,
        supported_image_sizes: &[],
        supports_transparent_background: true,
        supports_partial_images: false,
    },
    ImageModelCatalogEntry {
        id: "gpt-image-2.5-flare",
        display_name: "GPT Image 2.5 Flare",
        provider: IMAGE_PROVIDER_OPENAI,
        is_default: false,
        legacy: true,
        supports_edit: true,
        supports_multiple_outputs: true,
        supported_aspect_ratios: &[],
        supported_sizes: OPENAI_SIZES,
        supported_image_sizes: &[],
        supports_transparent_background: true,
        supports_partial_images: false,
    },
    ImageModelCatalogEntry {
        id: "gpt-image-2.5-sunburst",
        display_name: "GPT Image 2.5 Sunburst",
        provider: IMAGE_PROVIDER_OPENAI,
        is_default: false,
        legacy: true,
        supports_edit: true,
        supports_multiple_outputs: true,
        supported_aspect_ratios: &[],
        supported_sizes: OPENAI_SIZES,
        supported_image_sizes: &[],
        supports_transparent_background: true,
        supports_partial_images: false,
    },
    ImageModelCatalogEntry {
        id: "gpt-image-2",
        display_name: "GPT Image 2",
        provider: IMAGE_PROVIDER_OPENAI,
        is_default: false,
        legacy: true,
        supports_edit: true,
        supports_multiple_outputs: true,
        supported_aspect_ratios: &[],
        supported_sizes: OPENAI_SIZES,
        supported_image_sizes: &[],
        supports_transparent_background: true,
        supports_partial_images: false,
    },
    ImageModelCatalogEntry {
        id: "gpt-image-1.5",
        display_name: "GPT Image 1.5",
        provider: IMAGE_PROVIDER_OPENAI,
        is_default: false,
        legacy: true,
        supports_edit: true,
        supports_multiple_outputs: true,
        supported_aspect_ratios: &[],
        supported_sizes: OPENAI_SIZES,
        supported_image_sizes: &[],
        supports_transparent_background: true,
        supports_partial_images: false,
    },
    ImageModelCatalogEntry {
        id: "gpt-image-1",
        display_name: "GPT Image 1",
        provider: IMAGE_PROVIDER_OPENAI,
        is_default: false,
        legacy: true,
        supports_edit: true,
        supports_multiple_outputs: true,
        supported_aspect_ratios: &[],
        supported_sizes: OPENAI_SIZES,
        supported_image_sizes: &[],
        supports_transparent_background: true,
        supports_partial_images: false,
    },
    ImageModelCatalogEntry {
        id: "gpt-image-1-mini",
        display_name: "GPT Image 1 Mini",
        provider: IMAGE_PROVIDER_OPENAI,
        is_default: false,
        legacy: true,
        supports_edit: true,
        supports_multiple_outputs: true,
        supported_aspect_ratios: &[],
        supported_sizes: OPENAI_SIZES,
        supported_image_sizes: &[],
        supports_transparent_background: true,
        supports_partial_images: false,
    },
    ImageModelCatalogEntry {
        id: "gemini-nano-banana-3",
        display_name: "Nano Banana 3",
        provider: IMAGE_PROVIDER_GOOGLE,
        is_default: true,
        legacy: false,
        supports_edit: true,
        supports_multiple_outputs: false,
        supported_aspect_ratios: GOOGLE_WIDE_ASPECT_RATIOS,
        supported_sizes: &[],
        supported_image_sizes: &["1K", "2K", "4K", "8K"],
        supports_transparent_background: true,
        supports_partial_images: false,
    },
    ImageModelCatalogEntry {
        id: "gemini-nano-banana-2.1",
        display_name: "Nano Banana 2.1",
        provider: IMAGE_PROVIDER_GOOGLE,
        is_default: false,
        legacy: false,
        supports_edit: true,
        supports_multiple_outputs: false,
        supported_aspect_ratios: GOOGLE_WIDE_ASPECT_RATIOS,
        supported_sizes: &[],
        supported_image_sizes: &["1K", "2K", "4K"],
        supports_transparent_background: false,
        supports_partial_images: false,
    },
    ImageModelCatalogEntry {
        id: "gemini-3.1-flash-lite-image",
        display_name: "Nano Banana 2 Lite",
        provider: IMAGE_PROVIDER_GOOGLE,
        is_default: false,
        legacy: false,
        supports_edit: true,
        supports_multiple_outputs: false,
        supported_aspect_ratios: GOOGLE_WIDE_ASPECT_RATIOS,
        supported_sizes: &[],
        supported_image_sizes: &["1K"],
        supports_transparent_background: false,
        supports_partial_images: false,
    },
    ImageModelCatalogEntry {
        id: "gemini-3-pro-image",
        display_name: "Nano Banana Pro",
        provider: IMAGE_PROVIDER_GOOGLE,
        is_default: false,
        legacy: false,
        supports_edit: true,
        supports_multiple_outputs: false,
        supported_aspect_ratios: GOOGLE_ASPECT_RATIOS,
        supported_sizes: &[],
        supported_image_sizes: &["1K", "2K", "4K"],
        supports_transparent_background: false,
        supports_partial_images: false,
    },
    ImageModelCatalogEntry {
        id: "gemini-3.1-flash-image",
        display_name: "Nano Banana 2",
        provider: IMAGE_PROVIDER_GOOGLE,
        is_default: false,
        legacy: true,
        supports_edit: true,
        supports_multiple_outputs: false,
        supported_aspect_ratios: GOOGLE_WIDE_ASPECT_RATIOS,
        supported_sizes: &[],
        supported_image_sizes: &["512", "1K", "2K", "4K"],
        supports_transparent_background: false,
        supports_partial_images: false,
    },
    ImageModelCatalogEntry {
        id: "gemini-2.5-flash-image",
        display_name: "Nano Banana",
        provider: IMAGE_PROVIDER_GOOGLE,
        is_default: false,
        legacy: true,
        supports_edit: true,
        supports_multiple_outputs: false,
        supported_aspect_ratios: GOOGLE_ASPECT_RATIOS,
        supported_sizes: &[],
        supported_image_sizes: &[],
        supports_transparent_background: false,
        supports_partial_images: false,
    },
];

pub fn built_in_image_providers() -> &'static [ImageProviderCatalogEntry] {
    IMAGE_PROVIDERS
}

pub fn lookup_image_provider(id: &str) -> Option<&'static ImageProviderCatalogEntry> {
    IMAGE_PROVIDERS.iter().find(|provider| provider.id == id)
}

pub fn image_models_for_provider(provider: &str) -> Vec<&'static ImageModelCatalogEntry> {
    IMAGE_MODELS
        .iter()
        .filter(|model| model.provider == provider)
        .collect()
}

pub fn lookup_image_model(provider: &str, id: &str) -> Option<&'static ImageModelCatalogEntry> {
    IMAGE_MODELS
        .iter()
        .find(|model| model.provider == provider && model.id == id)
}

pub fn image_model_descriptors(provider: &str) -> Vec<ImageModelDescriptor> {
    image_models_for_provider(provider)
        .into_iter()
        .map(ImageModelCatalogEntry::descriptor)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_generation_catalog_lists_openai_and_google_models() {
        let openai_ids: Vec<&str> = image_models_for_provider(IMAGE_PROVIDER_OPENAI)
            .iter()
            .map(|model| model.id)
            .collect();
        assert_eq!(
            openai_ids,
            vec![
                "gpt-image-2.6-flare",
                "gpt-image-2.6-sunburst",
                "gpt-image-2.5-flare",
                "gpt-image-2.5-sunburst",
                "gpt-image-2",
                "gpt-image-1.5",
                "gpt-image-1",
                "gpt-image-1-mini"
            ]
        );

        let google_ids: Vec<&str> = image_models_for_provider(IMAGE_PROVIDER_GOOGLE)
            .iter()
            .map(|model| model.id)
            .collect();
        assert_eq!(
            google_ids,
            vec![
                "gemini-nano-banana-3",
                "gemini-nano-banana-2.1",
                "gemini-3.1-flash-lite-image",
                "gemini-3-pro-image",
                "gemini-3.1-flash-image",
                "gemini-2.5-flash-image"
            ]
        );
    }

    #[test]
    fn image_generation_default_models_match_provider_entries() {
        for provider in built_in_image_providers() {
            let default = image_models_for_provider(provider.id)
                .into_iter()
                .find(|model| model.is_default)
                .expect("image provider declares a default model");
            assert_eq!(default.id, provider.default_model);
        }
    }

    #[test]
    fn non_primary_openai_image_models_are_marked_legacy() {
        for model in image_models_for_provider(IMAGE_PROVIDER_OPENAI) {
            assert_eq!(
                model.legacy,
                !model.id.starts_with("gpt-image-2.6-"),
                "{}",
                model.id
            );
        }
    }

    /// <https://ai.google.dev/gemini-api/docs/image-generation>
    #[test]
    fn google_image_options_are_model_specific() {
        for (id, name, sizes, wide) in [
            ("gemini-nano-banana-3", "Nano Banana 3", "1K 2K 4K 8K", true),
            (
                "gemini-nano-banana-2.1",
                "Nano Banana 2.1",
                "1K 2K 4K",
                true,
            ),
            (
                "gemini-3.1-flash-lite-image",
                "Nano Banana 2 Lite",
                "1K",
                true,
            ),
            ("gemini-3-pro-image", "Nano Banana Pro", "1K 2K 4K", false),
            (
                "gemini-3.1-flash-image",
                "Nano Banana 2",
                "512 1K 2K 4K",
                true,
            ),
            ("gemini-2.5-flash-image", "Nano Banana", "", false),
        ] {
            let model = lookup_image_model(IMAGE_PROVIDER_GOOGLE, id).expect("model entry");
            assert_eq!(model.display_name, name);
            assert_eq!(model.supported_image_sizes.join(" "), sizes, "{id}");
            assert_eq!(model.supported_aspect_ratios.contains(&"8:1"), wide, "{id}");
            assert!(model.supported_aspect_ratios.contains(&"16:9"), "{id}");
            assert_eq!(
                model.supports_transparent_background,
                id == "gemini-nano-banana-3",
                "{id}"
            );
        }
    }

    #[test]
    fn image_model_descriptor_conversion_keeps_capability_metadata() {
        let descriptor = lookup_image_model(IMAGE_PROVIDER_OPENAI, "gpt-image-2.6-flare")
            .unwrap()
            .descriptor();
        assert!(descriptor.is_default);
        assert!(descriptor.supports_edit);
        assert!(descriptor.supports_transparent_background);
        assert!(
            descriptor
                .supported_sizes
                .contains(&"1536x1024".to_string())
        );
    }

    #[test]
    fn image_generation_models_are_absent_from_chat_model_catalog() {
        for model in IMAGE_MODELS {
            assert!(
                crate::catalog::BUILT_IN_MODELS
                    .iter()
                    .all(|entry| entry.id != model.id),
                "image model {} must not appear in the chat model catalog",
                model.id
            );
        }
    }
}
