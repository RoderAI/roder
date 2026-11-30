use std::path::PathBuf;

use anyhow::ensure;
use roder_api::backend::{BackendEvent, BackendQuestion};
use roder_api::policy_mode::PolicyMode;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::hooks::{self, Event, Observation};

use super::Session;
use super::screen::trust;
use super::turn;

pub(super) enum Request {
    Trust,
    Permission(PathBuf),
    Question {
        reply: PathBuf,
        input: Value,
        questions: Vec<BackendQuestion>,
    },
}

impl Session {
    pub(super) fn drain_requests(&mut self) {
        for request in self.requests.drain().map(|(_, request)| request) {
            match request {
                Request::Trust => {}
                Request::Permission(reply) => {
                    let _ = hooks::reply(&reply, permission(false));
                }
                Request::Question { reply, .. } => {
                    let _ = hooks::reply(
                        &reply,
                        json!({"hookSpecificOutput":{
                            "hookEventName":"PreToolUse","permissionDecision":"deny",
                            "permissionDecisionReason":"The Roder turn ended",
                        }}),
                    );
                }
            }
        }
    }

    pub(super) fn observe_hooks(&mut self) -> anyhow::Result<()> {
        for Observation { event, request } in hooks::drain(self.pane.state_dir())? {
            let Some(turn) = self
                .turn
                .as_mut()
                .filter(|turn| turn.pending_prompt.is_none())
            else {
                if let Some(reply) = request {
                    hooks::reply(&reply, json!({}))?;
                }
                continue;
            };
            if let Some(reply) = request {
                let id = Uuid::new_v4().to_string();
                match event {
                    Event::PermissionRequest {
                        tool_name,
                        tool_input,
                    } => {
                        let description = format!(
                            "Allow Claude Code to use {tool_name}?\n\n{}",
                            turn::tool_text(&tool_input)
                        );
                        self.requests.insert(id.clone(), Request::Permission(reply));
                        self.events.push_back(BackendEvent::Approval {
                            request_id: id,
                            description,
                        });
                    }
                    Event::PreToolUse {
                        tool_name,
                        tool_use_id,
                        tool_input,
                    } if tool_name == "AskUserQuestion" => {
                        turn.start_tool(
                            &mut self.events,
                            tool_use_id,
                            tool_name,
                            tool_input.clone(),
                        );
                        if let Some(questions) = hooks::questions(&tool_input) {
                            self.requests.insert(
                                id.clone(),
                                Request::Question {
                                    reply,
                                    input: tool_input,
                                    questions: questions.clone(),
                                },
                            );
                            self.events.push_back(BackendEvent::Question {
                                request_id: id,
                                questions,
                            });
                        } else {
                            hooks::reply(&reply, json!({}))?;
                            self.events.push_back(BackendEvent::Notice(
                                "Claude Code opened a question that needs its native terminal controls.".into(),
                            ));
                        }
                    }
                    _ => hooks::reply(&reply, json!({}))?,
                }
            } else {
                turn.observe(event, &mut self.events);
            }
        }
        Ok(())
    }

    pub(super) async fn approve_request(
        &mut self,
        request_id: &str,
        approved: bool,
    ) -> anyhow::Result<()> {
        match self.requests.get(request_id) {
            Some(Request::Trust) => trust(&mut self.pane, approved).await?,
            Some(Request::Permission(reply)) => hooks::reply(reply, permission(approved))?,
            _ => anyhow::bail!("Claude Code approval expired"),
        }
        let request = self.requests.remove(request_id);
        if !approved && matches!(request, Some(Request::Trust)) {
            self.finish("interrupted");
        }
        Ok(())
    }

    pub(super) fn answer_question(
        &mut self,
        request_id: &str,
        answers: Vec<(String, String)>,
    ) -> anyhow::Result<()> {
        let Some(Request::Question {
            reply,
            input,
            questions,
        }) = self.requests.get(request_id)
        else {
            anyhow::bail!("Claude Code question expired");
        };
        ensure!(
            answers.len() == questions.len(),
            "answer every Claude Code question"
        );
        let mut result = serde_json::Map::new();
        for (key, answer) in answers {
            let question = questions
                .iter()
                .find(|q| q.id == key)
                .ok_or_else(|| anyhow::anyhow!("unknown Claude Code question {key}"))?;
            ensure!(
                !answer.trim().is_empty() && answer.len() <= 4096,
                "invalid Claude Code answer"
            );
            result.insert(question.text.clone(), json!(answer));
        }
        ensure!(
            result.len() == questions.len(),
            "answer each Claude Code question exactly once"
        );
        let mut input = input.clone();
        input["answers"] = Value::Object(result);
        hooks::reply(
            reply,
            json!({"hookSpecificOutput":{
                "hookEventName":"PreToolUse","permissionDecision":"allow","updatedInput":input
            }}),
        )?;
        self.requests.remove(request_id);
        Ok(())
    }
}

fn permission(approved: bool) -> Value {
    let decision = if approved {
        json!({"behavior":"allow"})
    } else {
        json!({"behavior":"deny","message":"The user denied permission in Roder"})
    };
    json!({"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":decision}})
}

pub(super) fn permission_mode(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Default => "default",
        PolicyMode::AcceptAll => "acceptEdits",
        PolicyMode::Plan => "plan",
        PolicyMode::Bypass => "bypassPermissions",
    }
}
