//! Registry of attached XComponent instances and the (FFI-free) dispatch
//! layer the platform trampolines call into.
//!
//! Lock-ordering rule: the registry lock is only held to insert, remove or
//! snapshot an entry. Handler methods are always invoked with no crate lock
//! held, so handlers may freely re-enter the crate (e.g. register another
//! instance).

// Outside of tests, only the ohos-gated trampoline layer calls into this
// module.
#![cfg_attr(not(target_env = "ohos"), allow(dead_code))]

use std::collections::HashMap;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use ohos_sys_opaque_types::OHNativeWindow;
use xcomponent_sys::{
    OH_NativeXComponent, OH_NativeXComponent_KeyEvent, OH_NativeXComponent_TouchEvent,
};

use crate::log::warn;
use crate::{KeyEvent, XComponent, XComponentHandler, XComponentInstanceId};

#[derive(Clone)]
pub(crate) struct Entry {
    pub(crate) instance_id: XComponentInstanceId,
    pub(crate) handler: Arc<dyn XComponentHandler>,
}

static NEXT_INSTANCE_ID: AtomicU64 = AtomicU64::new(1);

static REGISTRY: LazyLock<Mutex<HashMap<usize, Entry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Inserts a new entry keyed by the component pointer address.
///
/// Fails if the address is already registered. Instance ids are assigned from
/// a monotonically increasing counter and never reused, so embedder maps
/// cannot confuse a new component with an old one that happened to land on a
/// recycled allocation.
pub(crate) fn insert(
    component: usize,
    handler: Arc<dyn XComponentHandler>,
) -> Result<XComponentInstanceId, AlreadyRegistered> {
    let instance_id = XComponentInstanceId(NEXT_INSTANCE_ID.fetch_add(1, Ordering::Relaxed));
    let mut registry = REGISTRY.lock().unwrap();
    match registry.entry(component) {
        std::collections::hash_map::Entry::Occupied(_) => Err(AlreadyRegistered),
        std::collections::hash_map::Entry::Vacant(vacant) => {
            vacant.insert(Entry {
                instance_id,
                handler,
            });
            Ok(instance_id)
        }
    }
}

pub(crate) fn remove(component: usize) -> Option<Entry> {
    REGISTRY.lock().unwrap().remove(&component)
}

fn snapshot(component: usize, callback: &str) -> Option<Entry> {
    let entry = REGISTRY.lock().unwrap().get(&component).cloned();
    if entry.is_none() {
        warn!("Ignoring {callback} for unknown XComponent {component:#x}");
    }
    entry
}

#[derive(Debug)]
pub(crate) struct AlreadyRegistered;

pub(crate) fn surface_created(
    component: NonNull<OH_NativeXComponent>,
    window: NonNull<OHNativeWindow>,
) {
    let Some(entry) = snapshot(component.as_ptr() as usize, "OnSurfaceCreated") else {
        return;
    };
    let xc = XComponent::with_id(component, window, entry.instance_id);
    entry.handler.on_surface_created(&xc, window);
}

pub(crate) fn surface_changed(
    component: NonNull<OH_NativeXComponent>,
    window: NonNull<OHNativeWindow>,
) {
    let Some(entry) = snapshot(component.as_ptr() as usize, "OnSurfaceChanged") else {
        return;
    };
    let xc = XComponent::with_id(component, window, entry.instance_id);
    entry.handler.on_surface_changed(&xc, window);
}

/// Invokes `on_surface_destroyed`, then removes the entry.
///
/// `OnSurfaceDestroyed` is the last callback of an instance, so removing the
/// entry here deregisters automatically and closes the aliasing hazard of a
/// later component reusing the same allocation.
pub(crate) fn surface_destroyed(
    component: NonNull<OH_NativeXComponent>,
    window: NonNull<OHNativeWindow>,
) {
    let addr = component.as_ptr() as usize;
    let Some(entry) = snapshot(addr, "OnSurfaceDestroyed") else {
        return;
    };
    let xc = XComponent::with_id(component, window, entry.instance_id);
    entry.handler.on_surface_destroyed(&xc);
    remove(addr);
}

pub(crate) fn touch_event(
    component: NonNull<OH_NativeXComponent>,
    window: NonNull<OHNativeWindow>,
    event: OH_NativeXComponent_TouchEvent,
) {
    let Some(entry) = snapshot(component.as_ptr() as usize, "DispatchTouchEvent") else {
        return;
    };
    let xc = XComponent::with_id(component, window, entry.instance_id);
    entry.handler.on_touch_event(&xc, event);
}

pub(crate) fn key_event(
    component: NonNull<OH_NativeXComponent>,
    window: NonNull<OHNativeWindow>,
    event: NonNull<OH_NativeXComponent_KeyEvent>,
) {
    let Some(entry) = snapshot(component.as_ptr() as usize, "KeyEvent") else {
        return;
    };
    let xc = XComponent::with_id(component, window, entry.instance_id);
    let key_event = KeyEvent::from_raw(event);
    entry.handler.on_key_event(&xc, &key_event);
}

pub(crate) fn focus(component: NonNull<OH_NativeXComponent>, window: NonNull<OHNativeWindow>) {
    let Some(entry) = snapshot(component.as_ptr() as usize, "FocusEvent") else {
        return;
    };
    let xc = XComponent::with_id(component, window, entry.instance_id);
    entry.handler.on_focus(&xc);
}

pub(crate) fn blur(component: NonNull<OH_NativeXComponent>, window: NonNull<OHNativeWindow>) {
    let Some(entry) = snapshot(component.as_ptr() as usize, "BlurEvent") else {
        return;
    };
    let xc = XComponent::with_id(component, window, entry.instance_id);
    entry.handler.on_blur(&xc);
}

#[cfg(test)]
mod tests {
    use std::ptr::without_provenance_mut;
    use std::sync::Mutex;

    use super::*;

    #[derive(Debug, PartialEq, Clone)]
    enum Event {
        SurfaceCreated(Option<XComponentInstanceId>),
        SurfaceChanged,
        SurfaceDestroyed(Option<XComponentInstanceId>),
        Touch,
        RawKey(Option<XComponentInstanceId>),
        Focus,
        Blur,
    }

    #[derive(Default)]
    struct TestHandler {
        events: Mutex<Vec<Event>>,
    }

    impl TestHandler {
        fn events(&self) -> Vec<Event> {
            self.events.lock().unwrap().clone()
        }

        fn push(&self, event: Event) {
            self.events.lock().unwrap().push(event);
        }
    }

    impl XComponentHandler for TestHandler {
        fn on_surface_created(&self, xc: &XComponent, _window: NonNull<OHNativeWindow>) {
            self.push(Event::SurfaceCreated(xc.instance_id()));
        }

        fn on_surface_changed(&self, _xc: &XComponent, _window: NonNull<OHNativeWindow>) {
            self.push(Event::SurfaceChanged);
        }

        fn on_surface_destroyed(&self, xc: &XComponent) {
            self.push(Event::SurfaceDestroyed(xc.instance_id()));
        }

        fn on_touch_event(&self, _xc: &XComponent, _event: OH_NativeXComponent_TouchEvent) {
            self.push(Event::Touch);
        }

        fn on_key_event(&self, xc: &XComponent, _event: &KeyEvent) {
            self.push(Event::RawKey(xc.instance_id()));
        }

        fn on_focus(&self, _xc: &XComponent) {
            self.push(Event::Focus);
        }

        fn on_blur(&self, _xc: &XComponent) {
            self.push(Event::Blur);
        }
    }

    fn component(addr: usize) -> NonNull<OH_NativeXComponent> {
        NonNull::new(without_provenance_mut(addr)).unwrap()
    }

    fn window() -> NonNull<OHNativeWindow> {
        NonNull::new(without_provenance_mut(0xf000)).unwrap()
    }

    fn key_event_ptr() -> NonNull<OH_NativeXComponent_KeyEvent> {
        NonNull::new(without_provenance_mut(0xe000)).unwrap()
    }

    #[test]
    fn insert_remove() {
        let addr = 0x1000;
        let handler = Arc::new(TestHandler::default());
        let id = insert(addr, handler.clone()).unwrap();
        assert!(matches!(insert(addr, handler), Err(AlreadyRegistered)));
        assert_eq!(remove(addr).unwrap().instance_id, id);
        assert!(remove(addr).is_none());
    }

    #[test]
    fn instance_ids_are_monotonic_and_never_reused() {
        let (a, b) = (0x2000, 0x3000);
        let handler = Arc::new(TestHandler::default());
        let id_a = insert(a, handler.clone()).unwrap();
        let id_b = insert(b, handler.clone()).unwrap();
        assert!(id_b > id_a);
        remove(a);
        let id_a2 = insert(a, handler).unwrap();
        assert!(id_a2 > id_b);
        remove(a);
        remove(b);
    }

    #[test]
    fn dispatch_routes_and_carries_instance_id() {
        let addr = 0x4000;
        let handler = Arc::new(TestHandler::default());
        let id = insert(addr, handler.clone()).unwrap();
        surface_created(component(addr), window());
        surface_changed(component(addr), window());
        touch_event(component(addr), window(), unsafe { core::mem::zeroed() });
        focus(component(addr), window());
        key_event(component(addr), window(), key_event_ptr());
        blur(component(addr), window());
        assert_eq!(
            handler.events(),
            vec![
                Event::SurfaceCreated(Some(id)),
                Event::SurfaceChanged,
                Event::Touch,
                Event::Focus,
                Event::RawKey(Some(id)),
                Event::Blur,
            ]
        );
        remove(addr);
    }

    #[test]
    fn surface_destroyed_calls_handler_then_removes_entry() {
        let addr = 0x5000;
        let handler = Arc::new(TestHandler::default());
        let id = insert(addr, handler.clone()).unwrap();
        surface_destroyed(component(addr), window());
        assert_eq!(handler.events(), vec![Event::SurfaceDestroyed(Some(id))]);
        // Entry is gone: further events are ignored.
        key_event(component(addr), window(), key_event_ptr());
        assert_eq!(handler.events(), vec![Event::SurfaceDestroyed(Some(id))]);
        assert!(remove(addr).is_none());
    }

    #[test]
    fn unknown_component_is_ignored() {
        let addr = 0x6000;
        surface_created(component(addr), window());
        touch_event(component(addr), window(), unsafe { core::mem::zeroed() });
        surface_destroyed(component(addr), window());
    }
}
