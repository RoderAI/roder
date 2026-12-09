//! Codex backend sticky routing within a turn.
//!
//! The Codex backend reports an opaque `x-codex-turn-state` token in the
//! headers of a WebSocket metadata event (or the handshake response). Sending
//! it back in `client_metadata` on every later `response.create` of the same
//! turn keeps those requests on the turn's route, as the Codex CLI does. The
//! token is per turn: a new turn starts without one.

use serde_json::{Value, json};

pub(crate) const TURN_STATE_KEY: &str = "x-codex-turn-state";

/// Sticky-routing token of the current turn, reset whenever the turn changes.
#[derive(Default)]
pub(crate) struct TurnRouting {
    turn_id: Option<String>,
    state: Option<String>,
}

impl TurnRouting {
    /// Start or continue `turn_id`; a different turn drops the previous token.
    pub(crate) fn enter_turn(&mut self, turn_id: &str) {
        if self.turn_id.as_deref() != Some(turn_id) {
            self.turn_id = Some(turn_id.to_string());
            self.state = None;
        }
    }

    /// Keep the first token the server reports in this turn, as Codex does.
    pub(crate) fn observe(&mut self, state: Option<String>) {
        if self.state.is_none() {
            self.state = state.filter(|state| !state.is_empty());
        }
    }

    /// The current turn's token, if the server has reported one.
    pub(crate) fn state(&self) -> Option<&str> {
        self.state.as_deref()
    }

    /// Attach the token to an outgoing `response.create`, if one is known.
    pub(crate) fn apply(&self, request: &mut Value) {
        if let Some(state) = &self.state {
            request["client_metadata"] = json!({ TURN_STATE_KEY: state });
        }
    }
}

/// The token carried by a `response.metadata` / `codex.response.metadata`
/// WebSocket event, matching the header name case-insensitively.
pub(crate) fn turn_state_from_event(event: &Value) -> Option<String> {
    let kind = event.get("type").and_then(Value::as_str)?;
    if !matches!(kind, "response.metadata" | "codex.response.metadata") {
        return None;
    }
    event
        .get("headers")
        .and_then(Value::as_object)?
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(TURN_STATE_KEY))
        .and_then(|(_, value)| match value {
            Value::String(value) => Some(value.clone()),
            Value::Array(values) => values.first().and_then(Value::as_str).map(String::from),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_events_carry_the_turn_state_header() {
        let event = json!({"type":"codex.response.metadata","headers":{"X-Codex-Turn-State":"t1","x-models-etag":"e"}});
        assert_eq!(turn_state_from_event(&event).as_deref(), Some("t1"));
        let event = json!({"type":"response.metadata","headers":{"x-codex-turn-state":["t2"]}});
        assert_eq!(turn_state_from_event(&event).as_deref(), Some("t2"));
        let other = json!({"type":"response.completed","headers":{"x-codex-turn-state":"t3"}});
        assert_eq!(turn_state_from_event(&other), None);
    }

    #[test]
    fn first_token_wins_within_a_turn_and_a_new_turn_starts_clean() {
        let mut routing = TurnRouting::default();
        routing.enter_turn("turn-1");
        let mut request = json!({"type":"response.create"});
        routing.apply(&mut request);
        assert!(request.get("client_metadata").is_none());

        routing.observe(Some("first".into()));
        routing.observe(Some("second".into()));
        routing.enter_turn("turn-1");
        routing.apply(&mut request);
        assert_eq!(request["client_metadata"][TURN_STATE_KEY], "first");

        routing.enter_turn("turn-2");
        let mut next = json!({"type":"response.create"});
        routing.apply(&mut next);
        assert!(next.get("client_metadata").is_none());
    }
}
