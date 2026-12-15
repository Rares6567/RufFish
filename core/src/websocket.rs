//! Messages exchanged between the AIR WebSocket class and a navigator backend.

use async_channel::{Receiver, Sender};

pub const MAX_MESSAGE_SIZE: usize = 16 * 1024 * 1024;
pub const QUEUE_LENGTH: usize = 16;

pub enum WebSocketCommand {
    Message(u32, Vec<u8>),
    Close(u16),
}

pub enum WebSocketEvent {
    Connected(Option<String>),
    Message(u32, Vec<u8>),
    Closed(u16),
    IoError(&'static str),
    SecurityError(&'static str),
    CertificateError(&'static str),
}

pub struct WebSocketConnection {
    pub commands: Sender<WebSocketCommand>,
    pub events: Receiver<WebSocketEvent>,
}
