//! What a client and the service say to each other: one JSON message per
//! frame, each frame a 4-byte big-endian length then that many bytes. A
//! request names rules and items by their ids. No request has a field for a
//! path, and an unknown field makes the whole message malformed.

use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;
/// The largest frame read or written.
pub const MAX_FRAME: usize = 64 * 1024;
/// The most rule ids one plan request may name.
pub const MAX_RULES: usize = 256;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    /// The protocol version the client speaks.
    pub v: u32,
    /// Chosen by the client, repeated in the reply.
    pub id: u64,
    pub request: Request,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Request {
    Hello,
    /// Builds a plan from these rule ids. The service finds the paths.
    Plan {
        rules: Vec<String>,
    },
    /// Asks for the token that lets this selection of a plan run once.
    Select {
        plan: String,
        items: Vec<String>,
    },
    /// Runs the selection the token was issued for.
    Execute {
        plan: String,
        token: String,
        items: Vec<String>,
        simulate: bool,
    },
    /// The result of the last scheduled scan.
    Report,
    /// Runs one task of the service's own closed list.
    Task {
        task: String,
        simulate: bool,
    },
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Refusal {
    Unauthorized,
    Malformed,
    Version,
    TooLarge,
    TooFast,
    OutOfScope,
    UnknownPlan,
    /// The selection or its token was refused: empty, unknown item,
    /// expired, already used, or not issued by this service.
    Token,
    Failed,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlanItem {
    pub id: String,
    pub rule: String,
    pub bytes: u64,
    /// Shown to the person. Never read back from a client.
    pub path: Option<String>,
    pub restorable: bool,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ItemResult {
    pub id: String,
    pub result: String,
    pub reason: Option<String>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Response {
    Welcome {
        version: u32,
        /// True only in a development build without elevated rights.
        dev: bool,
    },
    #[serde(rename_all = "camelCase")]
    Planned {
        plan: String,
        /// Seconds since the Unix epoch.
        expires_at: u64,
        items: Vec<PlanItem>,
    },
    Token {
        token: String,
    },
    Done {
        simulated: bool,
        stopped: bool,
        items: Vec<ItemResult>,
    },
    #[serde(rename_all = "camelCase")]
    Report {
        /// Seconds since the Unix epoch; absent when no scan has run.
        at: Option<u64>,
        items: u64,
        bytes: u64,
    },
    TaskDone {
        simulated: bool,
        /// What would run (simulation) or what the program printed.
        output: String,
    },
    Refused {
        reason: Refusal,
        message: String,
    },
}

#[derive(Debug, Serialize)]
pub struct Reply {
    pub v: u32,
    /// The request's id, or 0 when the request could not be read.
    pub id: u64,
    pub response: Response,
}

#[derive(Debug)]
pub enum FrameError {
    /// The other side closed the connection between two frames.
    Closed,
    /// The announced length is over [`MAX_FRAME`]; nothing more was read.
    TooLarge(usize),
    Io(io::Error),
}

/// Reads one frame. A length over the limit is refused before its bytes are
/// read, so a client cannot make the service hold a large message.
pub fn read_frame(reader: &mut impl Read) -> Result<Vec<u8>, FrameError> {
    let mut length = [0u8; 4];
    let mut read = 0;
    while read < length.len() {
        match reader.read(&mut length[read..]) {
            Ok(0) if read == 0 => return Err(FrameError::Closed),
            Ok(0) => return Err(FrameError::Io(io::ErrorKind::UnexpectedEof.into())),
            Ok(count) => read += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(FrameError::Io(error)),
        }
    }
    let length = u32::from_be_bytes(length) as usize;
    if length > MAX_FRAME {
        return Err(FrameError::TooLarge(length));
    }
    let mut frame = vec![0u8; length];
    reader.read_exact(&mut frame).map_err(FrameError::Io)?;
    Ok(frame)
}

pub fn write_frame(writer: &mut impl Write, frame: &[u8]) -> io::Result<()> {
    let length = u32::try_from(frame.len())
        .ok()
        .filter(|_| frame.len() <= MAX_FRAME)
        .ok_or_else(|| io::Error::other("the reply is over the frame limit"))?;
    writer.write_all(&length.to_be_bytes())?;
    writer.write_all(frame)?;
    writer.flush()
}
