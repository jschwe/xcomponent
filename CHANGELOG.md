# Changelog

## 0.2.0 (unreleased)

Breaking release turning the crate into a full lifecycle abstraction over
`OH_NativeXComponent`.

New functionality:

- `XComponentHandler` trait covering the surface lifecycle, touch, key,
  focus and blur callbacks, registered via the new `register()` napi entry
  point (feature `register`) or the `unsafe attach_raw()` escape hatch.
  Instances are deregistered automatically after `OnSurfaceDestroyed`.
- `XComponentInstanceId` (never reused) for routing when one handler serves
  multiple XComponent instances; available via `XComponent::instance_id()`.
- `KeyEvent` view over `OH_NativeXComponent_KeyEvent` with safe getters.
- `keyboard` feature: key events are additionally decoded
  into `keyboard_types::KeyboardEvent` (repeat detection, modifiers with
  tracked Meta, US-layout key values) and delivered via
  `XComponentHandler::on_decoded_key_event`; decoder state is reset on blur.

Breaking changes:

- Raised the MSRV to 1.85 and switched to edition 2024.
  The `register` feature additionally requires Rust 1.88 (MSRV of napi-ohos).
- Replaced the `ohos-sys 0.1` dependency with `xcomponent-sys 0.4`.
  All re-exported FFI types now come from `xcomponent-sys` (re-exported as
  `xcomponent::xcomponent_sys`).
- Updated `napi-ohos` to 1.2. `register_xcomponent_callbacks` now takes
  `&napi_ohos::bindgen_prelude::Object` instead of the deprecated `JsObject`.
- Functions performing FFI calls are only available on OpenHarmony targets
  (`target_env = "ohos"`).
- The crate now requires OpenHarmony API level 20 or newer
  (`xcomponent-sys/api-20` is always enabled). New `api-21` ... `api-23`
  features forward to the corresponding `xcomponent-sys` API-level features.
- Added `XComponent::raw` and `XComponent::native_window` accessors.
- Replaced `impl Into<String> for RegisterCallbackError` with
  `impl From<RegisterCallbackError> for String`.

## 0.1.2

Last release of the 0.1 series, based on `ohos-sys 0.1` and `napi-ohos 0.1`.
