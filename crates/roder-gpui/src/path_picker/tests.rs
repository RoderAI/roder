#[cfg(target_os = "macos")]
use super::LaunchImage;
use super::{Purpose, entries, pasted_path, validated};
use std::fs;
use std::path::Path;

#[test]
fn project_listing_excludes_files_and_attachment_mode_allows_navigation() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("Project Δ")).unwrap();
    fs::create_dir(dir.join(".hidden")).unwrap();
    fs::write(dir.join("photo.png"), []).unwrap();
    let projects = entries(dir, Purpose::Projects, false).unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].name, "Project Δ");
    assert_eq!(entries(dir, Purpose::Startup, true).unwrap().len(), 2);

    let attachments = entries(dir, Purpose::Attachments, false).unwrap();
    assert_eq!(attachments.len(), 2);
    assert!(attachments[0].directory);
    assert_eq!(attachments[1].name, "photo.png");
}

#[test]
fn fallback_obeys_native_selection_rules_and_rechecks_removed_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let file = dir.join("a.txt");
    let sub = dir.join("code");
    fs::write(&file, []).unwrap();
    fs::create_dir(&sub).unwrap();
    let folders = vec![dir.to_owned(), sub.clone()];
    assert_eq!(
        validated(Purpose::Projects, folders.clone()).unwrap(),
        folders
    );
    assert!(validated(Purpose::Startup, folders.clone()).is_err());
    assert!(validated(Purpose::Attachments, folders).is_err());
    assert!(validated(Purpose::Projects, vec![file.clone()]).is_err());
    assert!(validated(Purpose::Attachments, vec![file]).is_ok());
    fs::remove_dir(&sub).unwrap();
    assert!(validated(Purpose::Projects, vec![sub]).is_err());
}

#[test]
fn pasted_directories_keep_spaces_case_and_unicode() {
    let home = Path::new("/home/test");
    let project = Path::new("/project");
    assert_eq!(
        pasted_path("~/Work Folder/日本語\n", project, Some(home)),
        home.join("Work Folder/日本語")
    );
    assert_eq!(
        pasted_path("/tmp/Work", project, None),
        Path::new("/tmp/Work")
    );
    assert_eq!(
        pasted_path("Sub Project", project, None),
        project.join("Sub Project")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn replacing_the_launch_executable_disables_system_panels_in_the_old_instance() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("roder-gpui");
    fs::write(&path, b"running").unwrap();
    let running = LaunchImage::at(path.clone()).unwrap();
    assert!(running.unchanged());
    let other = tmp.path().join("new");
    fs::write(&other, b"replacement").unwrap();
    fs::rename(other, &path).unwrap();
    assert!(!running.unchanged());
    assert!(LaunchImage::at(path.clone()).unwrap().unchanged());
    fs::remove_file(path).unwrap();
    assert!(!running.unchanged());
}
