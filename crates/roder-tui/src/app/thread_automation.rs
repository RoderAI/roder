use roder_api::backend::{BackendAutomation, BackendAutomationUpdate};
use roder_app_client::AppClient;
use roder_protocol::{
    JsonRpcRequest, ThreadAutomationSettingsParams, ThreadAutomationSettingsResult,
    ThreadSetAutomationSettingsParams,
};
use serde_json::json;

use super::{TuiApp, decode_response};

fn parse_update(args: &str) -> Option<BackendAutomationUpdate> {
    let mut words = args.split_whitespace();
    let setting = words.next()?;
    let enabled = match words.next()? {
        "on" => true,
        "off" => false,
        _ => return None,
    };
    if words.next().is_some() {
        return None;
    }
    let mut update = BackendAutomationUpdate::default();
    match setting {
        "compaction" => update.auto_compaction_enabled = Some(enabled),
        "retry" => update.auto_retry_enabled = Some(enabled),
        _ => return None,
    }
    Some(update)
}

fn settings_text(settings: BackendAutomation) -> String {
    let label = |enabled| if enabled { "on" } else { "off" };
    format!(
        "Pi automation: compaction {}; retry {}.",
        label(settings.auto_compaction_enabled),
        settings.auto_retry_enabled.map_or("not reported", label),
    )
}

impl<C: AppClient> TuiApp<C> {
    pub(super) async fn run_pi_automation_slash_command(&mut self, args: &str) {
        let thread_id = self.thread_id.clone();
        let (method, params) = if args.trim().is_empty() {
            (
                "thread/automation_settings",
                json!(ThreadAutomationSettingsParams { thread_id }),
            )
        } else if let Some(settings) = parse_update(args) {
            (
                "thread/set_automation_settings",
                json!(ThreadSetAutomationSettingsParams {
                    thread_id,
                    settings
                }),
            )
        } else {
            self.record_error("Usage: /pi-automation [compaction|retry on|off]".into());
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
        match decode_response::<ThreadAutomationSettingsResult>(response) {
            Ok(result) => self.timeline.push_system(settings_text(result.settings)),
            Err(error) => self.record_error(format!("{method} failed: {error}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_setting_and_distinguishes_unknown_retry() {
        assert_eq!(
            json!(parse_update(" retry off ").unwrap()),
            json!({"autoRetryEnabled": false})
        );
        assert_eq!(
            json!(parse_update("compaction on").unwrap()),
            json!({"autoCompactionEnabled": true})
        );
        for invalid in ["compaction", "retry yes", "other on", "retry off extra"] {
            assert!(parse_update(invalid).is_none(), "{invalid}");
        }
        assert_eq!(
            settings_text(BackendAutomation {
                auto_compaction_enabled: true,
                auto_retry_enabled: None,
            }),
            "Pi automation: compaction on; retry not reported."
        );
    }
}
