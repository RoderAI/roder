use super::*;
use crate::AppEventReceiver;
use roder_api::events::{EventSource, RoderEvent, RuntimeStarted};
use time::OffsetDateTime;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio_tungstenite::{WebSocketStream, tungstenite::protocol::Role};

fn event(seq: u64) -> Arc<EventEnvelope> {
    Arc::new(EventEnvelope {
        event_id: format!("event-{seq}"),
        seq,
        timestamp: OffsetDateTime::UNIX_EPOCH,
        source: EventSource::Core,
        kind: "runtime.started".to_owned(),
        thread_id: None,
        turn_id: None,
        event: RoderEvent::RuntimeStarted(RuntimeStarted {
            timestamp: OffsetDateTime::UNIX_EPOCH,
        }),
    })
}

#[tokio::test]
async fn subscribers_receive_independent_events_and_release_the_payload() {
    let client = RemoteAppClient::new();
    let mut first = client.subscribe_events();
    let mut last = client.subscribe_events();
    let item = event(1);
    let weak = Arc::downgrade(&item);
    client.inner.events.send(item).unwrap();
    let mut received = AppEventReceiver::recv(&mut first).await.unwrap();
    received.kind.clear();
    assert_eq!(weak.strong_count(), 1);
    assert_eq!(
        AppEventReceiver::try_recv(&mut last).unwrap().kind,
        "runtime.started"
    );
    assert_eq!(weak.strong_count(), 0);
    assert!(matches!(first.try_recv(), Err(TryRecvError::Empty)));
    drop(client);
    assert!(matches!(last.recv().await, Err(RecvError::Closed)));
}

#[tokio::test]
async fn slow_subscriber_keeps_the_full_burst_capacity() {
    let client = RemoteAppClient::new();
    let mut events = client.subscribe_events();
    for seq in 0..=1024 {
        client.inner.events.send(event(seq)).unwrap();
    }
    assert!(matches!(events.recv().await, Err(RecvError::Lagged(1))));
    for seq in 1..=1024 {
        assert_eq!(events.try_recv().unwrap().seq, seq);
    }
}

#[tokio::test]
async fn driver_finishes_after_failing_pending_requests_on_disconnect() {
    let client = RemoteAppClient::new();
    let (io, peer) = tokio::io::duplex(1024);
    let socket =
        WebSocketStream::from_raw_socket(Box::new(io) as Box<dyn SocketIo>, Role::Client, None)
            .await;
    let driver = spawn_connection_driver(client.inner.clone(), socket).await;
    let (tx, rx) = oneshot::channel();
    let id = Some(serde_json::json!("pending"));
    client.inner.pending.lock().await.insert(
        1,
        Pending {
            original_id: id.clone(),
            tx,
        },
    );
    drop(peer);
    tokio::time::timeout(Duration::from_secs(2), driver)
        .await
        .unwrap()
        .unwrap();
    assert!(client.inner.outbound.lock().await.is_none());
    assert!(client.inner.pending.lock().await.is_empty());
    let failure = rx.await.unwrap();
    assert_eq!(failure.id, id);
    assert!(failure.error.is_some());
}

#[tokio::test]
async fn last_client_drop_wakes_an_idle_driver() {
    let client = RemoteAppClient::new();
    let (io, _peer) = tokio::io::duplex(1024);
    let socket =
        WebSocketStream::from_raw_socket(Box::new(io) as Box<dyn SocketIo>, Role::Client, None)
            .await;
    let driver = spawn_connection_driver(client.inner.clone(), socket).await;
    let other = client.clone();
    drop(client);
    tokio::task::yield_now().await;
    assert!(!driver.is_finished());
    drop(other);
    tokio::time::timeout(Duration::from_secs(2), driver)
        .await
        .unwrap()
        .unwrap();
}
