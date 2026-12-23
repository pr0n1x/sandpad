//! The sandbox owner relays each native Wayland connection independently.
//! Only file drags cross the path translator. The compositor still handles
//! object allocation, rendering, focus, selection and action negotiation.

mod extensions;
mod mapping;
mod protocol;
mod transfer;
mod wire;

use crate::cli::Bind;
use crate::util::warn;
use mapping::{Mapping, View};
use protocol::Protocol;
use std::cell::RefCell;
use std::ffi::OsString;
use std::io;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use tokio::net::UnixStream;
use tokio::sync::{oneshot, Semaphore};
use tokio::task::LocalSet;
use tokio::time::timeout;

/// Limit simultaneous compositor connections per sandbox.
const MAX_CLIENTS: usize = 256;
/// Bound socket setup even when a compositor's backlog is full.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Wayland file drag relay I/O")]
    Io(#[from] io::Error),
    #[error("Wayland descriptor or path lookup failed")]
    System(#[from] rustix::io::Errno),
    #[error("invalid Wayland message")]
    Protocol,
    #[error("file selection is inaccessible or not permitted for this action")]
    Unreachable,
    #[error("Wayland compositor connection timed out")]
    Timeout(#[from] tokio::time::error::Elapsed),
    #[error("file transfer worker failed")]
    Worker(#[from] tokio::task::JoinError),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    ToHost,
    ToBox,
}

pub(crate) struct Relay {
    dir: tempfile::TempDir,
    listener: UnixListener,
    host: PathBuf,
    mapping: Mapping,
}

impl Relay {
    pub fn bind(
        runtime: &Path,
        host: PathBuf,
        home: &Path,
        backing: &Path,
        binds: &[Bind],
        args: &mut Vec<OsString>,
    ) -> Result<Self, Error> {
        let dir = tempfile::Builder::new()
            .prefix("sandpad-dnd-")
            .tempdir_in(runtime)?;
        let socket = dir.path().join("display");
        let listener = UnixListener::bind(&socket)?;
        listener.set_nonblocking(true)?;
        args.extend([
            "--ro-bind".into(),
            socket.into_os_string(),
            host.clone().into_os_string(),
        ]);
        Ok(Self {
            dir,
            listener,
            host,
            mapping: Mapping::new(home, backing, binds),
        })
    }

    pub fn start(self, init: i32) -> Result<Running, Error> {
        let view = Arc::new(self.mapping.attach(init)?);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let listener = {
            let _context = runtime.enter();
            tokio::net::UnixListener::from_std(self.listener)?
        };
        // Refuse an unavailable display before releasing the application.
        let first = runtime.block_on(connect(&self.host))?;
        let (stop, mut shutdown) = oneshot::channel::<()>();
        let worker = thread::Builder::new()
            .name("sandpad-wayland".into())
            .spawn(move || {
                let _dir = self.dir;
                let local = LocalSet::new();
                local.block_on(&runtime, async move {
                    let mut first = Some(first);
                    let clients = Arc::new(Semaphore::new(MAX_CLIENTS));
                    let slots = Arc::new(Semaphore::new(transfer::MAX_TRANSFERS));
                    loop {
                        let result = tokio::select! {
                            _ = &mut shutdown => break,
                            incoming = listener.accept() => incoming,
                        };
                        let client = match result {
                            Ok((client, _)) => client,
                            Err(error) => {
                                warn(format!("Wayland listener: {error}"));
                                break;
                            }
                        };
                        let Ok(permit) = clients.clone().try_acquire_owned() else {
                            continue;
                        };
                        let host = self.host.clone();
                        let view = view.clone();
                        let slots = slots.clone();
                        let initial = first.take();
                        tokio::task::spawn_local(async move {
                            let _permit = permit;
                            match relay(client, initial, &host, view, slots).await {
                                Ok(()) => (),
                                Err(Error::Io(error))
                                    if matches!(
                                        error.kind(),
                                        io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset
                                    ) => {}
                                Err(error) => warn(format!("Wayland connection: {error}")),
                            }
                        });
                    }
                });
                drop(local);
                // Filesystem lookups on a slow FUSE mount must not delay exit.
                runtime.shutdown_background();
            })?;
        Ok(Running {
            stop: Some(stop),
            worker: Some(worker),
        })
    }
}

async fn connect(host: &Path) -> Result<UnixStream, Error> {
    Ok(timeout(CONNECT_TIMEOUT, UnixStream::connect(host)).await??)
}

async fn relay(
    client: UnixStream,
    initial: Option<UnixStream>,
    host: &Path,
    view: Arc<View>,
    slots: Arc<Semaphore>,
) -> Result<(), Error> {
    let compositor = match initial {
        Some(socket) => socket,
        None => connect(host).await?,
    };
    let protocol = RefCell::new(Protocol::new(view, slots));
    tokio::select! {
        result = wire::pump(&client, &compositor, &protocol, Direction::ToHost) => result,
        result = wire::pump(&compositor, &client, &protocol, Direction::ToBox) => result,
    }
}

pub(crate) struct Running {
    stop: Option<oneshot::Sender<()>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        drop(self.stop.take());
        if self
            .worker
            .take()
            .is_some_and(|worker| worker.join().is_err())
        {
            warn("Wayland relay thread failed");
        }
    }
}
