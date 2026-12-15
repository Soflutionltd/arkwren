//! The only crate in this workspace that may contain unsafe code.
//!
//! Every other crate opts into `unsafe_code = "forbid"`. This one does not.
//! The audit checks Windows and macOS separately. On macOS we register
//! one missing AppKit delegate method before GPUI creates the application.

#[cfg(target_os = "macos")]
pub mod termination;

#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::{copy_refusal, rename_opened_no_replace, restrict_to_current_user};

/// A Finder launch can inherit a neutral POSIX locale even on a French Mac.
#[cfg(target_os = "macos")]
pub fn preferred_language() -> Option<String> {
    objc2_foundation::NSLocale::preferredLanguages()
        .firstObject()
        .map(|s| s.to_string())
}
