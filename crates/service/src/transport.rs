//! The local socket the service listens on (Unix), and the identity of
//! whoever connects, read from the kernel and the system.

use std::io;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use base::Places;

use crate::peer::{PeerIdentity, Policy};
use crate::session::{Service, serve};

/// How long the service waits for a client's next frame, or for a client to
/// read a reply.
pub const IO_LIMIT: Duration = Duration::from_secs(30);

/// Where the socket is. A development build keeps it in the person's own
/// data folder; a published build in the system's run folder.
pub fn socket_path(places: &Places) -> PathBuf {
    if cfg!(feature = "dev") {
        places.data_dir.join("service.sock")
    } else {
        Path::new("/var/run").join(format!("{}.sock", base::PRODUCT.identifier))
    }
}

/// Listens on `path`. `everyone` lets any local user connect: each client
/// is then judged by its signature. Otherwise only the owner connects.
pub fn listen(path: &Path, everyone: bool) -> io::Result<UnixListener> {
    base::prepare_socket_place(path).map_err(io::Error::other)?;
    let listener = UnixListener::bind(path)?;
    base::set_socket_access(path, everyone).map_err(io::Error::other)?;
    Ok(listener)
}

/// Waits for one client and serves it until it leaves. A client that stays
/// silent past [`IO_LIMIT`] is dropped.
pub fn serve_next(listener: &UnixListener, service: &Service) -> io::Result<()> {
    let (mut stream, _) = listener.accept()?;
    stream.set_read_timeout(Some(IO_LIMIT))?;
    stream.set_write_timeout(Some(IO_LIMIT))?;
    let peer = peer_identity(&stream, &service.policy);
    serve(service, &peer, &mut stream, &SystemTime::now)
}

/// Serves clients one after the other, for as long as the service runs. A
/// client's failure ends that client, not the service.
pub fn run(listener: &UnixListener, service: &Service) -> io::Result<()> {
    loop {
        match serve_next(listener, service) {
            Ok(()) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::BrokenPipe
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::UnexpectedEof
                ) => {}
            Err(error) => return Err(error),
        }
    }
}

/// Who is at the other end. On macOS the kernel gives the user and an audit
/// token, and the system checks the signature of the program that token
/// names. On other systems nothing is established yet, so every policy
/// refuses the client.
#[cfg(target_os = "macos")]
pub fn peer_identity(stream: &UnixStream, policy: &Policy) -> PeerIdentity {
    crate::macos::peer_identity(stream, policy)
}

#[cfg(not(target_os = "macos"))]
pub fn peer_identity(_stream: &UnixStream, _policy: &Policy) -> PeerIdentity {
    PeerIdentity {
        uid: None,
        remote: false,
        signer: None,
        polkit_authorized: None,
    }
}
