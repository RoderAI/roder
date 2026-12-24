//! The Decisions API's JSON.

use std::collections::{BTreeMap, HashSet};

use roder_api::decisions::{
    DecisionAnswer, DecisionQuestion, DecisionRequest, DecisionResponse, DecisionUsage,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::provider::PROVIDER_ID;

const MAX_KEY: usize = 64;

/// The request body, or what is wrong with the request.
pub(crate) fn body(request: &DecisionRequest) -> anyhow::Result<Value> {
    anyhow::ensure!(
        !request.model.trim().is_empty(),
        "no decisions model chosen"
    );
    anyhow::ensure!(!request.questions.is_empty(), "no question to decide");
    let mut questions = Map::new();
    for (key, asked) in &request.questions {
        let allowed = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        anyhow::ensure!(
            (1..=MAX_KEY).contains(&key.len()) && key.chars().all(allowed),
            "question key {key:?} must be 1 to {MAX_KEY} letters, digits, _ or -"
        );
        let double = questions.insert(key.clone(), question(key, asked)?);
        anyhow::ensure!(double.is_none(), "question key {key:?} is used twice");
    }
    let mut body = json!({
        "model": request.model,
        "state": request.state,
        "questions": questions,
    });
    if request.zero_retention {
        body["provider"] = json!({ "zdr": true, "data_collection": "deny" });
    }
    Ok(body)
}

fn question(key: &str, question: &DecisionQuestion) -> anyhow::Result<Value> {
    Ok(match question {
        DecisionQuestion::YesNo { instructions } => {
            json!({ "type": "noul", "instructions": instructions })
        }
        DecisionQuestion::Choice {
            instructions,
            options,
        } => {
            anyhow::ensure!(!options.is_empty(), "question {key:?} offers no options");
            let criteria: Map<_, _> = options
                .iter()
                .map(|option| (option.key.clone(), Value::from(option.description.as_str())))
                .collect();
            anyhow::ensure!(
                criteria.len() == options.len(),
                "question {key:?} offers an option twice"
            );
            json!({ "type": "choice", "instructions": instructions, "criteria": criteria })
        }
        DecisionQuestion::Score {
            instructions,
            levels,
        } => {
            anyhow::ensure!(
                levels.len() > 1,
                "question {key:?} needs two levels or more"
            );
            json!({ "type": "score", "instructions": instructions, "criteria": levels })
        }
    })
}

#[derive(Deserialize)]
pub(crate) struct Reply {
    #[serde(default)]
    model: Option<String>,
    answers: BTreeMap<String, Value>,
    #[serde(default)]
    usage: Usage,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Usage {
    input_tokens: u64,
    output_tokens: u64,
    cost: Option<f64>,
    input_tokens_details: Option<InputDetails>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct InputDetails {
    cached_tokens: Option<u64>,
}

pub(crate) fn response(request: &DecisionRequest, mut reply: Reply) -> DecisionResponse {
    let answers = request
        .questions
        .iter()
        .map(|(key, question)| {
            let answer = match reply.answers.remove(key) {
                Some(value) => answer(question, value),
                None => unanswered("the model left the question out"),
            };
            (key.clone(), answer)
        })
        .collect();
    DecisionResponse {
        provider_id: PROVIDER_ID.to_string(),
        model: reply.model.unwrap_or_else(|| request.model.clone()),
        answers,
        usage: DecisionUsage {
            input_tokens: reply.usage.input_tokens,
            cached_input_tokens: reply
                .usage
                .input_tokens_details
                .and_then(|details| details.cached_tokens)
                .unwrap_or_default(),
            output_tokens: reply.usage.output_tokens,
            cost_usd: reply.usage.cost,
        },
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Answer {
    Noul {
        noul: f64,
    },
    Choice {
        choice: String,
        confidence: Option<f64>,
        probabilities: Option<BTreeMap<String, f64>>,
    },
    Score {
        score: f64,
        confidence: Option<f64>,
    },
    Refusal,
}

/// The answer, if it is one to this question.
fn answer(question: &DecisionQuestion, value: Value) -> DecisionAnswer {
    let Ok(answer) = serde_json::from_value(value) else {
        return unanswered("the answer can't be read");
    };
    match (question, answer) {
        (_, Answer::Refusal) => unanswered("the model refused"),
        (DecisionQuestion::YesNo { .. }, Answer::Noul { noul }) if (0.0..=1.0).contains(&noul) => {
            DecisionAnswer::YesNo { probability: noul }
        }
        (
            DecisionQuestion::Choice { options, .. },
            Answer::Choice {
                choice,
                confidence,
                probabilities,
            },
        ) => {
            let offered: HashSet<_> = options.iter().map(|option| option.key.as_str()).collect();
            if !offered.contains(choice.as_str()) {
                return unanswered("the model chose an option that was not offered");
            }
            let mut probabilities = probabilities.unwrap_or_default();
            probabilities.retain(|key, _| offered.contains(key.as_str()));
            DecisionAnswer::Choice {
                choice,
                confidence,
                probabilities,
            }
        }
        (DecisionQuestion::Score { levels, .. }, Answer::Score { score, confidence })
            if (0.0..=(levels.len() - 1) as f64).contains(&score) =>
        {
            DecisionAnswer::Score { score, confidence }
        }
        _ => unanswered("the answer does not fit the question"),
    }
}

fn unanswered(reason: &str) -> DecisionAnswer {
    DecisionAnswer::Unanswered {
        reason: reason.to_string(),
    }
}
