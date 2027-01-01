//! Device settings, shortcut decisions and serializable data. No operating system calls.
#![forbid(unsafe_code)]

pub mod aggregate;
pub mod bindings;
pub mod clip;
pub mod clipboard_stats;
pub mod display;
pub use display::grouped;
pub mod engine;
pub mod function_keys;
#[cfg(feature = "jilu")]
pub mod jilu;
pub mod markdown;
pub mod snippets;
pub mod stats;
pub mod strict;

pub const EDITION: &str = "Desktop";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Stamp the native image with the supported package identity, including test
/// workers. The build and packaging tools check this before running a suite.
#[macro_export]
macro_rules! mark_edition {
    () => {
        #[used]
        #[link_section = ".space"]
        static SPACE_EDITION: [u8; 26] = *b"SpaceTome:Edition=Desktop\0";
    };
}
