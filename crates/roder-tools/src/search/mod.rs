mod filter;
mod glob_pattern;
#[cfg(test)]
mod tests;

use regex::RegexBuilder;
use roder_api::tools::{ToolCall, ToolExecutionContext, ToolExecutor, ToolResult, ToolSpec};
use roder_search::{
    DEFAULT_MAX_FILE_SIZE, SearchEngine, SearchMetadata, SearchMode, SearchOptions,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::backend::{WorkspaceBackendHandle, backend_from_context_or_fallback};
use crate::files::{parse, require_nonempty, result};
use crate::paging::{
    DEFAULT_PAGE_LINES, MAX_PAGE_LINES, append_continuation_instruction, clamp_limit, page_lines,
    page_metadata_with_continuation,
};
use crate::registration::ToolRegistrar;
use crate::response_format::ResponseFormat;
use crate::schema_text::{PAGE_OFFSET, PATH_FORMS};
use crate::workspace::Workspace;

#[cfg(test)]
pub(crate) use glob_pattern::normalize_relative_pattern;
pub(crate) use glob_pattern::{GlobOutcome, compile_glob, prepare_glob_pattern, visit_files};

pub(crate) fn register(
    registrar: &mut ToolRegistrar<'_>,
    workspace: Workspace,
    backend: WorkspaceBackendHandle,
) -> anyhow::Result<()> {
    registrar
        .register(GrepTool {
            workspace: workspace.clone(),
            backend: backend.clone(),
        })?
        .register(GlobTool { workspace, backend })?;
    Ok(())
}

struct GrepTool {
    workspace: Workspace,
    backend: WorkspaceBackendHandle,
}

#[async_trait::async_trait]
impl ToolExecutor for GrepTool {
    fn execution_mode(&self) -> roder_api::tools::ToolExecutionMode {
        roder_api::tools::ToolExecutionMode::SharedRead
    }
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "grep".to_string(),
            description: "Search text files for a regex or literal string. Paginated.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "path": {
                        "type": "string",
                        "default": ".",
                        "description": format!("File or directory to search. {PATH_FORMS}")
                    },
                    "glob": { "type": "string", "description": "File filter, applied before pagination." },
                    "regex": {
                        "type": "boolean",
                        "default": true,
                        "description": "false matches query literally."
                    },
                    "case_sensitive": { "type": "boolean", "default": true },
                    "word_boundary": { "type": "boolean", "default": false },
                    "mode": {
                        "type": "string",
                        "enum": ["auto", "indexed", "scan"],
                        "default": "auto",
                        "description": "auto uses the index when it narrows candidates."
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": PAGE_OFFSET
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_PAGE_LINES,
                        "default": DEFAULT_PAGE_LINES,
                        "description": "Maximum matching lines."
                    },
                    "response_format": ResponseFormat::schema_property()
                },
                "required": ["query"],
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        ctx.require_workspace()?;
        let args = parse::<GrepArgs>(&call)?;
        require_nonempty(&args.query, "query")?;
        let offset = args.offset.unwrap_or_default();
        let limit = clamp_limit(args.limit);
        let query = args.query.clone();
        let path = args.path.clone().unwrap_or_else(|| ".".to_string());
        let regex = args.regex.unwrap_or(true);
        let case_sensitive = args.case_sensitive.unwrap_or(true);
        let word_boundary = args.word_boundary.unwrap_or(false);
        let mode = args.mode.clone().unwrap_or_else(|| "auto".to_string());
        let response_format = args.response_format.unwrap_or_default();
        if regex
            && let Err(err) = RegexBuilder::new(&query)
                .case_insensitive(!case_sensitive)
                .build()
        {
            anyhow::bail!(
                "invalid regex {query:?}: {err}\nTo search for this text literally, set \"regex\": false."
            );
        }
        let backend = backend_from_context_or_fallback(&ctx, &self.workspace, &self.backend)?;
        let glob = args.glob.clone();
        let options = args.into_search_options()?;
        let (start, matches, metadata) = backend.grep_search(options).await?;
        let matches = filter::filter_grep_matches(matches, glob.as_deref())?;
        let provider_matches = matches
            .iter()
            .skip(offset)
            .take(limit)
            .cloned()
            .collect::<Vec<_>>();
        let matches = matches
            .iter()
            .map(|line| response_format.format_line(line))
            .collect::<Vec<_>>();
        let page = page_lines(&matches, offset, limit);
        let continuation_args = page.next_offset.map(|next| {
            let mut args = json!({
                "query": query,
                "path": path,
                "glob": glob,
                "regex": regex,
                "case_sensitive": case_sensitive,
                "word_boundary": word_boundary,
                "mode": mode,
                "offset": next,
                "limit": limit,
                "response_format": response_format.as_str(),
            });
            if glob.is_none() {
                args.as_object_mut().unwrap().remove("glob");
            }
            args
        });
        let mut text = page.text.clone();
        if let Some(args) = continuation_args.as_ref() {
            append_continuation_instruction(&mut text, &page, "grep", args);
        }
        // An empty success is indistinguishable from a broken tool; always
        // tell the model what was searched and how, plus likely remedies.
        if page.total == 0 {
            text = no_match_message(&query, regex, case_sensitive, &start, &metadata);
        }
        let mut data = page_metadata_with_continuation(
            start,
            offset,
            limit,
            &page,
            "grep",
            continuation_args.unwrap_or(Value::Null),
        );
        data["matches"] = json!(provider_matches);
        data["response_format"] = json!(response_format.as_str());
        merge_search_metadata(&mut data, &metadata);
        Ok(result(call, text, data, false))
    }
}

struct GlobTool {
    workspace: Workspace,
    backend: WorkspaceBackendHandle,
}

#[async_trait::async_trait]
impl ToolExecutor for GlobTool {
    fn execution_mode(&self) -> roder_api::tools::ToolExecutionMode {
        roder_api::tools::ToolExecutionMode::SharedRead
    }
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "glob".to_string(),
            description: "Find files matching a glob pattern. Paginated.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": {
                        "type": "string",
                        "description": "Supports *, ?, [..], {a,b} and **. Relative to the workspace root unless absolute, e.g. src/**/*.{ts,tsx}."
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": PAGE_OFFSET
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_PAGE_LINES,
                        "default": DEFAULT_PAGE_LINES,
                        "description": "Maximum paths."
                    },
                    "response_format": ResponseFormat::schema_property()
                },
                "required": ["pattern"],
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        ctx.require_workspace()?;
        let args = parse::<GlobArgs>(&call)?;
        require_nonempty(&args.pattern, "pattern")?;
        let backend = backend_from_context_or_fallback(&ctx, &self.workspace, &self.backend)?;
        let outcome = backend.glob(&args.pattern).await?;
        let matches = outcome.matches;
        let offset = args.offset.unwrap_or_default();
        let limit = clamp_limit(args.limit);
        let response_format = args.response_format.unwrap_or_default();
        let page = page_lines(&matches, offset, limit);
        let continuation_args = page.next_offset.map(|next| {
            json!({
                "pattern": args.pattern,
                "offset": next,
                "limit": limit,
                "response_format": response_format.as_str(),
            })
        });
        let mut text = page.text.clone();
        if let Some(args) = continuation_args.as_ref() {
            append_continuation_instruction(&mut text, &page, "glob", args);
        }
        if page.total == 0 {
            text = format!(
                "No files matched pattern {:?} ({} files considered). Relative patterns resolve from the workspace root; absolute patterns search that path directly when filesystem access is allowed. Supports *, ?, [..], {{a,b}} and **.",
                args.pattern, outcome.files_considered
            );
        }
        let mut data = page_metadata_with_continuation(
            ".".to_string(),
            offset,
            limit,
            &page,
            "glob",
            continuation_args.unwrap_or(Value::Null),
        );
        data["matches"] = json!(matches.iter().skip(offset).take(limit).collect::<Vec<_>>());
        data["response_format"] = json!(response_format.as_str());
        data["retrieval_mode"] = json!("file_name");
        data["files_considered"] = json!(outcome.files_considered);
        Ok(result(call, text, data, false))
    }
}

#[derive(Deserialize)]
struct GrepArgs {
    query: String,
    glob: Option<String>,
    path: Option<String>,
    regex: Option<bool>,
    case_sensitive: Option<bool>,
    word_boundary: Option<bool>,
    mode: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
    response_format: Option<ResponseFormat>,
}

impl GrepArgs {
    fn into_search_options(self) -> anyhow::Result<SearchOptions> {
        let mode = match self.mode.as_deref().unwrap_or("auto") {
            "auto" => SearchMode::Auto,
            "indexed" => SearchMode::Indexed,
            "scan" => SearchMode::Scan,
            other => anyhow::bail!("unsupported grep mode: {other}"),
        };
        Ok(SearchOptions {
            query: self.query,
            path: self.path.unwrap_or_else(|| ".".to_string()).into(),
            mode,
            regex: self.regex.unwrap_or(true),
            case_sensitive: self.case_sensitive.unwrap_or(true),
            word_boundary: self.word_boundary.unwrap_or(false),
            max_file_size: DEFAULT_MAX_FILE_SIZE,
        })
    }
}

#[derive(Deserialize)]
struct GlobArgs {
    pattern: String,
    offset: Option<usize>,
    limit: Option<usize>,
    response_format: Option<ResponseFormat>,
}

fn merge_search_metadata(data: &mut Value, metadata: &roder_search::SearchMetadata) {
    let Some(object) = data.as_object_mut() else {
        return;
    };
    object.insert("engine".to_string(), json!(metadata.engine.as_str()));
    object.insert("retrieval_mode".to_string(), json!("exact_text"));
    object.insert("index_version".to_string(), json!(metadata.index_version));
    object.insert(
        "candidate_files".to_string(),
        json!(metadata.candidate_files),
    );
    object.insert("verified_files".to_string(), json!(metadata.verified_files));
    object.insert("stale".to_string(), json!(metadata.stale));
    object.insert("elapsed_ms".to_string(), json!(metadata.elapsed_ms));
    object.insert("index_bytes".to_string(), json!(metadata.index_bytes));
    object.insert(
        "index_build_time_ms".to_string(),
        json!(metadata.index_build_time_ms),
    );
}

fn looks_like_regex(query: &str) -> bool {
    query.chars().any(|ch| {
        matches!(
            ch,
            '|' | '(' | ')' | '[' | ']' | '{' | '}' | '*' | '+' | '?' | '^' | '$' | '\\'
        )
    })
}

fn no_match_message(
    query: &str,
    regex: bool,
    case_sensitive: bool,
    start: &str,
    metadata: &SearchMetadata,
) -> String {
    let mode = if regex { "regex" } else { "literal string" };
    let case = if case_sensitive {
        "case-sensitive"
    } else {
        "case-insensitive"
    };
    let scope = if start.is_empty() || start == "." {
        "the workspace root"
    } else {
        start
    };
    let mut text = format!(
        "No matches for {query:?} ({mode}, {case}) under {scope}. engine={}, files_scanned={}, candidate_files={}.",
        metadata.engine.as_str(),
        metadata.verified_files,
        metadata.candidate_files,
    );
    if !regex && looks_like_regex(query) {
        text.push_str(
            "\nHint: the query contains regex syntax but was matched as a literal string; retry with \"regex\": true.",
        );
    }
    // Only the local scan engine reports a true files-walked count; the
    // runner backend reports matches only, so zero there is inconclusive.
    if metadata.candidate_files == 0
        && metadata.verified_files == 0
        && matches!(metadata.engine, SearchEngine::Scan)
    {
        text.push_str(
            "\nHint: no searchable text files were found under this path; it may be empty or contain only binary or oversized files.",
        );
    }
    text
}
