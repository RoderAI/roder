use roder_api::media::MEDIA_GENERATE_IMAGE_TOOL_NAME;
use roder_api::policy_mode::EXIT_PLAN_MODE_TOOL_NAME;

use super::*;

impl Runtime {
    /**
     * Allowlists apply to built-in tools only; external tools are advertised with their
     * host-supplied schemas as given. An external tool shadows a built-in with the same name in
     * both advertisement and dispatch (see `route_tool_call`).
     */
    pub(super) fn filtered_tool_specs(
        &self,
        cfg: &RuntimeConfig,
        model: &str,
        provider: &str,
        profile: Option<&ModelHarnessProfile>,
        policy_mode: PolicyMode,
        overrides: &ThreadTurnOverrides,
    ) -> Vec<roder_api::tools::ToolSpec> {
        let thread_allowlist = &overrides.tool_allowlist;
        let external_tools = &overrides.external_tools;
        let images = self.tool_images(provider, model);
        let mut specs = self
            .tool_registry
            .specs_for_edit_tool_with_schema_policy(
                edit_tool_for_model(cfg, provider, model),
                schema_policy_for_model(profile),
            )
            .into_iter()
            .filter(|spec| {
                profile_advertises(cfg.runtime_profile, &spec.name)
                    && mode_advertises(policy_mode, &spec.name)
                    && (spec.name != MEDIA_GENERATE_IMAGE_TOOL_NAME
                        || self.media_generation.advertises_image_tool())
                    && native_tool_supported(&spec.name, provider, images)
                    && allowlist_permits(&cfg.tool_allowlist, &spec.name)
                    && allowlist_permits(thread_allowlist, &spec.name)
                    && !external_tools.iter().any(|tool| tool.name == spec.name)
            })
            .collect::<Vec<_>>();
        specs.extend(
            external_tools
                .iter()
                .filter(|tool| tool.name != roder_api::computer::COMPUTER_TOOL_NAME)
                .cloned(),
        );
        if let Some(custom_chat) = cfg.custom_chat_providers.get(provider)
            && !custom_chat.tool_allowlist.is_empty()
        {
            specs.retain(|spec| {
                custom_chat
                    .tool_allowlist
                    .iter()
                    .any(|name| name == &spec.name)
            });
        }
        specs
    }
}

/**
 * The task ledger and verification review only matter to the Eval profile: the verification gate
 * and ledger enforcement are Eval-only, and the forced ledger round gets its spec through
 * `task_ledger_tool_specs`. Other profiles leave them registered for dispatch but unadvertised.
 */
fn profile_advertises(runtime_profile: RuntimeProfile, name: &str) -> bool {
    runtime_profile == RuntimeProfile::Eval
        || (name != TASK_LEDGER_TOOL_NAME
            && name != crate::verification_gate::VERIFICATION_TOOL_NAME)
}

/** `exit_plan_mode` fails outside plan mode, so only plan-mode threads see it. */
fn mode_advertises(policy_mode: PolicyMode, name: &str) -> bool {
    policy_mode == PolicyMode::Plan || name != EXIT_PLAN_MODE_TOOL_NAME
}

fn native_tool_supported(name: &str, provider: &str, images: ToolImages) -> bool {
    (name != roder_api::computer::COMPUTER_TOOL_NAME || provider == "openai") && images.offers(name)
}

pub(super) fn validate_external_tool_names(
    tools: &[roder_api::tools::ToolSpec],
) -> anyhow::Result<()> {
    anyhow::ensure!(
        !tools
            .iter()
            .any(|tool| tool.name == roder_api::computer::COMPUTER_TOOL_NAME),
        "computer is reserved for the native browser binding; rename the external function tool"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_api::extension::{ExtensionRegistryBuilder, ToolProviderId};
    use roder_api::tools::{
        ToolCall, ToolContributor, ToolExecutionContext, ToolExecutor, ToolRegistry, ToolResult,
        ToolSpec,
    };

    struct NamedTool(&'static str);

    #[async_trait::async_trait]
    impl ToolExecutor for NamedTool {
        fn spec(&self) -> ToolSpec {
            ToolSpec {
                name: self.0.to_string(),
                description: format!("{} test tool", self.0),
                parameters: serde_json::json!({"type": "object", "properties": {}}),
            }
        }

        async fn execute(
            &self,
            _ctx: ToolExecutionContext,
            _call: ToolCall,
        ) -> anyhow::Result<ToolResult> {
            unreachable!("advertisement tests never execute tools")
        }
    }

    struct EvalOnlyToolsContributor;

    impl ToolContributor for EvalOnlyToolsContributor {
        fn id(&self) -> ToolProviderId {
            "eval-only-tools".to_string()
        }

        fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
            for name in [
                "shell",
                TASK_LEDGER_TOOL_NAME,
                crate::verification_gate::VERIFICATION_TOOL_NAME,
            ] {
                registry.register(Arc::new(NamedTool(name)))?;
            }
            Ok(())
        }
    }

    fn advertised_names(runtime_profile: RuntimeProfile) -> Vec<String> {
        let mut builder = ExtensionRegistryBuilder::new();
        builder.inference_engine(Arc::new(crate::fake_provider::FakeInferenceEngine));
        builder.tool_contributor(Arc::new(EvalOnlyToolsContributor));
        let cfg = RuntimeConfig {
            default_provider: roder_api::catalog::PROVIDER_MOCK.to_string(),
            default_model: "gpt-5.5".to_string(),
            runtime_profile,
            ..RuntimeConfig::default()
        };
        let runtime = Runtime::new(builder.build().unwrap(), cfg.clone()).unwrap();
        runtime
            .filtered_tool_specs(
                &cfg,
                &cfg.default_model,
                &cfg.default_provider,
                None,
                PolicyMode::Default,
                &ThreadTurnOverrides::default(),
            )
            .into_iter()
            .map(|spec| spec.name)
            .collect()
    }

    #[test]
    fn task_ledger_and_verification_review_are_advertised_only_in_eval() {
        let eval_only = [
            TASK_LEDGER_TOOL_NAME,
            crate::verification_gate::VERIFICATION_TOOL_NAME,
        ];
        for profile in [RuntimeProfile::Interactive, RuntimeProfile::NonInteractive] {
            let names = advertised_names(profile);
            assert!(names.iter().any(|name| name == "shell"), "{profile:?}");
            for tool in eval_only {
                assert!(!names.iter().any(|name| name == tool), "{profile:?} {tool}");
            }
        }
        let eval = advertised_names(RuntimeProfile::Eval);
        for tool in [
            "shell",
            TASK_LEDGER_TOOL_NAME,
            crate::verification_gate::VERIFICATION_TOOL_NAME,
        ] {
            assert!(eval.iter().any(|name| name == tool), "eval {tool}");
        }
    }

    struct PlanModeToolContributor;

    impl ToolContributor for PlanModeToolContributor {
        fn id(&self) -> ToolProviderId {
            "plan-mode-tools".to_string()
        }

        fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
            registry.register(Arc::new(NamedTool(EXIT_PLAN_MODE_TOOL_NAME)))
        }
    }

    struct StubImageProvider {
        configured: bool,
    }

    #[async_trait::async_trait]
    impl roder_api::media::MediaGeneratorProvider for StubImageProvider {
        fn provider_id(&self) -> &str {
            "stub"
        }

        fn descriptor(&self) -> roder_api::media::MediaProviderDescriptor {
            roder_api::media::MediaProviderDescriptor {
                id: "stub".to_string(),
                supports_images: true,
                configured: self.configured,
                ..Default::default()
            }
        }
    }

    fn runtime_with(
        media: crate::media_generation::RuntimeMediaGenerationConfig,
        image_provider: Option<StubImageProvider>,
    ) -> (Runtime, RuntimeConfig) {
        let mut builder = ExtensionRegistryBuilder::new();
        builder.inference_engine(Arc::new(crate::fake_provider::FakeInferenceEngine));
        builder.tool_contributor(Arc::new(PlanModeToolContributor));
        if let Some(provider) = image_provider {
            builder.media_generator_provider(Arc::new(provider));
        }
        let cfg = RuntimeConfig {
            default_provider: roder_api::catalog::PROVIDER_MOCK.to_string(),
            default_model: "gpt-5.5".to_string(),
            media_generation: media,
            ..RuntimeConfig::default()
        };
        (
            Runtime::new(builder.build().unwrap(), cfg.clone()).unwrap(),
            cfg,
        )
    }

    fn names_in_mode(runtime: &Runtime, cfg: &RuntimeConfig, mode: PolicyMode) -> Vec<String> {
        runtime
            .filtered_tool_specs(
                cfg,
                &cfg.default_model,
                &cfg.default_provider,
                None,
                mode,
                &ThreadTurnOverrides::default(),
            )
            .into_iter()
            .map(|spec| spec.name)
            .collect()
    }

    #[test]
    fn exit_plan_mode_is_advertised_only_to_plan_mode_threads() {
        let (runtime, cfg) = runtime_with(Default::default(), None);
        for mode in [
            PolicyMode::Default,
            PolicyMode::AcceptAll,
            PolicyMode::Bypass,
        ] {
            let names = names_in_mode(&runtime, &cfg, mode);
            assert!(names.iter().any(|name| name == "spawn_agent"), "{mode:?}");
            assert!(
                !names.iter().any(|name| name == EXIT_PLAN_MODE_TOOL_NAME),
                "{mode:?}"
            );
        }
        let plan = names_in_mode(&runtime, &cfg, PolicyMode::Plan);
        assert!(plan.iter().any(|name| name == EXIT_PLAN_MODE_TOOL_NAME));
        // Hidden is not unregistered: a stale call still reaches the tool's own mode check.
        assert!(
            runtime
                .tool_registry
                .get(EXIT_PLAN_MODE_TOOL_NAME)
                .is_some()
        );
    }

    #[test]
    fn image_generation_is_not_advertised_with_only_the_offline_fake() {
        let advertised = |media, provider| {
            let (runtime, cfg) = runtime_with(media, provider);
            assert!(
                runtime
                    .tool_registry
                    .get(MEDIA_GENERATE_IMAGE_TOOL_NAME)
                    .is_some()
            );
            names_in_mode(&runtime, &cfg, PolicyMode::Default)
                .iter()
                .any(|name| name == MEDIA_GENERATE_IMAGE_TOOL_NAME)
        };
        assert!(!advertised(Default::default(), None));
        assert!(!advertised(
            Default::default(),
            Some(StubImageProvider { configured: false })
        ));
        assert!(advertised(
            Default::default(),
            Some(StubImageProvider { configured: true })
        ));
        // Naming the fake provider opts in to the offline generator.
        let named_fake = crate::media_generation::RuntimeMediaGenerationConfig {
            default_provider: Some(roder_api::media::FAKE_MEDIA_PROVIDER_ID.to_string()),
            ..Default::default()
        };
        assert!(advertised(named_fake, None));
    }

    /**
     * Character budget for the runtime-owned agent-control and thread-event schemas (name,
     * description and compact parameter JSON: 7,449 characters before the schema diet, 5,576 after).
     */
    #[test]
    fn runtime_owned_tool_schemas_stay_within_budget() {
        let (runtime, cfg) = runtime_with(Default::default(), None);
        let specs = runtime.filtered_tool_specs(
            &cfg,
            &cfg.default_model,
            &cfg.default_provider,
            None,
            PolicyMode::Default,
            &ThreadTurnOverrides::default(),
        );
        let owned = specs
            .iter()
            .filter(|spec| {
                crate::agent_control_tools::is_agent_control_tool(&spec.name)
                    || crate::thread_events::is_event_tool(&spec.name)
            })
            .collect::<Vec<_>>();
        assert_eq!(owned.len(), 11);
        let chars: usize = owned
            .iter()
            .map(|spec| {
                spec.name.len()
                    + spec.description.len()
                    + serde_json::to_string(&spec.parameters).unwrap().len()
            })
            .sum();
        assert!(chars <= 6_000, "runtime-owned tool schemas: {chars} chars");
    }

    #[test]
    fn external_functions_cannot_shadow_the_native_computer_binding() {
        assert!(
            validate_external_tool_names(&[roder_api::computer::computer_tool_spec()]).is_err()
        );
        let mut external = roder_api::computer::computer_tool_spec();
        external.name = "host_computer".into();
        validate_external_tool_names(&[external]).unwrap();
    }
    #[test]
    fn computer_is_native_openai_only() {
        let images = ToolImages::Forwarded;
        assert!(native_tool_supported("computer", "openai", images));
        for provider in ["codex", "anthropic", "openrouter", "xai", "mock"] {
            assert!(!native_tool_supported("computer", provider, images));
            assert!(native_tool_supported("chrome_click", provider, images));
        }
    }
    #[test]
    fn screenshot_only_tools_are_offered_only_to_engines_that_receive_images() {
        assert!(native_tool_supported(
            "chrome_screenshot",
            "openai",
            ToolImages::Forwarded
        ));
        assert!(!native_tool_supported(
            "chrome_screenshot",
            "mock",
            ToolImages::Withheld
        ));
        assert!(native_tool_supported(
            "chrome_click",
            "mock",
            ToolImages::Withheld
        ));
    }
}
