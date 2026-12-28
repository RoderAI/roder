//! Roder Cloud browser sign-in.

use roder_api::catalog::PROVIDER_RODER_CLOUD;
use roder_ext_roder_cloud as cloud;
use roder_protocol::*;

use crate::server::{AppServer, internal_error};

fn answer(signed_in: bool, account_id: Option<String>) -> Result<serde_json::Value, JsonRpcError> {
    Ok(serde_json::to_value(ProviderAuthResult {
        signed_in,
        account_id,
    })
    .unwrap())
}

impl AppServer {
    fn require_saved_config(&self) -> Result<(), JsonRpcError> {
        if self.persist_user_config {
            return Ok(());
        }
        Err(internal_error(
            "roder-cloud auth persistence is disabled for this app-server",
        ))
    }

    pub(super) async fn handle_roder_cloud_auth_login(
        &self,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.require_saved_config()?;
        let (failed, mut browser) = tokio::sync::oneshot::channel();
        let web_url = cloud::web_url();
        let login = cloud::login(&web_url, |prompt| {
            // Nobody would see the link, so do not wait for it to be approved.
            if let Some(err) = prompt.browser_error {
                let _ = failed.send(err);
            }
        });
        tokio::pin!(login);
        let account = tokio::select! {
            account = &mut login => account.map_err(internal_error)?,
            Ok(err) = &mut browser => return Err(internal_error(format!(
                "could not open a browser ({err}); run `{}` on this computer instead",
                roder_api::cli_identity::auth_login_command(PROVIDER_RODER_CLOUD)
            ))),
        };
        cloud::save_account(&account)
            .await
            .map_err(internal_error)?;
        answer(
            true,
            Some(format!("{} ({})", account.account, account.workspace)),
        )
    }

    pub(super) async fn handle_roder_cloud_auth_status(
        &self,
    ) -> Result<serde_json::Value, JsonRpcError> {
        answer(cloud::api_key().is_some(), None)
    }

    pub(super) async fn handle_roder_cloud_auth_logout(
        &self,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.require_saved_config()?;
        cloud::logout().await.map_err(internal_error)?;
        answer(cloud::api_key().is_some(), None)
    }
}
