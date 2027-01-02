//! The front matter that opens a workflow file.
//!
//! ```js
//! /**
//!  * ---
//!  * name: survey
//!  * description: Survey a topic
//!  * phase: Explore -- Read the code
//!  * ---
//!  */
//! export default async function survey(args) { ... }
//! ```

use anyhow::{Context, bail, ensure};
use roder_api::dynamic_workflows::{
    WorkflowScript, WorkflowScriptPhase, WorkflowScriptSource, WorkflowScriptSourceKind,
};
use sha2::{Digest, Sha256};

const MAX_SOURCE_BYTES: usize = 512 * 1024;
const MAX_NAME: usize = 64;
const MAX_TEXT: usize = 2_048;
const MAX_PHASES: usize = 64;

/// Reads the front matter. It does not run the script; see [`crate::check`].
pub fn parse_workflow_script(
    source: &str,
    kind: WorkflowScriptSourceKind,
    path: Option<String>,
) -> anyhow::Result<WorkflowScript> {
    ensure!(
        source.len() <= MAX_SOURCE_BYTES,
        "a workflow file can be at most {} KB",
        MAX_SOURCE_BYTES / 1024
    );
    let mut name = None;
    let mut description = None;
    let mut when_to_use = None;
    let mut phases: Vec<WorkflowScriptPhase> = Vec::new();
    for line in front_matter(source)? {
        let (key, value) = line
            .split_once(':')
            .with_context(|| format!("front matter line is not `key: value`: {line}"))?;
        let (key, value) = (key.trim(), value.trim());
        ensure!(!value.is_empty(), "front matter `{key}` is empty");
        ensure!(
            value.len() <= MAX_TEXT,
            "front matter `{key}` is longer than {MAX_TEXT} bytes"
        );
        let slot = match key {
            "name" => &mut name,
            "description" => &mut description,
            "when_to_use" => &mut when_to_use,
            "phase" => {
                let (title, detail) = match value.split_once("--") {
                    Some((title, detail)) => (title.trim(), Some(detail.trim().to_string())),
                    None => (value, None),
                };
                ensure!(!title.is_empty(), "a phase needs a title");
                ensure!(
                    !phases.iter().any(|phase| phase.title == title),
                    "phase `{title}` is listed twice"
                );
                ensure!(phases.len() < MAX_PHASES, "too many phases");
                phases.push(WorkflowScriptPhase {
                    title: title.to_string(),
                    detail: detail.filter(|detail| !detail.is_empty()),
                });
                continue;
            }
            _ => bail!("unknown front-matter key: {key}"),
        };
        ensure!(slot.is_none(), "front matter `{key}` is given twice");
        *slot = Some(value.to_string());
    }
    let name = name.context("front matter needs a `name`")?;
    validate_name(&name)?;
    let hash = crate::hex(&Sha256::digest(source.as_bytes()));
    Ok(WorkflowScript {
        script_id: format!("{name}-{}", &hash[..12]),
        name,
        description: description.context("front matter needs a `description`")?,
        when_to_use,
        phases,
        source: WorkflowScriptSource { kind, path },
        hash,
        body: Some(source.to_string()),
    })
}

pub(crate) fn validate_name(name: &str) -> anyhow::Result<()> {
    let valid = name.len() <= MAX_NAME
        && name.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        });
    ensure!(
        valid,
        "workflow name `{name}` must be lowercase letters and digits joined by single hyphens, \
         at most {MAX_NAME} characters"
    );
    Ok(())
}

fn front_matter(source: &str) -> anyhow::Result<Vec<&str>> {
    const SHAPE: &str = "a workflow file must open with a /** ... */ comment holding its front \
                         matter between two `---` lines";
    let mut rest = source.trim_start_matches('\u{feff}').trim_start();
    if rest.starts_with("#!") {
        rest = rest
            .split_once('\n')
            .map_or("", |(_, rest)| rest)
            .trim_start();
    }
    let comment = rest
        .strip_prefix("/**")
        .and_then(|rest| rest.split_once("*/"))
        .map(|(comment, _)| comment)
        .context(SHAPE)?;
    let mut lines = comment
        .lines()
        .map(|line| line.trim())
        .map(|line| line.strip_prefix('*').unwrap_or(line).trim())
        .filter(|line| !line.is_empty());
    ensure!(lines.next() == Some("---"), SHAPE);
    let mut matter = Vec::new();
    for line in lines {
        if line == "---" {
            return Ok(matter);
        }
        matter.push(line);
    }
    bail!(SHAPE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(matter: &str) -> anyhow::Result<WorkflowScript> {
        let source = format!("#!/usr/bin/env roder\n\n/**\n * ---\n{matter} * ---\n */\n");
        parse_workflow_script(&source, WorkflowScriptSourceKind::Workspace, None)
    }

    #[test]
    fn reads_every_key() {
        let script = parse(
            " * name: survey-2\n * description: Survey: a topic\n * when_to_use: Often\n\
             \x20* phase: Explore -- Two agents -- one angle each\n * phase: Report\n",
        )
        .unwrap();
        assert_eq!(script.name, "survey-2");
        assert_eq!(script.description, "Survey: a topic");
        assert_eq!(script.when_to_use.as_deref(), Some("Often"));
        assert_eq!(script.phases[0].title, "Explore");
        assert_eq!(
            script.phases[0].detail.as_deref(),
            Some("Two agents -- one angle each")
        );
        assert_eq!(script.phases[1].detail, None);
    }

    #[test]
    fn explains_what_is_wrong() {
        for (matter, problem) in [
            (" * name: a\n", "needs a `description`"),
            (" * description: a\n", "needs a `name`"),
            (
                " * name: a\n * model: b\n",
                "unknown front-matter key: model",
            ),
            (" * name: a\n * name: b\n", "given twice"),
            (" * name: A_b\n * description: c\n", "lowercase"),
            (" * name: ../x\n * description: c\n", "lowercase"),
            (" * phase: a\n * phase: a\n", "listed twice"),
        ] {
            let error = parse(matter).unwrap_err().to_string();
            assert!(error.contains(problem), "{matter}: {error}");
        }
        let bare = "export default async function x() {}";
        let error = parse_workflow_script(bare, WorkflowScriptSourceKind::User, None);
        assert!(error.unwrap_err().to_string().contains("must open with"));
    }
}
