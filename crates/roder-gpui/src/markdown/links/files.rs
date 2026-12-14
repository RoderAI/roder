//! Markdown file destinations are data, never native URL handlers. Resolve
//! links only on explicit clicks in local sessions.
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
    if path.chars().any(char::is_control)
        || path.starts_with(['/', '\\']) && path[1..].starts_with(['/', '\\'])
    {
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
    if Path::new(path).is_absolute() {
        return Path::new(path).canonicalize().ok();
    }
    if let Some(relative) = path.strip_prefix("~/") {
        return std::env::home_dir()?.join(relative).canonicalize().ok();
    }
    let root = root.canonicalize().ok()?;
    let file = root.join(path).canonicalize().ok()?;
    file.starts_with(root).then_some(file)
}

fn save_copy(source: &Path, destination: &Path) -> std::io::Result<()> {
    if destination.canonicalize().is_ok_and(|p| p == source) {
        return Ok(());
    }
    // A failed copy must not truncate an existing download or follow a destination symlink.
    let mut input = std::fs::File::open(source)?;
    let mut output =
        tempfile::NamedTempFile::new_in(destination.parent().unwrap_or(Path::new(".")))?;
    std::io::copy(&mut input, &mut output)?;
    output.persist(destination)?;
    Ok(())
}

pub(super) fn click(path: &str, root: Option<&Path>, window: &mut Window, cx: &mut App) {
    let modifier = if cfg!(target_os = "macos") {
        window.modifiers().platform
    } else {
        window.modifiers().control
    };
    let Some(root) = root.filter(|_| !window.modifiers().shift) else {
        cx.write_to_clipboard(ClipboardItem::new_string(path.to_owned()));
        return;
    };
    let window = window.window_handle();
    let root = root.to_owned();
    let path = path.to_owned();
    let task = cx.background_executor().spawn(async move {
        let file = local_file(&root, &path)?;
        let regular = file.is_file();
        Some((file, regular))
    });
    cx.spawn(async move |cx| {
        let error = |cx: &mut AsyncApp, message: &str| {
            let _ = window.update(cx, |_, w, cx| {
                drop(w.prompt(PromptLevel::Info, "File link unavailable", Some(message),
                    &[PromptButton::ok("OK")], cx));
            });
        };
        let Some((file, regular)) = task.await else {
            error(cx, "Check that the file exists. Use an absolute path for files outside the project. Shift-click to copy the path.");
            return;
        };
        if modifier || !regular {
            cx.update(|cx| cx.reveal_path(&file));
            return;
        }
        let directory = std::env::home_dir().map(|home| home.join("Downloads"));
        let dialog = cx.update(|cx| cx.prompt_for_new_path(
            directory.as_deref().unwrap_or_else(|| file.parent().unwrap_or(&file)),
            file.file_name().and_then(|name| name.to_str()),
        ));
        let destination = match dialog.await {
            Ok(Ok(Some(path))) => path,
            Ok(Ok(None)) => return,
            _ => return error(cx, "Could not open the Save As dialog."),
        };
        let result = cx.background_executor().spawn(async move {
            save_copy(&file, &destination)?;
            Ok::<_, std::io::Error>(destination)
        }).await;
        match result {
            Ok(saved) => cx.update(|cx| cx.reveal_path(&saved)),
            Err(err) => error(cx, &format!("Could not save the file: {err}")),
        }
    }).detach();
}

#[cfg(test)]
mod tests {
    use super::{local_file, parse, save_copy};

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
            "%5C%5Cserver%5Cshare",
            "#local",
            "a%0Ab",
        ] {
            assert_eq!(parse(invalid), None);
        }
    }

    #[test]
    fn absolute_links_work_outside_the_project_but_relative_links_stay_scoped() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("inside"), "").unwrap();
        std::fs::write(dir.path().join("outside"), "").unwrap();
        let outside = dir.path().join("outside");
        let url = url::Url::from_file_path(&outside).unwrap();
        assert_eq!(
            local_file(&root, &parse(url.as_str()).unwrap()),
            outside.canonicalize().ok()
        );
        assert_eq!(
            local_file(&root, "~/"),
            std::env::home_dir().unwrap().canonicalize().ok()
        );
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

    #[test]
    fn download_preserves_original_and_handles_same_destination() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().canonicalize().unwrap().join("full size.png");
        let destination = dir.path().join("download.png");
        std::fs::write(&source, b"PNG\0data").unwrap();
        save_copy(&source, &destination).unwrap();
        save_copy(&source, &source).unwrap();
        assert_eq!(std::fs::read(&source).unwrap(), b"PNG\0data");
        assert_eq!(std::fs::read(&destination).unwrap(), b"PNG\0data");
        assert!(save_copy(&dir.path().join("missing"), &destination).is_err());
        assert_eq!(std::fs::read(&destination).unwrap(), b"PNG\0data");
    }
}
