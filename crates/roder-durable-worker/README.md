# roder-durable-worker

Opt-in library for trusted [Roder](https://roder.sh) hosts. It does not start a listener, load credentials,
change the interactive turn loop or run a polling daemon.

1. Build `roder_core::Runtime` with the host's existing inference engine,
   thread store, remote runner provider and native tools registered. Disable
   local workspaces with `runtime.set_allow_local_workspaces(false)` before
   sharing it. Keep provider credentials in the host. Do not put them in the
   request, thread metadata or runner destination.
2. Use a private `Queue::Sqlite(path)` (local file, not `:memory:`) or
   `Queue::Postgres(PostgresStore::connect(url).await?)` per trust domain.
   Run `PostgresStore::migrate(url).await?` before starting PostgreSQL workers.
   The same queue accepts a store configured with [S3 payloads](../roder-durable/POSTGRES.md).
   `tenant` attributes usage; it is **not** an access control boundary.
3. Persist a trusted mapping from unique turn ID to thread, model and allowed
   runner binding and tool names. Serialize against changes to these settings
   and other turns on the same thread. Construct a `Target` from that mapping.
   Use `runner: None` and an empty `tools` set for inference only. Otherwise,
   pin the full approved `ThreadRunnerBinding` (including destination, workspace
   and read roots), not just the runner provider. Maintain a host approval
   responder for any tools requiring approval.
4. Call `target.start(&queue, tenant, prompt).await?` once. Process **one**
   effect per claim, looking up the target by run ID every time:

```rust,ignore
let Some(job) = queue.claim().await? else { return Ok(()) };
let target = host.resolve_target(job.tenant(), job.run()).await?;
let op = job.operation_id();
host.authorize(&target, job.effect()).await?;
job.dispatch(&target, Duration::from_secs(120))
    .await.with_context(|| format!("reconcile {op} on failure"))?;
```

For bursts, `queue.claim_batch(free_slots).await?` returns up to 64 jobs.
Use only immediately available slots: the lease starts at claim, not dispatch.
Process each job independently through the same target and authorization checks.
PostgreSQL combines the claims in one statement and refreshes the lease in
the reservation statement. SQLite shares a connection across individual claims.
The worker commits individual results promptly, without waiting to fill a batch.

For long-lived PostgreSQL workers, retain `let mut dispatcher = queue.listen().await?`
and call `dispatcher.claim_when_ready(free_slots).await?` when capacity is
available. This sleeps instead of polling an empty queue. See
[scheduling and tenant limits](../roder-durable/POSTGRES.md#scheduling-and-tenant-limits).
SQLite remains a local, non-listening queue.

For sampled PostgreSQL worker diagnostics:

```rust,ignore
let (result, profile) = roder_durable::profile::measure(
    job.dispatch(&target, Duration::from_secs(120))
).await;
host.record_sample(profile);
result?;
```

The optional profile separates transition CPU, other CPU on the dispatch
future's poll thread, and suspended wall time. Suspended time includes network,
database and scheduler waits, not exclusively inference latency. Sampling
uses two thread-clock reads per poll; leave it off for the cheapest hot path.
Spawned tasks, SQLite's blocking pool and database server CPU are outside the
sample. Failed commits can still have measured work. Bill only from the ledger.

Dispatch checks lease ownership after host authorization and reserves the
operation in the queue's database before calling the provider or runner.
Reservations prevent duplicate dispatch across workers and restarts, even
after a lease expires. The worker renews a 60-second lease
every 20 seconds during execution and commits only under the current lease.
Dispatch timeout covers execution, not host authorization or the final commit.

Timeout, cancellation, lease loss and provider errors may leave an ambiguous
outcome. Never automatically clear reservations or retry an external effect.
After expiry, use `queue.claim_reconciliation()` for PostgreSQL or regular
`queue.claim()` for SQLite. Verify the operation independently, then use
`job.reconcile(event).await?` to record its result or a terminal failure.
No automatic exactly-once guarantee or cross-service transaction is provided.
The durable store owns the result; the worker does not append the final turn
back into interactive thread history.
