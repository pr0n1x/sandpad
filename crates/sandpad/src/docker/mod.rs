//! The sandbox owner serves the Docker API on a private Unix socket.

mod http;
mod mapping;

use crate::cli::Bind;
use crate::util::warn;
use mapping::Mapping;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use tempfile::TempDir;
use tokio::sync::oneshot;

/// The host's conventional endpoint and the proxy's name in the box.
const SOCKET: &str = "/run/docker.sock";

#[derive(Debug, thiserror::Error)]
pub enum DockerError {
    #[error("-a docker needs a local unix:///path/to/socket in DOCKER_HOST")]
    Endpoint,
    #[error("-a docker: cannot open Docker socket {path}")]
    Open { path: PathBuf, source: io::Error },
    #[error("-a docker: {0} is not a Unix socket")]
    NotSocket(PathBuf),
    #[error("-a docker: binding {0} would expose the daemon socket directly")]
    Direct(PathBuf),
    #[error("-a docker: cannot start the socket proxy")]
    Proxy(#[from] io::Error),
}

/// Only the system client paths imply daemon access. A project may
/// supply its own executable named docker earlier on PATH.
pub fn is_client(app: &Path) -> bool {
    matches!(
        app.to_str(),
        Some("/usr/bin/docker" | "/bin/docker" | "/usr/local/bin/docker")
    )
}

pub fn endpoint(binds: &[Bind]) -> Result<PathBuf, DockerError> {
    let host = std::env::var("DOCKER_HOST");
    let path = match &host {
        Err(std::env::VarError::NotPresent) => Path::new(SOCKET),
        Ok(value) if value.is_empty() => Path::new(SOCKET),
        Ok(value) => value
            .strip_prefix("unix://")
            .map(Path::new)
            .filter(|path| path.is_absolute())
            .ok_or(DockerError::Endpoint)?,
        Err(_) => return Err(DockerError::Endpoint),
    };
    let socket = fs::canonicalize(path).map_err(|source| DockerError::Open {
        path: path.into(),
        source,
    })?;
    if !socket.metadata()?.file_type().is_socket() {
        return Err(DockerError::NotSocket(socket));
    }
    for bind in binds {
        if socket.starts_with(&bind.real) {
            return Err(DockerError::Direct(bind.real.clone()));
        }
    }
    Ok(socket)
}

pub fn environment(args: &mut Vec<OsString>) {
    args.extend([
        "--setenv".into(),
        "DOCKER_HOST".into(),
        format!("unix://{SOCKET}").into(),
    ]);
    for name in [
        "DOCKER_CONTEXT",
        "DOCKER_TLS_VERIFY",
        "DOCKER_CERT_PATH",
        "DOCKER_TLS",
    ] {
        args.extend(["--unsetenv".into(), name.into()]);
    }
}

struct Daemon {
    socket: PathBuf,
    mapping: Mapping,
}

pub struct Proxy {
    dir: TempDir,
    listener: UnixListener,
    daemon: Daemon,
}

impl Proxy {
    pub fn bind(
        runtime: &Path,
        socket: PathBuf,
        home: &Path,
        backing: &Path,
        binds: &[Bind],
        layered: bool,
        args: &mut Vec<OsString>,
    ) -> Result<Self, DockerError> {
        let dir = tempfile::Builder::new()
            .prefix("sandpad-docker-")
            .tempdir_in(runtime)?;
        let path = dir.path().join("sock");
        let listener = UnixListener::bind(&path)?;
        listener.set_nonblocking(true)?;
        args.extend(["--ro-bind".into(), path.into_os_string(), SOCKET.into()]);
        if !layered {
            args.extend(["--symlink".into(), "/run".into(), "/var/run".into()]);
        }
        let mapping = Mapping::new(home, backing, binds);
        Ok(Self {
            dir,
            listener,
            daemon: Daemon { socket, mapping },
        })
    }

    /// The listener must exist before bwrap starts. Start threads only
    /// after the sandbox owner has forked its other helpers.
    pub fn start(self) -> Result<Server, DockerError> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()?;
        let listener = {
            let _context = runtime.enter();
            tokio::net::UnixListener::from_std(self.listener)?
        };
        let (stop, stopped) = oneshot::channel();
        let daemon = Arc::new(self.daemon);
        let thread = thread::Builder::new()
            .name("docker-proxy".into())
            .spawn(move || {
                let _dir = self.dir;
                runtime.spawn(async move {
                    loop {
                        match listener.accept().await {
                            Ok((client, _)) => {
                                tokio::spawn(http::serve(client, daemon.clone()));
                            }
                            Err(error) => {
                                warn(format!("Docker socket: {error}"));
                                break;
                            }
                        }
                    }
                });
                if runtime.block_on(stopped).is_err() {
                    warn("Docker proxy lost its owner");
                }
            })?;
        Ok(Server {
            stop: Some(stop),
            thread: Some(thread),
        })
    }
}

/// Dropping the runtime cancels open streams, including idle clients.
pub struct Server {
    stop: Option<oneshot::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        if self.stop.take().is_some_and(|stop| stop.send(()).is_err()) {
            warn("Docker proxy stopped early");
        }
        if self
            .thread
            .take()
            .is_some_and(|thread| thread.join().is_err())
        {
            warn("Docker proxy thread failed");
        }
    }
}
