use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::catalog::normalize_provider_id;

pub const BACKEND_RODER: &str = "roder";
pub const BACKEND_CODEX: &str = "codex";
pub const BACKEND_CLAUDE_CODE: &str = "claude-code";
pub const BACKEND_ANTIGRAVITY: &str = "antigravity";
pub const BACKEND_PI: &str = "pi";

pub const BUILT_IN_BACKENDS: &[&str] = &[
    BACKEND_RODER,
    BACKEND_CODEX,
    BACKEND_CLAUDE_CODE,
    BACKEND_ANTIGRAVITY,
    BACKEND_PI,
];

pub fn default_roder_backend() -> String {
    BACKEND_RODER.to_string()
}

pub fn normalize_backend_id(s: &str) -> String {
    match s.trim().to_ascii_lowercase().as_str() {
        "claude_code" | "claudecode" => BACKEND_CLAUDE_CODE.to_string(),
        "agy" => BACKEND_ANTIGRAVITY.to_string(),
        other => other.to_string(),
    }
}

pub fn is_built_in_backend(s: &str) -> bool {
    let normalized = normalize_backend_id(s);
    BUILT_IN_BACKENDS.contains(&normalized.as_str())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelRefError {
    InvalidFormat(String),
    EmptySegment(&'static str),
    SlashInSegment(&'static str),
}

impl fmt::Display for ModelRefError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat(raw) => write!(
                f,
                "invalid model reference {raw:?}; expected canonical '<backend>/<provider>/<model_id>' format"
            ),
            Self::EmptySegment(segment) => {
                write!(
                    f,
                    "invalid model reference: {segment} segment must not be empty"
                )
            }
            Self::SlashInSegment(segment) => {
                write!(
                    f,
                    "invalid model reference: {segment} segment must not contain '/'"
                )
            }
        }
    }
}

impl std::error::Error for ModelRefError {}

/// Canonical 3-part model identifier: `<backend>/<provider>/<model_id>`.
///
/// `backend` and `provider` are normalized and must not contain `'/'`.
/// `model_id` is preserved verbatim (trimmed) and may contain `'/'` (for example
/// `roder/openrouter/x-ai/grok-4.6` or
/// `roder/fireworks/accounts/fireworks/models/qwen3-235b-a22b`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModelRef {
    pub backend: String,
    pub provider: String,
    pub model_id: String,
}

impl ModelRef {
    pub fn new(
        backend: impl AsRef<str>,
        provider: impl AsRef<str>,
        model_id: impl AsRef<str>,
    ) -> Result<Self, ModelRefError> {
        let backend = normalize_backend_id(backend.as_ref());
        if backend.is_empty() {
            return Err(ModelRefError::EmptySegment("backend"));
        }
        if backend.contains('/') {
            return Err(ModelRefError::SlashInSegment("backend"));
        }

        let provider = normalize_provider_id(provider.as_ref());
        if provider.is_empty() {
            return Err(ModelRefError::EmptySegment("provider"));
        }
        if provider.contains('/') {
            return Err(ModelRefError::SlashInSegment("provider"));
        }

        let model_id = model_id.as_ref().trim();
        if model_id.is_empty() {
            return Err(ModelRefError::EmptySegment("model_id"));
        }

        Ok(Self {
            backend,
            provider,
            model_id: model_id.to_string(),
        })
    }

    pub fn roder(provider: impl AsRef<str>, model_id: impl AsRef<str>) -> Self {
        Self {
            backend: BACKEND_RODER.to_string(),
            provider: normalize_provider_id(provider.as_ref()),
            model_id: model_id.as_ref().trim().to_string(),
        }
    }

    pub fn auto() -> Self {
        Self::roder(crate::catalog::PROVIDER_AUTO, crate::catalog::MODEL_AUTO)
    }

    pub fn is_auto(&self) -> bool {
        self.is_roder() && self.provider == crate::catalog::PROVIDER_AUTO
    }

    pub fn parse_or_auto(s: &str) -> Result<Self, ModelRefError> {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case(crate::catalog::PROVIDER_AUTO)
            || trimmed.eq_ignore_ascii_case("auto/auto")
            || trimmed.eq_ignore_ascii_case("roder/auto")
        {
            return Ok(Self::auto());
        }
        Self::parse(trimmed)
    }

    pub fn parse(s: &str) -> Result<Self, ModelRefError> {
        let trimmed = s.trim();
        let mut parts = trimmed.splitn(3, '/');
        let backend = parts
            .next()
            .ok_or_else(|| ModelRefError::InvalidFormat(s.to_string()))?;
        let provider = parts
            .next()
            .ok_or_else(|| ModelRefError::InvalidFormat(s.to_string()))?;
        let model_id = parts
            .next()
            .ok_or_else(|| ModelRefError::InvalidFormat(s.to_string()))?;
        Self::new(backend, provider, model_id)
    }

    pub fn is_roder(&self) -> bool {
        self.backend == BACKEND_RODER
    }
}

impl FromStr for ModelRef {
    type Err = ModelRefError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl fmt::Display for ModelRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}/{}", self.backend, self.provider, self.model_id)
    }
}

impl Serialize for ModelRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for ModelRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{BUILT_IN_MODELS, lookup_model_ref};

    #[derive(Clone)]
    struct SplitMix64(u64);

    impl SplitMix64 {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        }

        fn next_usize(&mut self, bound: usize) -> usize {
            (self.next_u64() as usize) % bound
        }
    }

    fn random_token(
        rng: &mut SplitMix64,
        alphabet: &[u8],
        min_len: usize,
        max_len: usize,
    ) -> String {
        let len = min_len + rng.next_usize(max_len - min_len + 1);
        let mut out = String::with_capacity(len);
        for _ in 0..len {
            let idx = rng.next_usize(alphabet.len());
            out.push(alphabet[idx] as char);
        }
        out
    }

    #[test]
    fn normalize_backend_id_handles_aliases_case_and_whitespace() {
        assert_eq!(normalize_backend_id("  RODER "), BACKEND_RODER);
        assert_eq!(normalize_backend_id("codex"), BACKEND_CODEX);
        assert_eq!(normalize_backend_id("claude_code"), BACKEND_CLAUDE_CODE);
        assert_eq!(normalize_backend_id("ClaudeCode"), BACKEND_CLAUDE_CODE);
        assert_eq!(normalize_backend_id("claude-code"), BACKEND_CLAUDE_CODE);
        assert_eq!(normalize_backend_id("agy"), BACKEND_ANTIGRAVITY);
        assert_eq!(normalize_backend_id("  AGY\t"), BACKEND_ANTIGRAVITY);
        assert_eq!(normalize_backend_id("PI"), BACKEND_PI);
        assert!(is_built_in_backend("agy"));
        assert!(is_built_in_backend("claude_code"));
        assert!(!is_built_in_backend("custom-backend"));
    }

    #[test]
    fn parse_and_new_preserve_multi_slash_model_ids_and_normalize_segments() {
        let openrouter = ModelRef::parse("roder/openrouter/x-ai/grok-4.6").unwrap();
        assert_eq!(openrouter.backend, BACKEND_RODER);
        assert_eq!(openrouter.provider, "openrouter");
        assert_eq!(openrouter.model_id, "x-ai/grok-4.6");
        assert_eq!(openrouter.to_string(), "roder/openrouter/x-ai/grok-4.6");

        let fireworks =
            ModelRef::parse("RODER/fireworks-ai/accounts/fireworks/models/qwen3-235b-a22b")
                .unwrap();
        assert_eq!(fireworks.backend, BACKEND_RODER);
        assert_eq!(fireworks.provider, "fireworks");
        assert_eq!(
            fireworks.model_id,
            "accounts/fireworks/models/qwen3-235b-a22b"
        );
        assert_eq!(
            fireworks.to_string(),
            "roder/fireworks/accounts/fireworks/models/qwen3-235b-a22b"
        );

        let agy = ModelRef::parse("  AGY/Google/gemini-3.8-flash  ").unwrap();
        assert_eq!(agy.backend, BACKEND_ANTIGRAVITY);
        assert_eq!(agy.provider, "google");
        assert_eq!(agy.model_id, "gemini-3.8-flash");

        let cc = "claude_code/Anthropic/sonnet".parse::<ModelRef>().unwrap();
        assert_eq!(cc.backend, BACKEND_CLAUDE_CODE);
        assert_eq!(cc.provider, "anthropic");
        assert_eq!(cc.model_id, "sonnet");

        let roder = ModelRef::roder("grok", "grok-4.7");
        assert_eq!(roder.to_string(), "roder/xai/grok-4.7");
        assert!(roder.is_roder());
    }

    #[test]
    fn parse_and_new_reject_invalid_inputs() {
        for bad in [
            "",
            "   ",
            "gpt-6.1-sol",
            "openai/gpt-6.1-sol",
            "/openai/gpt-6.1-sol",
            "roder//gpt-6.1-sol",
            "roder/openai/",
            "roder/openai/   ",
            "  /openai/gpt-6.1-sol",
            "roder/  /gpt-6.1-sol",
            "//",
        ] {
            assert!(
                ModelRef::parse(bad).is_err(),
                "expected error for invalid model ref {bad:?}"
            );
        }

        assert_eq!(
            ModelRef::new("ro/der", "openai", "gpt-6.1-sol"),
            Err(ModelRefError::SlashInSegment("backend"))
        );
        assert_eq!(
            ModelRef::new("roder", "open/ai", "gpt-6.1-sol"),
            Err(ModelRefError::SlashInSegment("provider"))
        );
        assert_eq!(
            ModelRef::new("", "openai", "gpt-6.1-sol"),
            Err(ModelRefError::EmptySegment("backend"))
        );
        assert_eq!(
            ModelRef::new("roder", "   ", "gpt-6.1-sol"),
            Err(ModelRefError::EmptySegment("provider"))
        );
        assert_eq!(
            ModelRef::new("roder", "openai", "  "),
            Err(ModelRefError::EmptySegment("model_id"))
        );
    }

    #[test]
    fn serde_json_and_toml_roundtrip() {
        let model_ref = ModelRef::parse("pi/anthropic/claude-sonnet-4-5").unwrap();
        let json = serde_json::to_string(&model_ref).unwrap();
        assert_eq!(json, "\"pi/anthropic/claude-sonnet-4-5\"");
        let parsed: ModelRef = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, model_ref);

        let err = serde_json::from_str::<ModelRef>("\"anthropic/claude-sonnet-4-5\"").unwrap_err();
        assert!(err.to_string().contains("<backend>/<provider>/<model_id>"));
    }

    #[test]
    fn every_built_in_catalog_entry_roundtrips_as_model_ref() {
        for entry in BUILT_IN_MODELS {
            let model_ref =
                ModelRef::new(BACKEND_RODER, entry.provider, entry.id).unwrap_or_else(|err| {
                    panic!("catalog entry {}/{}: {err}", entry.provider, entry.id)
                });
            let formatted = model_ref.to_string();
            let reparsed = ModelRef::parse(&formatted).unwrap();
            assert_eq!(reparsed, model_ref);
            let found = lookup_model_ref(&reparsed)
                .unwrap_or_else(|| panic!("lookup_model_ref failed for built-in {formatted}"));
            assert_eq!(found.provider, entry.provider);
            assert_eq!(found.id, entry.id);
        }
    }

    #[test]
    fn deterministic_fuzz_roundtrip_and_invalid_inputs() {
        let mut rng = SplitMix64(0x5eed_cafe_1234_5678);
        let seg_alpha = b"abcdefghijklmnopqrstuvwxyz0123456789-_";
        let model_alpha = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.:";
        let backend_pool = [
            "roder",
            "RODER",
            "codex",
            "claude-code",
            "claude_code",
            "ClaudeCode",
            "antigravity",
            "agy",
            "AGY",
            "pi",
        ];
        let provider_pool = [
            "openai",
            "OpenAI",
            "anthropic",
            "grok",
            "x-ai",
            "openrouter",
            "fireworks-ai",
            "synthetic.new",
            "roder.cloud",
            "kimi",
            "composer",
        ];

        for i in 0..500 {
            let backend = if i % 2 == 0 {
                backend_pool[rng.next_usize(backend_pool.len())].to_string()
            } else {
                random_token(&mut rng, seg_alpha, 1, 12)
            };
            let provider = if i % 2 == 0 {
                provider_pool[rng.next_usize(provider_pool.len())].to_string()
            } else {
                random_token(&mut rng, seg_alpha, 1, 14)
            };
            let slash_segments = 1 + rng.next_usize(4);
            let mut model_parts = Vec::with_capacity(slash_segments);
            for _ in 0..slash_segments {
                model_parts.push(random_token(&mut rng, model_alpha, 1, 12));
            }
            let model_id = model_parts.join("/");

            let constructed = ModelRef::new(&backend, &provider, &model_id)
                .unwrap_or_else(|err| panic!("case {i}: {err}"));
            let formatted = constructed.to_string();
            let parsed = ModelRef::parse(&formatted).unwrap();
            assert_eq!(parsed, constructed, "display/parse mismatch on case {i}");
            assert_eq!(
                formatted.parse::<ModelRef>().unwrap(),
                constructed,
                "FromStr mismatch on case {i}"
            );
            // Normalization idempotence
            let renormalized =
                ModelRef::new(&parsed.backend, &parsed.provider, &parsed.model_id).unwrap();
            assert_eq!(renormalized, constructed);

            // Serde roundtrip
            let json = serde_json::to_string(&constructed).unwrap();
            let from_json: ModelRef = serde_json::from_str(&json).unwrap();
            assert_eq!(from_json, constructed);

            // Leading/trailing whitespace around the full string parses identically
            let padded = format!("  {formatted}\t");
            assert_eq!(ModelRef::parse(&padded).unwrap(), constructed);
        }

        // Deterministic invalid fuzz cases
        for i in 0..250 {
            let a = random_token(&mut rng, seg_alpha, 1, 8);
            let b = random_token(&mut rng, seg_alpha, 1, 8);
            let bad = match i % 6 {
                0 => a.clone(),
                1 => format!("{a}/{b}"),
                2 => format!("/{a}/{b}"),
                3 => format!("{a}//{b}"),
                4 => format!("{a}/{b}/"),
                _ => format!("{a}/{b}/   "),
            };
            assert!(
                ModelRef::parse(&bad).is_err(),
                "expected invalid case {i} ({bad:?}) to fail"
            );
        }
    }
}
