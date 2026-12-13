//! Markdown file destinations are data, never native URL handlers. Resolve
//! links only on an explicit reveal, inside the active local project.
use gpui::*;
use std::path::{Path, PathBuf};

pub(super) fn parse(url: &str) -> Option<String> {
    let raw = match url.strip_prefix("file://") {
        Some(file) if file.starts_with('/') => file,
        Some(_) => return None,
        None => url,
    };
    let raw = raw.split(['#', '?']).next()?;
    let mut path = raw;
    // Strip a source line and optional column, without treating a URI scheme
    // as part of a relative project path.
    for _ in 0..2 {
        if let Some((file, line)) = path.rsplit_once(':')
            && line.parse::<u32>().is_ok()
        {
            path = file;
        }
    }
    if path.is_empty() || path.starts_with("//") {
        return None;
    }
    let mut bytes = path.bytes();
    let mut decoded = Vec::with_capacity(path.len());
    while let Some(b) = bytes.next() {
        decoded.push(if b == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            b
        });
    }
    let mut path = String::from_utf8(decoded).ok()?;
    if path.chars().any(char::is_control) || path.starts_with("//") {
        return None;
    }
    // A URI scheme precedes the first slash. A Windows drive letter is the
    // exception, with a leading slash in a file URI (file:///C:/src/lib.rs).
    if let Some((prefix, tail)) = path.split_once(':') {
        let drive = prefix.strip_prefix('/').unwrap_or(prefix);
        if drive.len() == 1
            && drive.as_bytes()[0].is_ascii_alphabetic()
            && tail.starts_with(['/', '\\'])
            && !tail.starts_with("//")
        {
            if prefix.starts_with('/') && url.starts_with("file://") {
                path.remove(0);
            }
        } else if !prefix.contains(['/', '\\']) {
            return None;
        }
    }
    Some(path)
}

fn local_file(root: &Path, path: &str) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let file = root.join(path).canonicalize().ok()?;
    file.starts_with(root).then_some(file)
}

pub(super) fn click(path: &str, root: Option<&Path>, window: &mut Window, cx: &mut App) {
    let modifier = if cfg!(target_os = "macos") {
        window.modifiers().platform
    } else {
        window.modifiers().control
    };
    let Some(root) = root.filter(|_| modifier) else {
        cx.write_to_clipboard(ClipboardItem::new_string(path.to_owned()));
        return;
    };
    let window = window.window_handle();
    let root = root.to_owned();
    let path = path.to_owned();
    let task = cx
        .background_executor()
        .spawn(async move { local_file(&root, &path) });
    cx.spawn(async move |cx| {
        let file = task.await;
        cx.update(|cx| {
            if let Some(file) = file {
                cx.reveal_path(&file);
            } else {
                let _ = window.update(cx, |_, w, cx| {
                    drop(w.prompt(PromptLevel::Info, "Couldn’t reveal this file",
                        Some("Only existing paths in this project can be revealed. Click the link to copy the path."),
                        &[PromptButton::ok("OK")], cx));
                });
            }
        });
    }).detach();
}

#[cfg(test)]
mod tests {
    use super::{local_file, parse};

    #[test]
    fn file_links_support_markdown_escapes_and_locations_without_custom_handlers() {
        assert_eq!(
            parse("src/My%20File.rs#L31").as_deref(),
            Some("src/My File.rs")
        );
        assert_eq!(parse("file:///tmp/test:12:1").as_deref(), Some("/tmp/test"));
        assert_eq!(parse("./README").as_deref(), Some("./README"));
        assert_eq!(
            parse("./reports/a:b.md:7").as_deref(),
            Some("./reports/a:b.md")
        );
        assert_eq!(parse("src/a%3Ab.rs").as_deref(), Some("src/a:b.rs"));
        assert_eq!(
            parse("file:///C:/src/app.rs#L9").as_deref(),
            Some("C:/src/app.rs")
        );
        for invalid in [
            "custom:alert",
            "custom%3Aalert",
            "x://example.org",
            "mailto:dev@test",
            "file://elsewhere/README",
            "#local",
            "a%0Ab",
        ] {
            assert_eq!(parse(invalid), None);
        }
    }

    #[test]
    fn reveal_is_limited_to_existing_project_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("inside"), "").unwrap();
        std::fs::write(dir.path().join("outside"), "").unwrap();
        assert_eq!(
            local_file(&root, "inside"),
            root.join("inside").canonicalize().ok()
        );
        assert!(local_file(&root, "missing").is_none());
        assert!(local_file(&root, "../outside").is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("../outside", root.join("alias")).unwrap();
            assert!(local_file(&root, "alias").is_none());
        }
    }
}
