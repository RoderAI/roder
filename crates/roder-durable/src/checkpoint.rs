//! Internal storage only. Postcard is positional: bump the version before
//! changing field order, enum tags or nested ToolCallCompleted fields.
use anyhow::{Result, ensure};

use crate::State;

const V1: u8 = 0x10;
pub(crate) const V1_TOOL: u8 = V1 | 1;

pub(crate) fn encode(state: &State) -> Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(64);
    bytes.push(if state.pending.is_empty() {
        V1
    } else {
        V1_TOOL
    });
    Ok(postcard::to_extend(state, bytes)?)
}

pub(crate) fn decode(bytes: &[u8]) -> Result<State> {
    // Previously committed JSON checkpoints remain readable until next commit.
    if bytes.first() == Some(&b'{') {
        return Ok(serde_json::from_slice(bytes)?);
    }
    let [tag @ (V1 | V1_TOOL), payload @ ..] = bytes else {
        anyhow::bail!("unknown checkpoint format");
    };
    let (state, rest) = postcard::take_from_bytes::<State>(payload)?;
    ensure!(rest.is_empty(), "trailing checkpoint bytes");
    ensure!(
        (*tag == V1) == state.pending.is_empty(),
        "invalid checkpoint routing flag"
    );
    Ok(state)
}
