//! File access that refuses anything but a regular file.
//!
//! Opening a named pipe blocks until something opens its other end, and a
//! device such as `/dev/zero` never ends, so an ordinary read or write of one
//! can hang a tool call for good. The type is checked before opening, to avoid
//! touching a device at all, and again on the open handle, in case the path
//! changed in between.

use std::fs::{File, FileType, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

/// Far above any file worth loading whole, and low enough to protect memory.
pub const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;

pub fn read_to_string(path: &Path) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "stream did not contain valid UTF-8",
        )
    })
}

pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    read_up_to(path, MAX_FILE_BYTES)
}

fn read_up_to(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let file = open(path, OpenOptions::new().read(true))?;
    let length = file.metadata()?.len();
    if length > limit {
        return Err(too_large(path, limit));
    }
    // Some files, such as those in /proc, report a length of zero, and others
    // grow while they are read, so the limit applies to the bytes as well.
    let mut bytes = Vec::with_capacity(length as usize);
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(too_large(path, limit));
    }
    Ok(bytes)
}

/// Creates or replaces a file. Nothing is truncated until the open handle is
/// known to be a regular file.
pub fn write(path: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
    let mut file = open(
        path,
        OpenOptions::new().write(true).create(true).truncate(false),
    )?;
    file.set_len(0)?;
    file.write_all(contents.as_ref())
}

fn open(path: &Path, options: &mut OpenOptions) -> io::Result<File> {
    match std::fs::metadata(path) {
        Ok(metadata) => require_regular(path, metadata.file_type())?,
        // A missing file is the caller's to create or report.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // No effect on regular files. If a pipe appears here after the check
        // above, opening it returns at once instead of waiting.
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    let file = options.open(path)?;
    require_regular(path, file.metadata()?.file_type())?;
    Ok(file)
}

fn require_regular(path: &Path, file_type: FileType) -> io::Result<()> {
    if file_type.is_file() {
        return Ok(());
    }
    let kind = if file_type.is_dir() {
        "a directory"
    } else {
        special_kind(file_type)
    };
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{} is {kind}, not a regular file", path.display()),
    ))
}

#[cfg(unix)]
fn special_kind(file_type: FileType) -> &'static str {
    use std::os::unix::fs::FileTypeExt;
    if file_type.is_fifo() {
        "a named pipe"
    } else if file_type.is_socket() {
        "a socket"
    } else {
        "a device"
    }
}

#[cfg(not(unix))]
fn special_kind(_file_type: FileType) -> &'static str {
    "a special file"
}

fn too_large(path: &Path, limit: u64) -> io::Error {
    io::Error::new(
        io::ErrorKind::FileTooLarge,
        format!(
            "{} is larger than the {} MB limit",
            path.display(),
            limit / (1024 * 1024)
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "roder-regular-file-{name}-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_and_replaces_regular_files_up_to_the_limit() {
        let dir = temp_dir("regular");
        let path = dir.join("a.txt");
        write(&path, "a longer first version").unwrap();
        write(&path, "short").unwrap();
        assert_eq!(read_to_string(&path).unwrap(), "short");
        assert_eq!(read_up_to(&path, 5).unwrap(), b"short");
        let error = read_up_to(&path, 4).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
        let missing = read(&dir.join("missing")).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
        let directory = read(&dir).unwrap_err();
        assert!(directory.to_string().contains("is a directory"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn pipes_and_devices_are_refused_without_waiting() {
        use std::os::unix::ffi::OsStrExt;
        let dir = temp_dir("special");
        let pipe = dir.join("pipe");
        let name = std::ffi::CString::new(pipe.as_os_str().as_bytes()).unwrap();
        // SAFETY: `name` is a valid NUL-terminated path for the whole call.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        let link = dir.join("link");
        std::os::unix::fs::symlink(&pipe, &link).unwrap();

        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let errors = [
                read(&pipe).unwrap_err(),
                write(&pipe, "x").unwrap_err(),
                read(&link).unwrap_err(),
                read(Path::new("/dev/zero")).unwrap_err(),
                write(Path::new("/dev/null"), "x").unwrap_err(),
            ];
            done.send(errors.map(|error| error.to_string())).unwrap();
        });
        let errors = finished
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("special files must be refused without blocking");
        for error in &errors[..3] {
            assert!(error.contains("is a named pipe"), "{error}");
        }
        for error in &errors[3..] {
            assert!(error.contains("is a device"), "{error}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
