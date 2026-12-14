//! The background service: scheduled scans that only report, and the few
//! operations that need elevated rights. It listens on a local socket or
//! named pipe only, never on a network port.

mod peer;
mod protocol;
mod session;

pub use peer::{PeerIdentity, PeerRefusal, Policy, Signer};
pub use protocol::{
    Envelope, FrameError, ItemResult, MAX_FRAME, MAX_RULES, PROTOCOL_VERSION, PlanItem, Refusal,
    Reply, Request, Response, read_frame, write_frame,
};
pub use session::{MAX_PLANS, MAX_REQUESTS, RATE_WINDOW, Service, Session, serve};

/// Product name, reached through `base` and `security`.
pub fn linked_product_name() -> &'static str {
    let _ = security::linked_product_name();
    base::PRODUCT.name
}
