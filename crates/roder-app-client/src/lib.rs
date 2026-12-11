pub mod agent_node;
mod client;
pub mod remote;
pub mod remote_client;
pub mod remote_client_stdio;
pub mod transcript;

pub use client::{AppClient, AppEventReceiver, AppNotificationReceiver};
pub use remote_client::{RemoteAppClient, RemoteNodeConnection};

/// A client that can also host remote connections to its local runtime.
pub trait LocalClient: AppClient {
    fn remote_host(&self) -> std::sync::Arc<dyn remote::RemoteHost>;
}
