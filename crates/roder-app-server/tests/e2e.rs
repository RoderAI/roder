use base64::Engine;
use futures::{SinkExt, StreamExt, stream};
use roder_api::artifacts::ContextArtifactKind;
use roder_api::automations::{
    AutomationConcurrencyPolicy, AutomationProject, AutomationRunState, AutomationSchedule,
    CatchUpPolicy,
};
use roder_api::capabilities::CapabilityDecision;
use roder_api::catalog::{
    PROVIDER_CLAUDE_CODE, PROVIDER_CODEX, PROVIDER_CURSOR, PROVIDER_FIREWORKS, PROVIDER_MOCK,
    PROVIDER_OPENCODE, PROVIDER_OPENCODE_GO, PROVIDER_OPENROUTER, PROVIDER_SUPERGROK,
    PROVIDER_SYNTHETIC, PROVIDER_XAI, REASONING_HIGH, REASONING_LOW, REASONING_MAX,
    REASONING_MEDIUM, REASONING_NONE, REASONING_ULTRA, REASONING_XHIGH,
};
use roder_api::code_index::CodeIndexStatus;
use roder_api::discovery::DiscoverySourceKind;
use roder_api::dynamic_workflows::WorkflowApprovalDecision;
use roder_api::extension::{ExtensionRegistryBuilder, InferenceEngineId};
use roder_api::inference::*;
use roder_api::inference_routing::{
    InferenceRouter, InferenceRoutingContext, InferenceRoutingDecision,
    InferenceRoutingOptionDescriptor, ModelSelectionMode,
};
use roder_api::marketplace::MarketplaceInstallState;
use roder_api::media::{MediaDimensions, MediaKind};
use roder_api::memory::MemoryScope;
use roder_api::plan_review::{
    HunkDiffLine, HunkDiffLineKind, HunkRecord, HunkRollbackState, PlanCommentAnchor, PlanReview,
    PlanReviewStatus,
};
use roder_api::policy_mode::PolicyMode;
use roder_api::retrieval::{
    RetrievalConfidence, RetrievalIntent, RetrievalMeasuredOutcome, RetrievalMode,
    RetrievalOutcomeKind, RetrievalPromotionSkipped, RetrievalRecommendation, RetrievalResultUsed,
    RetrievalRouteAccepted, RetrievalRouteIgnored, RetrievalRoutePlan, RetrievalRoutePlanned,
};
use roder_api::skills::{SkillActivationState, SkillExposure, SkillSelector};
use roder_api::subagents::{SubagentDefinition, SubagentPermissionMode};
use roder_api::tasks::TaskState;
use roder_api::thread::{ThreadMetadata, ThreadSnapshot, ThreadStore, ThreadStoreFactory};
use roder_api::workspace_changes::{
    WorkspaceChangeConfidence, WorkspaceChangeObservation, WorkspaceChangeSource,
    WorkspaceChangeStatus, WorkspaceObservedFile,
};
use roder_app_server::remote::{
    RemoteServerOptions, RemoteToken, listen_remote_websocket, listen_remote_websocket_controller,
};
use roder_app_server::{AppServer, AppServerFeatureConfig, LocalAppClient};
use roder_core::inference_routing::RuntimeInferenceRouterConfig;
use roder_core::{
    CreateThreadRequest, PendingPlanExit, Runtime, RuntimeConfig, StartTurnRequest,
    default_instructions,
    fake_provider::FakeInferenceEngine,
    media_artifacts::{GeneratedMediaSpec, MediaArtifactStore},
};
use roder_ext_google_embeddings::GoogleEmbeddingsExtension;
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;
use roder_ext_knowledge_md::KnowledgeMdExtension;
use roder_ext_memory::MemoryExtension;
use roder_ext_openai_embeddings::OpenAiEmbeddingsExtension;
use roder_ext_subagents::{
    InProcessDispatcher, InProcessDispatcherConfig, InferenceEngineRegistry, SubagentsExtension,
};
use roder_ext_zeroentropy_embeddings::ZeroEntropyEmbeddingsExtension;
use roder_extension_host::{
    DefaultRegistryConfig, DefaultWebSearchConfig, DefaultWebSearchProviderConfig,
    InferenceProviderSelection, build_default_registry,
};
use roder_protocol::{
    AgentsListResult, ArtifactDeleteParams, ArtifactDeleteResult, ArtifactGrepParams,
    ArtifactGrepResult, ArtifactListParams, ArtifactListResult, ArtifactReadParams,
    ArtifactReadResult, ArtifactTailParams, ArtifactTailResult, AutomationsCreateParams,
    AutomationsCreateResult, AutomationsListResult, AutomationsRunNowParams,
    AutomationsRunNowResult, AutomationsRunsParams, AutomationsRunsResult, AutomationsStatusResult,
    CodeIndexProofsListParams, CodeIndexProofsListResult, CodeIndexReadChunkParams,
    CodeIndexReadChunkResult, CodeIndexRebuildParams, CodeIndexRebuildResult,
    CodeIndexSearchParams, CodeIndexSearchResultEnvelope, CodeIndexStatusParams,
    CodeIndexStatusResult, CommandsExpandParams, CommandsExpandResult, CommandsListResult,
    CommandsRunParams, CommandsRunResult, DiscoveryGroupsParams, DiscoveryGroupsResult,
    DiscoveryPromoteParams, DiscoveryPromoteResult, DiscoveryPromotedClearParams,
    DiscoveryPromotedClearResult, DiscoveryPromotedListParams, DiscoveryPromotedListResult,
    DiscoveryReadParams, DiscoveryReadResult, DiscoveryRefreshResult, DiscoverySearchParams,
    DiscoverySearchResult, ExtensionsListResult, HunkListParams, HunkListResult, HunkReadParams,
    HunkReadResult, HunkRollbackParams, HunkRollbackResult, InitializeResult, Item, JsonRpcError,
    JsonRpcRequest, KnowledgeDeleteParams, KnowledgeDeleteResult, KnowledgeLinkSetParams,
    KnowledgeListParams, KnowledgeListResult, KnowledgeReadParams, KnowledgeReadResult,
    KnowledgeRevisionsParams, KnowledgeRevisionsResult, KnowledgeSaveParams, KnowledgeSaveResult,
    KnowledgeSearchParams, KnowledgeSearchResults, KnowledgeUpdateParams, LifecycleMetricsParams,
    LifecycleMetricsResult, MarketplacesAddParams, MarketplacesAddResult, MarketplacesListResult,
    MarketplacesRefreshParams, MarketplacesRefreshResult, MarketplacesRemoveParams,
    MarketplacesRemoveResult, MarketplacesSearchParams, MarketplacesSearchResult,
    MediaAttachToTurnParams, MediaAttachToTurnResult, MediaDeleteParams, MediaDeleteResult,
    MediaImageGenerateResult, MediaImageProvidersListResult, MediaListParams, MediaListResult,
    MediaReadParams, MediaReadResult, MediaThumbnailParams, MediaThumbnailResult,
    MemoryDeleteParams, MemoryDeleteResult, MemoryListParams, MemoryListResult,
    MemoryProviderListResult, MemoryQueryParams, MemoryQueryResult, MemoryReadParams,
    MemoryReadResult, MemoryRecallPreviewParams, MemoryRecallPreviewResult, MemorySaveParams,
    MemorySaveResult, MemoryUpdateParams, ModelSelectChoice, ModelSelectParams, ModelSelectResult,
    PlanReviewApproveParams, PlanReviewCommentParams, PlanReviewCommentResult,
    PlanReviewReadParams, PlanReviewReadResult, PluginDisableParams, PluginDisableResult,
    PluginInstallAllVariantsParams, PluginInstallAllVariantsResult, PluginInstallParams,
    PluginInstallResult, PluginListInstalledResult, PluginPreviewInstallParams,
    PluginPreviewInstallResult, PluginUninstallParams, PluginUninstallResult, ProcessesGetParams,
    ProcessesGetResult, ProcessesListParams, ProcessesListResult, ProcessesStopAllParams,
    ProcessesStopAllResult, ProcessesStopParams, ProcessesStopResult, ProviderAuthResult,
    ProviderClearParams, ProviderClearResult, ProviderConfigureParams, ProviderConfigureResult,
    ProviderSelectParams, ProviderSelectResult, ProvidersListResult, RetrievalMetricsResult,
    RetrievalPromotedResult, RetrievalRecommendationsResult, RetrievalTurnParams, ReviewDelivery,
    ReviewOutput, ReviewPriority, ReviewPublishParams, ReviewPublishersListResult,
    ReviewStartParams, ReviewStartResult, ReviewTarget, RunnersDeleteResult, RunnersListResult,
    RunnersSelectParams, RunnersSelectResult, RunnersSessionResult, RuntimeDrainParams,
    RuntimeDrainResult, RuntimeDrainStatus, SearchIndexClearParams, SearchIndexClearResult,
    SearchIndexRebuildParams, SearchIndexRebuildResult, SearchIndexStatusParams,
    SearchIndexStatusResult, SearchIndexStatusState, SearchIndexWarmupParams,
    SearchIndexWarmupResult, SettingsGetResult, SettingsSetDefaultModeParams,
    SettingsSetDefaultModeResult, SettingsSetFileBackedDynamicContextParams,
    SettingsSetFileBackedDynamicContextResult, SettingsSetSearchIndexParams,
    SettingsSetSearchIndexResult, SettingsSetShellParams, SettingsSetShellResult,
    SettingsSetWebSearchParams, SettingsSetWebSearchResult, SkillsListResult,
    SkillsSetEnabledParams, SkillsSetExposureParams, SkillsUpdateResult, SubagentTraceReadParams,
    SubagentTraceReadResult, SubagentTracesListParams, SubagentTracesListResult, TasksGetParams,
    TasksGetResult, TasksListResult, TasksSubmitParams, TasksSubmitResult, TeamCleanupParams,
    TeamCleanupResult, TeamListParams, TeamListResult, TeamMemberInterruptParams,
    TeamMemberInterruptResult, TeamMemberMessageParams, TeamMemberMessageResult,
    TeamMemberStartParams, TeamMemberStartResult, TeamReadParams, TeamReadResult,
    TeamStartMemberParams, TeamStartParams, TeamStartResult, ThreadArchiveParams,
    ThreadArchiveResult, ThreadExitPlanParams, ThreadExitPlanResult, ThreadGoalClearParams,
    ThreadGoalClearResult, ThreadGoalGetParams, ThreadGoalGetResult, ThreadGoalSetParams,
    ThreadGoalSetResult, ThreadGoalStatus, ThreadItemStatus, ThreadListParams, ThreadListResult,
    ThreadReadParams, ThreadReadResult, ThreadResolveApprovalParams, ThreadResolveApprovalResult,
    ThreadResolveUserInputParams, ThreadResolveUserInputResult, ThreadSetAgentSwarmModeParams,
    ThreadSetAgentSwarmModeResult, ThreadSetModeParams, ThreadSetModeResult,
    ThreadSetUltraModeParams, ThreadSetUltraModeResult, ThreadStartParams, ThreadStartResult,
    ThreadStateResult, ToolCallParams, ToolCallResult, ToolsListResult, ToolsResolveParams,
    ToolsResolveResult, TurnInputItem, TurnInterruptParams, TurnInterruptResult, TurnStartParams,
    TurnStartResult, TurnSteerParams, TurnSteerResult, WebwrightArtifactsResult,
    WebwrightExportParams, WebwrightExportResult, WebwrightLatestRunResult, WebwrightPrepareParams,
    WebwrightPrepareResult, WebwrightReportResult, WebwrightRerunParams, WebwrightRerunResult,
    WebwrightSetupParams, WebwrightSetupResult, WebwrightVerifyResult, WebwrightVisualJudgeParams,
    WebwrightVisualJudgeResult, WebwrightWorkspaceParams, WorkflowEnableParams,
    WorkflowEnableResult, WorkflowPreviewParams, WorkflowPreviewResult, WorkflowScanParams,
    WorkflowScanResult, WorkspaceChangesListParams, WorkspaceChangesListResult,
};
use roder_protocol::{
    WorkflowsApproveParams, WorkflowsApproveResult, WorkflowsGetParams, WorkflowsGetResult,
    WorkflowsListParams, WorkflowsListResult, WorkflowsPauseParams, WorkflowsPauseResult,
    WorkflowsPlanParams, WorkflowsPlanResult, WorkflowsResumeParams, WorkflowsResumeResult,
    WorkflowsSaveParams, WorkflowsSaveResult, WorkflowsSaveScope, WorkflowsScriptsListParams,
    WorkflowsScriptsListResult, WorkflowsStopParams, WorkflowsStopResult,
};
use std::collections::HashMap;
use std::process::Command;
use std::sync::{Arc, LazyLock, Mutex as StdMutex};
use std::time::Duration;
use time::OffsetDateTime;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

static SEARCH_INDEX_TEST_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
static DISCOVERY_TEST_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
static MARKETPLACE_TEST_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
static PROVIDER_TEST_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
static SKILLS_TEST_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
static RODER_CONFIG_DIR_TEST_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

#[path = "e2e/fakes_engines.rs"]
mod fakes_engines;
#[path = "e2e/fakes_stores.rs"]
mod fakes_stores;
#[path = "e2e/helpers.rs"]
mod helpers;

use fakes_engines::*;
use fakes_stores::*;
use helpers::*;

#[path = "e2e/approvals_and_user_input.rs"]
mod approvals_and_user_input;
#[path = "e2e/automations.rs"]
mod automations;
#[path = "e2e/commands_and_skills.rs"]
mod commands_and_skills;
#[path = "e2e/core_and_review.rs"]
mod core_and_review;
#[path = "e2e/discovery_and_retrieval.rs"]
mod discovery_and_retrieval;
#[path = "e2e/external_tools.rs"]
mod external_tools;
#[path = "e2e/fs_and_artifacts.rs"]
mod fs_and_artifacts;
#[path = "e2e/marketplace.rs"]
mod marketplace;
#[path = "e2e/media.rs"]
mod media;
#[path = "e2e/memory_and_knowledge.rs"]
mod memory_and_knowledge;
#[path = "e2e/model_selection.rs"]
mod model_selection;
#[path = "e2e/plan_review.rs"]
mod plan_review;
#[path = "e2e/providers_auth.rs"]
mod providers_auth;
#[path = "e2e/providers_catalog.rs"]
mod providers_catalog;
#[path = "e2e/remote_websocket.rs"]
mod remote_websocket;
#[path = "e2e/roadmap.rs"]
mod roadmap;
#[path = "e2e/runners.rs"]
mod runners;
#[path = "e2e/search_and_code_index.rs"]
mod search_and_code_index;
#[path = "e2e/settings_and_modes.rs"]
mod settings_and_modes;
#[path = "e2e/subagents.rs"]
mod subagents;
#[path = "e2e/tasks_and_processes.rs"]
mod tasks_and_processes;
#[path = "e2e/teams.rs"]
mod teams;
#[path = "e2e/threads_contract.rs"]
mod threads_contract;
#[path = "e2e/threads_snapshots.rs"]
mod threads_snapshots;
#[path = "e2e/turns_lifecycle.rs"]
mod turns_lifecycle;
#[path = "e2e/turns_protocol.rs"]
mod turns_protocol;
#[path = "e2e/turns_steering_and_controls.rs"]
mod turns_steering_and_controls;
#[path = "e2e/vcs_changes.rs"]
mod vcs_changes;
#[path = "e2e/webwright.rs"]
mod webwright;
#[path = "e2e/workflows.rs"]
mod workflows;
#[path = "e2e/workspaces.rs"]
mod workspaces;

#[path = "computer_external_tools.rs"]
mod computer_external_tools;

#[path = "e2e/host_system_instructions.rs"]
mod host_system_instructions;

#[path = "e2e/context_window_settings.rs"]
mod context_window_settings;

#[path = "e2e/goals.rs"]
mod goal_tests;

#[path = "e2e/native_compaction.rs"]
mod native_compaction;

#[path = "service_tiers.rs"]
mod service_tiers;

#[path = "thread_events.rs"]
mod thread_events;

#[path = "thread_history.rs"]
mod thread_history;

#[path = "e2e/agent_message_board.rs"]
mod agent_message_board;
