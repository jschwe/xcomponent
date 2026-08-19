# XComponent

Rust bindings to the native [XComponent] of ArkUI on OpenHarmony.

The crate builds on [xcomponent-sys] and targets OpenHarmony
(`aarch64-unknown-linux-ohos` and friends); functions that call into the
native SDK are only available when `target_env = "ohos"`. OpenHarmony
API level 20 or newer is required.

## Features

* `register`: `register_xcomponent_callbacks` to register XComponent callbacks
  from a napi module init function (via [napi-ohos]).
* `log`: diagnostics via the `log` crate.
* `api-21` ... `api-23`: forwarded to the corresponding `xcomponent-sys`
  API-level features.

[XComponent]: https://gitee.com/openharmony/docs/blob/master/zh-cn/application-dev/ui/napi-xcomponent-guidelines.md
[xcomponent-sys]: https://crates.io/crates/xcomponent-sys
[napi-ohos]: https://crates.io/crates/napi-ohos

## License

This crate is licensed under the Apache-2.0 license, matching the OpenHarmony OS SDK.
