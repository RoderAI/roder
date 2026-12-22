//! Automations that wake an existing thread. The agent registers them with
//! `automation_update`, and the daemon that owns the thread starts each run
//! there once the thread is idle, so runs keep their context.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use roder_api::automations::{
    AutomationClient, AutomationClientKind, AutomationConcurrencyPolicy, AutomationDefinition,
    AutomationProject, AutomationSchedule, CatchUpPolicy,
};
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};
use roder_api::tools::{
    ToolCall, ToolContributor, ToolExecutionContext, ToolExecutor, ToolRegistry, ToolResult,
    ToolSpec,
};
use serde::Deserialize;
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{AutomationStore, StoredAutomation, next_after};

pub const TOOL: &str = "automation_update";
const MIN_INTERVAL: u64 = 60;
const MAX_INTERVAL: u64 = 366 * 86_400;
const MAX_PER_THREAD: usize = 8;

/// The next run after the last one. Intervals count from creation, so a run
/// that waited for a busy thread does not shift the ones after it.
pub fn next_run(stored: &StoredAutomation) -> Result<Option<OffsetDateTime>> {
    let definition = &stored.definition;
    let last = stored.last_checked_at.unwrap_or(definition.created_at);
    if let AutomationSchedule::Interval { seconds } = definition.schedule {
        let step = i64::try_from(seconds)?;
        ensure!(step > 0, "interval must be greater than zero");
        let elapsed = (last - definition.created_at).whole_seconds().max(0);
        let runs = elapsed / step + 1;
        return Ok(Some(
            definition.created_at + Duration::seconds(runs.saturating_mul(step)),
        ));
    }
    next_after(&definition.schedule, last, false)
}

/// Enabled automations in `project` whose run time has passed. Runs missed
/// while the thread was busy or the daemon was stopped count as one.
pub fn due(
    store: &AutomationStore,
    project: &str,
    now: OffsetDateTime,
) -> Result<Vec<StoredAutomation>> {
    let mut due = store.list_automations()?;
    due.retain(|stored| {
        let definition = &stored.definition;
        definition.thread_id.is_some()
            && definition.enabled
            && definition.project.cwd == project
            && matches!(next_run(stored), Ok(Some(at)) if at <= now)
    });
    Ok(due)
}

/// Turn context for one run. The transcript shows only the name and instructions.
pub fn run_context(definition: &AutomationDefinition, now: OffsetDateTime) -> String {
    format!(
        "This turn was started by an automation, not by a new user message.\n\
         <automation_id>{}</automation_id>\n<name>{}</name>\n<schedule>{}</schedule>\n\
         <current_time>{}</current_time>\n\
         Follow the saved instructions within the user's existing authorization. If nothing needs \
         attention, say so in one short sentence. If the work is finished for good, delete this \
         automation with {TOOL}.",
        definition.id,
        definition.name,
        definition.schedule.label(),
        now.format(&Rfc3339).unwrap_or_default(),
    )
}

/// Registers `automation_update` for the threads of one project.
#[derive(Clone)]
pub struct ThreadAutomations {
    pub store_path: PathBuf,
    pub project: PathBuf,
}

impl RoderExtension for ThreadAutomations {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: "roder-thread-automations".into(),
            name: "Thread automations".into(),
            version: semver::Version::new(0, 1, 0),
            api_version: "0.1.0".into(),
            description: Some("Run saved instructions in a thread on a schedule.".into()),
            provides: vec![ProvidedService::ToolProvider("automations".into())],
            required_capabilities: vec![],
        }
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> Result<()> {
        registry.tool_contributor(Arc::new(self.clone()));
        Ok(())
    }
}

impl ToolContributor for ThreadAutomations {
    fn id(&self) -> String {
        "automations".into()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> Result<()> {
        registry.register(Arc::new(self.clone()))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Create,
    Update,
    List,
    Delete,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Arguments {
    mode: Mode,
    id: Option<String>,
    name: Option<String>,
    prompt: Option<String>,
    interval_seconds: Option<u64>,
    cron: Option<String>,
    timezone: Option<String>,
    paused: Option<bool>,
}

impl Arguments {
    fn schedule(&self) -> Result<Option<AutomationSchedule>> {
        let schedule = match (self.interval_seconds, &self.cron) {
            (Some(_), Some(_)) => anyhow::bail!("set intervalSeconds or cron, not both"),
            (Some(seconds), None) => {
                ensure!(
                    (MIN_INTERVAL..=MAX_INTERVAL).contains(&seconds),
                    "intervalSeconds must be from {MIN_INTERVAL} to {MAX_INTERVAL}"
                );
                AutomationSchedule::Interval { seconds }
            }
            (None, Some(cron)) => {
                ensure!(
                    cron.split_whitespace().count() == 5,
                    "cron must have five fields: minute hour day month weekday"
                );
                AutomationSchedule::Cron {
                    expression: cron.trim().into(),
                    timezone: match &self.timezone {
                        Some(timezone) => timezone.clone(),
                        None => iana_time_zone::get_timezone()
                            .context("could not read the local timezone; set timezone")?,
                    },
                }
            }
            (None, None) => {
                ensure!(self.timezone.is_none(), "timezone requires cron");
                return Ok(None);
            }
        };
        next_after(&schedule, OffsetDateTime::now_utc(), false)?;
        Ok(Some(schedule))
    }
}

fn text(value: Option<String>, name: &str, max: usize) -> Result<Option<String>> {
    let Some(value) = value.map(|v| v.trim().to_owned()) else {
        return Ok(None);
    };
    ensure!(
        !value.is_empty() && value.len() <= max,
        "{name} must contain 1 to {max} bytes"
    );
    Ok(Some(value))
}

fn describe(stored: &StoredAutomation) -> Value {
    let definition = &stored.definition;
    let next = next_run(stored)
        .ok()
        .flatten()
        .filter(|_| definition.enabled)
        .and_then(|at| at.format(&Rfc3339).ok());
    json!({
        "id": definition.id,
        "name": definition.name,
        "prompt": definition.prompt,
        "schedule": definition.schedule,
        "cadence": definition.schedule.label(),
        "paused": !definition.enabled,
        "nextRunAt": next,
    })
}

impl ThreadAutomations {
    fn apply(&self, thread: &str, arguments: Value) -> Result<Value> {
        let args: Arguments = serde_json::from_value(arguments)?;
        let store = AutomationStore::open(&self.store_path)?;
        let schedule = args.schedule()?;
        // The store keeps whole seconds. A fractional start would leave a slot
        // looking due again right after its run.
        let now = OffsetDateTime::now_utc().replace_nanosecond(0)?;
        // A thread can only see and change its own automations.
        let existing = store.thread_automations(thread)?;
        let find = |id: &Option<String>| {
            let id = id.as_deref().context("id is required")?;
            existing
                .iter()
                .find(|stored| stored.definition.id == id)
                .cloned()
                .with_context(|| format!("this thread has no automation {id}"))
        };
        match args.mode {
            Mode::List => {
                let list: Vec<_> = existing.iter().map(describe).collect();
                Ok(json!({"automations": list}))
            }
            Mode::Delete => {
                let stored = find(&args.id)?;
                store.delete_automation(&stored.definition.id)?;
                Ok(json!({"deleted": stored.definition.id}))
            }
            Mode::Create => {
                ensure!(args.id.is_none(), "create does not take an id");
                ensure!(
                    existing.len() < MAX_PER_THREAD,
                    "this thread already has {MAX_PER_THREAD} automations; update or delete one"
                );
                let definition = AutomationDefinition {
                    id: uuid::Uuid::new_v4().to_string(),
                    name: text(args.name, "name", 120)?.context("name is required")?,
                    project: AutomationProject {
                        cwd: self.project.display().to_string(),
                        display_name: None,
                    },
                    thread_id: Some(thread.into()),
                    schedule: schedule.context("set intervalSeconds or cron")?,
                    prompt: text(args.prompt, "prompt", 8192)?.context("prompt is required")?,
                    enabled: !args.paused.unwrap_or(false),
                    model_provider: None,
                    model: None,
                    policy_mode: None,
                    catch_up: CatchUpPolicy::RunLatestOnly,
                    concurrency: AutomationConcurrencyPolicy::Forbid,
                    created_by: AutomationClient {
                        id: thread.into(),
                        kind: AutomationClientKind::AppServer,
                    },
                    created_at: now,
                    updated_at: now,
                };
                self.save(&store, definition, now)
            }
            Mode::Update => {
                let mut stored = find(&args.id)?;
                let definition = &mut stored.definition;
                let resumed = args.paused == Some(false) && !definition.enabled;
                let rescheduled = schedule.is_some();
                if let Some(name) = text(args.name, "name", 120)? {
                    definition.name = name;
                }
                if let Some(prompt) = text(args.prompt, "prompt", 8192)? {
                    definition.prompt = prompt;
                }
                if let Some(schedule) = schedule {
                    definition.schedule = schedule;
                }
                if let Some(paused) = args.paused {
                    definition.enabled = !paused;
                }
                definition.updated_at = now;
                // Wait for the next slot instead of running immediately.
                let last = if resumed || rescheduled {
                    now
                } else {
                    stored.last_checked_at.unwrap_or(now)
                };
                self.save(&store, stored.definition, last)
            }
        }
    }

    fn save(
        &self,
        store: &AutomationStore,
        definition: AutomationDefinition,
        last: OffsetDateTime,
    ) -> Result<Value> {
        store.upsert_automation(&definition, Some(last))?;
        Ok(json!({"automation": describe(&StoredAutomation {
            definition,
            last_checked_at: Some(last),
        })}))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for ThreadAutomations {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: TOOL.into(),
            description: "Create, update, list or delete this thread's recurring automations. Use it when the user asks for something on a schedule, such as \"do this every 2 hours\" or \"check every weekday at 9\". Each run starts a turn in this thread with its full context, waits until the thread is idle, and survives closing or restarting Roder Flash. The first run is at the next scheduled time, so do the work now as well if the user wants it now. Create automations only when the user asks. Delete one when its work is finished for good.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "mode": {"type": "string", "enum": ["create", "update", "list", "delete"]},
                    "id": {"type": ["string", "null"], "description": "Required for update and delete."},
                    "name": {"type": ["string", "null"], "description": "Short label. Required for create."},
                    "prompt": {"type": ["string", "null"], "description": "Self-contained instructions for every run, including when to stay quiet and when to stop. Leave out the schedule. Required for create."},
                    "intervalSeconds": {"type": ["integer", "null"], "minimum": MIN_INTERVAL, "maximum": MAX_INTERVAL, "description": "For \"every N minutes, hours or days\"."},
                    "cron": {"type": ["string", "null"], "description": "Five-field cron for clock times, such as \"0 9 * * 1-5\"."},
                    "timezone": {"type": ["string", "null"], "description": "IANA timezone for cron. Defaults to this machine's."},
                    "paused": {"type": ["boolean", "null"], "description": "Pause or resume without deleting."}
                },
                "required": ["mode"],
                "additionalProperties": false
            }),
        }
    }

    async fn execute(&self, ctx: ToolExecutionContext, call: ToolCall) -> Result<ToolResult> {
        let (data, is_error) = match self.apply(&ctx.thread_id, call.arguments) {
            Ok(data) => (data, false),
            Err(error) => (json!({"error": format!("{error:#}")}), true),
        };
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            text: data.to_string(),
            data,
            is_error,
        })
    }
}

/// Record a run before starting it, so a crash skips one run instead of
/// repeating it. Returns false if the automation changed since it was read.
pub fn claim(path: &Path, stored: &StoredAutomation, now: OffsetDateTime) -> Result<bool> {
    let store = AutomationStore::open(path)?;
    if store.get_automation(&stored.definition.id)?.as_ref() != Some(stored) {
        return Ok(false);
    }
    store.update_last_checked(&stored.definition.id, now)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, ThreadAutomations) {
        let dir = tempfile::tempdir().unwrap();
        let tool = ThreadAutomations {
            store_path: dir.path().join("automations.sqlite3"),
            project: "/project".into(),
        };
        (dir, tool)
    }

    fn create(tool: &ThreadAutomations, thread: &str) -> String {
        let args = json!({"mode":"create","name":"CI","prompt":"Check CI","intervalSeconds":3600});
        let created = tool.apply(thread, args).unwrap();
        assert_eq!(created["automation"]["cadence"], "Every hour");
        created["automation"]["id"].as_str().unwrap().into()
    }

    #[test]
    fn missed_runs_coalesce_and_keep_their_original_slots() {
        let (_dir, tool) = fixture();
        let id = create(&tool, "a");
        let store = AutomationStore::open(&tool.store_path).unwrap();
        let created = store.get_automation(&id).unwrap().unwrap();
        let start = created.definition.created_at;
        let at = |minutes| start + Duration::minutes(minutes);
        assert!(due(&store, "/project", at(59)).unwrap().is_empty());
        assert!(due(&store, "/other", at(61)).unwrap().is_empty());
        let instant = at(60) + Duration::milliseconds(300);
        let first = due(&store, "/project", instant).unwrap();
        assert!(claim(&tool.store_path, &first[0], instant).unwrap());
        assert!(due(&store, "/project", at(119)).unwrap().is_empty());
        // Three slots pass while the thread is busy. Only one run follows.
        let waiting = due(&store, "/project", at(250)).unwrap();
        assert_eq!(waiting.len(), 1);
        assert!(claim(&tool.store_path, &waiting[0], at(250)).unwrap());
        assert!(!claim(&tool.store_path, &waiting[0], at(250)).unwrap());
        assert!(due(&store, "/project", at(299)).unwrap().is_empty());
        assert_eq!(due(&store, "/project", at(301)).unwrap().len(), 1);
    }

    #[test]
    fn threads_only_change_their_own_automations() {
        let (_dir, tool) = fixture();
        let id = create(&tool, "a");
        for mode in ["update", "delete"] {
            assert!(tool.apply("b", json!({"mode":mode,"id":id})).is_err());
        }
        let list = tool.apply("b", json!({"mode":"list"})).unwrap();
        assert_eq!(list, json!({"automations":[]}));
        let paused = json!({"mode":"update","id":id,"paused":true});
        let paused = tool.apply("a", paused).unwrap();
        assert_eq!(paused["automation"]["nextRunAt"], Value::Null);
        assert_eq!(paused["automation"]["prompt"], "Check CI");
        let later = OffsetDateTime::now_utc() + Duration::days(2);
        let store = AutomationStore::open(&tool.store_path).unwrap();
        assert!(due(&store, "/project", later).unwrap().is_empty());
        tool.apply("a", json!({"mode":"delete","id":id})).unwrap();
        assert!(store.thread_automations("a").unwrap().is_empty());
    }

    #[test]
    fn invalid_schedules_are_rejected_before_saving() {
        let (_dir, tool) = fixture();
        for schedule in [
            json!({}),
            json!({"intervalSeconds":59}),
            json!({"intervalSeconds":60,"cron":"0 9 * * *"}),
            json!({"cron":"nonsense"}),
            json!({"cron":"0 9 * * *","timezone":"Mars/Base"}),
        ] {
            let mut args = json!({"mode":"create","name":"x","prompt":"y"});
            args.as_object_mut()
                .unwrap()
                .extend(schedule.as_object().unwrap().clone());
            assert!(tool.apply("a", args.clone()).is_err(), "{args}");
        }
        let store = AutomationStore::open(&tool.store_path).unwrap();
        assert!(store.list_automations().unwrap().is_empty());
    }

    #[test]
    fn standalone_scheduler_leaves_thread_automations_alone() {
        let (_dir, tool) = fixture();
        let id = create(&tool, "a");
        let store = AutomationStore::open(&tool.store_path).unwrap();
        let before = store.get_automation(&id).unwrap();
        let clock = crate::FakeClock::new(OffsetDateTime::now_utc() + Duration::days(1));
        let tick = crate::run_due_tick(&store, &Default::default(), &clock).unwrap();
        assert_eq!(tick.runs_due, 0);
        assert_eq!(store.get_automation(&id).unwrap(), before);
    }

    #[test]
    fn automations_follow_a_moved_thread_and_leave_with_a_deleted_one() {
        let (_dir, tool) = fixture();
        create(&tool, "a");
        create(&tool, "b");
        let store = AutomationStore::open(&tool.store_path).unwrap();
        store.move_thread_automations("a", "/new").unwrap();
        let later = OffsetDateTime::now_utc() + Duration::hours(2);
        assert_eq!(due(&store, "/new", later).unwrap().len(), 1);
        store.delete_thread_automations("a").unwrap();
        assert!(due(&store, "/new", later).unwrap().is_empty());
        assert_eq!(due(&store, "/project", later).unwrap().len(), 1);
    }
}
