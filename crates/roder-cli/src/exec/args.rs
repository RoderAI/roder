use std::path::PathBuf;

use crate::{CliOptions, parse_policy_mode, parse_runtime_profile};

#[derive(Debug, Clone)]
pub(crate) struct ExecCli {
    pub prompt: Option<String>,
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
    Last,
}

pub(super) fn print_exec_help() {
    println!(
        "Usage: roder exec [OPTIONS] [PROMPT]\n       roder exec resume [THREAD_ID|--last] [PROMPT]\n\nOptions:\n  --model <BACKEND/PROVIDER/ID>  select canonical model reference (roder/<provider>/<model_id>)\n  --json                         emit JSONL events to stdout\n  --output-last-message <FILE>   write final assistant text to FILE\n  --skip-git-repo-check          allow benchmark sandboxes without git metadata\n  --ephemeral                    request an ephemeral thread where supported\n  --task-ledger-required         require eval task ledger updates before work\n  --profile <PROFILE>            select runtime profile, for example eval\n  --mode <MODE>                  select policy mode, for example bypass\n  --image <FILE>                 attach local image input\n  --record-api-transcript <FILE> capture the app-server API transcript as JSONL\n  -                              read prompt from stdin\n  -h, --help                     show this help\n\nDefault stdout is the final assistant message only; diagnostics are written to stderr."
    );
}

pub(crate) fn parse_exec_cli(args: &[String]) -> anyhow::Result<ExecCli> {
    let mut cli_options = CliOptions::default();
    let mut explicit_backend = None;
    let mut raw_model = None;
    let mut prompt_parts = Vec::new();
    let mut resume = ExecResume::New;
    let mut json = false;
    let mut output_last_message = None;
    let mut skip_git_repo_check = false;
    let mut ephemeral = false;
    let mut task_ledger_required = false;
    let mut images = Vec::new();
    let mut i = 0;

    if args.first().map(String::as_str) == Some("resume") {
        resume = ExecResume::Last;
        i = 1;
        if let Some(arg) = args.get(i)
            && !arg.starts_with('-')
        {
            resume = ExecResume::Thread(arg.clone());
            i += 1;
        }
    }

    while i < args.len() {
        match args[i].as_str() {
            "--backend" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--backend requires a backend ID"))?;
                explicit_backend = Some(crate::parse_backend(value)?);
                i += 1;
            }
            arg if arg.starts_with("--backend=") => {
                explicit_backend = Some(crate::parse_backend(&arg["--backend=".len()..])?);
            }
            "--model" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--model requires a value"))?;
                raw_model = Some(value.clone());
                i += 1;
            }
            arg if arg.starts_with("--model=") => {
                raw_model = Some(arg["--model=".len()..].to_string());
            }
            "--json" => json = true,
            "--output-last-message" => {
                let Some(path) = args.get(i + 1) else {
                    anyhow::bail!("--output-last-message requires a file");
                };
                output_last_message = Some(PathBuf::from(path));
                i += 1;
            }
            arg if arg.starts_with("--output-last-message=") => {
                output_last_message = Some(PathBuf::from(&arg["--output-last-message=".len()..]));
            }
            "--skip-git-repo-check" => skip_git_repo_check = true,
            "--ephemeral" => ephemeral = true,
            "--task-ledger-required" => task_ledger_required = true,
            "--image" => {
                let Some(path) = args.get(i + 1) else {
                    anyhow::bail!("--image requires a file");
                };
                images.push(PathBuf::from(path));
                i += 1;
            }
            arg if arg.starts_with("--image=") => {
                images.push(PathBuf::from(&arg["--image=".len()..]));
            }
            "--last" if matches!(resume, ExecResume::Last) => {
                resume = ExecResume::Last;
            }
            "--mode" => {
                let Some(mode) = args.get(i + 1) else {
                    anyhow::bail!("--mode requires a value");
                };
                cli_options.policy_mode = Some(parse_policy_mode(mode)?);
                i += 1;
            }
            arg if arg.starts_with("--mode=") => {
                cli_options.policy_mode = Some(parse_policy_mode(&arg["--mode=".len()..])?);
            }
            "--profile" => {
                let Some(profile) = args.get(i + 1) else {
                    anyhow::bail!("--profile requires a value");
                };
                cli_options.runtime_profile = Some(parse_runtime_profile(profile)?);
                i += 1;
            }
            arg if arg.starts_with("--profile=") => {
                cli_options.runtime_profile =
                    Some(parse_runtime_profile(&arg["--profile=".len()..])?);
            }
            "--record-api-transcript" => {
                let Some(path) = args.get(i + 1) else {
                    anyhow::bail!("--record-api-transcript requires a path");
                };
                cli_options.record_api_transcript = Some(PathBuf::from(path));
                i += 1;
            }
            arg if arg.starts_with("--record-api-transcript=") => {
                cli_options.record_api_transcript =
                    Some(PathBuf::from(&arg["--record-api-transcript=".len()..]));
            }
            "--browser-use" => cli_options.browser_use = true,
            "-" => prompt_parts.push("-".to_string()),
            arg => prompt_parts.push(arg.to_string()),
        }
        i += 1;
    }

    crate::args::apply_backend_and_model(&mut cli_options, explicit_backend, raw_model.as_deref())?;
    crate::require_native_backend(cli_options.backend, "exec")?;
    Ok(ExecCli {
        prompt: if prompt_parts.is_empty() {
            None
        } else {
            Some(prompt_parts.join(" "))
        },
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

    #[test]
    fn exec_cli_parses_resume_last() {
        let args = vec!["resume".to_string(), "--last".to_string(), "-".to_string()];
        let parsed = parse_exec_cli(&args).unwrap();
        assert_eq!(parsed.resume, ExecResume::Last);
        assert_eq!(parsed.prompt.as_deref(), Some("-"));
    }

    #[test]
    fn exec_cli_parses_resume_thread() {
        let args = vec![
            "resume".to_string(),
            "thread_1".to_string(),
            "continue".to_string(),
        ];
        let parsed = parse_exec_cli(&args).unwrap();
        assert_eq!(parsed.resume, ExecResume::Thread("thread_1".to_string()));
        assert_eq!(parsed.prompt.as_deref(), Some("continue"));
    }
}
