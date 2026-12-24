//! Decisions models: typed questions about a state, answered with one of the
//! offered options and its probability instead of generated text.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::extension::DecisionProviderId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionProviderDescriptor {
    pub id: DecisionProviderId,
    pub name: String,
}

/// One option of a choice.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DecisionOption {
    pub key: String,
    /// What belongs to the option.
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum DecisionQuestion {
    /// How likely the statement is true.
    YesNo { instructions: String },
    /// Which option fits best.
    Choice {
        instructions: String,
        options: Vec<DecisionOption>,
    },
    /// Where the state falls on levels ordered from lowest to highest.
    Score {
        instructions: String,
        levels: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct DecisionRequest {
    pub model: String,
    /// What the questions are about: text, or structured JSON.
    pub state: Value,
    /// The questions by key, in the order they are asked.
    pub questions: Vec<(String, DecisionQuestion)>,
    /// Only use endpoints that keep nothing of the request. A provider that
    /// can't promise it fails the request.
    pub zero_retention: bool,
    /// The most time one attempt may take.
    pub timeout: Option<Duration>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum DecisionAnswer {
    YesNo {
        /// Probability of yes, 0 to 1.
        probability: f64,
    },
    Choice {
        /// Always one of the options that were offered.
        choice: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confidence: Option<f64>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        probabilities: BTreeMap<String, f64>,
    },
    Score {
        /// 0 for the lowest level, up to the number of levels less one.
        score: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confidence: Option<f64>,
    },
    /// Refused, missing or unusable. Never evidence for or against anything.
    Unanswered { reason: String },
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DecisionUsage {
    pub input_tokens: u64,
    /// The part of `input_tokens` the provider had cached.
    #[serde(default)]
    pub cached_input_tokens: u64,
    pub output_tokens: u64,
    /// What the provider charged, in US dollars, when it says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DecisionResponse {
    pub provider_id: DecisionProviderId,
    /// The model that answered.
    pub model: String,
    /// One answer for every question that was asked.
    pub answers: BTreeMap<String, DecisionAnswer>,
    pub usage: DecisionUsage,
}

#[async_trait::async_trait]
pub trait DecisionProvider: Send + Sync + 'static {
    fn descriptor(&self) -> DecisionProviderDescriptor;

    async fn decide(&self, request: DecisionRequest) -> anyhow::Result<DecisionResponse>;
}
