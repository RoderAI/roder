//! Multi-process queue benchmark. Only use a new disposable rd_scale_* database.
#[cfg(unix)]
#[path = "load/fixture.rs"]
mod fixture;
#[cfg(unix)]
#[path = "load/scale.rs"]
mod scale;

#[cfg(unix)]
#[tokio::main(worker_threads = 2)]
async fn main() -> anyhow::Result<()> {
    tokio::time::timeout(std::time::Duration::from_secs(900), scale::run()).await?
}

#[cfg(not(unix))]
fn main() {
    panic!("scale requires Unix process accounting");
}
