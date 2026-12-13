//! Explicit selection of a runner desktop or the local macOS desktop.
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum CuaBackend {
    #[default]
    Runner,
    LocalMacos,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct CuaConfig {
    pub enabled: bool,
    pub backend: CuaBackend,
    /// Trusted runner launcher. Local macOS runs in process.
    pub program: Option<String>,
    pub timeout_ms: u64,
    pub max_image_dimension: u32,
    /// Permit requests to attach an existing profile. The driver also needs its own launch-time grant.
    pub allow_existing_browser_profile: bool,
}

impl Default for CuaConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            backend: CuaBackend::Runner,
            program: None,
            timeout_ms: 45_000,
            max_image_dimension: 1280,
            allow_existing_browser_profile: false,
        }
    }
}

impl CuaConfig {
    pub fn program(&self) -> &str {
        self.program
            .as_deref()
            .unwrap_or("/opt/roder-cua/bin/cua-call")
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.program().starts_with('/') && !self.program().contains('\0'),
            "cua.program must be an absolute executable path"
        );
        anyhow::ensure!(
            self.backend == CuaBackend::Runner || self.program.is_none(),
            "cua.program is only valid for backend = runner"
        );
        anyhow::ensure!(
            (1000..=120_000).contains(&self.timeout_ms),
            "cua.timeout_ms must be between 1000 and 120000"
        );
        anyhow::ensure!(
            self.max_image_dimension <= 4096,
            "cua.max_image_dimension must be 0 (native) or at most 4096"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config_is_opt_in_and_rejects_unknown_routing() {
        let config: crate::Config = toml::from_str("[cua]\nenabled = true\n").unwrap();
        let cua = config.cua.unwrap();
        assert!(cua.enabled);
        cua.validate().unwrap();
        assert!(!CuaConfig::default().enabled);
        assert!(!cua.allow_existing_browser_profile);
        let granted: crate::Config =
            toml::from_str("[cua]\nallow_existing_browser_profile=true\n").unwrap();
        assert!(granted.cua.unwrap().allow_existing_browser_profile);
        assert!(toml::from_str::<crate::Config>("[cua]\nsandbox = 'other'\n").is_err());
    }
    #[test]
    fn only_runner_accepts_an_external_program() {
        let runner = CuaConfig::default();
        assert_eq!(runner.backend, CuaBackend::Runner);
        assert_eq!(runner.program(), "/opt/roder-cua/bin/cua-call");
        let config: crate::Config =
            toml::from_str("[cua]\nenabled=true\nbackend='local-macos'\n").unwrap();
        let mut local = config.cua.unwrap();
        local.validate().unwrap();
        local.program = Some("/tmp/driver".into());
        assert!(local.validate().is_err());
        local.backend = CuaBackend::Runner;
        local.validate().unwrap();
        assert!(toml::from_str::<crate::Config>("[cua]\nsocket_path='/tmp/socket'\n").is_err());
        assert!(toml::from_str::<crate::Config>("[cua]\nbackend='automatic'\n").is_err());
    }
}
