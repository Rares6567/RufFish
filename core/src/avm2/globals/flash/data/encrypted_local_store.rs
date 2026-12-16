use crate::avm2::bytearray::ByteArrayStorage;
use crate::avm2::error::{Error2004Type, make_error_2004};
use crate::avm2::function::FunctionArgs;
use crate::avm2::object::ByteArrayObject;
use crate::avm2::parameters::ParametersExt;
use crate::avm2::{Activation, Error, Value};
use std::collections::BTreeMap;
use std::fmt::Write;
use url::Url;

const STORE_MAGIC: &[u8; 4] = b"ELS1";
const MAX_STORE_SIZE: usize = 10 * 1024 * 1024;

fn storage_key(movie_url: &str) -> Option<String> {
    let mut movie = Url::parse(movie_url).ok()?;
    if movie.scheme() != "file" {
        return None;
    }
    movie.set_query(None);
    movie.set_fragment(None);
    let mut key = String::from("@air-els-v1");
    for chunk in movie.as_str().as_bytes().chunks(80) {
        key.push('/');
        for byte in chunk {
            write!(key, "{byte:02x}").ok()?;
        }
    }
    key.push_str("/store");
    Some(key)
}

fn caller_store_key<'gc>(activation: &mut Activation<'_, 'gc>) -> Option<String> {
    let avm = activation.avm2();
    let caller = avm
        .call_stack()
        .borrow()
        .caller_movie_outside(avm.playerglobals_domain());
    let root = *activation.context.root_swf;
    if caller != Some(root) {
        return None;
    }
    storage_key(root.url())
}

fn require_store_key<'gc>(activation: &mut Activation<'_, 'gc>) -> Result<String, Error<'gc>> {
    caller_store_key(activation)
        .ok_or_else(|| make_error_2004(activation, Error2004Type::ArgumentError))
}

fn require_name<'gc>(
    activation: &mut Activation<'_, 'gc>,
    args: FunctionArgs<'_, 'gc>,
) -> Result<String, Error<'gc>> {
    let Some(name) = args.try_get_string(0) else {
        return Err(make_error_2004(activation, Error2004Type::ArgumentError));
    };
    let name = name.to_utf8_lossy().into_owned();
    if name.is_empty() {
        return Err(make_error_2004(activation, Error2004Type::ArgumentError));
    }
    Ok(name)
}

fn decode_store(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut map = BTreeMap::new();
    if bytes.len() < 8 || &bytes[..4] != STORE_MAGIC {
        return map;
    }
    let count = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let mut cursor = 8;
    for _ in 0..count {
        if cursor + 4 > bytes.len() {
            break;
        }
        let key_len = u32::from_le_bytes(bytes[cursor..cursor + 4].try_into().unwrap()) as usize;
        cursor += 4;
        if cursor + key_len + 4 > bytes.len() {
            break;
        }
        let Ok(key) = std::str::from_utf8(&bytes[cursor..cursor + key_len]) else {
            break;
        };
        cursor += key_len;
        let val_len = u32::from_le_bytes(bytes[cursor..cursor + 4].try_into().unwrap()) as usize;
        cursor += 4;
        if cursor + val_len > bytes.len() {
            break;
        }
        map.insert(key.to_owned(), bytes[cursor..cursor + val_len].to_vec());
        cursor += val_len;
    }
    map
}

fn encode_store(map: &BTreeMap<String, Vec<u8>>) -> Option<Vec<u8>> {
    let count = u32::try_from(map.len()).ok()?;
    let mut out = Vec::with_capacity(8);
    out.extend_from_slice(STORE_MAGIC);
    out.extend_from_slice(&count.to_le_bytes());
    for (key, value) in map {
        let key_len = u32::try_from(key.len()).ok()?;
        let val_len = u32::try_from(value.len()).ok()?;
        let next_len = out.len().checked_add(8)?.checked_add(key.len())?.checked_add(value.len())?;
        if next_len > MAX_STORE_SIZE {
            return None;
        }
        out.extend_from_slice(&key_len.to_le_bytes());
        out.extend_from_slice(key.as_bytes());
        out.extend_from_slice(&val_len.to_le_bytes());
        out.extend_from_slice(value);
    }
    Some(out)
}

fn load_store(activation: &Activation<'_, '_>, key: &str) -> BTreeMap<String, Vec<u8>> {
    activation
        .context
        .storage
        .get(key)
        .map(|bytes| decode_store(&bytes))
        .unwrap_or_default()
}

pub fn get_is_supported<'gc>(
    activation: &mut Activation<'_, 'gc>,
    _this: Value<'gc>,
    _args: FunctionArgs<'_, 'gc>,
) -> Result<Value<'gc>, Error<'gc>> {
    Ok(caller_store_key(activation).is_some().into())
}

pub fn get_item<'gc>(
    activation: &mut Activation<'_, 'gc>,
    _this: Value<'gc>,
    args: FunctionArgs<'_, 'gc>,
) -> Result<Value<'gc>, Error<'gc>> {
    let name = require_name(activation, args)?;
    let key = require_store_key(activation)?;
    let Some(data) = load_store(activation, &key).remove(&name) else {
        return Ok(Value::Null);
    };
    let bytes = ByteArrayStorage::from_vec(activation.context, data);
    Ok(ByteArrayObject::from_storage(activation.context, bytes).into())
}

pub fn set_item<'gc>(
    activation: &mut Activation<'_, 'gc>,
    _this: Value<'gc>,
    args: FunctionArgs<'_, 'gc>,
) -> Result<Value<'gc>, Error<'gc>> {
    let name = require_name(activation, args)?;
    let Some(object) = args.try_get_object(1) else {
        return Err(make_error_2004(activation, Error2004Type::ArgumentError));
    };
    let data = object.as_bytearray().unwrap().bytes().to_vec();
    let key = require_store_key(activation)?;
    let mut map = load_store(activation, &key);
    map.insert(name, data);
    let encoded = encode_store(&map)
        .ok_or_else(|| make_error_2004(activation, Error2004Type::ArgumentError))?;
    activation.context.storage.put(&key, &encoded);
    Ok(Value::Undefined)
}

pub fn remove_item<'gc>(
    activation: &mut Activation<'_, 'gc>,
    _this: Value<'gc>,
    args: FunctionArgs<'_, 'gc>,
) -> Result<Value<'gc>, Error<'gc>> {
    let name = require_name(activation, args)?;
    let key = require_store_key(activation)?;
    let mut map = load_store(activation, &key);
    if map.remove(&name).is_some() {
        if map.is_empty() {
            activation.context.storage.remove_key(&key);
        } else if let Some(encoded) = encode_store(&map) {
            activation.context.storage.put(&key, &encoded);
        }
    }
    Ok(Value::Undefined)
}

pub fn reset<'gc>(
    activation: &mut Activation<'_, 'gc>,
    _this: Value<'gc>,
    _args: FunctionArgs<'_, 'gc>,
) -> Result<Value<'gc>, Error<'gc>> {
    let key = require_store_key(activation)?;
    activation.context.storage.remove_key(&key);
    Ok(Value::Undefined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_store_entries() {
        let mut map = BTreeMap::new();
        map.insert("user".to_owned(), b"alice".to_vec());
        map.insert("token".to_owned(), vec![0, 1, 2, 255]);
        let encoded = encode_store(&map).unwrap();
        assert_eq!(decode_store(&encoded), map);
    }

    #[test]
    fn decode_rejects_corrupt_header() {
        assert!(decode_store(b"NOPE1234").is_empty());
    }
}
