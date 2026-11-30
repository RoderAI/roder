use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};
use roder_api::interactive::{
    HandlerOutcome, HoverCursor, InteractiveEvent, InteractiveRegion, InteractiveRegionHandler,
    RegionKind, RegionRect,
};
use roder_api::remote_runner::RunnerDestination;
use semver::Version;

use crate::{DefaultRegistryConfig, ExtraExtensions, build_default_registry};

struct FakeInteractiveExtension {
    calls: Arc<AtomicUsize>,
}

impl RoderExtension for FakeInteractiveExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: "roder-ext-test-interactive".to_string(),
            name: "Test Interactive Regions".to_string(),
            version: Version::new(0, 1, 0),
            api_version: "0.1.0".to_string(),
            description: None,
            provides: vec![ProvidedService::InteractiveRegionHandler(
                "test-composer-handler".to_string(),
            )],
            required_capabilities: vec![],
        }
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.interactive_region_handler(Arc::new(FakeInteractiveRegionHandler {
            calls: Arc::clone(&self.calls),
        }));
        Ok(())
    }
}

struct FakeInteractiveRegionHandler {
    calls: Arc<AtomicUsize>,
}

#[async_trait::async_trait]
impl InteractiveRegionHandler for FakeInteractiveRegionHandler {
    fn id(&self) -> String {
        "test-composer-handler".to_string()
    }

    fn kinds(&self) -> &[&'static str] {
        &["Composer"]
    }

    async fn handle(
        &self,
        _event: InteractiveEvent,
        _region: &InteractiveRegion,
    ) -> anyhow::Result<HandlerOutcome> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(HandlerOutcome::Consumed)
    }
}

struct FakeDistributionRunnerProvider;

#[async_trait::async_trait]
impl roder_api::remote_runner::RemoteRunnerProvider for FakeDistributionRunnerProvider {
    fn id(&self) -> roder_api::remote_runner::RemoteRunnerProviderId {
        "fake-distribution".to_string()
    }

    fn capabilities(&self) -> roder_api::remote_runner::RunnerCapabilities {
        roder_api::remote_runner::RunnerCapabilities {
            command_exec: true,
            file_read: true,
            file_write: true,
            port_preview: false,
            snapshots: false,
            cancellation: false,
            artifact_export: false,
            mounts: Default::default(),
            pausable: false,
            detachable: false,
        }
    }

    async fn create_session(
        &self,
        _destination: RunnerDestination,
    ) -> anyhow::Result<Arc<dyn roder_api::remote_runner::RemoteRunnerSession>> {
        anyhow::bail!("not used in this test")
    }

    async fn resume_session(
        &self,
        _state: roder_api::remote_runner::RunnerSessionState,
    ) -> anyhow::Result<Arc<dyn roder_api::remote_runner::RemoteRunnerSession>> {
        anyhow::bail!("not used in this test")
    }
}

struct FakeDistributionExtension;

impl RoderExtension for FakeDistributionExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: "roder-ext-test-distribution".to_string(),
            name: "Test Distribution Extension".to_string(),
            version: Version::new(0, 1, 0),
            api_version: "0.1.0".to_string(),
            description: None,
            provides: vec![ProvidedService::RemoteRunnerProvider(
                "fake-distribution".to_string(),
            )],
            required_capabilities: vec![],
        }
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.remote_runner_provider(Arc::new(FakeDistributionRunnerProvider));
        Ok(())
    }
}

#[test]
fn default_registry_installs_enabled_process_extensions() {
    let fixtures =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../roder-ext-process-host/tests/fixtures");
    let manifest = fixtures.join("fake-extension.toml");
    let entry = roder_api::process_extension::ProcessExtensionConfig {
        id: "fake-child".to_string(),
        enabled: true,
        manifest: manifest.display().to_string(),
        command: "python3".to_string(),
        args: vec![fixtures.join("fake_child.py").display().to_string()],
        cwd: None,
        env: std::collections::BTreeMap::from([(
            "FAKE_CHILD_MANIFEST".to_string(),
            manifest.display().to_string(),
        )]),
        startup_timeout_ms: 10_000,
        event_filter: roder_api::process_extension::ProcessEventFilter::default(),
    };

    let registry = build_default_registry(DefaultRegistryConfig {
        process_extensions: vec![entry.clone()],
        ..Default::default()
    })
    .unwrap();
    assert!(
        registry
            .manifests
            .iter()
            .any(|manifest| manifest.id == "roder-ext-fake-child")
    );
    assert!(registry.inference_engine("fake-process-engine").is_some());
    assert_eq!(registry.event_sinks.len(), 1);

    // Disabled entries are skipped entirely.
    let registry = build_default_registry(DefaultRegistryConfig {
        process_extensions: vec![roder_api::process_extension::ProcessExtensionConfig {
            enabled: false,
            ..entry.clone()
        }],
        ..Default::default()
    })
    .unwrap();
    assert!(registry.inference_engine("fake-process-engine").is_none());

    // Enabled entries with unreadable manifests fail loudly.
    let err = match build_default_registry(DefaultRegistryConfig {
        process_extensions: vec![roder_api::process_extension::ProcessExtensionConfig {
            manifest: "/definitely/missing.toml".to_string(),
            ..entry
        }],
        ..Default::default()
    }) {
        Ok(_) => panic!("expected unreadable manifest to fail registry construction"),
        Err(err) => err.to_string(),
    };
    assert!(err.contains("unreadable"), "{err}");
}

#[test]
fn default_registry_installs_extra_extensions() {
    let registry = build_default_registry(DefaultRegistryConfig {
        extra_extensions: ExtraExtensions(vec![Arc::new(FakeDistributionExtension)]),
        ..Default::default()
    })
    .unwrap();

    assert!(
        registry
            .manifests
            .iter()
            .any(|manifest| manifest.id == "roder-ext-test-distribution")
    );
    assert!(
        registry
            .remote_runner_providers
            .iter()
            .any(|provider| provider.id() == "fake-distribution")
    );
    assert!(
        registry
            .provided_services()
            .contains(&ProvidedService::RemoteRunnerProvider(
                "fake-distribution".to_string()
            ))
    );
}

#[test]
fn extra_extensions_with_duplicate_id_fail_to_install() {
    let err = match build_default_registry(DefaultRegistryConfig {
        extra_extensions: ExtraExtensions(vec![
            Arc::new(FakeDistributionExtension),
            Arc::new(FakeDistributionExtension),
        ]),
        ..Default::default()
    }) {
        Ok(_) => panic!("expected duplicate extra extension to fail"),
        Err(err) => err,
    };

    assert!(err.to_string().contains("already installed"));
}

#[tokio::test]
async fn mouse_integration_extension_installs_interactive_region_handler() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut builder = ExtensionRegistryBuilder::new();
    builder
        .install(FakeInteractiveExtension {
            calls: Arc::clone(&calls),
        })
        .unwrap();
    let registry = builder.build().unwrap();

    assert_eq!(registry.interactive_region_handlers.len(), 1);
    assert!(
        registry
            .provided_services()
            .contains(&ProvidedService::InteractiveRegionHandler(
                "test-composer-handler".to_string()
            ))
    );

    let region = InteractiveRegion {
        id: "composer".to_string(),
        rect: RegionRect {
            x: 0,
            y: 0,
            width: 10,
            height: 1,
        },
        z: 0,
        kind: RegionKind::Composer,
        hover_cursor: HoverCursor::Text,
        keyboard_binding: None,
    };

    let outcome = registry.interactive_region_handlers[0]
        .handle(
            InteractiveEvent::HoverEnter {
                region: "composer".to_string(),
            },
            &region,
        )
        .await
        .unwrap();

    assert_eq!(outcome, HandlerOutcome::Consumed);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
