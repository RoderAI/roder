//! SSH helpers install immutable binaries. Coordinate their activation through
//! the same workspace launch lock used by attaching clients.
use super::*;
use roder_app_server::agent_node::AgentNodeController;
use std::io::ErrorKind;

const REQUEST: &str = "server-update.json";
const DEFERRED: &str = "server-update-deferred";
#[derive(Serialize, Deserialize)]
struct Request {
    build: String,
    ticket: String,
}

pub(super) fn managed_build() -> Option<String> {
    let build = std::env::var("RODER_FLASH_SERVER_BUILD").ok()?;
    if !valid(&build) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    (exe.file_name()?.to_str()? == format!("roder-{build}")).then_some(build)
}
fn valid(build: &str) -> bool {
    build.len() == 64 && build.bytes().all(|b| b.is_ascii_hexdigit())
}
fn save(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.persist(dir.join(name))?;
    Ok(())
}
fn endpoint(dir: &Path) -> Option<Endpoint> {
    serde_json::from_slice(&fs::read(dir.join("endpoint.json")).ok()?).ok()
}

/// Give an idle managed daemon the first chance to switch builds before a
/// new client attaches. A busy one acknowledges the request and keeps serving.
pub(super) async fn request(dir: &Path, build: &str) -> Result<()> {
    let Some(previous) = endpoint(dir).and_then(|e| e.build) else {
        return Ok(());
    };
    if previous == build {
        return Ok(());
    }
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    let ticket = file
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    serde_json::to_writer(
        &mut file,
        &Request {
            build: build.into(),
            ticket: ticket.clone(),
        },
    )?;
    file.persist(dir.join(REQUEST))?;
    let limit = tokio::time::Instant::now() + Duration::from_secs(12);
    while tokio::time::Instant::now() < limit {
        if endpoint(dir).is_some_and(|e| e.build.as_deref() == Some(build))
            || fs::read_to_string(dir.join(DEFERRED)).ok().as_ref() == Some(&ticket)
            || lock(&dir.join("daemon.lock"))?.try_lock().is_ok()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok(())
}

pub(super) struct Replacement {
    exe: PathBuf,
    build: String,
    _gate: File,
}
impl Replacement {
    pub fn restart(self, args: &[String]) -> Result<()> {
        let mut cmd = Command::new(self.exe);
        cmd.args(["app-server", "--daemon"])
            .args(args)
            .env("RODER_FLASH_SERVER_BUILD", self.build);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            Err(cmd.exec()).context("Activate updated SSH app-server")
        }
        #[cfg(not(unix))]
        {
            cmd.spawn()?;
            Ok(())
        }
    }
}

pub(super) async fn wait(
    dir: &Path,
    build: Option<&str>,
    server: &AppServer,
    controller: &AgentNodeController,
    pairing: &pairing::DaemonPairing,
) -> Result<Option<Replacement>> {
    let Some(build) = build else {
        tokio::signal::ctrl_c().await?;
        return Ok(None);
    };
    let mut timer = tokio::time::interval(Duration::from_millis(400));
    let mut deferred = String::new();
    let interrupt = tokio::signal::ctrl_c();
    tokio::pin!(interrupt);
    loop {
        tokio::select! {res=&mut interrupt=>{res?;return Ok(None);},_=timer.tick()=>{}}
        let bytes = match fs::read(dir.join(REQUEST)) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        let Ok(request) = serde_json::from_slice::<Request>(&bytes) else {
            continue;
        };
        if request.build == build || !valid(&request.build) {
            continue;
        }
        let exe = std::env::current_exe()?.with_file_name(format!("roder-{}", request.build));
        if !exe.is_file() {
            continue;
        }
        let gate = lock(&dir.join("launch.lock"))?;
        if gate.try_lock().is_err() {
            continue;
        }
        if controller.has_connections()
            || !pairing.can_restart().await
            || !server.idle_for_update().await
        {
            if deferred != request.ticket {
                save(dir, DEFERRED, request.ticket.as_bytes())?;
                deferred = request.ticket;
            }
            continue;
        }
        return Ok(Some(Replacement {
            exe,
            build: request.build,
            _gate: gate,
        }));
    }
}
