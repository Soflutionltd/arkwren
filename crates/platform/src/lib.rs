//! The only crate in this workspace that may contain unsafe code.
//!
//! Every other crate opts into `unsafe_code = "forbid"`. This one does not.
//! `xtask check-unsafe` fails the build if a fourth unsafe block appears, or
//! if one appears anywhere else. The three blocks are the rename, the
//! Windows stream and ACL read, and the access list that leaves only the
//! current user.

#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::{copy_refusal, rename_opened_no_replace, restrict_to_current_user};
