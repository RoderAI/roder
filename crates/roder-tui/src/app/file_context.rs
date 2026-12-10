//! Text inputs carry document snapshots across every supported backend. The
//! suffix can also restore attachment chips when editing a queued turn.
use super::{PromptAttachment, tool_timeline::cache_attachment};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, path::Path};

const HEADER: &str = "\n\nAttached files (JSON):\n";

#[derive(Serialize, Deserialize)]
struct Document {
    name: String,
    encoding: Encoding,
    content: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Encoding {
    Utf8,
    Base64,
}

pub(super) fn with_files(text: &str, attachments: &[PromptAttachment]) -> anyhow::Result<String> {
    let mut files = Vec::new();
    for attachment in attachments.iter().filter(|a| !a.is_image()) {
        let Some(path) = attachment.path() else {
            continue;
        };
        let bytes = std::fs::read(path)?;
        let (encoding, content) = match String::from_utf8(bytes) {
            Ok(text) if !text.contains('\0') => (Encoding::Utf8, text),
            Ok(binary) => (Encoding::Base64, STANDARD.encode(binary.as_bytes())),
            Err(binary) => (Encoding::Base64, STANDARD.encode(binary.as_bytes())),
        };
        files.push(Document {
            name: attachment.label(),
            encoding,
            content,
        });
    }
    if files.is_empty() {
        return Ok(text.to_owned());
    }
    Ok(format!("{text}{HEADER}{}", serde_json::to_string(&files)?))
}

fn split(message: &str) -> Option<(&str, Vec<Document>)> {
    let (prompt, files) = message.rsplit_once(HEADER)?;
    let files: Vec<Document> = serde_json::from_str(files).ok()?;
    (!files.is_empty()
        && files.iter().all(|f| {
            Path::new(&f.name).file_name().and_then(|s| s.to_str()) == Some(f.name.as_str())
        }))
    .then_some((prompt, files))
}

pub(super) fn display(message: &str) -> String {
    let Some((prompt, files)) = split(message) else {
        return message.to_owned();
    };
    let names = files
        .iter()
        .map(|f| f.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{}attached file{}: {names}",
        if prompt.is_empty() {
            String::new()
        } else {
            format!("{prompt}\n")
        },
        super::prompt_queue::plural_s(files.len())
    )
}

pub(super) fn edit(message: &str) -> anyhow::Result<(Cow<'_, str>, Vec<PromptAttachment>)> {
    let Some((prompt, files)) = split(message) else {
        return Ok((message.into(), Vec::new()));
    };
    let dir = tempfile::tempdir()?;
    let mut attachments = Vec::new();
    for file in files {
        let path = dir.path().join(file.name);
        let bytes = match file.encoding {
            Encoding::Utf8 => file.content.into_bytes(),
            Encoding::Base64 => STANDARD.decode(file.content)?,
        };
        std::fs::write(&path, bytes)?;
        attachments.push(PromptAttachment::new(cache_attachment(&path)?));
    }
    Ok((prompt.into(), attachments))
}
