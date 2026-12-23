//! An owner-managed portal endpoint on the sandbox's private session bus.

mod bus;
mod control;
mod host;
mod identity;
mod request;
mod screencast;
mod screenshot;
pub(crate) use screenshot::Files;

pub(crate) use bus::address;
pub(crate) use control::register;
pub(crate) use identity::enter;
pub use identity::{Application, IdentityError, Launches};

use crate::util::warn;
use futures_lite::StreamExt;
use rustix::process::{getpid, pidfd_open, pidfd_send_signal, Pid, PidfdFlags, Signal};
use std::ffi::OsString;
use std::io;
use std::os::fd::AsFd;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::Child;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::time::timeout;

/// D-Bus well-known name and path used by desktop portal clients.
const DESTINATION: &str = "org.freedesktop.portal.Desktop";
/// Both the registry and capture interfaces are on this object.
const OBJECT: &str = "/org/freedesktop/portal/desktop";
/// Bound automatic handshakes independently of human interaction time.
const SETUP_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error("desktop portal bridge I/O")]
    Io(#[from] io::Error),
    #[error("private portal bus did not start")]
    Startup,
    #[error("desktop portal peer verification failed")]
    Peer,
    #[error("desktop portal bus error")]
    Bus(#[from] zbus::Error),
    #[error("desktop portal bus request failed")]
    Request(#[from] zbus::fdo::Error),
    #[error("invalid desktop portal bus name")]
    Name(#[from] zbus::names::Error),
    #[error("cannot register desktop ID {id}")]
    Registration {
        id: String,
        source: Box<zbus::Error>,
    },
    #[error("desktop portal handshake timed out")]
    Timeout(#[from] tokio::time::error::Elapsed),
    #[error("desktop portal disconnected")]
    Disconnected,
    #[error("invalid desktop portal response")]
    Response,
    #[error("unsafe private screenshot destination")]
    Destination,
    #[error("screenshot copy worker stopped")]
    Copy(#[from] tokio::task::JoinError),
}

#[derive(Clone, Copy)]
pub(crate) struct Grants {
    colorpick: bool,
    screencast: bool,
    persistent: bool,
}

impl Grants {
    pub(crate) fn from_cli(options: &crate::cli::Cli) -> Self {
        Self {
            colorpick: options.colorpick(),
            screencast: options.screencast(),
            persistent: options.persistent_screencast(),
        }
    }
}

pub(crate) struct Bridge {
    grants: Grants,
    bus: bus::Prepared,
    files: Option<Files>,
    control: UnixListener,
    launches: Launches,
}

impl Bridge {
    pub(crate) fn bind(
        runtime: &Path,
        initial: Option<Application>,
        grants: Grants,
        files: Option<Files>,
        root: bool,
        args: &mut Vec<OsString>,
    ) -> Result<Self, Error> {
        let mut launches = Launches::default();
        if let Some(app) = initial {
            let process = pidfd_open(getpid(), PidfdFlags::empty()).map_err(io::Error::from)?;
            launches.record(process.as_fd(), app)?;
        }
        let control = control::bind()?;
        let bus = bus::Prepared::bind(runtime, root, args)?;
        Ok(Self {
            bus,
            grants,
            files,
            control,
            launches,
        })
    }

    /// Start threads only after the launcher has finished forking.
    pub(crate) fn start(self, child: &Child, init: i32) -> Result<Running, Error> {
        let sandbox =
            pidfd_open(Pid::from_child(child), PidfdFlags::empty()).map_err(io::Error::from)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (ready, started) = mpsc::sync_channel(1);
        let (stop, shutdown) = oneshot::channel();
        let files = self.files.map(|files| files.attach(init)).transpose()?;
        let bus = self.bus.spawn(init)?;
        let worker = thread::Builder::new()
            .name("sandpad-portal".into())
            .spawn(move || {
                runtime.block_on(async move {
                    let setup =
                        Endpoint::new(&bus, self.control, self.launches, self.grants, files);
                    let endpoint = match bounded(setup).await {
                        Ok(endpoint) => endpoint,
                        Err(error) => {
                            if ready.send(Err(error)).is_err() {
                                warn("portal startup receiver closed");
                            }
                            return;
                        }
                    };
                    if ready.send(Ok(())).is_err() {
                        return;
                    }
                    tokio::select! {
                        _ = shutdown => (),
                        result = endpoint.serve() => {
                            if let Err(error) = result {
                                warn(format!("desktop portal: {error}"));
                            }
                            if let Err(error) = pidfd_send_signal(sandbox, Signal::KILL) {
                                if error != rustix::io::Errno::SRCH {
                                    warn(format!("stopping sandbox: {error}"));
                                }
                            }
                        }
                    }
                    drop(bus);
                });
                // A filesystem operation on a FUSE bind may outlive the
                // client. It must not delay SIGTERM or owner shutdown.
                runtime.shutdown_background();
            })?;
        let running = Running {
            stop: Some(stop),
            worker: Some(worker),
        };
        started
            .recv_timeout(SETUP_TIMEOUT)
            .map_err(|_| Error::Startup)??;
        Ok(running)
    }
}

async fn bounded<T>(
    operation: impl std::future::Future<Output = Result<T, Error>>,
) -> Result<T, Error> {
    timeout(SETUP_TIMEOUT, operation).await?
}

struct Endpoint {
    control: tokio::net::UnixListener,
    messages: zbus::MessageStream,
    requests: request::Requests,
    launches: Launches,
}

impl Endpoint {
    async fn new(
        bus: &bus::Bus,
        listener: UnixListener,
        launches: Launches,
        grants: Grants,
        files: Option<screenshot::View>,
    ) -> Result<Self, Error> {
        let control = tokio::net::UnixListener::from_std(listener)?;
        let (connection, messages) = bus.reserve().await?;
        let requests = request::Requests::new(connection, grants, files).await?;
        Ok(Self {
            control,
            messages,
            requests,
            launches,
        })
    }

    async fn serve(mut self) -> Result<(), Error> {
        loop {
            tokio::select! {
                incoming = self.control.accept() => {
                    let (stream, _address) = incoming?;
                    if let Err(error) = bounded(control::receive(stream, &mut self.launches)).await {
                        warn(format!("portal join: {error}"));
                    }
                }
                message = self.messages.next() => {
                    let message = message.ok_or(Error::Disconnected)??;
                    self.requests.dispatch(message, &self.launches).await?;
                }
            }
        }
    }
}

pub(crate) struct Running {
    stop: Option<oneshot::Sender<()>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            // The receiver also goes away on bus failure.
            drop(stop);
        }
        if self
            .worker
            .take()
            .is_some_and(|worker| worker.join().is_err())
        {
            warn("portal worker panicked");
        }
    }
}
