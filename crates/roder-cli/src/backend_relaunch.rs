//! Relaunch the TUI with a different agent backend (`/backend`, `/model`, or
//! Ctrl+P > Agent backend / Models).
//!
//! A backend is bound when the in-process app-server starts, so switching
//! re-runs this binary with the original arguments and either `--model
//! <backend>/<provider>/<model_id>` or `--backend <id>`.

use std::process::Command;

use roder_api::ModelRef;

use crate::args::PICKED_MODEL_FLAG;

/// Original CLI arguments with backend-specific selections removed and the new
/// backend (or canonical `ModelRef`) appended. `resume` targets a backend-owned
/// thread, and a transcript path would be overwritten. A model that replaces a
/// typed `--model` still applies to this session only.
pub(crate) fn relaunch_args(
    original: &[String],
    backend: &str,
    model_ref: Option<&ModelRef>,
) -> Vec<String> {
    let mut args = Vec::with_capacity(original.len() + 3);
    let mut model_typed = false;
    let mut model_picked = false;
    let mut i = 0;
    while i < original.len() {
        let arg = original[i].as_str();
        match arg {
            "--model" => {
                model_typed = true;
                i += 1;
            }
            PICKED_MODEL_FLAG => model_picked = true,
            "--backend" | "--record-api-transcript" => i += 1,
            "resume" => {
                if original
                    .get(i + 1)
                    .is_some_and(|value| !value.starts_with("--"))
                {
                    i += 1;
                }
            }
            _ if arg.starts_with("--model=") => model_typed = true,
            _ if arg.starts_with("--backend=") || arg.starts_with("--record-api-transcript=") => {}
            _ => args.push(original[i].clone()),
        }
        i += 1;
    }
    if let Some(model_ref) = model_ref {
        args.push("--model".to_string());
        args.push(model_ref.to_string());
        if model_picked || !model_typed {
            args.push(PICKED_MODEL_FLAG.to_string());
        }
    } else if backend != roder_api::BACKEND_RODER {
        args.push("--backend".to_string());
        args.push(backend.to_string());
    }
    args
}

/// Replace this process with Roder running on `backend` (and optional target
/// `model_ref`). Only returns on error.
pub(crate) fn relaunch(backend: &str, model_ref: Option<&ModelRef>) -> anyhow::Result<()> {
    let exe = std::env::current_exe()?;
    let original = std::env::args().skip(1).collect::<Vec<_>>();
    let mut command = Command::new(exe);
    command
        .env_remove("RODER_BACKEND")
        .env_remove("RODER_PROVIDER")
        .env_remove("RODER_MODEL")
        .args(relaunch_args(&original, backend, model_ref));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        Err(command.exec().into())
    }
    #[cfg(not(unix))]
    {
        let status = command.status()?;
        std::process::exit(status.code().unwrap_or(1));
    }
}

#[cfg(test)]
mod tests {
    use roder_api::ModelRef;

    use super::relaunch_args;
    use crate::args::parse_cli_options;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn replaces_backend_and_drops_backend_owned_selections() {
        let original = args(&[
            "--config-dir",
            "/tmp/cfg",
            "--backend",
            "codex",
            "--model=codex/openai/gpt-6-sol",
            "resume",
            "thread-1",
            "--yolo",
        ]);
        assert_eq!(
            relaunch_args(&original, "antigravity", None),
            args(&[
                "--config-dir",
                "/tmp/cfg",
                "--yolo",
                "--backend",
                "antigravity"
            ])
        );
    }

    #[test]
    fn native_backend_needs_no_flag() {
        let original = args(&[
            "--backend=antigravity",
            "--model",
            "antigravity/google/gemini-test",
            "resume",
            "--yolo",
        ]);
        assert_eq!(relaunch_args(&original, "roder", None), args(&["--yolo"]));
    }

    #[test]
    fn relaunch_with_model_ref_passes_canonical_model_flag() {
        let original = args(&[
            "--config-dir",
            "/tmp/cfg",
            "--backend=roder",
            "--model=roder/mock/mock",
            "--yolo",
        ]);
        let target = ModelRef::parse("codex/openai/gpt-6.2-astra").unwrap();
        assert_eq!(
            relaunch_args(&original, "codex", Some(&target)),
            args(&[
                "--config-dir",
                "/tmp/cfg",
                "--yolo",
                "--model",
                "codex/openai/gpt-6.2-astra",
            ])
        );
    }

    #[test]
    fn only_a_typed_model_stays_with_the_session() {
        let target = ModelRef::parse("roder/mock/mock").unwrap();
        for (original, for_this_run) in [
            (&["--yolo"][..], false),
            (&["--backend", "codex"], false),
            (&["--model=codex/openai/gpt-6-sol"], true),
            (&["--model", "codex/openai/gpt-6-sol"], true),
            (
                &["--model", "codex/openai/gpt-6-sol", "--model-picked"],
                false,
            ),
        ] {
            let relaunched = relaunch_args(&args(original), "roder", Some(&target));
            let options = parse_cli_options(&relaunched).unwrap();
            assert_eq!(options.model_ref.as_ref(), Some(&target));
            assert_eq!(options.model_for_this_run, for_this_run, "{original:?}");
        }
    }
}
