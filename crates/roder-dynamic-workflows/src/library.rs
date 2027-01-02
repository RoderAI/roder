//! Saved and built-in workflows.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use roder_api::dynamic_workflows::{WorkflowScript, WorkflowScriptSourceKind};

use crate::script::{parse_workflow_script, validate_name};

const DEEP_RESEARCH: &str = include_str!("deep_research.js");

/// Where a user's and a project's workflows live, one `<name>.js` file each.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkflowLibrary {
    pub workspace_dir: PathBuf,
    pub user_dir: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct WorkflowListing {
    /// One workflow per name: built-in first, then the project's, then the
    /// user's.
    pub scripts: Vec<WorkflowScript>,
    pub skipped: Vec<SkippedWorkflow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedWorkflow {
    pub path: PathBuf,
    pub reason: String,
}

impl WorkflowLibrary {
    pub fn list(&self) -> WorkflowListing {
        let mut listing = WorkflowListing {
            scripts: built_in_workflows(),
            skipped: Vec::new(),
        };
        for (dir, kind) in [
            (&self.workspace_dir, WorkflowScriptSourceKind::Workspace),
            (&self.user_dir, WorkflowScriptSourceKind::User),
        ] {
            let files = script_files(dir).unwrap_or_else(|error| {
                listing.skipped.push(SkippedWorkflow {
                    path: dir.clone(),
                    reason: error.to_string(),
                });
                Vec::new()
            });
            for path in files {
                let loaded = load(&path, kind).and_then(|script| {
                    let taken = listing
                        .scripts
                        .iter()
                        .any(|other| other.name == script.name);
                    ensure!(
                        !taken,
                        "another workflow is already named `{}`",
                        script.name
                    );
                    Ok(script)
                });
                match loaded {
                    Ok(script) => listing.scripts.push(script),
                    Err(error) => listing.skipped.push(SkippedWorkflow {
                        path,
                        reason: format!("{error:#}"),
                    }),
                }
            }
        }
        listing
    }

    pub fn find(&self, name: &str) -> anyhow::Result<WorkflowScript> {
        let listing = self.list();
        if let Some(script) = listing
            .scripts
            .into_iter()
            .find(|script| script.name == name)
        {
            return Ok(script);
        }
        // A broken file is a better explanation than "not found".
        let file = format!("{name}.js");
        match listing
            .skipped
            .iter()
            .find(|skipped| skipped.path.file_name().is_some_and(|name| *name == *file))
        {
            Some(skipped) => bail!("{}: {}", skipped.path.display(), skipped.reason),
            None => bail!("no workflow is named `{name}`"),
        }
    }

    pub fn save(
        &self,
        script: &WorkflowScript,
        kind: WorkflowScriptSourceKind,
        overwrite: bool,
    ) -> anyhow::Result<PathBuf> {
        let dir = match kind {
            WorkflowScriptSourceKind::User => &self.user_dir,
            WorkflowScriptSourceKind::Workspace => &self.workspace_dir,
            _ => bail!("save a workflow for the workspace or the user"),
        };
        let body = script
            .body
            .as_deref()
            .context("the script text is missing")?;
        validate_name(&script.name)?;
        ensure!(
            !built_in_workflows()
                .iter()
                .any(|other| other.name == script.name),
            "`{}` is a built-in workflow; choose another name",
            script.name
        );
        fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        let path = dir.join(format!("{}.js", script.name));
        // Written beside the old file and swapped in, so a failed save cannot
        // destroy it.
        let mut builder = tempfile::Builder::new();
        #[cfg(unix)]
        builder.permissions(match fs::metadata(&path) {
            Ok(old) => old.permissions(),
            Err(_) => std::os::unix::fs::PermissionsExt::from_mode(0o644),
        });
        let saved = builder.tempfile_in(dir).and_then(|mut file| {
            file.write_all(body.as_bytes())?;
            let moved = if overwrite {
                file.persist(&path)
            } else {
                file.persist_noclobber(&path)
            };
            moved.map_err(|error| error.error)
        });
        saved.with_context(|| format!("save {}", path.display()))?;
        Ok(path)
    }
}

pub fn built_in_workflows() -> Vec<WorkflowScript> {
    vec![
        parse_workflow_script(DEEP_RESEARCH, WorkflowScriptSourceKind::BuiltIn, None)
            .expect("the built-in workflow is valid"),
    ]
}

fn load(path: &Path, kind: WorkflowScriptSourceKind) -> anyhow::Result<WorkflowScript> {
    let source = fs::read_to_string(path)?;
    let script = parse_workflow_script(&source, kind, Some(path.display().to_string()))?;
    ensure!(
        path.file_stem()
            .is_some_and(|stem| stem == script.name.as_str()),
        "its name is `{}`, so the file must be called {}.js",
        script.name,
        script.name
    );
    Ok(script)
}

/// A missing folder holds no workflows. One that cannot be read is an error.
fn script_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut files = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "js") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(name: &str, description: &str) -> String {
        format!(
            "/**\n * ---\n * name: {name}\n * description: {description}\n * ---\n */\n\
             export default async function run() {{ return \"ok\"; }}\n"
        )
    }

    #[test]
    fn lists_each_name_once_and_says_why_others_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let library = WorkflowLibrary {
            workspace_dir: dir.path().join("project"),
            user_dir: dir.path().join("user"),
        };
        let write = |path: PathBuf, text: &str| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write(
            library.workspace_dir.join("audit.js"),
            &source("audit", "Project"),
        );
        write(library.user_dir.join("audit.js"), &source("audit", "User"));
        write(library.user_dir.join("mine.js"), &source("mine", "Mine"));
        write(
            library.user_dir.join("wrong.js"),
            &source("other", "Misnamed"),
        );
        write(
            library.user_dir.join("deep-research.js"),
            &source("deep-research", "Shadow"),
        );

        fs::create_dir(library.user_dir.join("folder.js")).unwrap();

        let listing = library.list();
        let names: Vec<_> = listing.scripts.iter().map(|script| &*script.name).collect();
        assert_eq!(names, ["deep-research", "audit", "mine"]);
        assert_eq!(listing.scripts[1].description, "Project");
        assert_eq!(listing.skipped.len(), 4);
        assert!(
            library
                .find("wrong")
                .unwrap_err()
                .to_string()
                .contains("other.js")
        );
        assert!(
            library
                .find("nope")
                .unwrap_err()
                .to_string()
                .contains("no workflow")
        );
    }

    #[test]
    fn saving_refuses_to_replace_a_file_unasked() {
        let dir = tempfile::tempdir().unwrap();
        let library = WorkflowLibrary {
            workspace_dir: dir.path().join("project"),
            user_dir: dir.path().join("user"),
        };
        let kind = WorkflowScriptSourceKind::Workspace;
        let script = parse_workflow_script(
            &source("audit", "One"),
            WorkflowScriptSourceKind::Generated,
            None,
        )
        .unwrap();
        let path = library.save(&script, kind, false).unwrap();
        assert!(path.ends_with("project/audit.js"));
        assert!(library.save(&script, kind, false).is_err());
        #[cfg(unix)]
        fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
        library.save(&script, kind, true).unwrap();
        #[cfg(unix)]
        {
            let mode = std::os::unix::fs::PermissionsExt::mode(
                &fs::metadata(&path).unwrap().permissions(),
            );
            assert_eq!(mode & 0o777, 0o600, "the file keeps its permissions");
        }
        assert_eq!(library.find("audit").unwrap().hash, script.hash);
    }
}
