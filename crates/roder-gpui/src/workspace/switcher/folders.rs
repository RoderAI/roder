use super::{Choice, Row, Switcher, Target};
use std::path::{Path, PathBuf};

impl Switcher {
    // Never lowercase a path or contact the filesystem while the query is edited.
    fn folder_path(&self) -> Option<&Path> {
        let path = Path::new(self.query.trim_start());
        (path.is_absolute() || path.starts_with("~")).then_some(path)
    }

    pub(super) fn folder_row(&self) -> Option<Row> {
        let path = self.folder_path()?;
        let (title, detail) = match self.folder_error {
            Some(error) => (error.to_owned(), "Edit path or retry"),
            None => (format!("Open {}", path.display()), "Local folder"),
        };
        Some((Choice::FolderPath, title, detail.into()))
    }

    pub(super) fn confirm_folder(&mut self, home: Option<PathBuf>) -> Option<Target> {
        let path = self.folder_path()?;
        match resolve(path, home) {
            Ok(target) => Some(target),
            Err(message) => {
                self.folder_error = Some(message);
                None
            }
        }
    }
}

fn resolve(path: &Path, home: Option<PathBuf>) -> Result<Target, &'static str> {
    let path = match path.strip_prefix("~") {
        Ok(relative) => home.ok_or("Home folder unavailable")?.join(relative),
        Err(_) => path.to_owned(),
    };
    match path.metadata() {
        Ok(metadata) if metadata.is_dir() => Ok(Target::local(path)),
        Ok(_) => Err("This path points to a file"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err("Folder not found"),
        Err(_) => Err("Cannot access this folder"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::switcher::Page;

    fn actions(s: &Switcher) -> Vec<Row> {
        let mut rows = Vec::new();
        s.add_actions(&s.query.to_lowercase(), &mut rows, None);
        rows
    }

    #[test]
    fn local_paths_preserve_case_and_spaces_and_only_resolve_on_confirm() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Mixed Case Δ");
        let mut s = Switcher::default();
        s.replace(None, folder.to_str().unwrap());
        let rows = actions(&s);
        assert_eq!(rows.len(), 1);
        assert!(matches!(rows[0].0, Choice::FolderPath));
        assert!(rows[0].1.ends_with("Mixed Case Δ"));
        std::fs::create_dir(&folder).unwrap();
        let expected = Target::local(folder);
        assert_eq!(s.confirm_folder(None), Some(expected.clone()));
        s.replace(Some(0..s.query.len()), "~/Mixed Case Δ");
        assert_eq!(s.confirm_folder(Some(root.path().into())), Some(expected));
    }

    #[test]
    fn missing_folder_and_file_are_editable_and_retryable() {
        let root = tempfile::tempdir().unwrap();
        let mut s = Switcher::default();
        s.replace(None, "~/Missing");
        assert!(s.confirm_folder(Some(root.path().into())).is_none());
        assert_eq!(actions(&s)[0].1, "Folder not found");
        assert_eq!(s.query, "~/Missing");
        s.replace(Some(2..s.query.len()), "File");
        assert!(s.folder_error.is_none());
        let path = root.path().join("File");
        std::fs::write(&path, "").unwrap();
        assert!(s.confirm_folder(Some(root.path().into())).is_none());
        assert!(actions(&s)[0].1.contains("file"));
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert_eq!(
            s.confirm_folder(Some(root.path().into())),
            Some(Target::local(path))
        );
    }

    #[test]
    fn explicit_ssh_and_host_paths_keep_ssh_routing() {
        let mut s = Switcher::default();
        s.replace(None, "host:/Work/Project");
        assert!(matches!(actions(&s)[0].0, Choice::Ssh(_)));
        s.open(Page::Ssh);
        s.replace(None, "~/Work");
        assert!(matches!(actions(&s)[0].0, Choice::Ssh(_)));
    }
}
