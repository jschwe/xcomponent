//! napi entry points for registering XComponent callbacks from the module
//! init function.

#[derive(Debug)]
pub enum RegisterCallbackError {
    XcomponentPropertyMissing(String),
    UnwrapXComponentFailed(i32),
    RegisterCallbackFailed(i32),
}

impl From<RegisterCallbackError> for String {
    fn from(value: RegisterCallbackError) -> Self {
        format!("{value:?}")
    }
}

/// Errors returned by [`register`](crate::register).
#[derive(Debug)]
pub enum RegisterError {
    XcomponentPropertyMissing(String),
    UnwrapXComponentFailed(i32),
    Attach(crate::AttachError),
}

impl From<RegisterError> for String {
    fn from(value: RegisterError) -> Self {
        format!("{value:?}")
    }
}

/// Unwraps the raw `OH_NativeXComponent` pointer from the
/// `__NATIVE_XCOMPONENT_OBJ__` property of the module `exports` object.
#[cfg(target_env = "ohos")]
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
/// # #[cfg(target_env = "ohos")]
/// # mod example {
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
#[cfg(target_env = "ohos")]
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
/// # #[cfg(target_env = "ohos")]
/// # mod example {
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
#[cfg(target_env = "ohos")]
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
