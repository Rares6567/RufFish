//! Virtual AIR application storage backed by the player's scoped storage backend.

use crate::avm2::bytearray::ByteArrayStorage;
use crate::avm2::error::{Error2004Type, make_error_2004};
use crate::avm2::function::FunctionArgs;
use crate::avm2::object::ByteArrayObject;
use crate::avm2::parameters::ParametersExt;
use crate::avm2::{Activation, Error, Value};
use std::fmt::Write;
use url::Url;

const MAX_FILE_SIZE: usize = 32 * 1024 * 1024;

fn storage_key(path: &str, movie_url: &str) -> Option<String> {
    if path.is_empty()
        || path.len() > 1024
        || path.contains(['\\', ':', '\0'])
        || path
            .split('/')
            .any(|part| matches!(part, "" | "." | "..") || part.len() > 80)
    {
        return None;
    }
    let mut movie = Url::parse(movie_url).ok()?;
    if movie.scheme() != "file" {
        return None;
    }
    movie.set_query(None);
    movie.set_fragment(None);
    let mut key = String::from("@air-app-storage-v1");
    // Encode the whole URL, including its scheme and origin, into path-safe components.
    for chunk in movie.as_str().as_bytes().chunks(80) {
        key.push('/');
        for byte in chunk {
            write!(key, "{byte:02x}").ok()?;
        }
    }
    key.push_str("/files/");
    // Encode each individual component so OS path quirks cannot alias another file.
    for byte in path.bytes() {
        if byte == b'/' {
            key.push('/');
        } else if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_') {
            key.push(char::from(byte));
        } else {
            write!(key, "%{byte:02x}").ok()?;
        }
    }
    Some(key)
}

fn key_arg<'gc>(
    activation: &mut Activation<'_, 'gc>,
    args: FunctionArgs<'_, 'gc>,
    index: usize,
) -> Result<String, Error<'gc>> {
    let path = args.get_string(activation, index);
    let avm = activation.avm2();
    let caller = avm
        .call_stack()
        .borrow()
        .caller_movie_outside(avm.playerglobals_domain());
    let root = *activation.context.root_swf;
    if caller != Some(root) {
        return Err(make_error_2004(activation, Error2004Type::ArgumentError));
    }
    storage_key(&path.to_utf8_lossy(), root.url())
        .ok_or_else(|| make_error_2004(activation, Error2004Type::ArgumentError))
}

pub fn storage_size<'gc>(
    activation: &mut Activation<'_, 'gc>,
    _this: Value<'gc>,
    args: FunctionArgs<'_, 'gc>,
) -> Result<Value<'gc>, Error<'gc>> {
    let key = key_arg(activation, args, 0)?;
    let size = activation
        .context
        .storage
        .get_size(&key)
        .map_or(-1.0, |size| size as f64);
    Ok(size.into())
}

pub fn read_storage<'gc>(
    activation: &mut Activation<'_, 'gc>,
    _this: Value<'gc>,
    args: FunctionArgs<'_, 'gc>,
) -> Result<Value<'gc>, Error<'gc>> {
    let key = key_arg(activation, args, 0)?;
    if let Some(size) = activation.context.storage.get_size(&key) {
        if size > MAX_FILE_SIZE {
            return Err(make_error_2004(activation, Error2004Type::ArgumentError));
        }
    } else {
        return Ok(Value::Null);
    }
    if let Some(data) = activation.context.storage.get(&key) {
        if data.len() > MAX_FILE_SIZE {
            return Err(make_error_2004(activation, Error2004Type::ArgumentError));
        }
        let bytes = ByteArrayStorage::from_vec(activation.context, data);
        Ok(ByteArrayObject::from_storage(activation.context, bytes).into())
    } else {
        Ok(Value::Null)
    }
}

pub fn write_storage<'gc>(
    activation: &mut Activation<'_, 'gc>,
    _this: Value<'gc>,
    args: FunctionArgs<'_, 'gc>,
) -> Result<Value<'gc>, Error<'gc>> {
    let key = key_arg(activation, args, 0)?;
    let object = args.get_object(activation, 1, "data")?;
    let data = object.as_bytearray().unwrap();
    if data.bytes().len() > MAX_FILE_SIZE {
        return Err(make_error_2004(activation, Error2004Type::ArgumentError));
    }
    Ok(activation.context.storage.put(&key, data.bytes()).into())
}

pub fn move_storage<'gc>(
    activation: &mut Activation<'_, 'gc>,
    _this: Value<'gc>,
    args: FunctionArgs<'_, 'gc>,
) -> Result<Value<'gc>, Error<'gc>> {
    let from = key_arg(activation, args, 0)?;
    let to = key_arg(activation, args, 1)?;
    let storage = &mut activation.context.storage;
    if from == to || !args.get_bool(2) && storage.get_size(&to).is_some() {
        return Ok(false.into());
    }
    let Some(value) = storage.get(&from) else {
        return Ok(false.into());
    };
    if value.len() > MAX_FILE_SIZE || !storage.put(&to, &value) {
        return Ok(false.into());
    }
    storage.remove_key(&from);
    Ok(true.into())
}
