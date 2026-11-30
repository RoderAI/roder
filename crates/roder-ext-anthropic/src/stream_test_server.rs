use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const SSE_RESPONSE_HEAD: &[u8] =
    b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";

/// Serves one SSE response, writing the body in the given raw byte chunks
/// (which may split frames and multi-byte characters) with a flush between
/// each.
pub(super) async fn spawn_sse_server(chunks: Vec<Vec<u8>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buf = [0_u8; 16384];
        let _ = stream.read(&mut buf).await.unwrap();
        stream.write_all(SSE_RESPONSE_HEAD).await.unwrap();
        for chunk in chunks {
            stream.write_all(&chunk).await.unwrap();
            stream.flush().await.unwrap();
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    format!("http://{addr}/v1/messages")
}

/// Serves one SSE response per body, each on its own connection.
pub(super) async fn spawn_sse_server_with_bodies(bodies: Vec<String>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for body in bodies {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut buf = [0_u8; 16384];
            let _ = stream.read(&mut buf).await.unwrap();
            stream.write_all(SSE_RESPONSE_HEAD).await.unwrap();
            stream.write_all(body.as_bytes()).await.unwrap();
        }
    });
    format!("http://{addr}/v1/messages")
}

/// Serves one SSE response in two parts, holding the second part until the
/// gate fires.
pub(super) async fn spawn_gated_sse_server(
    first: Vec<u8>,
    rest: Vec<u8>,
    gate: tokio::sync::oneshot::Receiver<()>,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buf = [0_u8; 16384];
        let _ = stream.read(&mut buf).await.unwrap();
        stream.write_all(SSE_RESPONSE_HEAD).await.unwrap();
        stream.write_all(&first).await.unwrap();
        stream.flush().await.unwrap();
        gate.await.unwrap();
        stream.write_all(&rest).await.unwrap();
    });
    format!("http://{addr}/v1/messages")
}

/// Serves a full SSE body, then holds the connection open without closing.
pub(super) async fn spawn_lingering_sse_server(body: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buf = [0_u8; 16384];
        let _ = stream.read(&mut buf).await.unwrap();
        stream.write_all(SSE_RESPONSE_HEAD).await.unwrap();
        stream.write_all(body.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();
        tokio::time::sleep(Duration::from_secs(60)).await;
    });
    format!("http://{addr}/v1/messages")
}

/// Writes a partial SSE body, then stalls without closing the connection.
pub(super) async fn spawn_stalling_sse_server(partial_body: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buf = [0_u8; 16384];
        let _ = stream.read(&mut buf).await.unwrap();
        stream.write_all(SSE_RESPONSE_HEAD).await.unwrap();
        stream.write_all(partial_body.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();
        tokio::time::sleep(Duration::from_secs(60)).await;
    });
    format!("http://{addr}/v1/messages")
}

/// Responds to the first request with an HTTP error status and to the
/// second with an SSE stream.
pub(super) async fn spawn_sse_retry_server(
    status: u16,
    error_body: &'static str,
    sse_body: String,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buf = [0_u8; 16384];
        let _ = stream.read(&mut buf).await.unwrap();
        let response = format!(
            "HTTP/1.1 {status} Error\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{error_body}",
            error_body.len()
        );
        stream.write_all(response.as_bytes()).await.unwrap();
        drop(stream);

        let (mut stream, _) = listener.accept().await.unwrap();
        let _ = stream.read(&mut buf).await.unwrap();
        stream.write_all(SSE_RESPONSE_HEAD).await.unwrap();
        stream.write_all(sse_body.as_bytes()).await.unwrap();
    });
    format!("http://{addr}/v1/messages")
}

pub(super) async fn spawn_counting_retry_server(
    responses: Vec<(u16, &'static str)>,
) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let request_count = Arc::new(AtomicUsize::new(0));
    let count = request_count.clone();
    tokio::spawn(async move {
        for (status, body) in responses {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            count.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0_u8; 4096];
            let _ = stream.read(&mut buf).await.unwrap();
            let reason = if status == 200 { "OK" } else { "Error" };
            let response = format!(
                "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    (format!("http://{addr}/v1/messages"), request_count)
}
