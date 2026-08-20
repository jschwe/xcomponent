use core::ptr::NonNull;

use ohos_sys_opaque_types::OHNativeWindow;
use xcomponent_sys::OH_NativeXComponent_TouchEvent;

use crate::{KeyEvent, XComponent};

/// Callbacks for the full XComponent lifecycle.
///
/// Register an implementation with [`register`](crate::register) (napi module
/// init) or [`attach_raw`](crate::attach_raw). One handler object may serve
/// multiple XComponent instances; use [`XComponent::instance_id`] to route
/// events. All callbacks arrive on the UI thread. After
/// [`on_surface_destroyed`](Self::on_surface_destroyed) returns, the instance
/// is deregistered and no further callbacks arrive for it.
///
/// Methods take `&self`; implementations needing mutable state should use
/// interior mutability.
pub trait XComponentHandler: Send + Sync + 'static {
    fn on_surface_created(&self, xc: &XComponent, window: NonNull<OHNativeWindow>);
    fn on_surface_changed(&self, _xc: &XComponent, _window: NonNull<OHNativeWindow>) {}
    fn on_surface_destroyed(&self, _xc: &XComponent) {}
    fn on_touch_event(&self, _xc: &XComponent, _event: OH_NativeXComponent_TouchEvent) {}
    /// Raw key event; see `on_decoded_key_event` for the convenience variant
    /// most embedders want.
    fn on_key_event(&self, _xc: &XComponent, _event: &KeyEvent) {}
    /// Key event decoded into a [`keyboard_types::KeyboardEvent`] (repeat
    /// detection, modifiers including tracked Meta, US-layout key value).
    ///
    /// Called for every key event, directly after
    /// [`on_key_event`](Self::on_key_event) — both methods always run, and
    /// the decoder state is fed every event regardless of which one is
    /// overridden. Not called when decoding fails (e.g. unknown key action).
    #[cfg(feature = "keyboard")]
    #[cfg_attr(docsrs, doc(cfg(feature = "keyboard")))]
    fn on_decoded_key_event(&self, _xc: &XComponent, _event: keyboard_types::KeyboardEvent) {}
    fn on_focus(&self, _xc: &XComponent) {}
    /// The XComponent lost focus.
    ///
    /// With the `keyboard` feature the key decoder state is reset before this
    /// is called: keys cannot be observed while unfocused, so pressed-key and
    /// Meta tracking would go stale.
    fn on_blur(&self, _xc: &XComponent) {}
}
