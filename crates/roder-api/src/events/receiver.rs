use super::EventEnvelope;
use std::sync::Arc;
use tokio::sync::broadcast;

/// A subscription to runtime events. A broadcast ring reserves its full
/// capacity up front, so store only pointers to the events that are in flight.
pub struct EventReceiver(broadcast::Receiver<Arc<EventEnvelope>>);

impl EventReceiver {
    pub fn subscribe(sender: &broadcast::Sender<Arc<EventEnvelope>>) -> Self {
        Self(sender.subscribe())
    }

    /// Read-only consumers such as WebSocket writers can share one payload.
    pub async fn recv_shared(&mut self) -> Result<Arc<EventEnvelope>, broadcast::error::RecvError> {
        self.0.recv().await
    }

    /// The last subscriber can take ownership without copying the payload.
    pub async fn recv(&mut self) -> Result<EventEnvelope, broadcast::error::RecvError> {
        self.recv_shared().await.map(Arc::unwrap_or_clone)
    }

    pub fn try_recv(&mut self) -> Result<EventEnvelope, broadcast::error::TryRecvError> {
        self.0.try_recv().map(Arc::unwrap_or_clone)
    }
}
