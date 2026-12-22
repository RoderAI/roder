//! Reads newline-delimited server output without assuming that it is UTF-8 or
//! that a line ever ends.

use std::fmt;

use serde::Deserializer;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use tokio::io::{AsyncBufRead, AsyncBufReadExt};

pub(crate) struct LineReader<R> {
    reader: R,
    buffer: Vec<u8>,
    max_bytes: usize,
}

pub(crate) struct Line<'a> {
    /// The line without its newline, cut at the reader's limit.
    pub bytes: &'a [u8],
    pub truncated: bool,
}

impl<R: AsyncBufRead + Unpin> LineReader<R> {
    pub(crate) fn new(reader: R, max_bytes: usize) -> Self {
        Self {
            reader,
            buffer: Vec::new(),
            max_bytes,
        }
    }

    /// The next line, or `None` at the end. Bytes past the limit are read and
    /// dropped, so the following line is still found.
    pub(crate) async fn next_line(&mut self) -> std::io::Result<Option<Line<'_>>> {
        // Give back what one very long line needed.
        self.buffer.clear();
        self.buffer.shrink_to(64 * 1024);
        let mut truncated = false;
        let mut read_any = false;
        loop {
            let available = match self.reader.fill_buf().await {
                Ok(available) => available,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            if available.is_empty() {
                if !read_any {
                    return Ok(None);
                }
                break;
            }
            read_any = true;
            let newline = available.iter().position(|byte| *byte == b'\n');
            let content = &available[..newline.unwrap_or(available.len())];
            let kept = content.len().min(self.max_bytes - self.buffer.len());
            self.buffer.extend_from_slice(&content[..kept]);
            truncated |= kept < content.len();
            let consumed = newline.map_or(available.len(), |at| at + 1);
            self.reader.consume(consumed);
            if newline.is_some() {
                break;
            }
        }
        Ok(Some(Line {
            bytes: &self.buffer,
            truncated,
        }))
    }
}

/// Which request a damaged message answers: `None` when the readable part does
/// not say, `Some(None)` when it shows that the message is not a response.
pub(crate) fn response_id(text: &str) -> Option<Option<i64>> {
    #[derive(Default)]
    struct Seen {
        id: Option<i64>,
        method: bool,
    }
    struct Fields<'a>(&'a mut Seen);

    impl<'de> Visitor<'de> for Fields<'_> {
        type Value = ();

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a JSON-RPC message")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
            while let Some(key) = map.next_key::<String>()? {
                match key.as_str() {
                    "id" => self.0.id = map.next_value::<serde_json::Value>()?.as_i64(),
                    "method" => {
                        self.0.method = true;
                        map.next_value::<IgnoredAny>()?;
                    }
                    _ => {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
            }
            Ok(())
        }
    }

    let mut seen = Seen::default();
    // The error is the damage; what was read before it is the answer.
    let _ = serde_json::Deserializer::from_str(text).deserialize_map(Fields(&mut seen));
    if seen.method {
        Some(None)
    } else {
        seen.id.map(Some)
    }
}
