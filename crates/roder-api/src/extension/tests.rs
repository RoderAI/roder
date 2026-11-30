use semver::Version;
use std::path::Path;
use std::sync::Arc;

use crate::tui_status::{PaletteSourceDescriptor, StatusCell, StatusSegment, StatusStyle};
use crate::version_control::{
    VcsCapabilities, VcsChangedContentPage, VcsChangedFile, VcsDetectionClaim, VcsError,
    VcsListChangesRequest, VcsProvider, VcsReadChangedContentRequest, VcsStatus, VcsStatusRequest,
    VcsWorkspace,
};

use super::*;

#[test]
fn provided_service_status_segment_round_trips_json() {
    let service = ProvidedService::StatusSegment("mode".to_string());
    let encoded = serde_json::to_value(&service).expect("serialize status segment service");
    assert_eq!(encoded, serde_json::json!({ "StatusSegment": "mode" }));

    let decoded = serde_json::from_value::<ProvidedService>(encoded)
        .expect("deserialize status segment service");
    assert_eq!(decoded, service);
}

#[test]
fn provided_service_inference_router_round_trips_json() {
    let service = ProvidedService::InferenceRouter("adaptive".to_string());
    let encoded = serde_json::to_value(&service).expect("serialize inference router service");
    assert_eq!(
        encoded,
        serde_json::json!({ "InferenceRouter": "adaptive" })
    );

    let decoded = serde_json::from_value::<ProvidedService>(encoded)
        .expect("deserialize inference router service");
    assert_eq!(decoded, service);
}

#[test]
fn provided_service_palette_source_round_trips_json() {
    let service = ProvidedService::PaletteSource("commands".to_string());
    let encoded = serde_json::to_value(&service).expect("serialize palette source service");
    assert_eq!(encoded, serde_json::json!({ "PaletteSource": "commands" }));

    let decoded = serde_json::from_value::<ProvidedService>(encoded)
        .expect("deserialize palette source service");
    assert_eq!(decoded, service);
}

#[test]
fn provided_service_media_generator_round_trips_json() {
    let service = ProvidedService::MediaGenerator("openai".to_string());
    let encoded = serde_json::to_value(&service).expect("serialize media generator service");
    assert_eq!(encoded, serde_json::json!({ "MediaGenerator": "openai" }));

    let decoded = serde_json::from_value::<ProvidedService>(encoded)
        .expect("deserialize media generator service");
    assert_eq!(decoded, service);
}

#[test]
fn registering_media_generator_advertises_service_and_resolves_provider() {
    struct FakeImageExtension;

    struct FakeImageProvider;

    #[async_trait::async_trait]
    impl crate::media::MediaGeneratorProvider for FakeImageProvider {
        fn provider_id(&self) -> &str {
            "fake"
        }

        fn descriptor(&self) -> crate::media::MediaProviderDescriptor {
            crate::media::MediaProviderDescriptor {
                id: "fake".to_string(),
                display_name: "Fake Image Provider".to_string(),
                supports_images: true,
                configured: true,
                ..crate::media::MediaProviderDescriptor::default()
            }
        }
    }

    impl RoderExtension for FakeImageExtension {
        fn manifest(&self) -> ExtensionManifest {
            ExtensionManifest {
                id: "fake-image-extension".to_string(),
                name: "Fake Image".to_string(),
                version: Version::new(0, 1, 0),
                api_version: SUPPORTED_EXTENSION_API_VERSION.to_string(),
                description: None,
                provides: vec![ProvidedService::MediaGenerator("fake".to_string())],
                required_capabilities: Vec::new(),
            }
        }

        fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
            registry.media_generator_provider(Arc::new(FakeImageProvider));
            Ok(())
        }
    }

    let mut builder = ExtensionRegistryBuilder::new();
    builder
        .install(FakeImageExtension)
        .expect("install image extension");
    let registry = builder.build().expect("build registry");

    assert!(
        registry
            .provided_services()
            .contains(&ProvidedService::MediaGenerator("fake".to_string()))
    );
    let provider = registry.media_generator("fake").expect("resolve provider");
    assert!(provider.descriptor().supports_images);
    assert!(registry.media_generator("missing").is_none());
}

#[test]
fn provided_service_task_executor_round_trips_json() {
    let service = ProvidedService::TaskExecutor("process".to_string());
    let encoded = serde_json::to_value(&service).expect("serialize task executor service");
    assert_eq!(encoded, serde_json::json!({ "TaskExecutor": "process" }));

    let decoded = serde_json::from_value::<ProvidedService>(encoded)
        .expect("deserialize task executor service");
    assert_eq!(decoded, service);
}

#[test]
fn provided_service_code_index_provider_round_trips_json() {
    let service = ProvidedService::CodeIndexProvider("local-code-index".to_string());
    let encoded = serde_json::to_value(&service).expect("serialize code index provider service");
    assert_eq!(
        encoded,
        serde_json::json!({ "CodeIndexProvider": "local-code-index" })
    );

    let decoded = serde_json::from_value::<ProvidedService>(encoded)
        .expect("deserialize code index provider service");
    assert_eq!(decoded, service);
}

#[test]
fn provided_service_notification_sink_round_trips_json() {
    let service = ProvidedService::NotificationSink("terminal-bell".to_string());
    let encoded = serde_json::to_value(&service).expect("serialize notification sink service");
    assert_eq!(
        encoded,
        serde_json::json!({ "NotificationSink": "terminal-bell" })
    );

    let decoded = serde_json::from_value::<ProvidedService>(encoded)
        .expect("deserialize notification sink service");
    assert_eq!(decoded, service);
}

#[test]
fn provided_service_interactive_region_handler_round_trips_json() {
    let service = ProvidedService::InteractiveRegionHandler("links".to_string());
    let encoded =
        serde_json::to_value(&service).expect("serialize interactive region handler service");
    assert_eq!(
        encoded,
        serde_json::json!({ "InteractiveRegionHandler": "links" })
    );

    let decoded = serde_json::from_value::<ProvidedService>(encoded)
        .expect("deserialize interactive region handler service");
    assert_eq!(decoded, service);
}

#[test]
fn provided_service_remote_runner_provider_round_trips_json() {
    let service = ProvidedService::RemoteRunnerProvider("unix-local".to_string());
    let encoded = serde_json::to_value(&service).expect("serialize remote runner provider service");
    assert_eq!(
        encoded,
        serde_json::json!({ "RemoteRunnerProvider": "unix-local" })
    );

    let decoded = serde_json::from_value::<ProvidedService>(encoded)
        .expect("deserialize remote runner provider service");
    assert_eq!(decoded, service);
}

#[test]
fn provided_service_version_control_provider_round_trips_json() {
    let service = ProvidedService::VersionControlProvider("git".to_string());
    let encoded =
        serde_json::to_value(&service).expect("serialize version control provider service");
    assert_eq!(
        encoded,
        serde_json::json!({ "VersionControlProvider": "git" })
    );

    let decoded = serde_json::from_value::<ProvidedService>(encoded)
        .expect("deserialize version control provider service");
    assert_eq!(decoded, service);
}

#[test]
fn registry_builder_records_status_segments() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.status_segment(StatusSegment::new("custom", 42, 6, |_| StatusCell {
        text: "ready".to_string(),
        style: StatusStyle::Accent,
        tooltip: None,
    }));

    let registry = builder.build().expect("build registry");
    assert_eq!(registry.status_segments.len(), 1);
    assert_eq!(registry.status_segments[0].id, "custom");
    assert_eq!(registry.status_segments[0].priority, 42);
    assert_eq!(registry.status_segments[0].min_width, 6);
}

#[test]
fn registry_builder_records_palette_sources() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.palette_source(PaletteSourceDescriptor {
        id: "commands".to_string(),
        label: "Commands".to_string(),
        priority: 100,
    });

    let registry = builder.build().expect("build registry");
    assert_eq!(registry.palette_sources.len(), 1);
    assert_eq!(registry.palette_sources[0].id, "commands");
    assert_eq!(registry.palette_sources[0].label, "Commands");
    assert_eq!(registry.palette_sources[0].priority, 100);
}

#[test]
fn registering_vcs_provider_advertises_service_and_builds_registry() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder
        .install(FakeVcsExtension::new("git"))
        .expect("install vcs extension");

    let registry = builder.build().expect("build registry");

    assert!(
        registry
            .provided_services()
            .contains(&ProvidedService::VersionControlProvider("git".to_string()))
    );
    assert!(registry.version_control_provider("git").is_some());
}

#[test]
fn duplicate_vcs_provider_ids_fail_registry_validation() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.version_control_provider(Arc::new(FakeVcsProvider::new("git")));
    builder.version_control_provider(Arc::new(FakeVcsProvider::new("git")));

    let error = match builder.build() {
        Ok(_) => panic!("duplicate provider should fail"),
        Err(error) => error,
    };

    assert!(
        error
            .to_string()
            .contains("duplicate installed service VersionControlProvider(git)")
    );
}

#[test]
fn installing_an_undeclared_service_fails_install() {
    let mut builder = ExtensionRegistryBuilder::new();

    let error = match builder.install(UndeclaredServiceExtension) {
        Ok(()) => panic!("undeclared service should fail install"),
        Err(error) => error,
    };

    assert!(
        error
            .to_string()
            .contains("installed undeclared service VersionControlProvider(git)"),
        "unexpected error: {error}"
    );
    assert!(builder.manifests.is_empty());
}

struct UndeclaredServiceExtension;

impl RoderExtension for UndeclaredServiceExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: "undeclared-service-extension".to_string(),
            name: "Undeclared Service".to_string(),
            version: Version::new(0, 1, 0),
            api_version: SUPPORTED_EXTENSION_API_VERSION.to_string(),
            description: None,
            provides: Vec::new(),
            required_capabilities: Vec::new(),
        }
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.version_control_provider(Arc::new(FakeVcsProvider::new("git")));
        Ok(())
    }
}

struct FakeVcsExtension {
    id: String,
}

impl FakeVcsExtension {
    fn new(id: impl Into<String>) -> Self {
        Self { id: id.into() }
    }
}

impl RoderExtension for FakeVcsExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: format!("{}-extension", self.id),
            name: "Fake VCS".to_string(),
            version: Version::new(0, 1, 0),
            api_version: SUPPORTED_EXTENSION_API_VERSION.to_string(),
            description: None,
            provides: vec![ProvidedService::VersionControlProvider(self.id.clone())],
            required_capabilities: Vec::new(),
        }
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.version_control_provider(Arc::new(FakeVcsProvider::new(self.id.clone())));
        Ok(())
    }
}

struct FakeVcsProvider {
    id: String,
}

impl FakeVcsProvider {
    fn new(id: impl Into<String>) -> Self {
        Self { id: id.into() }
    }
}

#[async_trait::async_trait]
impl VcsProvider for FakeVcsProvider {
    fn id(&self) -> crate::version_control::VcsProviderId {
        self.id.clone()
    }

    fn display_name(&self) -> String {
        self.id.clone()
    }

    async fn detect(&self, workspace_root: &Path) -> Result<Option<VcsDetectionClaim>, VcsError> {
        Ok(Some(VcsDetectionClaim {
            workspace: VcsWorkspace {
                root: workspace_root.to_path_buf(),
                id: None,
            },
            priority: 0,
            metadata: serde_json::Value::Null,
        }))
    }

    async fn status(&self, request: VcsStatusRequest) -> Result<VcsStatus, VcsError> {
        Ok(VcsStatus {
            provider: crate::version_control::VcsProviderIdentity {
                id: self.id.clone(),
                display_name: self.id.clone(),
            },
            workspace: VcsWorkspace {
                root: request.workspace_root,
                id: None,
            },
            active_line: None,
            base: None,
            capabilities: VcsCapabilities::default(),
            changed_file_count: 0,
        })
    }

    async fn list_changes(
        &self,
        _request: VcsListChangesRequest,
    ) -> Result<Vec<VcsChangedFile>, VcsError> {
        Ok(Vec::new())
    }

    async fn read_changed_content(
        &self,
        request: VcsReadChangedContentRequest,
    ) -> Result<VcsChangedContentPage, VcsError> {
        Ok(VcsChangedContentPage {
            path: request.path,
            content: Some(String::new()),
            offset: request.offset,
            total_lines: 0,
            next_offset: None,
            binary: false,
        })
    }
}
