//! Who is on the other end of a connection, as the kernel and the system
//! say it, and whether the service talks to them. The transport fills a
//! [`PeerIdentity`]; nothing in it comes from what the client sends.

/// The code signature of the client's program, checked by the system from
/// the identity the kernel gave for the connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signer {
    /// macOS: the team identifier. Windows: the certificate's subject.
    pub team: String,
    /// macOS: the signing identifier. Windows: the same subject.
    pub identifier: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerIdentity {
    /// The user the kernel reports for the connection (Unix).
    pub uid: Option<u32>,
    /// Windows: the client connected from another computer.
    pub remote: bool,
    /// The valid signature of the client's program, when it has one.
    pub signer: Option<Signer>,
    /// Linux: polkit's answer for this client and this service's action.
    pub polkit_authorized: Option<bool>,
}

/// Who the service accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Policy {
    /// macOS and Windows: a client signed by this team, under one of these
    /// identifiers.
    Signed {
        team: String,
        identifiers: Vec<String>,
    },
    /// Linux: a local user polkit authorized for the service's action.
    Polkit,
    /// Development only: an unsigned client of this same user.
    #[cfg(feature = "dev")]
    SameUser { uid: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerRefusal {
    Remote,
    Unsigned,
    WrongSigner,
    NotAuthorized,
    #[cfg(feature = "dev")]
    OtherUser,
}

impl Policy {
    /// A missing answer is a refusal: an identity the transport could not
    /// establish never passes.
    pub fn check(&self, peer: &PeerIdentity) -> Result<(), PeerRefusal> {
        if peer.remote {
            return Err(PeerRefusal::Remote);
        }
        match self {
            Self::Signed { team, identifiers } => {
                let signer = peer.signer.as_ref().ok_or(PeerRefusal::Unsigned)?;
                if signer.team == *team && identifiers.contains(&signer.identifier) {
                    Ok(())
                } else {
                    Err(PeerRefusal::WrongSigner)
                }
            }
            Self::Polkit => match (peer.uid, peer.polkit_authorized) {
                (Some(_), Some(true)) => Ok(()),
                _ => Err(PeerRefusal::NotAuthorized),
            },
            #[cfg(feature = "dev")]
            Self::SameUser { uid } => {
                if peer.uid == Some(*uid) {
                    Ok(())
                } else {
                    Err(PeerRefusal::OtherUser)
                }
            }
        }
    }
}
