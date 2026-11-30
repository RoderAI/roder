//! Byte-buffered, O(1)-amortized Server-Sent Events (SSE) frame decoder.
//!
//! Raw TCP / HTTP chunks are accumulated as bytes until an ASCII frame boundary
//! (`\n\n` or `\r\n\r\n`) is found. UTF-8 decoding happens only after frame
//! framing completes, so multi-byte UTF-8 sequences split across chunk boundaries
//! are never corrupted.

use std::collections::VecDeque;
use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::Bytes;
use futures::Stream;

const COMPACT_MIN_CURSOR: usize = 4096;

/// A single decoded Server-Sent Events frame.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SseFrame {
    pub event: Option<String>,
    pub data: String,
    pub id: Option<String>,
    pub retry_ms: Option<u64>,
}

impl SseFrame {
    /// Returns `true` when the frame carries the OpenAI-style `[DONE]` sentinel.
    pub fn is_done(&self) -> bool {
        self.data == "[DONE]"
    }
}

/// Incremental byte-buffered SSE frame decoder.
///
/// Uses a `Vec<u8>` buffer with a monotonically advancing read cursor and
/// compacts only when `cursor >= 4096 && cursor >= buf.len() / 2` (or resets in
/// O(1) when completely drained), guaranteeing O(1) amortized byte handling per
/// frame without `String::drain` shifts.
#[derive(Debug, Default)]
pub struct SseDecoder {
    buf: Vec<u8>,
    cursor: usize,
    scanned: usize,
    bom_checked: bool,
}

impl SseDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of unconsumed bytes currently buffered.
    pub fn buffered_len(&self) -> usize {
        self.buf.len().saturating_sub(self.cursor)
    }

    /// Push raw bytes from the transport and return all complete SSE frames
    /// decoded so far.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseFrame> {
        if chunk.is_empty() {
            return Vec::new();
        }
        self.buf.extend_from_slice(chunk);

        if !self.bom_checked && self.buffered_len() >= 3 {
            self.bom_checked = true;
            if &self.buf[self.cursor..self.cursor + 3] == b"\xEF\xBB\xBF" {
                self.cursor += 3;
                self.scanned = self.scanned.max(self.cursor);
            }
        }

        let mut frames = Vec::new();
        while let Some((frame_end, delimiter_len)) = self.find_next_boundary() {
            let raw_frame = &self.buf[self.cursor..frame_end];
            if let Some(frame) = parse_frame(raw_frame) {
                frames.push(frame);
            }
            self.cursor = frame_end + delimiter_len;
            self.scanned = self.cursor;
        }
        self.scanned = self.buf.len();
        self.maybe_compact();
        frames
    }

    /// Flush any trailing unterminated frame when the underlying byte stream
    /// reaches EOF.
    pub fn finish(&mut self) -> Option<SseFrame> {
        if !self.bom_checked && self.buffered_len() >= 3 {
            self.bom_checked = true;
            if &self.buf[self.cursor..self.cursor + 3] == b"\xEF\xBB\xBF" {
                self.cursor += 3;
            }
        }
        if self.cursor >= self.buf.len() {
            self.buf.clear();
            self.cursor = 0;
            self.scanned = 0;
            return None;
        }
        let trailing = &self.buf[self.cursor..];
        let frame = if trailing.iter().all(u8::is_ascii_whitespace) {
            None
        } else {
            parse_frame(trailing)
        };
        self.buf.clear();
        self.cursor = 0;
        self.scanned = 0;
        frame
    }

    fn find_next_boundary(&self) -> Option<(usize, usize)> {
        // A 4-byte `\r\n\r\n` delimiter can span the previous scan boundary by
        // up to 3 bytes.
        let scan_start = self.scanned.saturating_sub(3).max(self.cursor);
        let bytes = &self.buf;
        let len = bytes.len();
        let mut i = scan_start;
        while i + 1 < len {
            if bytes[i] == b'\n' && bytes[i + 1] == b'\n' {
                return Some((i, 2));
            }
            if bytes[i] == b'\r' && bytes[i + 1] == b'\n' {
                if i + 3 < len && bytes[i + 2] == b'\r' && bytes[i + 3] == b'\n' {
                    return Some((i, 4));
                }
                if i + 2 < len && bytes[i + 2] == b'\n' {
                    return Some((i, 3));
                }
            }
            if bytes[i] == b'\n' && i + 2 < len && bytes[i + 1] == b'\r' && bytes[i + 2] == b'\n' {
                return Some((i, 3));
            }
            i += 1;
        }
        None
    }

    fn maybe_compact(&mut self) {
        if self.cursor == self.buf.len() {
            self.buf.clear();
            self.cursor = 0;
            self.scanned = 0;
            return;
        }
        if self.cursor >= COMPACT_MIN_CURSOR && self.cursor >= self.buf.len() / 2 {
            let remaining = self.buf.len() - self.cursor;
            self.buf.copy_within(self.cursor.., 0);
            self.buf.truncate(remaining);
            self.scanned = self.scanned.saturating_sub(self.cursor);
            self.cursor = 0;
        }
    }
}

fn parse_frame(raw: &[u8]) -> Option<SseFrame> {
    let text = String::from_utf8_lossy(raw);
    let mut event: Option<String> = None;
    let mut data_lines: Vec<&str> = Vec::new();
    let mut id: Option<String> = None;
    let mut retry_ms: Option<u64> = None;
    let mut saw_field = false;

    for raw_line in text.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() || line.starts_with(':') {
            continue;
        }
        let (field, value) = match line.split_once(':') {
            Some((name, rest)) => (name, rest.strip_prefix(' ').unwrap_or(rest)),
            None => (line, ""),
        };
        match field {
            "event" => {
                saw_field = true;
                event = if value.is_empty() {
                    None
                } else {
                    Some(value.to_string())
                };
            }
            "data" => {
                saw_field = true;
                data_lines.push(value);
            }
            "id" => {
                saw_field = true;
                if !value.contains('\0') {
                    id = Some(value.to_string());
                }
            }
            "retry" => {
                if !value.is_empty()
                    && value.bytes().all(|b| b.is_ascii_digit())
                    && let Ok(ms) = value.parse::<u64>()
                {
                    saw_field = true;
                    retry_ms = Some(ms);
                }
            }
            _ => {}
        }
    }

    if !saw_field {
        return None;
    }

    Some(SseFrame {
        event,
        data: data_lines.join("\n"),
        id,
        retry_ms,
    })
}

/// Convert any byte-chunk stream into a boxed stream of decoded [`SseFrame`]s.
pub fn decode_sse_stream<S, E>(
    stream: S,
) -> Pin<Box<dyn Stream<Item = anyhow::Result<SseFrame>> + Send>>
where
    S: Stream<Item = Result<Bytes, E>> + Send + 'static,
    E: Into<anyhow::Error> + Send + 'static,
{
    Box::pin(SseFrameStream {
        inner: Box::pin(stream),
        decoder: SseDecoder::new(),
        pending: VecDeque::new(),
        finished: false,
    })
}

struct SseFrameStream<S> {
    inner: Pin<Box<S>>,
    decoder: SseDecoder,
    pending: VecDeque<SseFrame>,
    finished: bool,
}

impl<S, E> Stream for SseFrameStream<S>
where
    S: Stream<Item = Result<Bytes, E>> + Send + 'static,
    E: Into<anyhow::Error> + Send + 'static,
{
    type Item = anyhow::Result<SseFrame>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            if let Some(frame) = self.pending.pop_front() {
                return Poll::Ready(Some(Ok(frame)));
            }
            if self.finished {
                return Poll::Ready(None);
            }
            match self.inner.as_mut().poll_next(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Some(Ok(chunk))) => {
                    let frames = self.decoder.push(&chunk);
                    self.pending.extend(frames);
                }
                Poll::Ready(Some(Err(err))) => {
                    self.finished = true;
                    return Poll::Ready(Some(Err(err.into())));
                }
                Poll::Ready(None) => {
                    self.finished = true;
                    if let Some(frame) = self.decoder.finish() {
                        return Poll::Ready(Some(Ok(frame)));
                    }
                    return Poll::Ready(None);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use futures::StreamExt;

    use super::*;

    struct Xorshift64(u64);

    impl Xorshift64 {
        fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }

        fn gen_range(&mut self, low: usize, high_inclusive: usize) -> usize {
            let span = high_inclusive - low + 1;
            low + (self.next_u64() as usize % span)
        }
    }

    fn decode_all_with_chunks(payload: &[u8], chunk_sizes: &[usize]) -> Vec<SseFrame> {
        let mut decoder = SseDecoder::new();
        let mut out = Vec::new();
        let mut offset = 0;
        let mut idx = 0;
        while offset < payload.len() {
            let size = chunk_sizes[idx % chunk_sizes.len()].max(1);
            let end = (offset + size).min(payload.len());
            out.extend(decoder.push(&payload[offset..end]));
            offset = end;
            idx += 1;
        }
        if let Some(frame) = decoder.finish() {
            out.push(frame);
        }
        out
    }

    #[test]
    fn parses_lf_crlf_multiline_comments_id_retry_and_done() {
        let raw = concat!(
            ": keep-alive comment\n\n",
            "event: message_start\r\n",
            "id: evt-1\r\n",
            "retry: 1500\r\n",
            "data: {\"text\":\"héllo\"}\r\n\r\n",
            "event: content_block_delta\n",
            "data: line one\n",
            "data: line two 🚀\n\n",
            "data: [DONE]\n\n"
        );
        let frames = decode_all_with_chunks(raw.as_bytes(), &[raw.len()]);
        assert_eq!(frames.len(), 3);

        assert_eq!(frames[0].event.as_deref(), Some("message_start"));
        assert_eq!(frames[0].id.as_deref(), Some("evt-1"));
        assert_eq!(frames[0].retry_ms, Some(1500));
        assert_eq!(frames[0].data, r#"{"text":"héllo"}"#);
        assert!(!frames[0].is_done());

        assert_eq!(frames[1].event.as_deref(), Some("content_block_delta"));
        assert_eq!(frames[1].data, "line one\nline two 🚀");

        assert_eq!(frames[2].event, None);
        assert_eq!(frames[2].data, "[DONE]");
        assert!(frames[2].is_done());
    }

    #[test]
    fn compaction_keeps_buffered_bytes_bounded() {
        let mut decoder = SseDecoder::new();
        let big_payload = format!("data: {}\n\n", "a".repeat(5000));
        // Push one complete frame + a partial second frame so cursor is non-zero
        // and exceeds COMPACT_MIN_CURSOR when compacted.
        let mut combined = big_payload.into_bytes();
        combined.extend_from_slice(b"data: partial");
        let frames = decoder.push(&combined);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].data.len(), 5000);
        assert_eq!(decoder.cursor, 0);
        assert_eq!(decoder.buffered_len(), b"data: partial".len());

        let tail = decoder.push(b"_end\n\n");
        assert_eq!(tail.len(), 1);
        assert_eq!(tail[0].data, "partial_end");
        assert_eq!(decoder.buffered_len(), 0);
    }

    #[test]
    fn property_every_fixed_chunk_size_and_random_splits_preserve_utf8_and_frames() {
        let payload = concat!(
            "\u{FEFF}",
            ": initial comment\r\n\r\n",
            "event: delta\r\n",
            "id: 1\r\n",
            "data: Emoji 👨‍👩‍👧‍👦🚀✨ and CJK 你好世界日本語한국어\r\n",
            "data: Accents café naïve résumé über\r\n\r\n",
            ": heartbeat\n\n",
            "event: delta\n",
            "retry: 250\n",
            "data: {\"chunk\":\"🌍🌎🌏\",\"cjk\":\"テスト\"}\n\n",
            "data: [DONE]\r\n\r\n"
        );
        let bytes = payload.as_bytes();
        let expected = decode_all_with_chunks(bytes, &[bytes.len()]);
        assert_eq!(expected.len(), 3);
        assert_eq!(
            expected[0].data,
            "Emoji 👨‍👩‍👧‍👦🚀✨ and CJK 你好世界日本語한국어\nAccents café naïve résumé über"
        );
        assert_eq!(expected[1].retry_ms, Some(250));
        assert!(expected[2].is_done());

        // Exhaustive fixed chunk sizes 1..=64 bytes (splits every multi-byte UTF-8
        // sequence and every \r\n\r\n / \n\n boundary at every offset).
        for chunk_size in 1..=64 {
            let decoded = decode_all_with_chunks(bytes, &[chunk_size]);
            assert_eq!(
                decoded, expected,
                "mismatch at fixed chunk_size={chunk_size}"
            );
        }

        // Deterministic randomized variable-width chunk splits.
        let mut rng = Xorshift64(0x9E37_79B9_7F4A_7C15);
        for trial in 0..256 {
            let mut sizes = Vec::with_capacity(32);
            for _ in 0..32 {
                sizes.push(rng.gen_range(1, 29));
            }
            let decoded = decode_all_with_chunks(bytes, &sizes);
            assert_eq!(decoded, expected, "mismatch on random trial={trial}");
        }
    }

    #[tokio::test]
    async fn decode_sse_stream_handles_split_utf8_and_trailing_frame() {
        let raw = b"event: msg\ndata: hello \xF0\x9F\x9A\x80\n\ndata: trailing_without_blank_line";
        // Split right inside the 4-byte rocket emoji.
        let chunks: Vec<Result<Bytes, std::io::Error>> = vec![
            Ok(Bytes::copy_from_slice(&raw[..25])),
            Ok(Bytes::copy_from_slice(&raw[25..27])),
            Ok(Bytes::copy_from_slice(&raw[27..])),
        ];
        let mut stream = decode_sse_stream(futures::stream::iter(chunks));
        let first = stream.next().await.unwrap().unwrap();
        assert_eq!(first.event.as_deref(), Some("msg"));
        assert_eq!(first.data, "hello 🚀");
        let second = stream.next().await.unwrap().unwrap();
        assert_eq!(second.data, "trailing_without_blank_line");
        assert!(stream.next().await.is_none());
    }
}
