//! The only crate in this workspace that may contain unsafe code.
//!
//! Every other crate opts into `unsafe_code = "forbid"`. This one does not.
//! `xtask check-unsafe` fails the build if a third unsafe block appears, or
//! if one appears anywhere else. The two blocks are the rename and the
//! Windows stream and ACL read.

#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::{copy_refusal, rename_opened_no_replace};
