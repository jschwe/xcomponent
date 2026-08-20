//! Platform-facing layer: the extern "C" trampolines registered with the
//! native XComponent, and the callback registration itself.

use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::ptr::NonNull;
use std::sync::Arc;

use ohos_sys_opaque_types::OHNativeWindow;
use xcomponent_sys::{
    OH_NativeXComponent, OH_NativeXComponent_Callback, OH_NativeXComponent_GetKeyEvent,
    OH_NativeXComponent_GetTouchEvent, OH_NativeXComponent_KeyEvent,
    OH_NativeXComponent_RegisterBlurEventCallback, OH_NativeXComponent_RegisterCallback,
    OH_NativeXComponent_RegisterFocusEventCallback, OH_NativeXComponent_RegisterKeyEventCallback,
    OH_NativeXComponent_TouchEvent,
};

use crate::log::{error, warn};
use crate::{
    AttachError, KeyEvent, Size, XComponent, XComponentHandler, XComponentInstanceId, registry,
};

// Shared by all instances. Also satisfies the empirical requirement that the
// struct passed to `OH_NativeXComponent_RegisterCallback` stays alive after
// registration returns.
static CALLBACKS: OH_NativeXComponent_Callback = OH_NativeXComponent_Callback {
    OnSurfaceCreated: Some(on_surface_created),
    OnSurfaceChanged: Some(on_surface_changed),
    OnSurfaceDestroyed: Some(on_surface_destroyed),
    DispatchTouchEvent: Some(on_touch_event),
};

/// Attaches `handler` to a raw `OH_NativeXComponent` pointer.
///
/// Escape hatch for embedders that obtained the raw pointer some other way;
/// most embedders should use [`register`](crate::register) instead. Registers
/// the surface/touch, focus, blur and key event callbacks. The instance is
/// deregistered automatically after `OnSurfaceDestroyed`.
///
/// # Safety
///
/// `raw` must be a live `OH_NativeXComponent` pointer, valid until its
/// `OnSurfaceDestroyed` callback has fired.
pub unsafe fn attach_raw(
    raw: *mut OH_NativeXComponent,
    handler: Arc<dyn XComponentHandler>,
) -> Result<XComponentInstanceId, AttachError> {
    let Some(component) = NonNull::new(raw) else {
        return Err(AttachError::Null);
    };
    let addr = component.as_ptr() as usize;
    // The entry must exist before the native callbacks are registered: the
    // platform may invoke them as soon as registration succeeds.
    let instance_id =
        registry::insert(addr, handler).map_err(|_| AttachError::AlreadyRegistered)?;
    if let Err(e) = register_native_callbacks(component) {
        registry::remove(addr);
        return Err(e);
    }
    Ok(instance_id)
}

fn register_native_callbacks(component: NonNull<OH_NativeXComponent>) -> Result<(), AttachError> {
    // SAFETY: `component` is live (precondition of `attach_raw`). `CALLBACKS`
    // is a static and never mutated by the platform.
    let res = unsafe {
        OH_NativeXComponent_RegisterCallback(component.as_ptr(), &CALLBACKS as *const _ as *mut _)
    };
    if res != 0 {
        return Err(AttachError::RegisterCallback(res));
    }
    let res = unsafe {
        OH_NativeXComponent_RegisterFocusEventCallback(component.as_ptr(), Some(on_focus))
    };
    if res != 0 {
        return Err(AttachError::RegisterFocusEvent(res));
    }
    let res = unsafe {
        OH_NativeXComponent_RegisterKeyEventCallback(component.as_ptr(), Some(on_key_event))
    };
    if res != 0 {
        return Err(AttachError::RegisterKeyEvent(res));
    }
    let res =
        unsafe { OH_NativeXComponent_RegisterBlurEventCallback(component.as_ptr(), Some(on_blur)) };
    if res != 0 {
        return Err(AttachError::RegisterBlurEvent(res));
    }
    Ok(())
}

fn component_window(
    component: *mut OH_NativeXComponent,
    window: *mut c_void,
    callback: &str,
) -> Option<(NonNull<OH_NativeXComponent>, NonNull<OHNativeWindow>)> {
    match (NonNull::new(component), NonNull::new(window.cast())) {
        (Some(component), Some(window)) => Some((component, window)),
        _ => {
            warn!("Ignoring {callback} with null component or window");
            None
        }
    }
}

extern "C" fn on_surface_created(component: *mut OH_NativeXComponent, window: *mut c_void) {
    if let Some((component, window)) = component_window(component, window, "OnSurfaceCreated") {
        registry::surface_created(component, window);
    }
}

extern "C" fn on_surface_changed(component: *mut OH_NativeXComponent, window: *mut c_void) {
    if let Some((component, window)) = component_window(component, window, "OnSurfaceChanged") {
        registry::surface_changed(component, window);
    }
}

extern "C" fn on_surface_destroyed(component: *mut OH_NativeXComponent, window: *mut c_void) {
    if let Some((component, window)) = component_window(component, window, "OnSurfaceDestroyed") {
        registry::surface_destroyed(component, window);
    }
}

extern "C" fn on_touch_event(component: *mut OH_NativeXComponent, window: *mut c_void) {
    let Some((component, window)) = component_window(component, window, "DispatchTouchEvent")
    else {
        return;
    };
    let mut event = MaybeUninit::<OH_NativeXComponent_TouchEvent>::uninit();
    // SAFETY: component and window come from the callback; the out-pointer
    // points to a local of the correct type.
    let res = unsafe {
        OH_NativeXComponent_GetTouchEvent(
            component.as_ptr(),
            window.as_ptr().cast(),
            event.as_mut_ptr(),
        )
    };
    if res != 0 {
        error!("OH_NativeXComponent_GetTouchEvent failed with {res}");
        return;
    }
    // SAFETY: initialized by the successful GetTouchEvent call above.
    registry::touch_event(component, window, unsafe { event.assume_init() });
}

extern "C" fn on_key_event(component: *mut OH_NativeXComponent, window: *mut c_void) {
    let Some((component, window)) = component_window(component, window, "KeyEvent") else {
        return;
    };
    let mut event: *mut OH_NativeXComponent_KeyEvent = core::ptr::null_mut();
    // SAFETY: component comes from the callback.
    let res = unsafe { OH_NativeXComponent_GetKeyEvent(component.as_ptr(), &mut event) };
    if res != 0 {
        error!("OH_NativeXComponent_GetKeyEvent failed with {res}");
        return;
    }
    let Some(event) = NonNull::new(event) else {
        error!("OH_NativeXComponent_GetKeyEvent returned a null event");
        return;
    };
    #[cfg(not(feature = "keyboard"))]
    registry::key_event(component, window, event);
    #[cfg(feature = "keyboard")]
    registry::key_event(component, window, event, || poll_key_decode_input(event));
}

/// Polls action, key code, modifier bits and lock states for the decode step.
///
/// A failed action or key code read aborts decoding; failed modifier or lock
/// state reads default to false with a single warning.
#[cfg(feature = "keyboard")]
fn poll_key_decode_input(
    event: NonNull<OH_NativeXComponent_KeyEvent>,
) -> Option<registry::KeyDecodeInput> {
    use xcomponent_sys::keyboard_types_compat::ModifierState;

    // `ArkUI_ModifierKeyName` bits; the enum has no Meta bit.
    const MODIFIER_KEY_CTRL: u64 = 1 << 0;
    const MODIFIER_KEY_SHIFT: u64 = 1 << 1;
    const MODIFIER_KEY_ALT: u64 = 1 << 2;

    let key_event = crate::KeyEvent::from_raw(event);
    let action = key_event
        .action()
        .inspect_err(|res| {
            warn!("Skipping decoded key event: GetKeyEventAction failed with {res}");
        })
        .ok()?;
    let code = key_event
        .code()
        .inspect_err(|res| {
            warn!("Skipping decoded key event: GetKeyEventCode failed with {res}");
        })
        .ok()?;
    let mut poll_failed = false;
    let modifier_keys = key_event.modifier_key_states().unwrap_or_else(|_| {
        poll_failed = true;
        0
    });
    let mut lock_state = |value: Result<bool, i32>| {
        value.unwrap_or_else(|_| {
            poll_failed = true;
            false
        })
    };
    let caps_lock = lock_state(key_event.caps_lock());
    let num_lock = lock_state(key_event.num_lock());
    let scroll_lock = lock_state(key_event.scroll_lock());
    if poll_failed {
        warn!("Polling modifier/lock key states failed (partially); defaulting to unset");
    }
    let modifiers = ModifierState {
        shift: modifier_keys & MODIFIER_KEY_SHIFT != 0,
        ctrl: modifier_keys & MODIFIER_KEY_CTRL != 0,
        alt: modifier_keys & MODIFIER_KEY_ALT != 0,
        // No Meta bit in `ArkUI_ModifierKeyName`; the converter tracks Meta
        // from key transitions instead.
        meta: None,
        caps_lock,
        num_lock,
        scroll_lock,
    };
    Some((action, code, modifiers))
}

extern "C" fn on_focus(component: *mut OH_NativeXComponent, window: *mut c_void) {
    if let Some((component, window)) = component_window(component, window, "FocusEvent") {
        registry::focus(component, window);
    }
}

extern "C" fn on_blur(component: *mut OH_NativeXComponent, window: *mut c_void) {
    if let Some((component, window)) = component_window(component, window, "BlurEvent") {
        registry::blur(component, window);
    }
}

#[cfg_attr(docsrs, doc(cfg(target_env = "ohos")))]
impl XComponent<'_> {
    pub fn get_touch_event(&self) -> Result<OH_NativeXComponent_TouchEvent, i32> {
        use core::mem::MaybeUninit;

        use crate::log::error;
        let touch_event = unsafe {
            let mut touch_event: MaybeUninit<OH_NativeXComponent_TouchEvent> =
                MaybeUninit::uninit();
            let res = xcomponent_sys::OH_NativeXComponent_GetTouchEvent(
                self.raw(),
                self.native_window().as_ptr().cast(),
                touch_event.as_mut_ptr(),
            );
            if res != 0 {
                error!("OH_NativeXComponent_GetTouchEvent failed with {res}");
                return Err(res);
            }
            touch_event.assume_init()
        };

        Ok(touch_event)
    }

    /// Returns the size of the XComponent
    pub fn size(&self) -> Size {
        let mut width: u64 = 0;
        let mut height: u64 = 0;
        let res = unsafe {
            xcomponent_sys::OH_NativeXComponent_GetXComponentSize(
                self.raw(),
                self.native_window().as_ptr() as *const c_void,
                &mut width as *mut _,
                &mut height as *mut _,
            )
        };
        assert_eq!(res, 0, "OH_NativeXComponent_GetXComponentSize failed");
        Size {
            width,
            height,
            _opaque: [],
        }
    }
}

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

#[cfg(feature = "register")]
mod napi {
    use crate::{RegisterCallbackError, RegisterError};

    /// Unwraps the raw `OH_NativeXComponent` pointer from the
    /// `__NATIVE_XCOMPONENT_OBJ__` property of the module `exports` object.
    fn unwrap_native_xcomponent(
        exports: &napi_ohos::bindgen_prelude::Object,
        env: &napi_ohos::Env,
    ) -> Result<*mut xcomponent_sys::OH_NativeXComponent, RegisterError> {
        use core::ffi::c_void;

        use napi_ohos::JsValue;
        use napi_ohos::bindgen_prelude::{JsObjectValue, Object};
        use xcomponent_sys::{OH_NATIVE_XCOMPONENT_OBJ, OH_NativeXComponent};

        let xcomponent_js_object = exports
            .get_c_named_property::<Object>(OH_NATIVE_XCOMPONENT_OBJ)
            .map_err(|e| RegisterError::XcomponentPropertyMissing(e.to_string()))?;
        let raw = xcomponent_js_object.raw();
        let raw_env = env.raw();
        let mut native_xcomponent: *mut OH_NativeXComponent = core::ptr::null_mut();
        let res = unsafe {
            napi_ohos::sys::napi_unwrap(
                raw_env,
                raw,
                &mut native_xcomponent as *mut *mut OH_NativeXComponent as *mut *mut c_void,
            )
        };
        if res != 0 {
            return Err(RegisterError::UnwrapXComponentFailed(res));
        }
        Ok(native_xcomponent)
    }

    /// Registers `handler` for the XComponent instance owning this napi module
    /// init.
    ///
    /// Call from the napi module init function; each ArkTS `XComponent` instance
    /// using this library triggers the init with a fresh `exports` object carrying
    /// `__NATIVE_XCOMPONENT_OBJ__`. Registers the surface/touch, focus, blur and
    /// key event callbacks. The returned [`XComponentInstanceId`] identifies this
    /// instance in all later [`XComponentHandler`] callbacks; the instance is
    /// deregistered automatically after `OnSurfaceDestroyed`.
    ///
    /// ## Example:
    ///
    /// ```
    /// # /// # mod example {
    /// use std::sync::Arc;
    /// use core::ptr::NonNull;
    /// use napi_ohos::{Env, bindgen_prelude::Object};
    /// use xcomponent::{OHNativeWindow, XComponent, XComponentHandler};
    ///
    /// struct MyHandler;
    ///
    /// impl XComponentHandler for MyHandler {
    ///     fn on_surface_created(&self, xc: &XComponent, window: NonNull<OHNativeWindow>) {
    ///         // start rendering into `window` ...
    ///     }
    /// }
    ///
    /// // use napi_derive_ohos::module_exports;
    /// // #[module_exports]
    /// fn init(exports: Object, env: Env) -> napi_ohos::Result<()> {
    ///     let instance_id = xcomponent::register(&exports, &env, Arc::new(MyHandler))
    ///         .map_err(|e| napi_ohos::Error::from_reason(String::from(e)))?;
    ///     Ok(())
    /// }
    /// # }
    /// ```
    ///
    /// [`XComponentInstanceId`]: crate::XComponentInstanceId
    /// [`XComponentHandler`]: crate::XComponentHandler
    #[cfg_attr(docsrs, doc(cfg(feature = "register")))]
    pub fn register(
        exports: &napi_ohos::bindgen_prelude::Object,
        env: &napi_ohos::Env,
        handler: std::sync::Arc<dyn crate::XComponentHandler>,
    ) -> Result<crate::XComponentInstanceId, RegisterError> {
        let native_xcomponent = unwrap_native_xcomponent(exports, env)?;
        // SAFETY: the pointer was just unwrapped from the live
        // `__NATIVE_XCOMPONENT_OBJ__` of this module init.
        unsafe { crate::attach_raw(native_xcomponent, handler) }.map_err(RegisterError::Attach)
    }

    /// Register callbacks for the XComponent
    ///
    /// Low-level alternative to [`register`] for embedders that bring their own
    /// `extern "C"` callbacks. This function is intended to be called from the
    /// module init function (See Example below).
    /// We currently require the `callbacks` parameter to have a static lifetime, since despite
    /// contrary documentation `OH_NativeXComponent_RegisterCallback` seems to use the address of
    /// `callback` after it has returned.
    ///
    ///
    ///
    ///
    /// ## Example:
    ///
    /// ```
    /// # /// # mod example {
    /// # use core::ffi::c_void;
    /// # use log::info;
    /// # use napi_ohos::{Env, bindgen_prelude::Object};
    /// # use xcomponent_sys::{OH_NativeXComponent, OH_NativeXComponent_Callback};
    /// // use napi_derive_ohos::module_exports;
    /// // #[module_exports]
    /// fn init(exports: Object, env: Env) -> napi_ohos::Result<()> {
    ///     xcomponent::register_xcomponent_callbacks(&exports, &env, &XC_CALLBACKS)
    ///         .expect("Registering Callback failed.");
    ///     Ok(())
    /// }
    ///
    /// static XC_CALLBACKS: OH_NativeXComponent_Callback = OH_NativeXComponent_Callback {
    ///     OnSurfaceCreated: Some(on_surface_created_cb),
    ///     OnSurfaceChanged: Some(on_surface_changed_cb),
    ///     OnSurfaceDestroyed: Some(on_surface_destroyed_cb),
    ///     DispatchTouchEvent: Some(on_dispatch_touch_event_cb),
    /// };
    ///
    /// // Note: `pub` attribute or `#[no_mangle]` are NOT required, since we just register the function
    /// // pointer.
    /// extern "C" fn on_surface_created_cb(xcomponent: *mut OH_NativeXComponent, window: *mut c_void) {
    ///     info!("on_surface_created_cb");
    /// }
    /// extern "C" fn on_surface_changed_cb(xcomponent: *mut OH_NativeXComponent, window: *mut c_void) {
    ///     info!("on_surface_changed_cb");
    /// }
    /// extern "C" fn on_surface_destroyed_cb(xcomponent: *mut OH_NativeXComponent, window: *mut c_void) {
    ///     info!("on_surface_destroyed_cb");
    /// }
    /// extern "C" fn on_dispatch_touch_event_cb(xcomponent: *mut OH_NativeXComponent, window: *mut c_void) {
    ///     info!("on_dispatch_touch_event_cb");
    /// }
    /// # }
    /// ```
    #[cfg_attr(docsrs, doc(cfg(feature = "register")))]
    pub fn register_xcomponent_callbacks(
        exports: &napi_ohos::bindgen_prelude::Object,
        env: &napi_ohos::Env,
        callbacks: &'static xcomponent_sys::OH_NativeXComponent_Callback,
    ) -> Result<(), RegisterCallbackError> {
        use xcomponent_sys::OH_NativeXComponent_RegisterCallback;

        let native_xcomponent = unwrap_native_xcomponent(exports, env).map_err(|e| match e {
            RegisterError::XcomponentPropertyMissing(reason) => {
                RegisterCallbackError::XcomponentPropertyMissing(reason)
            }
            RegisterError::UnwrapXComponentFailed(status) => {
                RegisterCallbackError::UnwrapXComponentFailed(status)
            }
            RegisterError::Attach(_) => unreachable!(),
        })?;
        let res =
            // Note: The register function seems to offload the work to some other thread and return early.
            // so the CBs need to live longer than this function ....
            // SAFETY: `OH_NativeXComponent_RegisterCallback` will not mutate `callbacks`.
            unsafe { OH_NativeXComponent_RegisterCallback(native_xcomponent, callbacks as *const _ as *mut _) };
        if res != 0 {
            return Err(RegisterCallbackError::RegisterCallbackFailed(res));
        }
        Ok(())
    }
}
#[cfg(feature = "register")]
pub use napi::{register, register_xcomponent_callbacks};
