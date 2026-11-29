use std::path::{Path, PathBuf};

use roder_api::backend::BackendQuestion;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::store::read_json;

#[derive(Debug, Deserialize)]
#[serde(tag = "hook_event_name")]
pub(crate) enum Event {
    MessageDisplay {
        message_id: String,
        index: usize,
        delta: String,
    },
    PreToolUse {
        tool_name: String,
        tool_use_id: String,
        tool_input: Value,
    },
    PermissionRequest {
        tool_name: String,
        tool_input: Value,
    },
    PostToolUse {
        tool_name: String,
        tool_use_id: String,
        tool_response: Value,
    },
    PostToolUseFailure {
        tool_name: String,
        tool_use_id: String,
        error: String,
    },
    Stop {
        last_assistant_message: Option<String>,
    },
    StopFailure {
        error: Option<String>,
        last_assistant_message: Option<String>,
    },
}

pub(crate) struct Observation {
    pub request: Option<PathBuf>,
    pub event: Event,
}

pub(crate) fn drain(root: &Path) -> anyhow::Result<Vec<Observation>> {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some((kind, token)) = name.to_str().and_then(|name| name.split_once('.')) else {
            continue;
        };
        if !matches!(kind, "event" | "request")
            || token.len() != 12
            || !token.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            continue;
        }
        let reply = (kind == "request").then(|| root.join(format!("reply.{token}")));
        paths.push((entry.metadata()?.modified()?, entry.path(), reply));
    }
    paths.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let mut events = Vec::with_capacity(paths.len());
    for (_, path, request) in paths {
        let event = read_json(&path);
        std::fs::remove_file(path)?;
        if let Ok(event) = event {
            events.push(Observation { request, event });
        }
    }
    Ok(events)
}

pub(crate) fn reply(path: &Path, value: Value) -> anyhow::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().expect("hook reply directory"))?;
    serde_json::to_writer(file.as_file_mut(), &value)?;
    file.persist(path)?;
    Ok(())
}

pub(crate) fn questions(input: &Value) -> Option<Vec<BackendQuestion>> {
    input["questions"]
        .as_array()?
        .iter()
        .enumerate()
        .map(|(i, question)| {
            if question["multiSelect"] == true {
                return None;
            }
            let text = question["question"].as_str()?.to_owned();
            let options = question["options"]
                .as_array()?
                .iter()
                .map(|option| option["label"].as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()?;
            Some(BackendQuestion {
                id: (i + 1).to_string(),
                text,
                options,
                text_input: None,
            })
        })
        .collect::<Option<Vec<_>>>()
        .filter(|questions| !questions.is_empty())
}

pub(crate) fn settings() -> String {
    fn file_hook(file: &str) -> Value {
        let command = format!(
            r#"state="$RODER_CLAUDE_TERMINAL_STATE"; test -d "$state" && cat > "$state/{file}.$$" && mv "$state/{file}.$$" "$state/{file}""#,
        );
        json!({"hooks":[{"type":"command","command":command,"timeout":5}]})
    }

    fn spool(matcher: Option<&str>, request: bool) -> Value {
        let mut command = String::from(
            r#"state="$RODER_CLAUDE_TERMINAL_STATE"
test -d "$state" || exit 0
pending=$(mktemp "$state/pending.XXXXXXXXXXXX") || exit 0
token=${pending##*.}
cat > "$pending" || exit 0
"#,
        );
        if request {
            command.push_str(
                r#"
mv "$pending" "$state/request.$token" || exit 0
reply="$state/reply.$token"
while test -d "$state" && ! test -f "$reply"; do sleep 0.1; done
test -f "$reply" && cat "$reply"
unlink "$reply" 2>/dev/null || :
"#,
            );
        } else {
            command.push_str(r#"mv "$pending" "$state/event.$token""#);
        }
        let mut hook = json!({"hooks":[{"type":"command","command":command,"timeout":if request { 120 } else { 5 }}]});
        if let Some(matcher) = matcher {
            hook["matcher"] = json!(matcher);
        }
        hook
    }

    json!({"hooks":{
        "SessionStart": [file_hook("session.json")],
        "UserPromptSubmit": [file_hook("prompt.json")],
        "MessageDisplay": [spool(None, false)],
        "PreToolUse": [spool(None, false), spool(Some("AskUserQuestion"), true)],
        "PermissionRequest": [spool(None, true)],
        "PostToolUse": [spool(None, false)],
        "PostToolUseFailure": [spool(None, false)],
        "Stop": [spool(None, false)],
        "StopFailure": [spool(None, false)],
    }})
    .to_string()
}
