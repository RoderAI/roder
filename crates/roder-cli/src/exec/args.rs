use std::path::PathBuf;

use roder_api::ModelRef;

use crate::{CliOptions, parse_policy_mode, parse_runtime_profile};

#[derive(Debug, Clone)]
pub(crate) struct ExecCli {
    pub prompt: Option<String>,
    /// `-` was given: read stdin even when it is a terminal.
    pub prompt_from_stdin: bool,
    /// `--model` as given on the command line, before config defaults.
    pub model: Option<ModelRef>,
    pub effort: Option<String>,
    pub service_tier: Option<String>,
    pub resume: ExecResume,
    pub json: bool,
    pub output_last_message: Option<PathBuf>,
    pub skip_git_repo_check: bool,
    pub ephemeral: bool,
    pub task_ledger_required: bool,
    pub images: Vec<PathBuf>,
    pub cli_options: CliOptions,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ExecResume {
    New,
    Thread(String),
    /// The newest thread, from this directory unless `all_directories`.
    Last {
        all_directories: bool,
    },
}

const HELP: &str = "\
Usage: roder exec [OPTIONS] [PROMPT]
       roder exec [OPTIONS] resume [THREAD_ID|--last] [PROMPT]

Options:
  --model <BACKEND/PROVIDER/ID>  model for this run (roder/<provider>/<model_id>); your default stays
  --effort <LEVEL>               reasoning effort for this run, for example high
  --service-tier <TIER>          provider service tier for this run, for example priority
  --verbosity <LEVEL>            response detail for this run: low, medium, or high (OpenAI models)
  --json                         emit JSONL events to stdout
  --output-last-message <FILE>   write final assistant text to FILE
  --skip-git-repo-check          allow benchmark sandboxes without git metadata
  --ephemeral                    request an ephemeral thread where supported
  --task-ledger-required         require eval task ledger updates before work
  --profile <PROFILE>            select runtime profile, for example eval
  --mode <MODE>                  select policy mode, for example bypass
  --image <FILE>                 attach local image input
  --browser-use                  enable the browser-use provider for this run
  --record-api-transcript <FILE> capture the app-server API transcript as JSONL
  --last                         with resume: continue the newest thread from this directory
  --all                          with resume: let --last pick a thread from any directory
  -                              read prompt from stdin
  --                             treat everything after it as prompt text
  -h, --help                     show this help

Input piped to stdin beside a PROMPT is added to it. roder waits for stdin to
close, so redirect it from /dev/null when a script leaves it open.

Default stdout is the final assistant message only; diagnostics are written to stderr.";

pub(super) fn print_exec_help() {
    println!("{HELP}");
}

pub(super) fn wants_help(args: &[String]) -> bool {
    args.iter()
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--help" || arg == "-h")
}

/// A lone `-`, and text that merely starts with a dash such as a quoted list
/// item, are not options.
fn is_option(arg: &str) -> bool {
    let name = arg.split_once('=').map_or(arg, |(name, _)| name);
    name.len() > 1 && name.starts_with('-') && !name.contains(char::is_whitespace)
}

struct OptionValue<'a> {
    name: &'a str,
    inline: Option<&'a str>,
}

impl OptionValue<'_> {
    /// The value after `=`, or the next argument.
    fn take(&self, rest: &mut std::slice::Iter<'_, String>) -> anyhow::Result<String> {
        let value = match self.inline {
            Some(value) => value.to_string(),
            None => rest
                .next()
                .filter(|value| !value.starts_with("--"))
                .cloned()
                .unwrap_or_default(),
        };
        anyhow::ensure!(!value.trim().is_empty(), "{} requires a value", self.name);
        Ok(value)
    }

    fn flag(&self) -> anyhow::Result<bool> {
        anyhow::ensure!(self.inline.is_none(), "{} takes no value", self.name);
        Ok(true)
    }
}

pub(crate) fn parse_exec_cli(args: &[String]) -> anyhow::Result<ExecCli> {
    let mut cli_options = CliOptions {
        one_shot: true,
        ..CliOptions::for_turns()
    };
    let mut explicit_backend = None;
    let mut raw_model = None;
    let mut effort = None;
    let mut service_tier = None;
    let mut positionals: Vec<String> = Vec::new();
    let mut literal: Vec<String> = Vec::new();
    let mut resuming = false;
    let mut last = false;
    let mut all_directories = false;
    let mut prompt_from_stdin = false;
    let mut json = false;
    let mut output_last_message = None;
    let mut skip_git_repo_check = false;
    let mut ephemeral = false;
    let mut task_ledger_required = false;
    let mut images = Vec::new();

    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if arg == "--" {
            literal.extend(rest.by_ref().cloned());
            break;
        }
        if arg == "-" {
            prompt_from_stdin = true;
            continue;
        }
        if !is_option(arg) {
            if arg == "resume" && !resuming && positionals.is_empty() && !prompt_from_stdin {
                resuming = true;
            } else {
                positionals.push(arg.clone());
            }
            continue;
        }
        let (name, inline) = arg
            .split_once('=')
            .map_or((arg.as_str(), None), |(name, value)| (name, Some(value)));
        let option = OptionValue { name, inline };
        match name {
            "--backend" => {
                explicit_backend = Some(crate::parse_backend(&option.take(&mut rest)?)?);
            }
            "--model" => raw_model = Some(option.take(&mut rest)?),
            "--effort" => effort = Some(option.take(&mut rest)?),
            "--service-tier" => service_tier = Some(option.take(&mut rest)?),
            "--verbosity" => {
                let value = option.take(&mut rest)?;
                anyhow::ensure!(
                    matches!(value.as_str(), "low" | "medium" | "high"),
                    "unsupported --verbosity {value:?}; expected low, medium, or high"
                );
                cli_options.verbosity = Some(value);
            }
            "--json" => json = option.flag()?,
            "--output-last-message" => {
                output_last_message = Some(PathBuf::from(option.take(&mut rest)?));
            }
            "--skip-git-repo-check" => skip_git_repo_check = option.flag()?,
            "--ephemeral" => ephemeral = option.flag()?,
            "--task-ledger-required" => task_ledger_required = option.flag()?,
            "--image" => images.push(PathBuf::from(option.take(&mut rest)?)),
            "--last" => last = option.flag()?,
            "--all" => all_directories = option.flag()?,
            "--mode" => {
                cli_options.policy_mode = Some(parse_policy_mode(&option.take(&mut rest)?)?);
            }
            "--profile" => {
                cli_options.runtime_profile =
                    Some(parse_runtime_profile(&option.take(&mut rest)?)?);
            }
            "--record-api-transcript" => {
                cli_options.record_api_transcript = Some(PathBuf::from(option.take(&mut rest)?));
            }
            "--browser-use" => cli_options.browser_use = option.flag()?,
            _ => anyhow::bail!(
                "unknown option {name:?}; see `roder exec --help`, or put `--` before prompt text that starts with a dash"
            ),
        }
    }

    let resume = if !resuming {
        anyhow::ensure!(
            !last && !all_directories,
            "--last and --all only work with `roder exec resume`"
        );
        ExecResume::New
    } else if last || positionals.is_empty() {
        ExecResume::Last { all_directories }
    } else {
        anyhow::ensure!(
            !all_directories,
            "--all only works with `resume --last`, not with a thread ID"
        );
        ExecResume::Thread(positionals.remove(0))
    };
    positionals.extend(literal);

    crate::args::apply_backend_and_model(&mut cli_options, explicit_backend, raw_model.as_deref())?;
    crate::require_native_backend(cli_options.backend, "exec")?;
    Ok(ExecCli {
        prompt: (!positionals.is_empty()).then(|| positionals.join(" ")),
        prompt_from_stdin,
        model: cli_options.model_ref.clone(),
        effort,
        service_tier,
        resume,
        json,
        output_last_message,
        skip_git_repo_check,
        ephemeral,
        task_ledger_required,
        images,
        cli_options,
    })
}

#[cfg(test)]
mod tests {
    use roder_api::inference::RuntimeProfile;
    use roder_api::policy_mode::PolicyMode;
    use roder_api_transcript::{ApiTranscriptRecord, SUPPORTED_SCHEMA_VERSION};
    use roder_app_server::transcript::TranscriptRecorder;

    use super::*;
    use crate::exec::push_exec_transcript_header;

    #[test]
    fn exec_cli_parses_prompt_and_harness_flags() {
        let args = vec![
            "--json".to_string(),
            "--profile".to_string(),
            "eval".to_string(),
            "--mode=bypass".to_string(),
            "--skip-git-repo-check".to_string(),
            "--task-ledger-required".to_string(),
            "--output-last-message".to_string(),
            "/tmp/last.txt".to_string(),
            "reply".to_string(),
            "ok".to_string(),
        ];

        let parsed = parse_exec_cli(&args).unwrap();
        assert_eq!(parsed.prompt.as_deref(), Some("reply ok"));
        assert!(parsed.json);
        assert!(parsed.skip_git_repo_check);
        assert!(parsed.task_ledger_required);
        assert_eq!(parsed.cli_options.policy_mode, Some(PolicyMode::Bypass));
        assert_eq!(
            parsed.cli_options.runtime_profile,
            Some(RuntimeProfile::Eval)
        );
        assert_eq!(
            parsed.output_last_message.as_deref(),
            Some(std::path::Path::new("/tmp/last.txt"))
        );
    }

    #[test]
    fn exec_cli_parses_record_api_transcript() {
        let args = vec![
            "--record-api-transcript".to_string(),
            "/tmp/exec-transcript.jsonl".to_string(),
            "reply ok".to_string(),
        ];
        let parsed = parse_exec_cli(&args).unwrap();
        assert_eq!(
            parsed.cli_options.record_api_transcript.as_deref(),
            Some(std::path::Path::new("/tmp/exec-transcript.jsonl"))
        );

        let args = vec!["--record-api-transcript=/tmp/t.jsonl".to_string()];
        let parsed = parse_exec_cli(&args).unwrap();
        assert_eq!(
            parsed.cli_options.record_api_transcript.as_deref(),
            Some(std::path::Path::new("/tmp/t.jsonl"))
        );
    }

    #[test]
    fn exec_transcript_header_marks_exec_feature() {
        let recorder = TranscriptRecorder::default();
        push_exec_transcript_header(&recorder).unwrap();
        let records = recorder.records();
        assert_eq!(records.len(), 1);
        let ApiTranscriptRecord::Header(header) = &records[0] else {
            panic!("expected header record, got {records:?}");
        };
        assert_eq!(header.schema_version, SUPPORTED_SCHEMA_VERSION);
        assert_eq!(
            header.features,
            vec!["exec".to_string(), "app-server".to_string()]
        );
    }

    fn parse(args: &[&str]) -> anyhow::Result<ExecCli> {
        parse_exec_cli(&args.iter().map(ToString::to_string).collect::<Vec<_>>())
    }

    #[test]
    fn exec_cli_parses_resume_with_options_on_either_side() {
        let here = ExecResume::Last {
            all_directories: false,
        };
        let thread = ExecResume::Thread("thread_1".to_string());
        for (args, resume, prompt) in [
            (&["resume", "--last", "go"][..], &here, Some("go")),
            (&["--json", "resume", "--last", "go"], &here, Some("go")),
            (&["resume", "go", "--last"], &here, Some("go")),
            (&["resume"], &here, None),
            (&["resume", "thread_1", "go", "on"], &thread, Some("go on")),
            (&["resume", "--json", "thread_1"], &thread, None),
            (&["resume", "thread_1", "--", "--go"], &thread, Some("--go")),
        ] {
            let parsed = parse(args).unwrap();
            assert_eq!(&parsed.resume, resume, "{args:?}");
            assert_eq!(parsed.prompt.as_deref(), prompt, "{args:?}");
        }
        let all = parse(&["resume", "--last", "--all", "-"]).unwrap();
        assert_eq!(
            all.resume,
            ExecResume::Last {
                all_directories: true
            }
        );
        assert!(all.prompt_from_stdin);
        assert!(all.prompt.is_none());
        assert!(parse(&["--last", "go"]).is_err());
        assert!(parse(&["resume", "--all", "thread_1"]).is_err());
    }

    #[test]
    fn exec_cli_rejects_unknown_options_and_missing_values() {
        for args in [
            &["--modle", "x", "hi"][..],
            &["-x", "hi"],
            &["--jsn=1", "hi"],
            &["--json=yes", "hi"],
            &["--effort"],
            &["--effort="],
            &["--output-last-message", "--json", "hi"],
            &["--verbosity", "loud", "hi"],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn exec_cli_keeps_prompt_text_that_starts_with_a_dash() {
        for args in [&["--", "--json", "-"][..], &["--json", "--", "--json", "-"]] {
            let parsed = parse(args).unwrap();
            assert_eq!(parsed.prompt.as_deref(), Some("--json -"));
            assert!(!parsed.prompt_from_stdin);
        }
        let quoted = parse(&["- fix the parser", "--json"]).unwrap();
        assert_eq!(quoted.prompt.as_deref(), Some("- fix the parser"));
        assert!(!wants_help(&["--".into(), "--help".into()]));
        assert!(wants_help(&["--json".into(), "-h".into()]));
    }

    #[test]
    fn exec_cli_parses_per_run_model_settings() {
        let parsed = parse(&[
            "--effort",
            "high",
            "--service-tier=priority",
            "--verbosity",
            "low",
            "hi",
        ])
        .unwrap();
        assert_eq!(parsed.effort.as_deref(), Some("high"));
        assert_eq!(parsed.service_tier.as_deref(), Some("priority"));
        assert_eq!(parsed.cli_options.verbosity.as_deref(), Some("low"));
        assert_eq!(parsed.model, None);
    }

    #[test]
    fn the_first_turn_waits_for_mcp_servers() {
        let parsed = parse_exec_cli(&["hello".to_string()]).unwrap();
        assert_eq!(parsed.cli_options.mcp_start, crate::McpStart::Wait);
    }
}
