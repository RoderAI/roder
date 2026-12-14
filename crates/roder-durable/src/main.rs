use std::io::{self, Read};

use anyhow::{Context, Result, bail, ensure};
use roder_api::inference::{AgentInferenceRequest, ModelSelection};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{TranscriptItem, UserMessage};
use roder_durable::{Event, Lease, Store};
use serde::Deserialize;

#[derive(Deserialize)]
struct Start {
    model: ModelSelection,
    prompt: String,
    #[serde(default)]
    tools: Vec<ToolSpec>,
}

#[derive(Deserialize)]
struct Completion {
    lease: Lease,
    event: Event,
}

fn input<T: serde::de::DeserializeOwned>() -> Result<T> {
    const LIMIT: u64 = 4 * 1024 * 1024;
    let mut data = Vec::new();
    io::stdin().take(LIMIT + 1).read_to_end(&mut data)?;
    ensure!(data.len() <= LIMIT as usize, "input exceeds 4 MiB");
    Ok(serde_json::from_slice(&data)?)
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let path = args.next().context("expected database path")?;
    let command = args.next().context("expected command")?;
    let mut db = Store::open(path)?;
    let status = match command.as_str() {
        "start" => {
            let id = args.next().context("expected run ID")?;
            let start: Start = input()?;
            ensure!(!start.prompt.trim().is_empty(), "empty prompt");
            db.start_for(
                &args.next().unwrap_or_else(|| "default".into()),
                &id,
                AgentInferenceRequest {
                    model: start.model,
                    instructions: Default::default(),
                    transcript: vec![TranscriptItem::UserMessage(UserMessage::text(start.prompt))],
                    tool_choice: if start.tools.is_empty() {
                        ToolChoice::None
                    } else {
                        ToolChoice::Auto
                    },
                    tools: start.tools,
                    reasoning: Default::default(),
                    output: Default::default(),
                    runtime: Default::default(),
                    metadata: Default::default(),
                },
            )?;
            db.status(&id)?
        }
        "claim" => {
            let job = db.claim(args.next().map(|s| s.parse()).transpose()?.unwrap_or(300))?;
            println!("{}", serde_json::to_string(&job)?);
            return Ok(());
        }
        "reserve" => {
            let lease: Lease = input()?;
            db.reserve(&lease)?;
            println!(
                "{}",
                serde_json::json!({"operation_id":lease.operation_id()})
            );
            return Ok(());
        }
        "renew" => {
            let lease: Lease = input()?;
            db.renew(
                &lease,
                args.next().context("expected lease seconds")?.parse()?,
            )?;
            db.status(&lease.run)?
        }
        "complete" => {
            let item: Completion = input()?;
            db.complete(&item.lease, item.event)?;
            db.status(&item.lease.run)?
        }
        "status" => db.status(&args.next().context("expected run ID")?)?,
        "settle-cpu" => {
            let tenant = args.next().context("expected tenant")?;
            let batch = args.next().context("expected batch ID")?;
            let rate = args
                .next()
                .context("expected micro-USD per CPU second")?
                .parse()?;
            println!(
                "{}",
                serde_json::to_string(&db.settle_cpu(&tenant, &batch, rate)?)?
            );
            return Ok(());
        }
        _ => bail!("expected start, claim, reserve, renew, complete, status or settle-cpu"),
    };
    println!("{}", serde_json::to_string(&status)?);
    Ok(())
}
