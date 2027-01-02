//! One running workflow: the script, its agents, and the limits between them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use roder_api::dynamic_workflows::*;
use roder_api::events::RoderEvent;
use time::OffsetDateTime;
use tokio::sync::{Semaphore, mpsc, watch};
use tokio::task::JoinSet;

use crate::agent::{AgentOutcome, AgentOutcomeStatus, AgentRequest};
use crate::engine::{self, AgentCall, Script};
use crate::host::{AgentError, AgentReply, WorkflowHost};
use crate::journal::Journal;
use crate::store::Store;
use crate::{phases, schema};

const ANSWER_PREVIEW_CHARS: usize = 2_000;

macro_rules! event {
    ($run:expr, $name:ident { $($field:ident : $value:expr),* $(,)? }) => {
        RoderEvent::$name($name {
            run_id: $run.run_id.clone(),
            thread_id: $run.thread_id.clone(),
            turn_id: $run.turn_id.clone(),
            $($field: $value,)*
            timestamp: OffsetDateTime::now_utc(),
        })
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    Run,
    Pause,
    Stop,
}

pub(crate) struct ActiveRun {
    host: Arc<dyn WorkflowHost>,
    store: Store,
    run: Mutex<WorkflowRun>,
    control: watch::Sender<Control>,
    /// Updated once the events of a change are out.
    status: watch::Sender<WorkflowRunStatus>,
    /// Keeps events in the order their changes were made.
    publishing: tokio::sync::Mutex<()>,
    slots: Semaphore,
    /// The next call to let through. Agents start strictly in call order, so
    /// the budget is spent on the first calls.
    next_turn: watch::Sender<u64>,
    agents_started: AtomicU32,
    /// Set while an agent waits for a higher budget.
    needs_budget: AtomicBool,
    /// Whether the host hears about the end, rather than whoever waits for it.
    notify: AtomicBool,
}

impl ActiveRun {
    pub fn new(
        host: Arc<dyn WorkflowHost>,
        store: Store,
        run: WorkflowRun,
        answered: u32,
        notify: bool,
    ) -> Arc<Self> {
        Arc::new(Self {
            host,
            store,
            slots: Semaphore::new(run.limits.max_concurrent_agents.max(1) as usize),
            status: watch::Sender::new(run.status),
            run: Mutex::new(run),
            control: watch::Sender::new(Control::Run),
            publishing: tokio::sync::Mutex::new(()),
            next_turn: watch::Sender::new(0),
            agents_started: AtomicU32::new(answered),
            needs_budget: AtomicBool::new(false),
            notify: AtomicBool::new(notify),
        })
    }

    pub fn snapshot(&self) -> WorkflowRun {
        self.run
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub async fn wait(&self) -> WorkflowRun {
        let mut status = self.status.subscribe();
        let _ = status.wait_for(|status| status.is_final()).await;
        self.snapshot()
    }

    /// Waits until the run ends or needs someone to resume it. The caller stops
    /// waiting at a pause, so the host is told about the end after all.
    pub async fn wait_or_pause(&self) -> WorkflowRun {
        let mut status = self.status.subscribe();
        loop {
            let reached = status
                .wait_for(|status| status.is_final() || *status == WorkflowRunStatus::Paused)
                .await
                .map(|status| *status);
            if !matches!(reached, Ok(WorkflowRunStatus::Paused)) {
                return self.snapshot();
            }
            {
                // Under the lock, so the run cannot end before `notify` is set.
                let run = self.run.lock().unwrap_or_else(PoisonError::into_inner);
                if run.status == WorkflowRunStatus::Paused {
                    self.notify.store(true, Ordering::SeqCst);
                    return run.clone();
                }
            }
            // Someone resumed it first, so keep waiting.
            let _ = status.changed().await;
        }
    }

    pub async fn pause(&self, reason: String) -> anyhow::Result<()> {
        self.ensure_running()?;
        self.control.send_replace(Control::Pause);
        self.change(|run| {
            if run.status.is_final() {
                return Vec::new();
            }
            run.status = WorkflowRunStatus::Paused;
            run.pause_reason = Some(reason.clone());
            vec![event!(run, WorkflowRunPaused { reason: reason })]
        })
        .await;
        Ok(())
    }

    pub async fn resume(&self, agent_budget: Option<u32>) -> anyhow::Result<()> {
        self.ensure_running()?;
        let started = self.agents_started.load(Ordering::SeqCst);
        let budget = agent_budget.unwrap_or(self.snapshot().limits.max_agents_per_run);
        anyhow::ensure!(
            budget > started || agent_budget.is_none() && !self.needs_budget.load(Ordering::SeqCst),
            "the run has already started {started} agents; resume it with a higher agent budget"
        );
        self.needs_budget.store(false, Ordering::SeqCst);
        self.change(|run| {
            if run.status.is_final() {
                return Vec::new();
            }
            run.status = WorkflowRunStatus::Running;
            run.pause_reason = None;
            run.limits.max_agents_per_run = budget;
            vec![event!(run, WorkflowRunResumed { status: run.status })]
        })
        .await;
        self.control.send_replace(Control::Run);
        Ok(())
    }

    pub fn stop(&self) -> anyhow::Result<()> {
        self.ensure_running()?;
        self.control.send_replace(Control::Stop);
        Ok(())
    }

    fn ensure_running(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.status.borrow().is_final() && *self.control.borrow() != Control::Stop,
            "the workflow has ended"
        );
        Ok(())
    }

    fn is_out_of_budget(&self) -> bool {
        let budget = self.snapshot().limits.max_agents_per_run;
        self.agents_started.load(Ordering::SeqCst) >= budget
    }

    /// Applies a change, saves the run, and publishes what happened.
    async fn change(&self, edit: impl FnOnce(&mut WorkflowRun) -> Vec<RoderEvent>) {
        let _publishing = self.publishing.lock().await;
        let (events, run) = {
            let mut run = self.run.lock().unwrap_or_else(PoisonError::into_inner);
            let changes = edit(&mut run);
            let ended = run.status.is_final();
            // A phase is announced before its first agent and after its last.
            let mut events = Vec::new();
            for phase in phases::refresh(&mut run, ended) {
                match phase.status {
                    WorkflowPhaseStatus::Queued => {}
                    WorkflowPhaseStatus::Running => {
                        events.push(event!(run, WorkflowPhaseStarted { phase: phase }));
                    }
                    _ => events.push(event!(run, WorkflowPhaseCompleted { phase: phase })),
                }
            }
            events.extend(changes);
            (events, run.clone())
        };
        // The journal is what a resume depends on. Losing a progress update is
        // not worth failing the run over.
        let _ = self.store.save_run(&run);
        for event in events {
            self.host.emit(event).await;
        }
        self.status.send_replace(run.status);
    }

    async fn change_agent(&self, seq: u64, edit: impl FnOnce(&mut WorkflowAgentRun)) {
        self.change(|run| {
            let id = agent_id(seq);
            let Some(agent) = run.agents.iter_mut().find(|agent| agent.agent_id == id) else {
                return Vec::new();
            };
            edit(agent);
            let agent = agent.clone();
            vec![match agent.status {
                WorkflowAgentStatus::Queued => event!(run, WorkflowAgentQueued { agent: agent }),
                WorkflowAgentStatus::Running => event!(run, WorkflowAgentStarted { agent: agent }),
                WorkflowAgentStatus::Completed => {
                    event!(run, WorkflowAgentCompleted { agent: agent })
                }
                _ => {
                    let error = agent.error.clone().unwrap_or_default();
                    event!(
                        run,
                        WorkflowAgentFailed {
                            agent: agent,
                            error: error
                        }
                    )
                }
            }]
        })
        .await;
    }

    /// Runs the script to its end.
    pub async fn drive(self: Arc<Self>, journal: Journal) {
        self.change(|run| vec![event!(run, WorkflowRunStarted { run: run.clone() })])
            .await;
        let (status, outcome) = match self.run_script(journal).await {
            Ok(Some(report)) => (WorkflowRunStatus::Completed, report),
            Ok(None) => (WorkflowRunStatus::Stopped, String::new()),
            Err(error) => (WorkflowRunStatus::Failed, error),
        };
        self.change(|run| {
            let now = OffsetDateTime::now_utc();
            for agent in &mut run.agents {
                if !agent.status.is_final() {
                    agent.status = WorkflowAgentStatus::Cancelled;
                    agent.completed_at = Some(now);
                }
            }
            run.status = status;
            run.pause_reason = None;
            run.completed_at = Some(now);
            match status {
                WorkflowRunStatus::Completed => {
                    let report = truncate(outcome, run.limits.max_report_bytes as usize);
                    run.report = Some(report.clone());
                    let summary = run.summary();
                    vec![event!(
                        run,
                        WorkflowRunCompleted {
                            summary: summary,
                            report: report
                        }
                    )]
                }
                WorkflowRunStatus::Stopped => {
                    let summary = run.summary();
                    vec![event!(
                        run,
                        WorkflowRunStopped {
                            reason: None,
                            summary: summary
                        }
                    )]
                }
                _ => {
                    run.error = Some(outcome.clone());
                    let summary = run.summary();
                    vec![event!(
                        run,
                        WorkflowRunFailed {
                            error: outcome,
                            summary: summary
                        }
                    )]
                }
            }
        })
        .await;
        if self.notify.load(Ordering::SeqCst) {
            self.host.finished(&self.snapshot()).await;
        }
    }

    /// The script's report, `None` when the run was stopped, or what failed.
    async fn run_script(self: &Arc<Self>, journal: Journal) -> Result<Option<String>, String> {
        let run = self.snapshot();
        let (calls, mut asked) = mpsc::unbounded_channel();
        let (answer, answers) = std::sync::mpsc::channel();
        let mut script = engine::spawn(Script {
            source: run.script.body.clone().unwrap_or_default(),
            arguments: run.arguments.clone(),
            journal,
            calls,
            answers,
        })
        .map_err(|error| format!("could not start the script: {error}"))?;
        let limit = Duration::from_secs(run.limits.default_run_timeout_seconds);
        let deadline = tokio::time::sleep(limit);
        tokio::pin!(deadline);
        let mut control = self.control.subscribe();
        // Dropping the set stops every agent, however this function returns.
        let mut agents = JoinSet::new();
        let mut running = HashMap::new();
        let mut turn = 0;
        loop {
            tokio::select! {
                biased;
                () = stopped(&mut control) => return Ok(None),
                result = &mut script => {
                    return result
                        .unwrap_or_else(|_| Err("the script crashed".to_string()))
                        .map(Some);
                }
                Some(AgentCall { seq, request }) = asked.recv() => {
                    self.queue(seq, &request).await;
                    let task = agents.spawn(self.clone().run_agent(turn, seq, request));
                    turn += 1;
                    running.insert(task.id(), seq);
                }
                Some(ended) = agents.join_next_with_id() => {
                    let (task, outcome) = match ended {
                        Ok(ended) => ended,
                        Err(error) => (error.id(), AgentOutcome::failed("the agent crashed")),
                    };
                    if let Some(seq) = running.remove(&task) {
                        self.settle(seq, &outcome).await;
                        let _ = answer.send((seq, outcome));
                    }
                }
                () = &mut deadline => {
                    return Err(format!("it ran longer than {} minutes", limit.as_secs() / 60));
                }
            }
        }
    }

    async fn queue(&self, seq: u64, request: &AgentRequest) {
        self.change(|run| {
            let (phase_id, description) = phases::place(run, request.label.as_deref(), seq);
            let agent = WorkflowAgentRun {
                agent_id: agent_id(seq),
                phase_id,
                description,
                status: WorkflowAgentStatus::Queued,
                readonly: request.readonly,
                model: request.model.clone(),
                thread_id: None,
                usage: None,
                answer: None,
                error: None,
                started_at: None,
                completed_at: None,
            };
            run.agents.push(agent.clone());
            vec![event!(run, WorkflowAgentQueued { agent: agent })]
        })
        .await;
    }

    async fn settle(&self, seq: u64, outcome: &AgentOutcome) {
        self.change_agent(seq, |agent| {
            agent.completed_at = Some(OffsetDateTime::now_utc());
            let text = preview(&outcome.text);
            match outcome.status {
                AgentOutcomeStatus::Completed => {
                    agent.status = WorkflowAgentStatus::Completed;
                    agent.answer = Some(text);
                }
                AgentOutcomeStatus::Failed => {
                    // A timeout has already been marked as one.
                    if agent.status != WorkflowAgentStatus::Timeout {
                        agent.status = WorkflowAgentStatus::Failed;
                    }
                    agent.error = Some(text);
                }
                AgentOutcomeStatus::Cancelled => {
                    agent.status = WorkflowAgentStatus::Cancelled;
                    agent.error = Some(text);
                }
            }
        })
        .await;
    }

    async fn run_agent(
        self: Arc<Self>,
        turn: u64,
        seq: u64,
        request: AgentRequest,
    ) -> AgentOutcome {
        let _ = self
            .next_turn
            .subscribe()
            .wait_for(|next| *next == turn)
            .await;
        let Ok(_slot) = self.slots.acquire().await else {
            return AgentOutcome::cancelled("the run ended");
        };
        self.spend_budget().await;
        self.next_turn.send_replace(turn + 1);
        self.change_agent(seq, |agent| {
            agent.status = WorkflowAgentStatus::Running;
            agent.started_at = Some(OffsetDateTime::now_utc());
        })
        .await;
        let seconds = self.snapshot().limits.default_agent_timeout_seconds;
        let asked = self.ask(seq, &request);
        match tokio::time::timeout(Duration::from_secs(seconds), asked).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(AgentError::Cancelled)) => AgentOutcome::cancelled("the agent was interrupted"),
            Ok(Err(AgentError::Failed(error))) => AgentOutcome::failed(error),
            Err(_) => {
                let run_id = agent_id(seq);
                let mut run = self.run.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(agent) = run.agents.iter_mut().find(|agent| agent.agent_id == run_id) {
                    agent.status = WorkflowAgentStatus::Timeout;
                }
                AgentOutcome::failed(format!("the agent did not finish within {seconds} seconds"))
            }
        }
    }

    /// Waits until the run may start another agent, then counts it.
    async fn spend_budget(&self) {
        let mut control = self.control.subscribe();
        loop {
            if *control.borrow_and_update() == Control::Run {
                if !self.is_out_of_budget() {
                    self.agents_started.fetch_add(1, Ordering::SeqCst);
                    return;
                }
                let budget = self.snapshot().limits.max_agents_per_run;
                let reason = format!(
                    "It needs more than its budget of {budget} agents. Resume it with a higher \
                     budget, or stop it."
                );
                self.needs_budget.store(true, Ordering::SeqCst);
                let _ = self.pause(reason).await;
                continue;
            }
            if control.changed().await.is_err() {
                return;
            }
        }
    }

    async fn ask(&self, seq: u64, request: &AgentRequest) -> Result<AgentOutcome, AgentError> {
        let failed = |error: anyhow::Error| AgentError::Failed(format!("{error:#}"));
        let validator = request
            .schema
            .as_ref()
            .map(schema::compile)
            .transpose()
            .map_err(failed)?;
        let mut agent = self
            .host
            .start_agent(&self.snapshot(), request)
            .await
            .map_err(failed)?;
        let (thread_id, model) = (agent.thread_id(), agent.model());
        self.change_agent(seq, |agent| {
            agent.thread_id = thread_id;
            agent.model = model;
        })
        .await;

        let (Some(validator), Some(schema)) = (validator, &request.schema) else {
            let reply = agent.ask(&request.prompt).await?;
            self.count_usage(seq, &reply);
            return Ok(AgentOutcome::completed(reply.text));
        };
        let mut message = format!("{}\n\n{}", request.prompt, schema::instructions(schema));
        for last_try in [false, true] {
            let reply = agent.ask(&message).await?;
            self.count_usage(seq, &reply);
            match schema::parse(&validator, &reply.text) {
                Ok(value) => {
                    let mut outcome = AgentOutcome::completed(reply.text);
                    outcome.structured = Some(value);
                    return Ok(outcome);
                }
                Err(problem) if last_try => {
                    return Err(AgentError::Failed(format!(
                        "the agent's answer could not be used: {problem:#}"
                    )));
                }
                Err(problem) => message = schema::correction(&format!("{problem:#}")),
            }
        }
        unreachable!("the last try returns")
    }

    /// Saved and published with the agent's next change.
    fn count_usage(&self, seq: u64, reply: &AgentReply) {
        let Some(usage) = &reply.usage else { return };
        let id = agent_id(seq);
        let mut run = self.run.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(agent) = run.agents.iter_mut().find(|agent| agent.agent_id == id) {
            agent
                .usage
                .get_or_insert_with(Default::default)
                .add_assign(usage);
        }
    }
}

async fn stopped(control: &mut watch::Receiver<Control>) {
    let _ = control.wait_for(|control| *control == Control::Stop).await;
}

pub(crate) fn agent_id(seq: u64) -> String {
    format!("agent-{}", seq + 1)
}

fn preview(text: &str) -> String {
    match text.char_indices().nth(ANSWER_PREVIEW_CHARS) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.to_string(),
    }
}

fn truncate(mut text: String, max_bytes: usize) -> String {
    const CUT: &str = "\n\n[The rest of the report was cut off.]";
    if text.len() > max_bytes {
        let end = (0..=max_bytes.saturating_sub(CUT.len()))
            .rev()
            .find(|end| text.is_char_boundary(*end))
            .unwrap_or(0);
        text.truncate(end);
        text.push_str(CUT);
    }
    text
}
