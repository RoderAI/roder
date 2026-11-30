use roder_api::remote_runner::{RunnerDestination, RunnerSessionState};
use roder_ext_runner_hosted_common::config::{first_env, normalize_base_url, string_field};
pub use roder_ext_runner_hosted_common::redact::Redacted;
use serde_json::Value;

mod lifecycle;

pub use lifecycle::{ExpirationPolicy, ExpirationPolicyType, SandboxLifecycle};

pub const PROVIDER_ID: &str = "blaxel";
pub const EXTENSION_ID: &str = "roder-ext-runner-blaxel";

/// Documented credential env var (also accepts the Blaxel SDK's `BL_API_KEY`).
pub const TOKEN_ENV: &str = "BLAXEL_API_KEY";
pub const RODER_TOKEN_ENV: &str = "RODER_BLAXEL_API_KEY";
pub const BL_TOKEN_ENV: &str = "BL_API_KEY";

pub const WORKSPACE_ENV: &str = "BL_WORKSPACE";
pub const RODER_WORKSPACE_ENV: &str = "RODER_BLAXEL_WORKSPACE";
pub const BLAXEL_WORKSPACE_ENV: &str = "BLAXEL_WORKSPACE";

pub const BASE_URL_ENV: &str = "BLAXEL_RUNNER_BASE_URL";
pub const RODER_BASE_URL_ENV: &str = "RODER_BLAXEL_BASE_URL";

pub const LIVE_ENV: &str = "RODER_LIVE_BLAXEL_RUNNER";

pub const DEFAULT_BASE_URL: &str = "https://api.blaxel.ai/v0";
pub const DEFAULT_IMAGE: &str = "blaxel/base-image:latest";
pub const DEFAULT_MEMORY_MB: u32 = 4096;
pub const DEFAULT_WORKING_DIR: &str = "/home/user/roder";
pub const MAX_STANDBY_AFTER_SECONDS: u64 = 24 * 60 * 60;

/// Lifecycle behavior applied when a session is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanupMode {
    /// Permanently delete the sandbox on close (default for fresh sandboxes).
    DeleteOnClose,
    /// Leave the sandbox alive (scaling to standby) so it can be rejoined
    /// (default when reusing an existing sandbox).
    DetachOnClose,
    /// Never delete; identical to `DetachOnClose` but explicit and sticky.
    Keep,
}

impl CleanupMode {
    pub fn as_str(self) -> &'static str {
        match self {
            CleanupMode::DeleteOnClose => "delete-on-close",
            CleanupMode::DetachOnClose => "detach-on-close",
            CleanupMode::Keep => "keep",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "delete-on-close" => Some(CleanupMode::DeleteOnClose),
            "detach-on-close" => Some(CleanupMode::DetachOnClose),
            "keep" => Some(CleanupMode::Keep),
            _ => None,
        }
    }

    /// Whether `close` should delete the sandbox.
    pub fn deletes_on_close(self) -> bool {
        matches!(self, CleanupMode::DeleteOnClose)
    }
}

/// Resolved configuration for a Blaxel sandbox session. The API key is stored in
/// a [`Redacted`] wrapper and never appears in `Debug` output, logs, or
/// serialized session state.
#[derive(Debug, Clone)]
pub struct BlaxelConfig {
    pub token: Redacted,
    pub workspace: Option<String>,
    pub base_url: String,
    /// Existing sandbox name to reuse, if any.
    pub sandbox_name: Option<String>,
    /// Caller-owned external id used to recover the sandbox on rejoin.
    pub external_id: Option<String>,
    /// Prefix used when generating a fresh sandbox name.
    pub sandbox_name_prefix: String,
    pub image: String,
    pub memory_mb: u32,
    /// Additional ports are immutable runtime configuration, declared at creation.
    pub ports: Vec<crate::SandboxPort>,
    pub region: Option<String>,
    /// Immutable dedicated outbound gateway; absence uses shared egress.
    pub egress_gateway: Option<String>,
    /// Workspace frozen with a dedicated assignment; credentials may rotate,
    /// but an identically named gateway in another workspace is not the same IP.
    pub egress_workspace: Option<String>,
    pub ttl: Option<String>,
    /// Seconds to keep a bounded process lease alive after each runner operation.
    pub standby_after_seconds: Option<u64>,
    /// Server-side deletion policies reconciled on both create and rejoin.
    pub lifecycle: Option<SandboxLifecycle>,
    pub working_dir: String,
    pub cleanup: CleanupMode,
}

impl BlaxelConfig {
    fn resolve(config: &Value, default_cleanup: CleanupMode) -> anyhow::Result<Self> {
        // Environment overrides win over persisted/destination config so a
        // rotated key or relocated endpoint takes effect without rewriting
        // thread state.
        let token = first_env(&[RODER_TOKEN_ENV, TOKEN_ENV, BL_TOKEN_ENV])
            .or_else(|| string_field(config, "token"))
            .or_else(|| string_field(config, "api_key"))
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "blaxel runner requires {TOKEN_ENV} (or {BL_TOKEN_ENV}) or a destination config token"
                )
            })?;

        let workspace = first_env(&[RODER_WORKSPACE_ENV, WORKSPACE_ENV, BLAXEL_WORKSPACE_ENV])
            .or_else(|| string_field(config, "workspace"));
        let egress_gateway = crate::egress::gateway(config)?;
        let egress_workspace = if egress_gateway.is_some() {
            anyhow::ensure!(
                workspace.is_some(),
                "dedicated egress requires an explicit provider workspace"
            );
            if let Some(expected) = config.get("egress_workspace") {
                anyhow::ensure!(
                    workspace.as_deref() == expected.as_str(),
                    "dedicated egress provider workspace changed"
                );
            }
            workspace.clone()
        } else {
            None
        };

        let base_url = normalize_base_url(
            &first_env(&[RODER_BASE_URL_ENV, BASE_URL_ENV])
                .or_else(|| string_field(config, "base_url"))
                .unwrap_or_else(|| DEFAULT_BASE_URL.to_string()),
        );

        let cleanup = config
            .get("cleanup")
            .and_then(Value::as_str)
            .and_then(CleanupMode::parse)
            .unwrap_or(default_cleanup);

        let memory_mb = config
            .get("memory")
            .and_then(Value::as_u64)
            .map(|value| value as u32)
            .unwrap_or(DEFAULT_MEMORY_MB);

        let standby_after_seconds = lifecycle::parse_standby_after(config)?;
        let lifecycle = lifecycle::parse_lifecycle(config)?;

        Ok(Self {
            token: Redacted(token),
            workspace,
            base_url,
            sandbox_name: string_field(config, "sandbox_name"),
            external_id: string_field(config, "external_id"),
            sandbox_name_prefix: string_field(config, "sandbox_name_prefix")
                .unwrap_or_else(|| "roder".to_string()),
            image: string_field(config, "image").unwrap_or_else(|| DEFAULT_IMAGE.to_string()),
            memory_mb,
            ports: crate::ports::parse_ports(config)?,
            region: string_field(config, "region"),
            egress_gateway,
            egress_workspace,
            ttl: string_field(config, "ttl"),
            standby_after_seconds,
            lifecycle,
            working_dir: string_field(config, "working_dir")
                .unwrap_or_else(|| DEFAULT_WORKING_DIR.to_string()),
            cleanup,
        })
    }

    /// Resolve from a destination chosen at thread creation. Fresh sandboxes
    /// default to `delete-on-close`; reusing an existing `sandbox_name`
    /// defaults to `detach-on-close`.
    pub fn from_destination(destination: &RunnerDestination) -> anyhow::Result<Self> {
        let reusing_existing = string_field(&destination.config, "sandbox_name").is_some();
        let default_cleanup = if reusing_existing {
            CleanupMode::DetachOnClose
        } else {
            CleanupMode::DeleteOnClose
        };
        Self::resolve(&destination.config, default_cleanup)
    }

    /// Resolve from persisted session state for resume/rejoin. The token always
    /// comes from the environment, never from state.
    pub fn from_state(state: &RunnerSessionState) -> anyhow::Result<Self> {
        let mut config = Self::resolve(&state.metadata, CleanupMode::DetachOnClose)?;
        if let Some(name) = string_field(&state.metadata, "sandbox_name") {
            config.sandbox_name = Some(name);
        }
        Ok(config)
    }
}
