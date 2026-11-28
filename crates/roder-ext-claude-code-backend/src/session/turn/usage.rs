use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use roder_api::inference::TokenUsage;
use serde::Deserialize;

const MAX_SCAN_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Default)]
pub(super) struct UsageCursor {
    path: Option<PathBuf>,
    offset: u64,
    skipping_line: bool,
    requests: Vec<(String, ClaudeUsage)>,
}

#[derive(Deserialize)]
struct Record {
    #[serde(rename = "type")]
    kind: String,
    #[serde(rename = "isSidechain", default)]
    is_sidechain: bool,
    message: Message,
}

#[derive(Deserialize)]
struct Message {
    id: String,
    usage: ClaudeUsage,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
struct ClaudeUsage {
    input_tokens: u32,
    output_tokens: u32,
    #[serde(default)]
    cache_creation_input_tokens: u32,
    #[serde(default)]
    cache_read_input_tokens: u32,
    output_tokens_details: Option<OutputDetails>,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
struct OutputDetails {
    thinking_tokens: Option<u32>,
}

impl ClaudeUsage {
    fn tokens(&self) -> TokenUsage {
        let input = self
            .input_tokens
            .saturating_add(self.cache_creation_input_tokens)
            .saturating_add(self.cache_read_input_tokens);
        let total = input.saturating_add(self.output_tokens);
        TokenUsage::new(input, self.output_tokens, total)
            .with_cached_prompt_tokens(self.cache_read_input_tokens)
            .with_cache_creation_prompt_tokens(self.cache_creation_input_tokens)
            .with_context_tokens(Some(total))
    }
}

impl UsageCursor {
    pub(super) fn at_end(path: Option<&Path>) -> Self {
        let offset = path
            .and_then(|path| path.metadata().ok())
            .map_or(0, |metadata| metadata.len());
        Self {
            path: path.map(Path::to_owned),
            offset,
            ..Self::default()
        }
    }

    pub(super) fn read(&mut self, path: Option<&Path>) -> Option<(TokenUsage, Option<u32>)> {
        let path = path?;
        if self.path.get_or_insert_with(|| path.to_owned()) != path {
            return None;
        }
        let mut file = File::open(path).ok()?;
        file.seek(SeekFrom::Start(self.offset)).ok()?;
        let mut reader = BufReader::new(file.take(MAX_SCAN_BYTES));
        let mut line = Vec::new();
        let mut changed = false;
        let mut scanned = 0;
        loop {
            line.clear();
            let read = reader.read_until(b'\n', &mut line).ok()? as u64;
            if read == 0 {
                break;
            }
            scanned += read;
            if !line.ends_with(b"\n") {
                if scanned == MAX_SCAN_BYTES {
                    self.offset += read;
                    self.skipping_line = true;
                }
                break;
            }
            self.offset += read;
            if std::mem::take(&mut self.skipping_line) {
                continue;
            }
            if let Ok(record) = serde_json::from_slice::<Record>(&line)
                && record.kind == "assistant"
                && !record.is_sidechain
            {
                let Message { id, usage } = record.message;
                if usage.tokens().is_empty() {
                    continue;
                }
                if let Some((_, previous)) = self
                    .requests
                    .iter_mut()
                    .find(|(existing, _)| existing == &id)
                {
                    if previous != &usage {
                        *previous = usage;
                        changed = true;
                    }
                } else {
                    self.requests.push((id, usage));
                    changed = true;
                }
            }
        }
        if !changed {
            return None;
        }
        let mut total = TokenUsage::default();
        let mut thinking = None::<u32>;
        for (_, usage) in &self.requests {
            total.add_assign(&usage.tokens());
            if let Some(tokens) = usage
                .output_tokens_details
                .as_ref()
                .and_then(|details| details.thinking_tokens)
            {
                thinking = Some(thinking.unwrap_or_default().saturating_add(tokens));
            }
        }
        Some((total, thinking))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn counts_new_main_requests_once_and_retains_the_latest_context() {
        let mut transcript = tempfile::NamedTempFile::new().unwrap();
        let record = |id: &str, output: u32, is_sidechain: bool| {
            serde_json::json!({
                "type":"assistant","isSidechain":is_sidechain,"message":{
                    "id":id,"usage":{"input_tokens":2,"cache_creation_input_tokens":3,
                    "cache_read_input_tokens":5,"output_tokens":output,
                    "output_tokens_details":{"thinking_tokens":1}}
                }
            })
        };
        writeln!(transcript, "{}", record("previous", 40, false)).unwrap();
        let mut cursor = UsageCursor::at_end(Some(transcript.path()));
        for entry in [
            record("first", 4, false),
            record("sidechain", 900, true),
            record("first", 4, false),
        ] {
            writeln!(transcript, "{entry}").unwrap();
        }
        let (first, _) = cursor.read(Some(transcript.path())).unwrap();
        assert_eq!((first.prompt_tokens, first.completion_tokens), (10, 4));
        write!(transcript, "{}", record("second", 2, false)).unwrap();
        assert!(cursor.read(Some(transcript.path())).is_none());
        writeln!(transcript).unwrap();
        let (second, thinking) = cursor.read(Some(transcript.path())).unwrap();
        assert_eq!((second.prompt_tokens, second.completion_tokens), (20, 6));
        assert_eq!(
            (
                second.cached_prompt_tokens,
                second.cache_creation_prompt_tokens
            ),
            (10, 6)
        );
        assert_eq!(second.context_tokens, Some(12));
        assert_eq!(thinking, Some(2));
    }
}
