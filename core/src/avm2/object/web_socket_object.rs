use crate::avm2::object::script_object::ScriptObjectData;
use crate::avm2::object::{ClassObject, Object, TObject};
use crate::avm2::{Activation, Error};
use crate::websocket::WebSocketConnection;
use gc_arena::{Collect, Gc, GcWeak};
use ruffle_common::utils::HasPrefixField;
use std::cell::RefCell;
use std::fmt;

pub fn web_socket_allocator<'gc>(
    class: ClassObject<'gc>,
    activation: &mut Activation<'_, 'gc>,
) -> Result<Object<'gc>, Error<'gc>> {
    Ok(WebSocketObject(Gc::new(
        activation.gc(),
        WebSocketObjectData {
            base: ScriptObjectData::new(class),
            connection: RefCell::new(None),
        },
    ))
    .into())
}

#[derive(Clone, Collect, Copy)]
#[collect(no_drop)]
pub struct WebSocketObject<'gc>(pub Gc<'gc, WebSocketObjectData<'gc>>);

#[derive(Clone, Collect, Copy, Debug)]
#[collect(no_drop)]
pub struct WebSocketObjectWeak<'gc>(pub GcWeak<'gc, WebSocketObjectData<'gc>>);

impl<'gc> TObject<'gc> for WebSocketObject<'gc> {
    fn gc_base(&self) -> Gc<'gc, ScriptObjectData<'gc>> {
        HasPrefixField::as_prefix_gc(self.0)
    }
}

impl fmt::Debug for WebSocketObject<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebSocketObject")
            .field("ptr", &Gc::as_ptr(self.0))
            .finish()
    }
}

#[derive(Collect, HasPrefixField)]
#[collect(no_drop)]
#[repr(C, align(8))]
pub struct WebSocketObjectData<'gc> {
    base: ScriptObjectData<'gc>,
    // These channels only contain owned Rust values, without AVM references.
    #[collect(require_static)]
    pub connection: RefCell<Option<WebSocketConnection>>,
}
