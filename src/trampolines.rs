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
use crate::{AttachError, XComponentHandler, XComponentInstanceId, registry};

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
    registry::key_event(component, window, event);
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
