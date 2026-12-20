use std::path::PathBuf;

// Launch Services can mistake a surviving daemon for the GUI on Finder reopen.
pub(super) fn daemon_executable(exe: PathBuf) -> PathBuf {
    if exe.ends_with("Contents/MacOS/roder-gpui") {
        exe.parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("Helpers/roder-flash-server")
    } else {
        exe
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bundled_flash_uses_the_helper() {
        let contents = PathBuf::from("/Applications/Roder Flash.app/Contents");
        assert_eq!(
            daemon_executable(contents.join("MacOS/roder-gpui")),
            contents.join("Helpers/roder-flash-server")
        );
        for path in [
            "/usr/local/bin/roder",
            "/tmp/debug/roder-gpui",
            "/tmp/roder-flash",
        ] {
            assert_eq!(daemon_executable(path.into()), PathBuf::from(path));
        }
    }
}
