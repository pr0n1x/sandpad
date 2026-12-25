//! Joined launchers register before setns. Abstract sockets are confined
//! to the host network namespace and cannot leak through a file bind.

use super::{bounded, Application, Error, Launches, SETUP_TIMEOUT};
use crate::cli::valid_desktop_id;
use crate::util::warn;
use rustix::net::sockopt::socket_peercred;
use rustix::process::getuid;
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::RwLock;

/// One tag byte precedes a desktop ID or a Linux executable path.
const MAX_RECORD: u64 = libc::PATH_MAX as u64 + 1;
/// The path is never interpreted as an explicit Registry ID.
const PATH: u8 = b'P';
/// Desktop IDs have already passed CLI validation in the host launcher.
const DESKTOP: u8 = b'D';

fn address(owner: i32) -> io::Result<SocketAddr> {
    SocketAddr::from_abstract_name(format!("sandpad-portal-{}-{owner}", getuid().as_raw()))
}

pub(super) fn bind() -> io::Result<UnixListener> {
    let listener = UnixListener::bind_addr(&address(std::process::id() as i32)?)?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

pub(crate) fn register(owner: i32, app: &Application) -> Result<(), Error> {
    let mut stream = UnixStream::connect_addr(&address(owner)?)?;
    stream.set_read_timeout(Some(SETUP_TIMEOUT))?;
    stream.set_write_timeout(Some(SETUP_TIMEOUT))?;
    let peer = socket_peercred(&stream).map_err(io::Error::from)?;
    if peer.uid != getuid() || peer.pid.as_raw_pid() != owner {
        return Err(Error::Peer);
    }
    let (kind, bytes) = match app {
        Application::Desktop(id) => (DESKTOP, id.as_bytes()),
        Application::Invocation(path) => (PATH, path.as_os_str().as_bytes()),
    };
    stream.write_all(&[kind])?;
    stream.write_all(bytes)?;
    stream.shutdown(Shutdown::Write)?;
    let mut answer = [0];
    stream.read_exact(&mut answer)?;
    if answer != [kind] {
        return Err(Error::Peer);
    }
    Ok(())
}

pub(super) async fn serve(
    listener: tokio::net::UnixListener,
    launches: &RwLock<Launches>,
) -> Result<(), Error> {
    loop {
        let (stream, _address) = listener.accept().await?;
        if let Err(error) = bounded(receive(stream, launches)).await {
            warn(format!("desktop bridge join: {error}"));
        }
    }
}

async fn receive(
    mut stream: tokio::net::UnixStream,
    launches: &RwLock<Launches>,
) -> Result<(), Error> {
    let peer = socket_peercred(&stream).map_err(io::Error::from)?;
    if peer.uid != getuid() {
        return Err(Error::Peer);
    }
    let process = peer_process(&stream)?;
    let mut record = Vec::new();
    (&mut stream)
        .take(MAX_RECORD + 1)
        .read_to_end(&mut record)
        .await?;
    if record.len() as u64 > MAX_RECORD || record.len() < 2 {
        return Err(Error::Peer);
    }
    let kind = record.remove(0);
    let app = match kind {
        DESKTOP => {
            let id = String::from_utf8(record).map_err(|_| Error::Peer)?;
            if !valid_desktop_id(&id) {
                return Err(Error::Peer);
            }
            Application::Desktop(id)
        }
        PATH if record.starts_with(b"/") => {
            Application::Invocation(OsString::from_vec(record).into())
        }
        _ => return Err(Error::Peer),
    };
    launches.write().await.record(process.as_fd(), app)?;
    stream.write_all(&[kind]).await?;
    Ok(())
}

fn peer_process(stream: &tokio::net::UnixStream) -> io::Result<OwnedFd> {
    let mut fd = -1i32;
    let mut size = size_of_val(&fd) as libc::socklen_t;
    // SAFETY: fd and size are writable for the supplied lengths. On
    // success SO_PEERPIDFD transfers ownership of a new descriptor.
    unsafe {
        if libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERPIDFD,
            (&mut fd as *mut i32).cast(),
            &mut size,
        ) < 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedFd::from_raw_fd(fd))
    }
}
