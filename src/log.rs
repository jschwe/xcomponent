#![allow(unused_imports)]

#[cfg(feature = "log")]
pub(crate) use log::{debug, error, info, trace, warn};
#[cfg(not(feature = "log"))]
pub(crate) use mock::{debug, error, info, trace, warn};

#[cfg(not(feature = "log"))]
#[allow(unused_macros)]
mod mock {
    // The mock macros still evaluate `format_args!` so that variables used
    // only in log messages don't trigger unused warnings without the feature.
    macro_rules! error {
        (target: $target:expr, $($arg:tt)+) => {{ let _ = format_args!($($arg)+); }};

        ($($arg:tt)+) => {{ let _ = format_args!($($arg)+); }};
    }
    macro_rules! warn_ {
        (target: $target:expr, $($arg:tt)+) => {{ let _ = format_args!($($arg)+); }};

        ($($arg:tt)+) => {{ let _ = format_args!($($arg)+); }};
    }
    macro_rules! info {
        (target: $target:expr, $($arg:tt)+) => {{ let _ = format_args!($($arg)+); }};

        ($($arg:tt)+) => {{ let _ = format_args!($($arg)+); }};
    }
    macro_rules! debug {
        (target: $target:expr, $($arg:tt)+) => {{ let _ = format_args!($($arg)+); }};

        ($($arg:tt)+) => {{ let _ = format_args!($($arg)+); }};
    }
    macro_rules! trace {
        (target: $target:expr, $($arg:tt)+) => {{ let _ = format_args!($($arg)+); }};

        ($($arg:tt)+) => {{ let _ = format_args!($($arg)+); }};
    }
    pub(crate) use warn_ as warn;
    pub(crate) use {debug, error, info, trace};
}
