use roder_api::inference_routing::InferenceRoutingContext;

/// Broad task-domain profile used by Auto frontier routing to pick the best
/// authenticated frontier model for a turn's workload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskDomain {
    GeneralEngineering,
    ScientificAndMathematical,
    VisualAndSpatial,
    CryptanalysisAndLowLevelSecurity,
}

/// Default frontier priority for general multi-file software engineering,
/// systems programming, databases, compilers, and debugging.
pub const GENERAL_FRONTIER_PRIORITY: &[(&str, &str)] = &[
    ("claude-code", "claude-fable-5-2"),
    ("codex", "gpt-6.2-astra"),
    ("claude-code", "claude-opus-5-6"),
    ("claude-code", "claude-opus-5-5"),
    ("anthropic", "claude-fable-5-2"),
    ("openai", "gpt-6.2-astra"),
    ("codex", "gpt-6.2-sol"),
    ("anthropic", "claude-opus-5-6"),
    ("anthropic", "claude-opus-5-5"),
    ("claude-code", "fable"),
    ("claude-code", "claude-fable-5-1"),
    ("anthropic", "claude-fable-5-1"),
    ("openai", "gpt-6.2-sol"),
    ("codex", "gpt-6.1-sol"),
    ("claude-code", "claude-sonnet-5-6"),
    ("claude-code", "claude-sonnet-5-5"),
    ("anthropic", "claude-sonnet-5-6"),
    ("anthropic", "claude-sonnet-5-5"),
    ("gemini", "gemini-3.1-pro-preview"),
];

/// Frontier priority for quantitative, scientific, and mathematical modeling.
const SCIENTIFIC_FRONTIER_PRIORITY: &[(&str, &str)] = &[
    ("claude-code", "claude-fable-5-2"),
    ("anthropic", "claude-fable-5-2"),
    ("claude-code", "fable"),
    ("codex", "gpt-6.2-astra"),
    ("openai", "gpt-6.2-astra"),
    ("claude-code", "claude-opus-5-6"),
    ("claude-code", "claude-opus-5-5"),
    ("anthropic", "claude-opus-5-6"),
    ("anthropic", "claude-opus-5-5"),
    ("codex", "gpt-6.2-sol"),
    ("claude-code", "claude-fable-5-1"),
    ("anthropic", "claude-fable-5-1"),
    ("openai", "gpt-6.2-sol"),
    ("codex", "gpt-6.1-sol"),
    ("claude-code", "claude-sonnet-5-6"),
    ("claude-code", "claude-sonnet-5-5"),
    ("anthropic", "claude-sonnet-5-6"),
    ("anthropic", "claude-sonnet-5-5"),
    ("gemini", "gemini-3.1-pro-preview"),
];

/// Frontier priority for visual, multimodal, CAD, and spatial UI workflows.
const VISUAL_SPATIAL_FRONTIER_PRIORITY: &[(&str, &str)] = &[
    ("claude-code", "claude-fable-5-2"),
    ("codex", "gpt-6.2-astra"),
    ("anthropic", "claude-fable-5-2"),
    ("openai", "gpt-6.2-astra"),
    ("claude-code", "claude-opus-5-6"),
    ("claude-code", "claude-opus-5-5"),
    ("anthropic", "claude-opus-5-6"),
    ("anthropic", "claude-opus-5-5"),
    ("codex", "gpt-6.2-sol"),
    ("claude-code", "fable"),
    ("claude-code", "claude-fable-5-1"),
    ("anthropic", "claude-fable-5-1"),
    ("openai", "gpt-6.2-sol"),
    ("codex", "gpt-6.1-sol"),
    ("claude-code", "claude-sonnet-5-6"),
    ("claude-code", "claude-sonnet-5-5"),
    ("anthropic", "claude-sonnet-5-6"),
    ("anthropic", "claude-sonnet-5-5"),
    ("gemini", "gemini-3.1-pro-preview"),
];

/// Frontier priority for cryptanalysis and low-level reverse engineering,
/// prioritizing models least prone to mid-stream safety interruptions while
/// preserving full fallback across families.
const CRYPTANALYSIS_SECURITY_PRIORITY: &[(&str, &str)] = &[
    ("codex", "gpt-6.2-astra"),
    ("openai", "gpt-6.2-astra"),
    ("codex", "gpt-6.2-sol"),
    ("openai", "gpt-6.2-sol"),
    ("claude-code", "claude-fable-5-2"),
    ("anthropic", "claude-fable-5-2"),
    ("claude-code", "claude-opus-5-6"),
    ("claude-code", "claude-opus-5-5"),
    ("anthropic", "claude-opus-5-6"),
    ("anthropic", "claude-opus-5-5"),
    ("claude-code", "fable"),
    ("claude-code", "claude-fable-5-1"),
    ("anthropic", "claude-fable-5-1"),
    ("codex", "gpt-6.1-sol"),
    ("claude-code", "claude-sonnet-5-6"),
    ("claude-code", "claude-sonnet-5-5"),
    ("anthropic", "claude-sonnet-5-6"),
    ("anthropic", "claude-sonnet-5-5"),
    ("gemini", "gemini-3.1-pro-preview"),
];

const CRYPTANALYSIS_KEYWORDS: &[&str] = &[
    "cryptanaly",
    "ciphertext",
    "plaintext",
    "key recovery",
    "recover the key",
    "break the cipher",
    "block cipher",
    "stream cipher",
    "differential crypt",
    "linear crypt",
    "reverse engineer",
    "deobfuscat",
    "shellcode",
    "bootkit",
    "binary exploit",
];

const VISUAL_SPATIAL_KEYWORDS: &[&str] = &[
    "3d model",
    "openscad",
    "freecad",
    "brep",
    "step file",
    "visual layout",
    "screenshot",
    "svg",
    "canvas",
    "mesh",
    "stl",
    "render",
    "cad",
];

const SCIENTIFIC_MATH_KEYWORDS: &[&str] = &[
    "optimization",
    "linear program",
    "integer program",
    "milp",
    "regression",
    "statistical model",
    "differential equation",
    "numerical",
    "simulation",
    "bioinformatics",
    "mass spectrometry",
    "chemistry",
    "molecular",
    "protein",
    "physics",
    "theorem",
    "formal proof",
    "graph algorithm",
];

impl TaskDomain {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GeneralEngineering => "general_engineering",
            Self::ScientificAndMathematical => "scientific_and_mathematical",
            Self::VisualAndSpatial => "visual_and_spatial",
            Self::CryptanalysisAndLowLevelSecurity => "cryptanalysis_and_low_level_security",
        }
    }

    pub fn priority_list(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::GeneralEngineering => GENERAL_FRONTIER_PRIORITY,
            Self::ScientificAndMathematical => SCIENTIFIC_FRONTIER_PRIORITY,
            Self::VisualAndSpatial => VISUAL_SPATIAL_FRONTIER_PRIORITY,
            Self::CryptanalysisAndLowLevelSecurity => CRYPTANALYSIS_SECURITY_PRIORITY,
        }
    }

    pub fn frontier_rank(self, provider: &str, model: &str) -> usize {
        let list = self.priority_list();
        list.iter()
            .position(|(p, m)| *p == provider && *m == model)
            .unwrap_or(list.len())
    }
}

pub fn classify_task_domain(context: &InferenceRoutingContext) -> TaskDomain {
    let preview = context
        .transcript
        .latest_user_message_preview
        .as_deref()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    if contains_any_keyword(&preview, CRYPTANALYSIS_KEYWORDS) {
        return TaskDomain::CryptanalysisAndLowLevelSecurity;
    }
    if context.transcript.has_image_input || contains_any_keyword(&preview, VISUAL_SPATIAL_KEYWORDS)
    {
        return TaskDomain::VisualAndSpatial;
    }
    if contains_any_keyword(&preview, SCIENTIFIC_MATH_KEYWORDS) {
        return TaskDomain::ScientificAndMathematical;
    }
    TaskDomain::GeneralEngineering
}

fn contains_any_keyword(text: &str, keywords: &[&str]) -> bool {
    keywords.iter().any(|keyword| {
        if keyword.len() <= 3 && keyword.chars().all(|ch| ch.is_ascii_alphanumeric()) {
            contains_ascii_word(text, keyword)
        } else {
            text.contains(keyword)
        }
    })
}

fn contains_ascii_word(text: &str, word: &str) -> bool {
    text.split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|token| token == word)
}
