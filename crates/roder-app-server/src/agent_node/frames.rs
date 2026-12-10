use futures::{Sink, SinkExt};
use tokio_tungstenite::tungstenite::protocol::frame::Frame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::{Data, OpCode};
use tokio_tungstenite::tungstenite::{Bytes, Message};

// Image batches can exceed the receiver's default 16 MiB frame limit while
// fitting into a single JSON-RPC message. Fragment on the wire in both directions.
const FRAME_BYTES: usize = 1024 * 1024;

pub(crate) async fn send_message<S: Sink<Message> + Unpin>(
    writer: &mut S,
    message: Message,
) -> Result<(), S::Error> {
    let text = match message {
        Message::Text(text) if text.len() > FRAME_BYTES => text,
        other => return writer.send(other).await,
    };
    let mut bytes = Bytes::from(text);
    let mut opcode = Data::Text;
    while !bytes.is_empty() {
        let chunk = bytes.split_to(FRAME_BYTES.min(bytes.len()));
        let frame = Frame::message(chunk, OpCode::Data(opcode), bytes.is_empty());
        writer.feed(Message::Frame(frame)).await?;
        opcode = Data::Continue;
    }
    writer.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::protocol::Role;

    #[tokio::test]
    async fn large_text_is_received_as_one_message_before_the_next_message() {
        let (tx, rx) = tokio::io::duplex(64 * 1024);
        let mut client = WebSocketStream::from_raw_socket(tx, Role::Client, None).await;
        let mut server = WebSocketStream::from_raw_socket(rx, Role::Server, None).await;
        // A three-byte character crosses frame boundaries inside an image-sized payload.
        let large = Message::text("界".repeat((16 << 20) / 3 + 1));
        let next = Message::text("next request");
        let ((), ()) = tokio::join!(
            async {
                send_message(&mut client, large.clone()).await.unwrap();
                send_message(&mut client, next.clone()).await.unwrap();
            },
            async {
                assert!(server.next().await.unwrap().unwrap() == large);
                assert_eq!(server.next().await.unwrap().unwrap(), next);
            }
        );
    }
}
