//! Synchronous boundary for the SQLite Durable Object. The host owns I/O.
use wasm_bindgen::prelude::*;

use crate::{Event, Start, checkpoint, start::initial_state};

fn js_error(error: anyhow::Error) -> JsError {
    JsError::new(&error.to_string())
}

#[wasm_bindgen(getter_with_clone)]
pub struct Transition {
    pub checkpoint: Vec<u8>,
    pub request: Option<String>,
    pub items: String,
    pub usage: Option<String>,
    pub outcome: Option<String>,
    pub tool: Option<String>,
}

#[wasm_bindgen]
pub fn start(input: &str) -> Result<Transition, JsError> {
    let request = serde_json::from_str::<Start>(input)?
        .request()
        .map_err(js_error)?;
    let state = initial_state(&request).map_err(js_error)?;
    Ok(Transition {
        checkpoint: checkpoint::encode(&state).map_err(js_error)?,
        request: Some(serde_json::to_string(&request)?),
        items: "[]".into(),
        usage: None,
        outcome: None,
        tool: None,
    })
}

#[wasm_bindgen]
pub fn advance(raw: &[u8], input: &str) -> Result<Transition, JsError> {
    let mut state = checkpoint::decode(raw).map_err(js_error)?;
    let event = serde_json::from_str::<Event>(input)?;
    let mut delta = state.advance(event).map_err(js_error)?;
    delta.materialize(&state);
    Ok(Transition {
        checkpoint: checkpoint::encode(&state).map_err(js_error)?,
        request: None,
        items: serde_json::to_string(&delta.items)?,
        usage: delta
            .usage
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?,
        outcome: state
            .outcome
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?,
        tool: state
            .pending
            .front()
            .map(serde_json::to_string)
            .transpose()?,
    })
}
