//! An abstraction over the OpenHarmony [XComponent]
//!
//! The primary API is the [`XComponentHandler`] trait: implement it on a
//! (shared) handler object and register it with [`register`] from the napi
//! module init (feature `register`), or with [`attach_raw`] if you obtained
//! the raw `OH_NativeXComponent` pointer some other way. The crate registers
//! all native callbacks (surface lifecycle, touch, key, focus, blur), routes
//! them to the handler, and deregisters the instance automatically when its
//! surface is destroyed.
//!
//! ## Example
//! ```
//! # #[cfg(target_env = "ohos")]
//! # mod example {
//! use core::ffi::c_void;
//! use xcomponent_sys::OH_NativeXComponent;
//!
//! pub extern "C" fn on_surface_created_cb(xcomponent: *mut OH_NativeXComponent, window: *mut c_void) {
//!     let xc = xcomponent::XComponent::new(xcomponent, window).expect("Invalid XC");
//!     let size = xc.size();
//!     // do something with the xcomponent ...
//! }
//!
//! pub extern "C" fn on_dispatch_touch_event_cb(
//!     component: *mut OH_NativeXComponent,
//!     window: *mut c_void,
//! ) {
//!      let xc = xcomponent::XComponent::new(component, window).unwrap();
//!      let touch_event = xc.get_touch_event().unwrap();
//!      // Handle the touch event ....
//! }
//! # }
//! ```
//!
//! ## Features
//!
//! * log: Outputs error and diagnostic messages via the `log` crate if enabled.
//! * register: Add [`register`] and [`register_xcomponent_callbacks`] to register XComponent
//!   callbacks from a napi module init function.
//! * keyboard: Decode key events into [`keyboard_types::KeyboardEvent`] values delivered via
//!   `XComponentHandler::on_decoded_key_event`. Requires OpenHarmony API level 20.
//! * api-11 ... api-23: Forwarded to the corresponding `xcomponent-sys` API-level features.
//!
//! [XComponent]: https://gitee.com/openharmony/docs/blob/master/zh-cn/application-dev/ui/napi-xcomponent-guidelines.md
#![cfg_attr(docsrs, feature(doc_cfg))]

use core::{ffi::c_void, marker::PhantomData, ptr::NonNull};

use xcomponent_sys::OH_NativeXComponent;
#[cfg(target_env = "ohos")]
use xcomponent_sys::OH_NativeXComponent_TouchEvent;

#[cfg(feature = "keyboard")]
#[cfg_attr(docsrs, doc(cfg(feature = "keyboard")))]
pub use keyboard_types;
pub use ohos_sys_opaque_types::OHNativeWindow;
pub use xcomponent_sys;

mod handler;
mod key_event;
mod log;
#[cfg(feature = "register")]
mod register;
mod registry;
#[cfg(target_env = "ohos")]
mod trampolines;

pub use handler::XComponentHandler;
pub use key_event::KeyEvent;
#[cfg(feature = "register")]
#[cfg_attr(docsrs, doc(cfg(feature = "register")))]
pub use register::{RegisterCallbackError, RegisterError};
#[cfg(all(feature = "register", target_env = "ohos"))]
#[cfg_attr(docsrs, doc(cfg(feature = "register")))]
pub use register::{register, register_xcomponent_callbacks};
#[cfg(target_env = "ohos")]
#[cfg_attr(docsrs, doc(cfg(target_env = "ohos")))]
pub use trampolines::attach_raw;

/// Crate-assigned identity of a registered XComponent instance.
///
/// Assigned from a monotonically increasing counter at registration and never
/// reused, unlike the component pointer address. Suitable as a key in embedder
/// maps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct XComponentInstanceId(u64);

/// Errors returned by [`attach_raw`].
///
/// If one of the later callback registrations fails, the instance is removed
/// from the crate registry again, but callbacks registered up to that point
/// remain registered with the platform (there is no unregister API); their
/// events are ignored.
#[derive(Debug)]
pub enum AttachError {
    /// The component pointer was null.
    Null,
    /// The component pointer is already registered.
    AlreadyRegistered,
    /// `OH_NativeXComponent_RegisterCallback` failed with the contained status.
    RegisterCallback(i32),
    /// `OH_NativeXComponent_RegisterFocusEventCallback` failed with the contained status.
    RegisterFocusEvent(i32),
    /// `OH_NativeXComponent_RegisterKeyEventCallback` failed with the contained status.
    RegisterKeyEvent(i32),
    /// `OH_NativeXComponent_RegisterBlurEventCallback` failed with the contained status.
    RegisterBlurEvent(i32),
}

impl From<AttachError> for String {
    fn from(value: AttachError) -> Self {
        format!("{value:?}")
    }
}

pub struct Size {
    pub width: u64,
    pub height: u64,
    _opaque: [u64; 0],
}

/// Ephemeral view over the XComponent of the current callback.
///
/// Handed to [`XComponentHandler`] methods; only valid for the duration of the
/// callback. Views can also be constructed manually with [`XComponent::new`]
/// by embedders using their own callbacks.
pub struct XComponent<'a> {
    xcomponent: NonNull<OH_NativeXComponent>,
    window: NonNull<OHNativeWindow>,
    instance_id: Option<XComponentInstanceId>,
    phantom: PhantomData<&'a mut OH_NativeXComponent>,
}

impl<'a> XComponent<'a> {
    pub fn new(
        xcomponent: *mut OH_NativeXComponent,
        window: *mut c_void,
    ) -> Option<XComponent<'a>> {
        Some(XComponent {
            xcomponent: NonNull::new(xcomponent)?,
            window: NonNull::new(window.cast())?,
            instance_id: None,
            phantom: PhantomData,
        })
    }

    #[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
    pub(crate) fn with_id(
        xcomponent: NonNull<OH_NativeXComponent>,
        window: NonNull<OHNativeWindow>,
        instance_id: XComponentInstanceId,
    ) -> XComponent<'a> {
        XComponent {
            xcomponent,
            window,
            instance_id: Some(instance_id),
            phantom: PhantomData,
        }
    }

    /// Returns the identity of the registered instance this view refers to.
    ///
    /// `Some` for views constructed by the crate for [`XComponentHandler`]
    /// callbacks; `None` for views constructed via [`XComponent::new`].
    pub fn instance_id(&self) -> Option<XComponentInstanceId> {
        self.instance_id
    }

    /// Returns the raw `OH_NativeXComponent` pointer.
    pub fn raw(&self) -> *mut OH_NativeXComponent {
        self.xcomponent.as_ptr()
    }

    /// Returns the native window associated with this callback invocation.
    pub fn native_window(&self) -> NonNull<OHNativeWindow> {
        self.window
    }

    #[cfg(target_env = "ohos")]
    #[cfg_attr(docsrs, doc(cfg(target_env = "ohos")))]
    pub fn get_touch_event(&self) -> Result<OH_NativeXComponent_TouchEvent, i32> {
        use core::mem::MaybeUninit;

        use crate::log::error;
        let touch_event = unsafe {
            let mut touch_event: MaybeUninit<OH_NativeXComponent_TouchEvent> =
                MaybeUninit::uninit();
            let res = xcomponent_sys::OH_NativeXComponent_GetTouchEvent(
                self.xcomponent.as_ptr(),
                self.window.as_ptr().cast(),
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
    #[cfg(target_env = "ohos")]
    #[cfg_attr(docsrs, doc(cfg(target_env = "ohos")))]
    pub fn size(&self) -> Size {
        let mut width: u64 = 0;
        let mut height: u64 = 0;
        let res = unsafe {
            xcomponent_sys::OH_NativeXComponent_GetXComponentSize(
                self.xcomponent.as_ptr(),
                self.window.as_ptr() as *const c_void,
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
