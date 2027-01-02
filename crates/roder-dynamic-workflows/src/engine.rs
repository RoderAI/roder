//! Runs a workflow module on its own thread.
//!
//! The module stays alive between agent calls: `host.agent(...)` queues a call,
//! `.wait()` is a real promise, and the promise settles when the agent answers.
//! Answers are journaled before the script sees them and always delivered one
//! at a time, so replaying the journal walks the script down the same path even
//! when agents ran in parallel and finished out of order.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::mpsc;

use boa_engine::builtins::promise::PromiseState;
use boa_engine::module::IdleModuleLoader;
use boa_engine::object::builtins::JsPromise;
use boa_engine::{Context, JsObject, JsResult, JsValue, Module, Source, js_string};
use roder_api::dynamic_workflows::MAX_WORKFLOW_AGENTS;
use tokio::sync::{mpsc as async_mpsc, oneshot};

use crate::agent::{AgentOutcome, AgentRequest};
use crate::journal::Journal;

const PRELUDE: &str = include_str!("prelude.js");
/// Parsing and running deeply nested scripts overflows a default thread stack.
const STACK_BYTES: usize = 32 * 1024 * 1024;
const MAX_LOOP_ITERATIONS: u64 = 1_000_000;
const MAX_RECURSION: usize = 128;

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub(crate) struct AgentCall {
    pub seq: u64,
    pub request: AgentRequest,
}

pub(crate) struct Script {
    pub source: String,
    pub arguments: serde_json::Value,
    pub journal: Journal,
    /// Receives each call that has no recorded answer.
    pub calls: async_mpsc::UnboundedSender<AgentCall>,
    /// Answers, in the order the script should see them. Dropping the sender
    /// ends the script.
    pub answers: mpsc::Receiver<(u64, AgentOutcome)>,
}

/// Starts the script. The receiver yields its result text or what went wrong.
pub(crate) fn spawn(script: Script) -> std::io::Result<oneshot::Receiver<Result<String, String>>> {
    let (done, result) = oneshot::channel();
    std::thread::Builder::new()
        .name("roder-workflow".to_string())
        .stack_size(STACK_BYTES)
        .spawn(move || {
            let _ = done.send(run(script));
        })?;
    Ok(result)
}

fn run(mut script: Script) -> Result<String, String> {
    // The default loader reads modules from disk. This one refuses them all.
    let mut context = Context::builder()
        .module_loader(Rc::new(IdleModuleLoader))
        .build()
        .map_err(|error| error.to_string())?;
    let limits = context.runtime_limits_mut();
    limits.set_loop_iteration_limit(MAX_LOOP_ITERATIONS);
    limits.set_recursion_limit(MAX_RECURSION);
    let bridge = Bridge::install(&mut context).map_err(|error| error.to_string())?;
    let result = start(&script.source, &script.arguments, &bridge, &mut context)?;

    let mut unanswered = BTreeMap::new();
    let mut running = 0usize;
    loop {
        context.run_jobs().map_err(|error| error.to_string())?;
        match result.state() {
            PromiseState::Fulfilled(value) => {
                return bridge
                    .call_text("text", &[value], &mut context)
                    .map_err(|error| error.to_string());
            }
            PromiseState::Rejected(error) => return Err(describe(&error)),
            PromiseState::Pending => {}
        }
        let calls = bridge
            .call_text("take", &[], &mut context)
            .map_err(|error| error.to_string())?;
        let calls: Vec<AgentCall> =
            serde_json::from_str(&calls).map_err(|error| format!("invalid agent call: {error}"))?;
        unanswered.extend(calls.into_iter().map(|call| (call.seq, call.request)));

        let (seq, answer) = if let Some(entry) = script.journal.next_recorded() {
            let request = unanswered.remove(&entry.seq);
            if request.is_none_or(|request| request.hash() != entry.request_hash) {
                return Err(
                    "the workflow took a different path than the run it resumes, so its recorded \
                     answers no longer apply; start it again"
                        .to_string(),
                );
            }
            (entry.seq, entry.outcome)
        } else {
            for (seq, request) in std::mem::take(&mut unanswered) {
                script.journal.expect(seq, request.hash());
                running += 1;
                let call = AgentCall { seq, request };
                script
                    .calls
                    .send(call)
                    .map_err(|_| "the run ended".to_string())?;
            }
            if running == 0 {
                return Err(
                    "the workflow is waiting for something that never happens; only \
                     host.agent(...).wait() can be awaited"
                        .to_string(),
                );
            }
            let (seq, answer) = script
                .answers
                .recv()
                .map_err(|_| "the run ended".to_string())?;
            running -= 1;
            script
                .journal
                .record(seq, &answer)
                .map_err(|error| format!("could not save an agent's answer: {error}"))?;
            (seq, answer)
        };
        bridge
            .settle(seq, &answer, &mut context)
            .map_err(|error| error.to_string())?;
    }
}

/// Loads the module and calls its default export.
fn start(
    source: &str,
    arguments: &serde_json::Value,
    bridge: &Bridge,
    context: &mut Context,
) -> Result<JsPromise, String> {
    let module = Module::parse(Source::from_bytes(source), None, context).map_err(|error| {
        let error = error.to_string();
        if error.contains("in async function declaration") {
            format!("{error}; write `export default async function name(args) {{ ... }}`")
        } else {
            error
        }
    })?;
    let loaded = module.load_link_evaluate(context);
    context.run_jobs().map_err(|error| error.to_string())?;
    match loaded.state() {
        PromiseState::Fulfilled(_) => {}
        PromiseState::Rejected(error) => return Err(describe(&error)),
        PromiseState::Pending => {
            return Err("start agents inside the exported function, not at the top level".into());
        }
    }
    let main = module
        .namespace(context)
        .get(js_string!("default"), context)
        .map_err(|error| error.to_string())?;
    let main = main
        .as_callable()
        .ok_or("the workflow must `export default` an async function")?;
    let arguments = bridge
        .call("args", &[json(arguments)], context)
        .map_err(|error| error.to_string())?;
    let result = main
        .call(&JsValue::undefined(), &[arguments], context)
        .map_err(|error| error.to_string())?;
    JsPromise::resolve(result, context).map_err(|error| error.to_string())
}

/// The object the prelude returns.
struct Bridge(JsObject);

impl Bridge {
    fn install(context: &mut Context) -> JsResult<Self> {
        let prelude = context.eval(Source::from_bytes(PRELUDE))?;
        let bridge = prelude.to_object(context)?.call(
            &JsValue::undefined(),
            &[JsValue::from(MAX_WORKFLOW_AGENTS)],
            context,
        )?;
        Ok(Self(bridge.to_object(context)?))
    }

    fn call(&self, name: &str, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
        let function = self.0.get(js_string!(name), context)?;
        function
            .to_object(context)?
            .call(&JsValue::undefined(), args, context)
    }

    fn call_text(&self, name: &str, args: &[JsValue], context: &mut Context) -> JsResult<String> {
        let value = self.call(name, args, context)?;
        Ok(value.to_string(context)?.to_std_string_lossy())
    }

    fn settle(&self, seq: u64, answer: &AgentOutcome, context: &mut Context) -> JsResult<()> {
        let answer = serde_json::to_value(answer).unwrap_or_default();
        self.call("settle", &[JsValue::from(seq), json(&answer)], context)?;
        Ok(())
    }
}

fn json(value: &serde_json::Value) -> JsValue {
    js_string!(value.to_string()).into()
}

/// The message and the top of the stack; a runaway recursion has hundreds of
/// frames.
fn describe(error: &JsValue) -> String {
    let error = boa_engine::JsError::from_opaque(error.clone()).to_string();
    error.lines().take(4).collect::<Vec<_>>().join("\n")
}
