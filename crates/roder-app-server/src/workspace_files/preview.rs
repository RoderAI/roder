use std::io::{Read, Seek, SeekFrom};

use roder_protocol::{
    JsonRpcError, WorkspaceFileEntry, WorkspaceFilesReadEncoding, WorkspaceFilesReadResult,
    WorkspaceRoot,
};

use super::internal_error;
use super::path_utils::{obvious_binary, scoped_existing_file};

pub(super) enum TextWindow {
    Text { skipped: usize, text: String },
    Binary,
    Unsupported,
}

pub(super) fn read_file_preview(
    root: &WorkspaceRoot,
    relative_path: &str,
    entry: WorkspaceFileEntry,
    offset: usize,
    read_limit: usize,
) -> Result<WorkspaceFilesReadResult, JsonRpcError> {
    let path = scoped_existing_file(root, relative_path)?;
    let metadata = std::fs::metadata(&path).map_err(internal_error)?;
    let total_bytes = metadata.len();
    if obvious_binary(&path) {
        return Ok(binary_read_result(entry, offset, read_limit, total_bytes));
    }
    if offset as u64 >= total_bytes {
        // At or past EOF: an empty, final page.
        return Ok(WorkspaceFilesReadResult {
            entry,
            encoding: WorkspaceFilesReadEncoding::Utf8,
            text: Some(String::new()),
            offset,
            limit: read_limit,
            total_bytes,
            has_more: false,
            truncated: false,
        });
    }

    // Read only this page's window straight from `offset` so pagination works
    // for files of any size and never re-reads the whole file.
    let mut file = std::fs::File::open(&path).map_err(internal_error)?;
    file.seek(SeekFrom::Start(offset as u64))
        .map_err(internal_error)?;
    let mut window = vec![0_u8; read_limit];
    let read = file.read(&mut window).map_err(internal_error)?;
    window.truncate(read);

    match decode_text_window(&window) {
        TextWindow::Binary => Ok(binary_read_result(entry, offset, read_limit, total_bytes)),
        TextWindow::Unsupported => Ok(WorkspaceFilesReadResult {
            entry,
            encoding: WorkspaceFilesReadEncoding::Unsupported,
            text: None,
            offset,
            limit: read_limit,
            total_bytes,
            has_more: false,
            truncated: false,
        }),
        TextWindow::Text { skipped, text } => {
            let start = offset + skipped;
            let end = (start + text.len()) as u64;
            Ok(WorkspaceFilesReadResult {
                entry,
                encoding: WorkspaceFilesReadEncoding::Utf8,
                offset: start,
                limit: read_limit,
                total_bytes,
                has_more: end < total_bytes,
                truncated: false,
                text: Some(text),
            })
        }
    }
}

fn binary_read_result(
    entry: WorkspaceFileEntry,
    offset: usize,
    read_limit: usize,
    total_bytes: u64,
) -> WorkspaceFilesReadResult {
    WorkspaceFilesReadResult {
        entry,
        encoding: WorkspaceFilesReadEncoding::Binary,
        text: None,
        offset,
        limit: read_limit,
        total_bytes,
        has_more: false,
        truncated: false,
    }
}

/// Decode a byte window read from an arbitrary file offset into UTF-8 text.
/// Because a window can start or end mid-character, leading continuation bytes
/// are skipped and an incomplete trailing character is dropped; a real invalid
/// sequence or a NUL byte marks the file as binary/unsupported instead.
pub(super) fn decode_text_window(bytes: &[u8]) -> TextWindow {
    if bytes.contains(&0) {
        return TextWindow::Binary;
    }
    let mut skipped = 0;
    while skipped < bytes.len() && (bytes[skipped] & 0xC0) == 0x80 {
        skipped += 1;
    }
    let slice = &bytes[skipped..];
    match std::str::from_utf8(slice) {
        Ok(text) => TextWindow::Text {
            skipped,
            text: text.to_string(),
        },
        // An incomplete final character at the window edge is expected during
        // pagination: keep the valid prefix.
        Err(err) if err.error_len().is_none() => TextWindow::Text {
            skipped,
            text: std::str::from_utf8(&slice[..err.valid_up_to()])
                .unwrap()
                .to_string(),
        },
        // A genuine invalid byte sequence: not UTF-8 text.
        Err(_) => TextWindow::Unsupported,
    }
}
