use std::time::Duration;

use anyhow::{Context, ensure};
use roder_api::backend::{
    BackendEvent, BackendQuestion, BackendTextInput, BackendUiAction, BackendUiLevel,
    BackendWidgetPlacement,
};
use serde_json::{Value, json};
use tokio::time::Instant;

enum Kind {
    Select(Vec<String>),
    Confirm,
    Text(BackendTextInput),
}

pub(crate) fn ui_action(record: &Value) -> Option<BackendUiAction> {
    let field = |name: &str| record[name].as_str().map(str::to_owned);
    Some(match record["method"].as_str()? {
        "notify" => BackendUiAction::Notice {
            message: field("message")?,
            level: match record["notifyType"].as_str() {
                Some("error") => BackendUiLevel::Error,
                Some("warning") => BackendUiLevel::Warning,
                _ => BackendUiLevel::Info,
            },
        },
        "setStatus" => BackendUiAction::Status {
            key: field("statusKey")?,
            text: field("statusText"),
        },
        "setWidget" => BackendUiAction::Widget {
            key: field("widgetKey")?,
            lines: match &record["widgetLines"] {
                Value::Null => None,
                Value::Array(lines) => Some(
                    lines
                        .iter()
                        .map(|line| line.as_str().map(str::to_owned))
                        .collect::<Option<_>>()?,
                ),
                _ => return None,
            },
            placement: if record["widgetPlacement"] == "belowEditor" {
                BackendWidgetPlacement::BelowEditor
            } else {
                BackendWidgetPlacement::AboveEditor
            },
        },
        "setTitle" => BackendUiAction::Title {
            title: field("title")?,
        },
        "set_editor_text" => BackendUiAction::ComposerText {
            text: field("text")?,
        },
        _ => return None,
    })
}

pub(crate) struct Dialog {
    pub(crate) id: String,
    pub(crate) deadline: Option<Instant>,
    title: String,
    kind: Kind,
}

impl Dialog {
    pub(crate) fn parse(record: &Value) -> anyhow::Result<Self> {
        let id = record["id"]
            .as_str()
            .context("Pi extension dialog is missing its ID")?
            .to_owned();
        let field = |key: &str| record[key].as_str().unwrap_or_default().to_owned();
        let mut title = field("title");
        let kind = match record["method"].as_str() {
            Some("select") => Kind::Select(
                record["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
            ),
            Some("confirm") => {
                if let Some(message) = record["message"].as_str().filter(|s| !s.is_empty()) {
                    if !title.is_empty() {
                        title.push('\n');
                    }
                    title.push_str(message);
                }
                Kind::Confirm
            }
            Some(method @ ("input" | "editor")) => Kind::Text(BackendTextInput {
                placeholder: field("placeholder"),
                prefill: field("prefill"),
                multiline: method == "editor",
            }),
            _ => anyhow::bail!("unsupported Pi extension dialog"),
        };
        let deadline = record["timeout"]
            .as_u64()
            .and_then(|ms| Instant::now().checked_add(Duration::from_millis(ms)));
        Ok(Self {
            id,
            deadline,
            title,
            kind,
        })
    }

    pub(crate) fn event(&self) -> BackendEvent {
        let (options, text_input) = match &self.kind {
            Kind::Select(options) => (options.clone(), None),
            Kind::Confirm => (vec!["Yes".into(), "No".into()], None),
            Kind::Text(input) => (vec![], Some(input.clone())),
        };
        BackendEvent::Question {
            request_id: self.id.clone(),
            questions: vec![BackendQuestion {
                id: "answer".into(),
                text: self.title.clone(),
                options,
                text_input,
            }],
        }
    }

    pub(crate) fn response(&self, answers: &[(String, String)]) -> anyhow::Result<Value> {
        let Some((_, value)) = answers.iter().find(|(key, _)| key == "answer") else {
            return Ok(json!({"id": self.id, "cancelled": true}));
        };
        match &self.kind {
            Kind::Select(options) => {
                ensure!(options.contains(value), "not a Pi dialog option");
                Ok(json!({"id": self.id, "value": value}))
            }
            Kind::Confirm => {
                ensure!(value == "Yes" || value == "No", "expected Yes or No");
                Ok(json!({"id": self.id, "confirmed": value == "Yes"}))
            }
            Kind::Text(input) => {
                ensure!(
                    input.multiline || !value.contains(['\n', '\r']),
                    "Pi input expects a single line"
                );
                Ok(json!({"id": self.id, "value": value}))
            }
        }
    }
}
