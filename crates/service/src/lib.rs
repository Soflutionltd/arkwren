//! The background service: scheduled scans that only report, and the few
//! operations that need elevated rights. It listens on a local socket or
//! named pipe only, never on a network port.

#[cfg(unix)]
mod client;
#[cfg(target_os = "macos")]
mod macos;
mod peer;
mod protocol;
mod session;
#[cfg(unix)]
mod transport;

#[cfg(unix)]
pub use client::{ClientError, call};
pub use peer::{PeerIdentity, PeerRefusal, Policy, Signer};
pub use protocol::{
    Envelope, FrameError, ItemResult, MAX_FRAME, MAX_RULES, PROTOCOL_VERSION, PlanItem, Refusal,
    Reply, Request, Response, read_frame, write_frame,
};
pub use session::{MAX_PLANS, MAX_REQUESTS, RATE_WINDOW, Service, Session, serve};
#[cfg(unix)]
pub use transport::{IO_LIMIT, listen, peer_identity, run, serve_next, socket_path};

/// Apple team that signs the app: the only clients a published service
/// accepts on macOS.
pub const APPLE_TEAM: &str = "TB8CC687M3";

/// Product name, reached through `base` and `security`.
pub fn linked_product_name() -> &'static str {
    let _ = security::linked_product_name();
    base::PRODUCT.name
}
pub mod upkeep;
