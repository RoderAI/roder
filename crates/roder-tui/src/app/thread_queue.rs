use roder_api::backend::{BackendQueueMode, BackendQueueModesUpdate, BackendQueuedText};
use roder_app_client::AppClient;
use roder_protocol::{
    JsonRpcRequest, ThreadQueueModesParams, ThreadQueueModesResult, ThreadSetQueueModesParams,
    TurnClearQueueParams, TurnClearQueueResult,
};
use serde_json::json;
use tui_textarea::CursorMove;

use super::{TuiApp, decode_response};

const USAGE: &str = "Usage: /queue-mode [steering|follow-up all|one-at-a-time]";

fn parse_update(args: &str) -> Option<BackendQueueModesUpdate> {
    let mut words = args.split_whitespace();
    let queue = words.next()?;
    let mode = match words.next()? {
        "all" => BackendQueueMode::All,
        "one-at-a-time" => BackendQueueMode::OneAtATime,
        _ => return None,
    };
    if words.next().is_some() {
        return None;
    }
    match queue {
        "steering" => Some(BackendQueueModesUpdate {
            steering_mode: Some(mode),
            follow_up_mode: None,
        }),
        "follow-up" => Some(BackendQueueModesUpdate {
            steering_mode: None,
            follow_up_mode: Some(mode),
        }),
        _ => None,
    }
}

fn mode_label(mode: BackendQueueMode) -> &'static str {
    match mode {
        BackendQueueMode::All => "all",
        BackendQueueMode::OneAtATime => "one-at-a-time",
    }
}

impl<C: AppClient> TuiApp<C> {
    pub(super) fn restore_pi_queue(&mut self, queue: BackendQueuedText) {
        let recovered = queue
            .steering
            .into_iter()
            .chain(queue.follow_up)
            .filter(|text| !text.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        if recovered.is_empty() {
            return;
        }
        self.composer.move_cursor(CursorMove::Bottom);
        self.composer.move_cursor(CursorMove::End);
        if !self.composer.is_empty() {
            self.composer.insert_str("\n\n");
        }
        self.composer.insert_str(recovered);
        self.slash_command_selection = 0;
        self.timeline
            .push_system("Restored unsent Pi queue text to the composer.");
    }

    pub(super) async fn run_pi_queue_clear_slash_command(&mut self, args: &str) {
        if !args.trim().is_empty() {
            self.record_error("Usage: /queue-clear".into());
            return;
        }
        let Some(expected_turn_id) = self.active_turn_id.clone() else {
            self.timeline.push_system("No active Pi turn.");
            return;
        };
        let params = TurnClearQueueParams {
            thread_id: self.focused_thread_id().to_owned(),
            expected_turn_id,
        };
        let response = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!("turn/clear_queue")),
                method: "turn/clear_queue".into(),
                params: Some(json!(params)),
            })
            .await;
        match decode_response::<TurnClearQueueResult>(response) {
            Ok(result) if result.cleared_queue.is_empty() => {
                self.timeline.push_system("Pi's native queues are empty.");
            }
            Ok(result) => self.restore_pi_queue(result.cleared_queue),
            Err(error) => self.record_error(format!("turn/clear_queue failed: {error}")),
        }
    }

    pub(super) async fn run_pi_queue_mode_slash_command(&mut self, args: &str) {
        let thread_id = self.thread_id.clone();
        let (method, params) = if args.trim().is_empty() {
            (
                "thread/queue_modes",
                json!(ThreadQueueModesParams { thread_id }),
            )
        } else if let Some(modes) = parse_update(args) {
            (
                "thread/set_queue_modes",
                json!(ThreadSetQueueModesParams { thread_id, modes }),
            )
        } else {
            self.record_error(USAGE.into());
            return;
        };
        let response = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(method)),
                method: method.into(),
                params: Some(params),
            })
            .await;
        match decode_response::<ThreadQueueModesResult>(response) {
            Ok(result) => self.timeline.push_system(format!(
                "Pi queue modes: steering {}, follow-up {}.",
                mode_label(result.modes.steering_mode),
                mode_label(result.modes.follow_up_mode),
            )),
            Err(error) => self.record_error(format!("{method} failed: {error}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{composer_text, tests::test_app};
    use super::*;

    #[test]
    fn interrupt_appends_queue_text_to_existing_draft_without_enqueueing_it() {
        let mut app = test_app();
        app.composer.insert_str("existing\ndraft");
        app.composer.move_cursor(CursorMove::Top);
        app.restore_pi_queue(BackendQueuedText {
            steering: vec!["steer first".into(), "steer second".into()],
            follow_up: vec!["follow later".into()],
        });
        assert_eq!(
            composer_text(&app.composer),
            "existing\ndraft\n\nsteer first\n\nsteer second\n\nfollow later"
        );
        assert_eq!(app.queued_prompt_count(), 0);
    }

    #[test]
    fn updates_only_the_requested_queue() {
        assert_eq!(
            json!(parse_update(" steering all ").unwrap()),
            json!({"steeringMode":"all"})
        );
        assert_eq!(
            json!(parse_update("follow-up one-at-a-time").unwrap()),
            json!({"followUpMode":"one-at-a-time"})
        );
        for invalid in [
            "follow-up",
            "steering any",
            "other all",
            "steering all extra",
        ] {
            assert!(parse_update(invalid).is_none(), "{invalid}");
        }
    }
}
