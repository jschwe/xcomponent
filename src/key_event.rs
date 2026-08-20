use core::marker::PhantomData;
use core::ptr::NonNull;

use xcomponent_sys::OH_NativeXComponent_KeyEvent;

/// Ephemeral view over the key event of the current key callback.
///
/// Only valid for the duration of the callback it was handed out in.
pub struct KeyEvent<'a> {
    raw: NonNull<OH_NativeXComponent_KeyEvent>,
    phantom: PhantomData<&'a mut OH_NativeXComponent_KeyEvent>,
}

impl KeyEvent<'_> {
    #[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
    pub(crate) fn from_raw(raw: NonNull<OH_NativeXComponent_KeyEvent>) -> Self {
        Self {
            raw,
            phantom: PhantomData,
        }
    }

    /// Returns the raw `OH_NativeXComponent_KeyEvent` pointer.
    pub fn raw(&self) -> *mut OH_NativeXComponent_KeyEvent {
        self.raw.as_ptr()
    }
}
