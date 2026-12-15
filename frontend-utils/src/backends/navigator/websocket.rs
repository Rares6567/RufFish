//! Desktop WebSocket transport for the AIR client API. Uses the system trust store.

use async_channel::{Receiver, Sender};
use futures::{SinkExt, StreamExt};
use ruffle_core::websocket::{MAX_MESSAGE_SIZE, WebSocketCommand, WebSocketEvent};
use std::time::Duration;
use tokio_tungstenite::connect_async_with_config;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::SEC_WEBSOCKET_PROTOCOL;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, Message, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error, protocol::frame::coding::CloseCode};
use url::Url;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);
const WRITE_TIMEOUT: Duration = Duration::from_secs(15);

pub(super) async fn run(
    url: Url,
    protocols: Vec<String>,
    commands: Receiver<WebSocketCommand>,
    events: Sender<WebSocketEvent>,
) {
    let Ok(mut request) = url.as_str().into_client_request() else {
        let _ = events
            .send(WebSocketEvent::IoError("Invalid WebSocket request."))
            .await;
        return;
    };
    if !protocols.is_empty() {
        let valid = protocols.iter().all(|protocol| {
            !protocol.is_empty()
                && protocol
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
        });
        let Ok(value) = HeaderValue::from_str(&protocols.join(", ")) else {
            let _ = events
                .send(WebSocketEvent::IoError("Invalid WebSocket subprotocol."))
                .await;
            return;
        };
        if !valid {
            let _ = events
                .send(WebSocketEvent::IoError("Invalid WebSocket subprotocol."))
                .await;
            return;
        }
        request.headers_mut().insert(SEC_WEBSOCKET_PROTOCOL, value);
    }

    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE_SIZE))
        .max_frame_size(Some(MAX_MESSAGE_SIZE));
    let handshake = tokio::select! {
        _ = events.closed() => return,
        result = tokio::time::timeout(HANDSHAKE_TIMEOUT, connect_async_with_config(request, Some(config), false)) => result,
    };
    let (mut stream, response) = match handshake {
        Ok(Ok(connection)) => connection,
        result => {
            let event = match result {
                Ok(Err(Error::Tls(_))) => {
                    WebSocketEvent::CertificateError("WebSocket TLS negotiation failed.")
                }
                Ok(Err(Error::Http(_) | Error::Protocol(_))) => WebSocketEvent::Closed(1006),
                _ => WebSocketEvent::IoError("Could not connect to the WebSocket server."),
            };
            let _ = events.send(event).await;
            return;
        }
    };
    let protocol = response
        .headers()
        .get(SEC_WEBSOCKET_PROTOCOL)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    if events
        .send(WebSocketEvent::Connected(protocol))
        .await
        .is_err()
    {
        return;
    }

    let close_reason = loop {
        tokio::select! {
            command = commands.recv() => {
                let message = match command {
                    Ok(WebSocketCommand::Message(1, data)) => {
                        let Ok(text) = String::from_utf8(data) else { break 1006 };
                        Message::Text(text.into())
                    }
                    Ok(WebSocketCommand::Message(2, data)) => Message::Binary(data.into()),
                    Ok(WebSocketCommand::Message(9, data)) => Message::Ping(data.into()),
                    Ok(WebSocketCommand::Message(10, data)) => Message::Pong(data.into()),
                    Ok(WebSocketCommand::Message(_, _)) => break 1006,
                    Ok(WebSocketCommand::Close(code)) => {
                        let frame = CloseFrame { code: CloseCode::from(code), reason: "".into() };
                        let _ = tokio::time::timeout(WRITE_TIMEOUT, stream.close(Some(frame))).await;
                        return;
                    }
                    Err(_) => {
                        let _ = tokio::time::timeout(WRITE_TIMEOUT, stream.close(None)).await;
                        return;
                    }
                };
                if !matches!(tokio::time::timeout(WRITE_TIMEOUT, stream.send(message)).await, Ok(Ok(()))) {
                    break 1006;
                }
            }
            message = stream.next() => {
                let event = match message {
                    Some(Ok(Message::Text(text))) => WebSocketEvent::Message(1, text.as_bytes().to_vec()),
                    Some(Ok(Message::Binary(data))) => WebSocketEvent::Message(2, data.to_vec()),
                    Some(Ok(Message::Close(frame))) => {
                        // Tungstenite queues the peer's close reply as part of reading the frame.
                        let _ = tokio::time::timeout(WRITE_TIMEOUT, stream.flush()).await;
                        break frame.map_or(1005, |frame| u16::from(frame.code));
                    }
                    Some(Ok(Message::Ping(_))) => {
                        // The protocol implementation queues a matching PONG automatically.
                        if !matches!(tokio::time::timeout(WRITE_TIMEOUT, stream.flush()).await, Ok(Ok(()))) {
                            break 1006;
                        }
                        continue;
                    }
                    Some(Ok(Message::Pong(_) | Message::Frame(_))) => continue,
                    _ => break 1006,
                };
                if events.send(event).await.is_err() {
                    return;
                }
            }
        }
    };
    let _ = events.send(WebSocketEvent::Closed(close_reason)).await;
}
