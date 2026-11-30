use super::*;

pub(super) type RunnerToolExecutionKey = (String, String);
pub(super) type RunnerToolExecutionMutex = Mutex<()>;
pub(super) type RunnerToolExecutionLockRegistry =
    Mutex<HashMap<RunnerToolExecutionKey, Weak<RunnerToolExecutionMutex>>>;

#[derive(Clone)]
pub(super) struct CachedRunnerSession {
    pub(super) destination: RunnerDestination,
    pub(super) session: Arc<dyn RemoteRunnerSession>,
}

pub(super) struct RunnerSessionSlot {
    pub(super) provider_id: String,
    pub(super) destination_id: String,
    pub(super) state: Mutex<RunnerSessionSlotState>,
    pub(super) initialized: Notify,
}

pub(super) enum RunnerSessionSlotState {
    Empty,
    Initializing,
    Ready(CachedRunnerSession),
    Failed(Arc<str>),
}

impl RunnerSessionSlot {
    pub(super) fn empty(destination: &RunnerDestination) -> Self {
        Self {
            provider_id: destination.provider_id.clone(),
            destination_id: destination.id.clone(),
            state: Mutex::new(RunnerSessionSlotState::Empty),
            initialized: Notify::new(),
        }
    }

    pub(super) fn ready(session: CachedRunnerSession) -> Self {
        Self {
            provider_id: session.destination.provider_id.clone(),
            destination_id: session.destination.id.clone(),
            state: Mutex::new(RunnerSessionSlotState::Ready(session)),
            initialized: Notify::new(),
        }
    }

    pub(super) fn matches(&self, destination: &RunnerDestination) -> bool {
        self.provider_id == destination.provider_id && self.destination_id == destination.id
    }
}

impl Runtime {
    pub(super) async fn runner_session_for_thread(
        &self,
        thread_id: &ThreadId,
    ) -> anyhow::Result<Option<(RunnerDestination, Arc<dyn RemoteRunnerSession>)>> {
        let metadata = if let Some(store) = &self.thread_store {
            store.load_thread_metadata(thread_id).await?
        } else {
            None
        };
        // An explicit per-thread binding wins over the runtime-level destination.
        let destination = metadata
            .as_ref()
            .and_then(|metadata| metadata.runner_binding.as_ref())
            .map(|binding| binding.destination.clone())
            .or(self.config.read().await.remote_runner_destination.clone());
        let Some(destination) = destination else {
            self.evict_runner_session(thread_id).await;
            return Ok(None);
        };
        let provider = self
            .registry
            .remote_runner_providers
            .iter()
            .find(|provider| provider.id() == destination.provider_id)
            .cloned()
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "remote runner provider {:?} is not installed",
                    destination.provider_id
                )
            })?;
        let persisted_state = metadata.and_then(|metadata| metadata.runner_state);
        let slot = {
            let mut sessions = self.runner_sessions.lock().await;
            match sessions.get(thread_id) {
                Some(slot) if slot.matches(&destination) => slot.clone(),
                _ => {
                    let slot = Arc::new(RunnerSessionSlot::empty(&destination));
                    sessions.insert(thread_id.clone(), slot.clone());
                    slot
                }
            }
        };

        loop {
            let initialized = slot.initialized.notified();
            let mut state = slot.state.lock().await;
            match &*state {
                RunnerSessionSlotState::Ready(cached) => {
                    return Ok(Some((cached.destination.clone(), cached.session.clone())));
                }
                RunnerSessionSlotState::Failed(error) => {
                    return Err(anyhow::anyhow!(error.to_string()));
                }
                RunnerSessionSlotState::Initializing => {
                    drop(state);
                    initialized.await;
                }
                RunnerSessionSlotState::Empty => {
                    *state = RunnerSessionSlotState::Initializing;
                    drop(state);
                    self.spawn_runner_session_initialization(
                        thread_id.clone(),
                        destination.clone(),
                        provider.clone(),
                        persisted_state.clone(),
                        slot.clone(),
                    );
                }
            }
        }
    }

    pub(super) fn spawn_runner_session_initialization(
        &self,
        thread_id: ThreadId,
        destination: RunnerDestination,
        provider: Arc<dyn RemoteRunnerProvider>,
        persisted_state: Option<RunnerSessionState>,
        slot: Arc<RunnerSessionSlot>,
    ) {
        let thread_store = self.thread_store.clone();
        let runner_sessions = self.runner_sessions.clone();
        // The task intentionally outlives the turn that first requested the
        // workspace. Interrupting that turn must not strand the slot in
        // `Initializing` and deadlock every later tool or lifecycle call.
        drop(tokio::spawn(async move {
            let initialized = async {
                let session = if let Some(state) = persisted_state
                    && state.provider_id == destination.provider_id
                    && state.destination_id == destination.id
                {
                    match provider.resume_session(state).await {
                        Ok(session) => session,
                        Err(_) => provider.create_session(destination.clone()).await?,
                    }
                } else {
                    provider.create_session(destination.clone()).await?
                };
                let resolved = (destination.clone(), session.clone());
                // Persist before releasing the singleflight or dispatching
                // the first tool. A later process can rejoin even if the turn
                // that requested initialization has already been interrupted.
                Self::persist_runner_state_in_store(
                    thread_store.as_ref(),
                    &thread_id,
                    Some(&resolved),
                )
                .await?;
                Ok::<_, anyhow::Error>(CachedRunnerSession {
                    destination,
                    session,
                })
            }
            .await;

            match initialized {
                Ok(cached) => {
                    *slot.state.lock().await = RunnerSessionSlotState::Ready(cached);
                    slot.initialized.notify_waiters();
                }
                Err(error) => {
                    let message: Arc<str> = Arc::from(format!("{error:#}"));
                    *slot.state.lock().await = RunnerSessionSlotState::Failed(message);
                    slot.initialized.notify_waiters();
                    let mut sessions = runner_sessions.lock().await;
                    let is_current = sessions
                        .get(&thread_id)
                        .is_some_and(|current| Arc::ptr_eq(current, &slot));
                    if is_current {
                        sessions.remove(&thread_id);
                    }
                }
            }
        }));
    }

    pub(super) async fn evict_runner_session(&self, thread_id: &ThreadId) {
        self.runner_sessions.lock().await.remove(thread_id);
    }

    pub(super) async fn cache_runner_session(
        &self,
        thread_id: &ThreadId,
        destination: RunnerDestination,
        session: Arc<dyn RemoteRunnerSession>,
    ) {
        let cached = CachedRunnerSession {
            destination,
            session,
        };
        self.runner_sessions.lock().await.insert(
            thread_id.clone(),
            Arc::new(RunnerSessionSlot::ready(cached)),
        );
    }

    /// Read a thread's explicit runner binding without creating or resuming a
    /// session. Tool routing uses this before local previews so runner-backed
    /// and fail-closed hosted calls never inspect the host workspace.
    pub(crate) async fn runner_binding_for_thread(
        &self,
        thread_id: &ThreadId,
    ) -> anyhow::Result<Option<ThreadRunnerBinding>> {
        let Some(store) = &self.thread_store else {
            return Ok(None);
        };
        Ok(store
            .load_thread_metadata(thread_id)
            .await?
            .and_then(|metadata| metadata.runner_binding))
    }

    /// Resolve a previously-read binding into a live remote workspace. The
    /// session remains lazy: callers invoke this only after policy approval.
    pub(crate) async fn remote_workspace_for_binding(
        &self,
        thread_id: &ThreadId,
        binding: ThreadRunnerBinding,
    ) -> anyhow::Result<Arc<RemoteWorkspace>> {
        let session = self
            .runner_session_for_thread(thread_id)
            .await?
            .map(|(_, session)| session)
            .ok_or_else(|| {
                anyhow::anyhow!("runner-bound thread {thread_id} has no runner session")
            })?;
        Ok(Arc::new(RemoteWorkspace {
            session,
            root: binding.workspace,
            read_roots: binding.read_roots,
        }))
    }

    pub(crate) async fn runner_tool_execution_lock(
        &self,
        session: &dyn RemoteRunnerSession,
    ) -> Arc<RunnerToolExecutionMutex> {
        let state = session.state();
        let key = (state.provider_id, state.session_id);
        let mut locks = self.runner_tool_execution_locks.lock().await;
        if let Some(lock) = locks.get(&key).and_then(Weak::upgrade) {
            return lock;
        }

        locks.retain(|_, lock| lock.strong_count() > 0);
        let lock = Arc::new(Mutex::new(()));
        locks.insert(key, Arc::downgrade(&lock));
        lock
    }
}
