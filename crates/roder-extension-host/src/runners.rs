use roder_api::extension::ExtensionRegistryBuilder;
#[cfg(feature = "runner-blaxel")]
use roder_ext_runner_blaxel::BlaxelRunnerExtension;
#[cfg(feature = "runner-cloudflare")]
use roder_ext_runner_cloudflare::CloudflareRunnerExtension;
#[cfg(feature = "runner-daytona")]
use roder_ext_runner_daytona::DaytonaRunnerExtension;
#[cfg(feature = "runner-docker")]
use roder_ext_runner_docker::DockerRunnerExtension;
#[cfg(feature = "runner-e2b")]
use roder_ext_runner_e2b::E2bRunnerExtension;
#[cfg(feature = "runner-modal")]
use roder_ext_runner_modal::ModalRunnerExtension;
#[cfg(feature = "runner-runloop")]
use roder_ext_runner_runloop::RunloopRunnerExtension;
#[cfg(feature = "runner-sprites")]
use roder_ext_runner_sprites::SpritesRunnerExtension;
use roder_ext_runner_unix_local::UnixLocalRunnerExtension;
#[cfg(feature = "runner-vercel")]
use roder_ext_runner_vercel::VercelRunnerExtension;

pub(crate) fn install_runners(builder: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
    builder.install(UnixLocalRunnerExtension)?;
    #[cfg(feature = "runner-docker")]
    builder.install(DockerRunnerExtension)?;
    #[cfg(feature = "runner-blaxel")]
    builder.install(BlaxelRunnerExtension)?;
    #[cfg(feature = "runner-cloudflare")]
    builder.install(CloudflareRunnerExtension)?;
    #[cfg(feature = "runner-daytona")]
    builder.install(DaytonaRunnerExtension)?;
    #[cfg(feature = "runner-e2b")]
    builder.install(E2bRunnerExtension)?;
    #[cfg(feature = "runner-modal")]
    builder.install(ModalRunnerExtension)?;
    #[cfg(feature = "runner-runloop")]
    builder.install(RunloopRunnerExtension)?;
    #[cfg(feature = "runner-sprites")]
    builder.install(SpritesRunnerExtension)?;
    #[cfg(feature = "runner-vercel")]
    builder.install(VercelRunnerExtension)?;
    Ok(())
}
