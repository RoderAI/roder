use semver::Version;
use serde::{Deserialize, Serialize};

use super::{ApiVersion, ExtensionId, ProvidedService, SUPPORTED_EXTENSION_API_VERSION};
use crate::capabilities::CapabilityRequest;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionManifest {
    pub id: ExtensionId,
    pub name: String,
    pub version: Version,
    pub api_version: ApiVersion,
    pub description: Option<String>,
    pub provides: Vec<ProvidedService>,
    pub required_capabilities: Vec<CapabilityRequest>,
}

impl ExtensionManifest {
    /// Start building an [`ExtensionManifest`] from an extension ID, display
    /// name, and Cargo package version string (typically `env!("CARGO_PKG_VERSION")`).
    pub fn builder(
        id: impl Into<ExtensionId>,
        name: impl Into<String>,
        version: &str,
    ) -> ExtensionManifestBuilder {
        let parsed_version = Version::parse(version).unwrap_or_else(|_| Version::new(0, 1, 0));
        ExtensionManifestBuilder {
            id: id.into(),
            name: name.into(),
            version: parsed_version,
            api_version: SUPPORTED_EXTENSION_API_VERSION.to_string(),
            description: None,
            provides: Vec::new(),
            required_capabilities: Vec::new(),
        }
    }
}

/// Fluent builder for [`ExtensionManifest`].
#[derive(Debug, Clone)]
pub struct ExtensionManifestBuilder {
    id: ExtensionId,
    name: String,
    version: Version,
    api_version: ApiVersion,
    description: Option<String>,
    provides: Vec<ProvidedService>,
    required_capabilities: Vec<CapabilityRequest>,
}

impl ExtensionManifestBuilder {
    pub fn api_version(mut self, api_version: impl Into<ApiVersion>) -> Self {
        self.api_version = api_version.into();
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn provides(mut self, service: ProvidedService) -> Self {
        self.provides.push(service);
        self
    }

    pub fn capability(mut self, capability: impl Into<CapabilityRequest>) -> Self {
        self.required_capabilities.push(capability.into());
        self
    }

    pub fn network_capability(mut self, host: impl AsRef<str>) -> Self {
        let host = host.as_ref().trim();
        let cap = if host.starts_with("network.") {
            host.to_string()
        } else {
            format!("network.{host}")
        };
        self.required_capabilities.push(CapabilityRequest::new(cap));
        self
    }

    pub fn secret_capability(mut self, secret: impl AsRef<str>) -> Self {
        let secret = secret.as_ref().trim();
        let cap = if secret.starts_with("secret.") {
            secret.to_string()
        } else {
            format!("secret.read.{secret}")
        };
        self.required_capabilities.push(CapabilityRequest::new(cap));
        self
    }

    pub fn build(self) -> ExtensionManifest {
        ExtensionManifest {
            id: self.id,
            name: self.name,
            version: self.version,
            api_version: self.api_version,
            description: self.description,
            provides: self.provides,
            required_capabilities: self.required_capabilities,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_builder_populates_version_capabilities_and_services() {
        let manifest = ExtensionManifest::builder("roder-ext-demo", "Demo Extension", "0.4.2")
            .description("Demo provider")
            .provides(ProvidedService::InferenceEngine("demo".to_string()))
            .network_capability("api.example.com")
            .secret_capability("DEMO_API_KEY")
            .capability(CapabilityRequest::with_reason("fs.read", "read config"))
            .build();

        assert_eq!(manifest.id, "roder-ext-demo");
        assert_eq!(manifest.name, "Demo Extension");
        assert_eq!(manifest.version, Version::new(0, 4, 2));
        assert_eq!(manifest.api_version, SUPPORTED_EXTENSION_API_VERSION);
        assert_eq!(manifest.description.as_deref(), Some("Demo provider"));
        assert_eq!(
            manifest.provides,
            vec![ProvidedService::InferenceEngine("demo".to_string())]
        );
        assert_eq!(manifest.required_capabilities.len(), 3);
        assert_eq!(
            manifest.required_capabilities[0].id,
            "network.api.example.com"
        );
        assert_eq!(
            manifest.required_capabilities[1].id,
            "secret.read.DEMO_API_KEY"
        );
        assert_eq!(manifest.required_capabilities[2].id, "fs.read");
        assert_eq!(
            manifest.required_capabilities[2].reason.as_deref(),
            Some("read config")
        );
    }
}
