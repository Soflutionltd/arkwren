//! The app's side of the local socket: one request, one reply.

use std::io;
use std::os::unix::net::UnixStream;
use std::path::Path;

use serde_json::{Value, json};

use crate::protocol::{PROTOCOL_VERSION, read_frame, write_frame};
use crate::transport::IO_LIMIT;

#[derive(Debug)]
pub enum ClientError {
    /// Nothing listens on the socket: the service is not installed or not
    /// running.
    Absent,
    /// The service answered with a refusal: its reason and message.
    Refused(String, String),
    Failed(String),
}

/// Sends one request and returns the service's response.
pub fn call(socket: &Path, request: &Value) -> Result<Value, ClientError> {
    let mut stream = UnixStream::connect(socket).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => ClientError::Absent,
        _ => ClientError::Failed(error.to_string()),
    })?;
    let failed = |error: io::Error| ClientError::Failed(error.to_string());
    stream.set_read_timeout(Some(IO_LIMIT)).map_err(failed)?;
    stream.set_write_timeout(Some(IO_LIMIT)).map_err(failed)?;
    let frame = serde_json::to_vec(&json!({"v": PROTOCOL_VERSION, "id": 1, "request": request}))
        .map_err(|error| ClientError::Failed(error.to_string()))?;
    // A client the service does not accept gets its refusal before it has
    // sent anything, and the service may have closed by the time it writes.
    let sent = write_frame(&mut stream, &frame);
    let reply =
        read_frame(&mut stream).map_err(|error| ClientError::Failed(format!("{error:?}")))?;
    let reply: Value =
        serde_json::from_slice(&reply).map_err(|error| ClientError::Failed(error.to_string()))?;
    let response = reply["response"].clone();
    if response["type"] == "refused" {
        return Err(ClientError::Refused(
            response["reason"].as_str().unwrap_or_default().to_string(),
            response["message"].as_str().unwrap_or_default().to_string(),
        ));
    }
    sent.map_err(failed)?;
    Ok(response)
}
