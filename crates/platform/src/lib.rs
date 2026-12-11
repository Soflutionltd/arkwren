//! The only crate in this workspace that may contain an unsafe block.
//!
//! Every other crate opts into `unsafe_code = "forbid"`. This one does not.
//! `xtask check-unsafe` fails the build if a second unsafe block appears, or
//! if one appears anywhere else.

#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::rename_opened_no_replace;
