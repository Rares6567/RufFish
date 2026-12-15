use crate::avm2::array::ArrayStorage;
use crate::avm2::bytearray::ByteArrayStorage;
use crate::avm2::error::{Error2004Type, make_error_2002, make_error_2004, make_error_2146};
use crate::avm2::function::FunctionArgs;
pub use crate::avm2::object::web_socket_allocator;
use crate::avm2::object::{ArrayObject, ByteArrayObject};
use crate::avm2::parameters::ParametersExt;
use crate::avm2::{Activation, Error, Value};
use crate::config::NetworkingAccessMode;
use crate::string::AvmString;
use crate::websocket::{
    MAX_MESSAGE_SIZE, QUEUE_LENGTH, WebSocketCommand, WebSocketConnection, WebSocketEvent,
};
use url::Url;

pub fn connect_native<'gc>(
    activation: &mut Activation<'_, 'gc>,
    this: Value<'gc>,
    args: FunctionArgs<'_, 'gc>,
) -> Result<Value<'gc>, Error<'gc>> {
    let socket = this.as_object().unwrap().as_web_socket().unwrap();
    if socket.0.connection.borrow().is_some() {
        return Err(make_error_2004(activation, Error2004Type::ArgumentError));
    }
    let url_value = args.get_string(activation, 0);
    let raw = url_value.to_utf8_lossy();
    let url = Url::parse(&raw).ok().filter(|url| {
        matches!(url.scheme(), "ws" | "wss")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
    });
    let Some(url) = url else {
        return Err(make_error_2004(activation, Error2004Type::ArgumentError));
    };
    if activation.context.allow_networking == NetworkingAccessMode::None {
        return Err(make_error_2146(activation, "WebSocket.connect"));
    }
    let mut protocols = Vec::new();
    if let Some(vector) = args.get_value(1).as_object() {
        let values = vector.as_vector_storage().unwrap();
        for index in 0..values.length() {
            let value = values.get(index, activation)?;
            protocols.push(
                value
                    .coerce_to_string(activation)?
                    .to_utf8_lossy()
                    .into_owned(),
            );
        }
    }
    let (commands, command_rx) = async_channel::bounded(QUEUE_LENGTH);
    let (event_tx, events) = async_channel::bounded(QUEUE_LENGTH);
    activation
        .context
        .navigator
        .connect_websocket(url, protocols, command_rx, event_tx);
    socket
        .0
        .connection
        .replace(Some(WebSocketConnection { commands, events }));
    Ok(Value::Undefined)
}

pub fn send_message<'gc>(
    activation: &mut Activation<'_, 'gc>,
    this: Value<'gc>,
    args: FunctionArgs<'_, 'gc>,
) -> Result<Value<'gc>, Error<'gc>> {
    let socket = this.as_object().unwrap().as_web_socket().unwrap();
    let opcode = args.get_u32(0);
    let limit = match opcode {
        1 | 2 => MAX_MESSAGE_SIZE,
        9 | 10 => 125,
        _ => return Err(make_error_2004(activation, Error2004Type::ArgumentError)),
    };
    let data = match args.get_value(1) {
        Value::String(value) => value.to_utf8_lossy().into_owned().into_bytes(),
        Value::Object(object) => {
            let Some(bytes) = object.as_bytearray() else {
                return Err(make_error_2004(activation, Error2004Type::ArgumentError));
            };
            if bytes.bytes().len() > limit {
                return Err(make_error_2004(activation, Error2004Type::ArgumentError));
            }
            bytes.bytes().to_vec()
        }
        _ => return Err(make_error_2004(activation, Error2004Type::ArgumentError)),
    };
    if data.len() > limit || (opcode == 1 && std::str::from_utf8(&data).is_err()) {
        return Err(make_error_2004(activation, Error2004Type::ArgumentError));
    }
    let state = socket.0.connection.borrow();
    let Some(connection) = &*state else {
        return Err(make_error_2002(activation));
    };
    connection
        .commands
        .try_send(WebSocketCommand::Message(opcode, data))
        .map_err(|_| make_error_2002(activation))?;
    Ok(Value::Undefined)
}

pub fn close_native<'gc>(
    activation: &mut Activation<'_, 'gc>,
    this: Value<'gc>,
    args: FunctionArgs<'_, 'gc>,
) -> Result<Value<'gc>, Error<'gc>> {
    let socket = this.as_object().unwrap().as_web_socket().unwrap();
    let code = args.get_u32(0);
    if !matches!(code, 1000..=1003 | 1007..=1014 | 3000..=4999) {
        return Err(make_error_2004(activation, Error2004Type::ArgumentError));
    }
    if let Some(connection) = socket.0.connection.take() {
        let _ = connection
            .commands
            .try_send(WebSocketCommand::Close(code as u16));
    }
    Ok(Value::Undefined)
}

pub fn poll_native<'gc>(
    activation: &mut Activation<'_, 'gc>,
    this: Value<'gc>,
    _args: FunctionArgs<'_, 'gc>,
) -> Result<Value<'gc>, Error<'gc>> {
    let socket = this.as_object().unwrap().as_web_socket().unwrap();
    let Some(read_result) = socket
        .0
        .connection
        .borrow()
        .as_ref()
        .map(|connection| connection.events.try_recv())
    else {
        return Ok(Value::Null);
    };
    let event = match read_result {
        Ok(event) => event,
        Err(async_channel::TryRecvError::Empty) => return Ok(Value::Null),
        Err(async_channel::TryRecvError::Closed) => WebSocketEvent::Closed(1006),
    };
    let (kind, value, extra) = match event {
        WebSocketEvent::Connected(protocol) => {
            let value = protocol.map_or(Value::Null, |value| {
                AvmString::new_utf8(activation.gc(), value).into()
            });
            (0, value, Value::Undefined)
        }
        WebSocketEvent::Message(opcode, data) => {
            let bytes = ByteArrayStorage::from_vec(activation.context, data);
            let object = ByteArrayObject::from_storage(activation.context, bytes);
            (1, opcode.into(), object.into())
        }
        WebSocketEvent::Closed(code) => (2, i32::from(code).into(), Value::Undefined),
        WebSocketEvent::IoError(message) => (
            3,
            AvmString::new_utf8(activation.gc(), message).into(),
            Value::Undefined,
        ),
        WebSocketEvent::SecurityError(message) => (
            4,
            AvmString::new_utf8(activation.gc(), message).into(),
            Value::Undefined,
        ),
        WebSocketEvent::CertificateError(message) => (
            5,
            AvmString::new_utf8(activation.gc(), message).into(),
            Value::Undefined,
        ),
    };
    if kind >= 2 {
        socket.0.connection.take();
    }
    Ok(ArrayObject::from_storage(
        activation.context,
        ArrayStorage::from_iter([kind.into(), value, extra]),
    )
    .into())
}
