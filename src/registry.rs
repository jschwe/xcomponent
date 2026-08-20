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
#[cfg(feature = "keyboard")]
use xcomponent_sys::keyboard_types_compat::{KeyEventConverter, ModifierState};
use xcomponent_sys::{
    OH_NativeXComponent, OH_NativeXComponent_KeyEvent, OH_NativeXComponent_TouchEvent,
};

use crate::log::warn;
use crate::{KeyEvent, XComponent, XComponentHandler, XComponentInstanceId};

/// Inputs for the key decode step, polled from the platform by the trampoline
/// layer (or synthesized in tests).
#[cfg(feature = "keyboard")]
pub(crate) type KeyDecodeInput = (
    xcomponent_sys::OH_NativeXComponent_KeyAction,
    xcomponent_sys::OH_NativeXComponent_KeyCode,
    ModifierState,
);

#[derive(Clone)]
pub(crate) struct Entry {
    pub(crate) instance_id: XComponentInstanceId,
    pub(crate) handler: Arc<dyn XComponentHandler>,
    #[cfg(feature = "keyboard")]
    pub(crate) converter: Arc<Mutex<KeyEventConverter>>,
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
                #[cfg(feature = "keyboard")]
                converter: Arc::new(Mutex::new(KeyEventConverter::new())),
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
    #[cfg(feature = "keyboard")] decode_input: impl FnOnce() -> Option<KeyDecodeInput>,
) {
    let Some(entry) = snapshot(component.as_ptr() as usize, "KeyEvent") else {
        return;
    };
    let xc = XComponent::with_id(component, window, entry.instance_id);
    let key_event = KeyEvent::from_raw(event);
    entry.handler.on_key_event(&xc, &key_event);
    #[cfg(feature = "keyboard")]
    {
        let Some((action, code, modifiers)) = decode_input() else {
            return;
        };
        // Convert unconditionally so the converter's repeat/Meta state sees
        // every event; the converter lock is dropped before the handler runs.
        let decoded = entry
            .converter
            .lock()
            .unwrap()
            .convert(action, code, modifiers);
        match decoded {
            Some(decoded) => entry.handler.on_decoded_key_event(&xc, decoded),
            None => warn!("Skipping decoded key event for unknown key action {action:?}"),
        }
    }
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
    // Key state cannot be observed while unfocused; reset the decoder so
    // repeat/Meta tracking doesn't go stale across the focus loss.
    #[cfg(feature = "keyboard")]
    entry.converter.lock().unwrap().clear();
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
        #[cfg(feature = "keyboard")]
        DecodedKey(keyboard_types::KeyboardEvent),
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

        #[cfg(feature = "keyboard")]
        fn on_decoded_key_event(&self, _xc: &XComponent, event: keyboard_types::KeyboardEvent) {
            self.push(Event::DecodedKey(event));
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

    /// Dispatches a raw key event; with the `keyboard` feature the decode
    /// input poll fails, so no decoded event is delivered.
    fn dispatch_key_without_decode_input(addr: usize) {
        #[cfg(not(feature = "keyboard"))]
        key_event(component(addr), window(), key_event_ptr());
        #[cfg(feature = "keyboard")]
        key_event(component(addr), window(), key_event_ptr(), || None);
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
        dispatch_key_without_decode_input(addr);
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
        dispatch_key_without_decode_input(addr);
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

    #[cfg(feature = "keyboard")]
    mod keyboard {
        use keyboard_types::{Code, Key, KeyState, Modifiers, NamedKey};
        use xcomponent_sys::OH_NativeXComponent_KeyAction as KeyAction;
        use xcomponent_sys::OH_NativeXComponent_KeyCode as KeyCode;
        use xcomponent_sys::keyboard_types_compat::ModifierState;

        use super::*;

        const DOWN: KeyAction = KeyAction::OH_NATIVEXCOMPONENT_KEY_ACTION_DOWN;
        const UP: KeyAction = KeyAction::OH_NATIVEXCOMPONENT_KEY_ACTION_UP;
        const UNKNOWN: KeyAction = KeyAction::OH_NATIVEXCOMPONENT_KEY_ACTION_UNKNOWN;

        fn dispatch_key(addr: usize, action: KeyAction, code: KeyCode, modifiers: ModifierState) {
            key_event(component(addr), window(), key_event_ptr(), || {
                Some((action, code, modifiers))
            });
        }

        fn decoded_events(handler: &TestHandler) -> Vec<keyboard_types::KeyboardEvent> {
            handler
                .events()
                .into_iter()
                .filter_map(|event| match event {
                    Event::DecodedKey(decoded) => Some(decoded),
                    _ => None,
                })
                .collect()
        }

        #[test]
        fn raw_key_then_decoded_key_ordering() {
            let addr = 0x7000;
            let handler = Arc::new(TestHandler::default());
            let id = insert(addr, handler.clone()).unwrap();
            dispatch_key(
                addr,
                DOWN,
                KeyCode::KEY_A,
                ModifierState {
                    shift: true,
                    ..Default::default()
                },
            );
            let events = handler.events();
            assert_eq!(events.len(), 2);
            assert_eq!(events[0], Event::RawKey(Some(id)));
            let Event::DecodedKey(decoded) = &events[1] else {
                panic!("expected decoded key event, got {:?}", events[1]);
            };
            assert_eq!(decoded.state, KeyState::Down);
            assert_eq!(decoded.key, Key::Character("A".into()));
            assert_eq!(decoded.code, Code::KeyA);
            assert_eq!(decoded.modifiers, Modifiers::SHIFT);
            assert!(!decoded.repeat);
            remove(addr);
        }

        #[test]
        fn repeat_detection_through_dispatch() {
            let addr = 0x8000;
            let handler = Arc::new(TestHandler::default());
            insert(addr, handler.clone()).unwrap();
            let no_modifiers = ModifierState::default();
            dispatch_key(addr, DOWN, KeyCode::KEY_B, no_modifiers);
            dispatch_key(addr, DOWN, KeyCode::KEY_B, no_modifiers);
            dispatch_key(addr, UP, KeyCode::KEY_B, no_modifiers);
            dispatch_key(addr, DOWN, KeyCode::KEY_B, no_modifiers);
            let repeats: Vec<bool> = decoded_events(&handler)
                .iter()
                .map(|event| event.repeat)
                .collect();
            assert_eq!(repeats, vec![false, true, false, false]);
            remove(addr);
        }

        #[test]
        fn meta_is_tracked_and_blur_resets_converter_state() {
            let addr = 0x9000;
            let handler = Arc::new(TestHandler::default());
            insert(addr, handler.clone()).unwrap();
            let no_modifiers = ModifierState::default();
            // Meta has no platform modifier bit; the converter tracks it from
            // key transitions.
            dispatch_key(addr, DOWN, KeyCode::KEY_META_LEFT, no_modifiers);
            dispatch_key(addr, DOWN, KeyCode::KEY_A, no_modifiers);
            // Blur while Meta and A are still down: converter state resets.
            blur(component(addr), window());
            dispatch_key(addr, DOWN, KeyCode::KEY_A, no_modifiers);
            let decoded = decoded_events(&handler);
            assert_eq!(decoded.len(), 3);
            assert_eq!(decoded[0].key, Key::Named(NamedKey::Meta));
            assert!(decoded[0].modifiers.contains(Modifiers::META));
            assert!(decoded[1].modifiers.contains(Modifiers::META));
            // After blur: Meta no longer considered pressed, A is not a repeat.
            assert!(!decoded[2].modifiers.contains(Modifiers::META));
            assert!(!decoded[2].repeat);
            assert_eq!(
                handler.events().last(),
                Some(&Event::DecodedKey(decoded[2].clone()))
            );
            remove(addr);
        }

        #[test]
        fn converter_state_is_per_instance() {
            let (a, b) = (0xa000, 0xb000);
            let handler = Arc::new(TestHandler::default());
            insert(a, handler.clone()).unwrap();
            insert(b, handler.clone()).unwrap();
            let no_modifiers = ModifierState::default();
            dispatch_key(a, DOWN, KeyCode::KEY_C, no_modifiers);
            dispatch_key(b, DOWN, KeyCode::KEY_C, no_modifiers);
            let decoded = decoded_events(&handler);
            assert_eq!(decoded.len(), 2);
            assert!(!decoded[0].repeat);
            assert!(!decoded[1].repeat);
            remove(a);
            remove(b);
        }

        #[test]
        fn unknown_action_skips_decoded_event() {
            let addr = 0xc000;
            let handler = Arc::new(TestHandler::default());
            let id = insert(addr, handler.clone()).unwrap();
            dispatch_key(addr, UNKNOWN, KeyCode::KEY_A, ModifierState::default());
            assert_eq!(handler.events(), vec![Event::RawKey(Some(id))]);
            remove(addr);
        }

        #[test]
        fn failed_decode_input_poll_skips_decoded_event() {
            let addr = 0xd000;
            let handler = Arc::new(TestHandler::default());
            let id = insert(addr, handler.clone()).unwrap();
            dispatch_key_without_decode_input(addr);
            assert_eq!(handler.events(), vec![Event::RawKey(Some(id))]);
            remove(addr);
        }
    }
}
