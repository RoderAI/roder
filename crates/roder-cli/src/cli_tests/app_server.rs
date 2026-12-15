use std::path::PathBuf;

use roder_api::policy_mode::PolicyMode;
use roder_app_server::AppServerFeatureConfig;

use crate::subcommands::app_server::{
    apply_app_server_automation_overrides, parse_app_server_options, render_remote_app_server_start,
};

#[test]
fn app_server_remote_defaults_to_websocket_listen() {
    let options = parse_app_server_options(&["--remote".to_string()]).unwrap();
    assert!(options.remote);
    assert_eq!(options.listen, "ws://0.0.0.0:0");
    assert!(options.print_qr);
}

#[test]
fn app_server_remote_options_do_not_change_stdio_default() {
    let options = parse_app_server_options(&[
        "--auth-token".to_string(),
        "remote-secret".to_string(),
        "--remote-token-ttl".to_string(),
        "60".to_string(),
        "--allowed-origin=https://client.example".to_string(),
        "--print-qr=false".to_string(),
    ])
    .unwrap();

    assert!(!options.remote);
    assert_eq!(options.listen, "stdio://");
    assert_eq!(options.auth_token.as_deref(), Some("remote-secret"));
    assert_eq!(options.remote_token_ttl, Some(time::Duration::seconds(60)));
    assert_eq!(
        options.allowed_origins,
        vec!["https://client.example".to_string()]
    );
    assert!(!options.print_qr);
}

#[test]
fn app_server_remote_accepts_auth_token_env() {
    unsafe {
        std::env::set_var("RODER_TEST_REMOTE_TOKEN", "remote-secret");
    }
    let options = parse_app_server_options(&[
        "--remote".to_string(),
        "--auth-token".to_string(),
        "env:RODER_TEST_REMOTE_TOKEN".to_string(),
        "--print-qr=false".to_string(),
    ])
    .unwrap();
    assert_eq!(options.auth_token.as_deref(), Some("remote-secret"));
    assert!(!options.print_qr);
}

#[test]
fn app_server_remote_accepts_token_ttl_seconds() {
    let options = parse_app_server_options(&[
        "--remote".to_string(),
        "--remote-token-ttl".to_string(),
        "60".to_string(),
    ])
    .unwrap();
    assert_eq!(options.remote_token_ttl, Some(time::Duration::seconds(60)));

    let err =
        parse_app_server_options(&["--remote".to_string(), "--remote-token-ttl=0".to_string()])
            .unwrap_err()
            .to_string();
    assert!(err.contains("positive second count"));
}

#[test]
fn app_server_remote_accepts_allowed_origins() {
    let options = parse_app_server_options(&[
        "--remote".to_string(),
        "--allowed-origin".to_string(),
        "https://client.example".to_string(),
        "--allowed-origin=https://second.example".to_string(),
    ])
    .unwrap();
    assert_eq!(
        options.allowed_origins,
        vec![
            "https://client.example".to_string(),
            "https://second.example".to_string(),
        ]
    );
}

#[test]
fn app_server_automations_parse_scheduler_flags() {
    let options = parse_app_server_options(&[
        "--enable-automations".to_string(),
        "--automation-server-id".to_string(),
        "desktop-main".to_string(),
        "--automation-server-role=desktop".to_string(),
        "--automation-store".to_string(),
        "/tmp/automations.sqlite3".to_string(),
        "--mode".to_string(),
        "default".to_string(),
    ])
    .unwrap();

    assert_eq!(options.enable_automations, Some(true));
    assert_eq!(
        options.automation_server_id.as_deref(),
        Some("desktop-main")
    );
    assert_eq!(options.automation_server_role.as_deref(), Some("desktop"));
    assert_eq!(
        options.automation_store,
        Some(PathBuf::from("/tmp/automations.sqlite3"))
    );
    assert_eq!(options.cli_options.policy_mode, Some(PolicyMode::Default));
}

#[test]
fn app_server_automations_reject_empty_flag_values() {
    let err = parse_app_server_options(&[
        "--enable-automations".to_string(),
        "--automation-server-id=".to_string(),
    ])
    .and_then(|options| {
        let mut features = AppServerFeatureConfig::default();
        apply_app_server_automation_overrides(&mut features, &options)
    })
    .unwrap_err()
    .to_string();

    assert!(err.contains("automation-server-id cannot be empty"));
}

#[test]
fn app_server_remote_start_message_supports_fake_qr_renderer() {
    let handle = roder_app_server::remote::RemoteServerHandle {
        listen_addr: "127.0.0.1:49152".parse().unwrap(),
        connect_urls: vec!["ws://127.0.0.1:49152".to_string()],
        token_preview: "secr...oken".to_string(),
        pairing_url: "roder://connect?payload=test".to_string(),
        pair_url: "http://127.0.0.1:49152/pair#roder-pair=test".to_string(),
    };

    let rendered = render_remote_app_server_start(&handle, true, |handle| {
        format!("fake qr for {}", handle.pairing_url)
    });
    assert_eq!(rendered, "fake qr for roder://connect?payload=test");

    let rendered =
        render_remote_app_server_start(&handle, false, |_| panic!("text mode must not render QR"));
    assert_eq!(
        rendered,
        "Remote app-server listening at 127.0.0.1:49152; token secr...oken"
    );
}
