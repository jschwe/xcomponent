# XComponent

Rust bindings to the native [XComponent] of ArkUI on OpenHarmony.

The crate builds on [xcomponent-sys] and targets OpenHarmony
(`aarch64-unknown-linux-ohos` and friends); functions that call into the
native SDK are only available when `target_env = "ohos"`. OpenHarmony
API level 20 or newer is required.

The primary API is the `XComponentHandler` trait: implement it on a shared
handler object and register it with `register` from the napi module init
(feature `register`), or with `attach_raw` for a raw `OH_NativeXComponent`
pointer. The crate registers all native callbacks (surface lifecycle, touch,
key, focus, blur), routes them to the handler, and deregisters each instance
automatically when its surface is destroyed.

## Features

* `register`: `register` and `register_xcomponent_callbacks` to register
  XComponent callbacks from a napi module init function (via [napi-ohos]).
* `keyboard`: decode key events into `keyboard_types::KeyboardEvent` values
  delivered via `XComponentHandler::on_decoded_key_event` (implies `log`).
* `log`: diagnostics via the `log` crate.
* `api-21` ... `api-23`: forwarded to the corresponding `xcomponent-sys`
  API-level features.

[XComponent]: https://gitee.com/openharmony/docs/blob/master/zh-cn/application-dev/ui/napi-xcomponent-guidelines.md
[xcomponent-sys]: https://crates.io/crates/xcomponent-sys
[napi-ohos]: https://crates.io/crates/napi-ohos

## License

This crate is licensed under the Apache-2.0 license, matching the OpenHarmony OS SDK.
