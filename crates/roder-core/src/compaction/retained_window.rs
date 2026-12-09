//! The window a local compaction keeps, stored with its summary.
//!
//! A summary is persisted after the items it keeps verbatim: the active
//! turn's context blocks, its prompt and its newest rounds. History replay
//! starts at the latest boundary, so those items would be read by no later
//! turn. The stored record therefore carries them, and replay rebuilds
//! `[summary] + retained window + [items persisted after the summary]`,
//! which is the window the compacting turn went on to send.

use roder_api::transcript::{ContextCompactionRecord, TranscriptItem};

/// The record to persist for a summary followed by `retained` in the window.
pub(crate) fn stored_compaction_record(
    summary: &str,
    retained: &[TranscriptItem],
) -> TranscriptItem {
    TranscriptItem::ContextCompaction(ContextCompactionRecord {
        summary: summary.to_string(),
        retained_window: retained.to_vec(),
    })
}

/// The live window for stored history whose latest boundary, at
/// `boundary_index`, is a local summary. The record in the window is left
/// without its stored copy, because the items follow it directly.
pub(crate) fn replay_from_local_boundary(
    items: Vec<TranscriptItem>,
    boundary_index: usize,
) -> Vec<TranscriptItem> {
    let mut later = items.into_iter().skip(boundary_index);
    let Some(TranscriptItem::ContextCompaction(mut record)) = later.next() else {
        unreachable!("the caller passes the index of a local compaction record");
    };
    let retained = std::mem::take(&mut record.retained_window);
    let mut window = Vec::with_capacity(1 + retained.len() + later.len());
    window.push(TranscriptItem::ContextCompaction(record));
    window.extend(retained);
    window.extend(later);
    window
}

/// How many leading items of `window` are the thread's stable context head.
/// Zero when the window no longer starts with it, as after a provider
/// compaction replaced the window.
pub(crate) fn stable_head_len(window: &[TranscriptItem], stable_head: &[TranscriptItem]) -> usize {
    if window.starts_with(stable_head) {
        stable_head.len()
    } else {
        0
    }
}
