//! macOS: the client's user and audit token come from the kernel, for the
//! connection itself. The signature is checked by the system on the
//! program the audit token names, never on a process number, which another
//! program could have taken over in the meantime.

use std::os::unix::net::UnixStream;
use std::str::FromStr;

use core_foundation::base::TCFType;
use core_foundation::data::CFData;
use nix::sys::socket::{getsockopt, sockopt};
use security_framework::os::macos::code_signing::{
    Flags, GuestAttributes, SecCode, SecRequirement,
};

use crate::peer::{PeerIdentity, Policy, Signer};

/// Team and signing identifiers are short names; anything else is never
/// put into a requirement.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
}

/// "Signed by Apple's chain, by this team, under this identifier."
pub(crate) fn requirement(team: &str, identifier: &str) -> Option<String> {
    (plain(team) && plain(identifier)).then(|| {
        format!(
            "anchor apple generic and identifier \"{identifier}\" and certificate leaf[subject.OU] = \"{team}\""
        )
    })
}

fn signer(stream: &UnixStream, team: &str, identifiers: &[String]) -> Option<Signer> {
    let token = getsockopt(stream, sockopt::LocalPeerToken).ok()?;
    let bytes: Vec<u8> = token
        .val
        .iter()
        .flat_map(|word| word.to_ne_bytes())
        .collect();
    let data = CFData::from_buffer(&bytes);
    let mut attributes = GuestAttributes::new();
    attributes.set_audit_token(data.as_concrete_TypeRef());
    let code = SecCode::copy_guest_with_attribues(None, &attributes, Flags::NONE).ok()?;
    identifiers.iter().find_map(|identifier| {
        let wanted = SecRequirement::from_str(&requirement(team, identifier)?).ok()?;
        code.check_validity(Flags::NONE, &wanted).ok()?;
        Some(Signer {
            team: team.to_string(),
            identifier: identifier.clone(),
        })
    })
}

pub(crate) fn peer_identity(stream: &UnixStream, policy: &Policy) -> PeerIdentity {
    let uid = getsockopt(stream, sockopt::LocalPeerCred)
        .ok()
        .map(|credentials| credentials.uid());
    let signer = match policy {
        Policy::Signed { team, identifiers } => signer(stream, team, identifiers),
        _ => None,
    };
    PeerIdentity {
        uid,
        remote: false,
        signer,
        polkit_authorized: None,
    }
}

#[cfg(test)]
mod tests {
    use super::requirement;

    #[test]
    fn a_requirement_never_takes_a_name_with_quotes_or_spaces() {
        assert_eq!(
            requirement("TEAMEXAMPLE", "com.example.app").as_deref(),
            Some(
                "anchor apple generic and identifier \"com.example.app\" and certificate leaf[subject.OU] = \"TEAMEXAMPLE\""
            )
        );
        assert!(requirement("TEAM\" or anchor apple", "com.example.app").is_none());
        assert!(requirement("TEAMEXAMPLE", "com.example app").is_none());
        assert!(requirement("", "com.example.app").is_none());
    }
}
