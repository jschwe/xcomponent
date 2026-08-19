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

#[cfg(target_env = "ohos")]
#[cfg_attr(docsrs, doc(cfg(target_env = "ohos")))]
impl KeyEvent<'_> {
    /// Returns the action (up / down) of the key event.
    pub fn action(&self) -> Result<xcomponent_sys::OH_NativeXComponent_KeyAction, i32> {
        let mut action =
            xcomponent_sys::OH_NativeXComponent_KeyAction::OH_NATIVEXCOMPONENT_KEY_ACTION_UNKNOWN;
        let res = unsafe {
            xcomponent_sys::OH_NativeXComponent_GetKeyEventAction(self.raw(), &mut action)
        };
        if res == 0 { Ok(action) } else { Err(res) }
    }

    /// Returns the key code of the key event.
    pub fn code(&self) -> Result<xcomponent_sys::OH_NativeXComponent_KeyCode, i32> {
        let mut code = xcomponent_sys::OH_NativeXComponent_KeyCode::KEY_UNKNOWN;
        let res =
            unsafe { xcomponent_sys::OH_NativeXComponent_GetKeyEventCode(self.raw(), &mut code) };
        if res == 0 { Ok(code) } else { Err(res) }
    }

    /// Returns the input source type of the key event.
    pub fn source_type(&self) -> Result<xcomponent_sys::OH_NativeXComponent_EventSourceType, i32> {
        let mut source_type = xcomponent_sys::OH_NativeXComponent_EventSourceType::OH_NATIVEXCOMPONENT_SOURCE_TYPE_UNKNOWN;
        let res = unsafe {
            xcomponent_sys::OH_NativeXComponent_GetKeyEventSourceType(self.raw(), &mut source_type)
        };
        if res == 0 { Ok(source_type) } else { Err(res) }
    }

    /// Returns the device id of the key event.
    pub fn device_id(&self) -> Result<i64, i32> {
        let mut device_id = 0;
        let res = unsafe {
            xcomponent_sys::OH_NativeXComponent_GetKeyEventDeviceId(self.raw(), &mut device_id)
        };
        if res == 0 { Ok(device_id) } else { Err(res) }
    }

    /// Returns the timestamp of the key event.
    pub fn timestamp(&self) -> Result<i64, i32> {
        let mut timestamp = 0;
        let res = unsafe {
            xcomponent_sys::OH_NativeXComponent_GetKeyEventTimestamp(self.raw(), &mut timestamp)
        };
        if res == 0 { Ok(timestamp) } else { Err(res) }
    }
}

#[cfg(target_env = "ohos")]
#[cfg_attr(docsrs, doc(cfg(target_env = "ohos")))]
impl KeyEvent<'_> {
    /// Returns the pressed modifier keys as [`ArkUI_ModifierKeyName`] bits.
    ///
    /// [`ArkUI_ModifierKeyName`]: https://docs.openharmony.cn/pages/v5.0/en/application-dev/reference/apis-arkui/_ark_u_i___native_module.md
    pub fn modifier_key_states(&self) -> Result<u64, i32> {
        let mut keys = 0;
        let res = unsafe {
            xcomponent_sys::OH_NativeXComponent_GetKeyEventModifierKeyStates(self.raw(), &mut keys)
        };
        if res == 0 { Ok(keys) } else { Err(res) }
    }

    /// Returns whether Caps Lock was on.
    pub fn caps_lock(&self) -> Result<bool, i32> {
        let mut on = false;
        let res = unsafe {
            xcomponent_sys::OH_NativeXComponent_GetKeyEventCapsLockState(self.raw(), &mut on)
        };
        if res == 0 { Ok(on) } else { Err(res) }
    }

    /// Returns whether Num Lock was on.
    pub fn num_lock(&self) -> Result<bool, i32> {
        let mut on = false;
        let res = unsafe {
            xcomponent_sys::OH_NativeXComponent_GetKeyEventNumLockState(self.raw(), &mut on)
        };
        if res == 0 { Ok(on) } else { Err(res) }
    }

    /// Returns whether Scroll Lock was on.
    pub fn scroll_lock(&self) -> Result<bool, i32> {
        let mut on = false;
        let res = unsafe {
            xcomponent_sys::OH_NativeXComponent_GetKeyEventScrollLockState(self.raw(), &mut on)
        };
        if res == 0 { Ok(on) } else { Err(res) }
    }
}
