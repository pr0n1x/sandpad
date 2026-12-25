//! Only the socket directory is mounted in the sandbox. The owner starts
//! the bus while bwrap is blocked and checks both the daemon and the name.
//! Its config contains no activation directories or inherited policies.

use super::{Error, DESTINATION, SETUP_TIMEOUT};
use crate::util::warn;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use tempfile::TempDir;
use zbus::fdo::{DBusProxy, RequestNameFlags, RequestNameReply};
use zbus::{Connection, MessageStream};

/// D-Bus permits these literal characters in Unix socket addresses.
const ESCAPE: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'.')
    .remove(b'-')
    .remove(b'_');

pub(super) struct Bus {
    child: Child,
    _dir: TempDir,
    uid: u32,
    address: String,
}

pub(super) struct Prepared {
    dir: TempDir,
    root: bool,
}

/// Only this subdirectory is visible inside. Configuration stays on the host.
const SOCKET_DIR: &str = "sandpad-portal";

pub(crate) fn address(runtime: &Path) -> String {
    let path = runtime.join(SOCKET_DIR).join("bus");
    format!(
        "unix:path={}",
        percent_encoding::percent_encode(path.as_os_str().as_encoded_bytes(), ESCAPE)
    )
}

impl Prepared {
    pub(super) fn bind(
        runtime: &Path,
        root: bool,
        args: &mut Vec<OsString>,
    ) -> Result<Self, Error> {
        let dir = tempfile::Builder::new()
            .prefix("sandpad-bus-")
            .tempdir_in(runtime)?;
        let visible = dir.path().join("socket");
        fs::create_dir(&visible)?;
        let inside = runtime.join(SOCKET_DIR);
        args.extend([
            "--ro-bind".into(),
            visible.into(),
            inside.clone().into(),
            "--symlink".into(),
            inside.join("bus").into(),
            runtime.join("bus").into(),
        ]);
        Ok(Self { dir, root })
    }

    pub(super) fn spawn(self, init: i32) -> Result<Bus, Error> {
        let config = self.dir.path().join("bus.conf");
        let socket = self.dir.path().join("socket/bus");
        let path = percent_encoding::percent_encode(socket.as_os_str().as_encoded_bytes(), ESCAPE);
        fs::write(
            &config,
            format!(
                r#"<busconfig>
  <type>session</type><keep_umask/><auth>EXTERNAL</auth>
  <apparmor mode="disabled"/>
  <listen>unix:path={path}</listen>
  <policy context="default">
    <allow own="*"/>
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
    <deny send_interface="org.freedesktop.DBus.Monitoring"/>
    <deny send_path="/org/freedesktop/DBus" send_member="BecomeMonitor"/>
    <deny send_path="/" send_member="BecomeMonitor"/>
    <deny receive_type="signal" receive_interface="org.freedesktop.portal.Request"/>
    <deny receive_type="signal" receive_interface="org.freedesktop.portal.Session"/>
    <allow receive_sender="{DESTINATION}"/>
  </policy>
</busconfig>"#
            ),
        )?;
        // libdbus sends the client's numeric uid in EXTERNAL. Only the
        // user namespace needs to match, ProcessFD remains host-visible.
        let mut command = if self.root {
            let mut enter = Command::new("nsenter");
            enter.args([
                "--preserve-credentials",
                "-U",
                "-t",
                &init.to_string(),
                "dbus-daemon",
            ]);
            enter
        } else {
            Command::new("dbus-daemon")
        };
        command
            .args([
                "--nofork",
                "--nosyslog",
                "--nopidfile",
                "--print-address=1",
                "--config-file",
            ])
            .arg(config)
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        let owner = std::process::id() as i32;
        // SAFETY: only async-signal-safe syscalls between fork and exec.
        // CLOEXEC also covers the bwrap status and blocking pipes.
        unsafe {
            command.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) < 0
                    || libc::close_range(3, u32::MAX, libc::CLOSE_RANGE_CLOEXEC as i32) < 0
                {
                    return Err(io::Error::last_os_error());
                }
                if libc::getppid() != owner {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                Ok(())
            });
        }
        let mut bus = Bus {
            child: command.spawn()?,
            _dir: self.dir,
            uid: if self.root {
                0
            } else {
                rustix::process::getuid().as_raw()
            },
            address: String::new(),
        };
        let output = bus.child.stdout.take().ok_or(Error::Startup)?;
        bus.address =
            crate::net::read_line_timeout(&fs::File::from(OwnedFd::from(output)), SETUP_TIMEOUT)
                .filter(|address| address.starts_with("unix:path="))
                .ok_or(Error::Startup)?;
        Ok(bus)
    }
}

impl Bus {
    pub(super) async fn connect(&self) -> Result<Connection, Error> {
        let bus = zbus::connection::Builder::address(self.address.as_str())?
            .user_id(self.uid)
            .method_timeout(SETUP_TIMEOUT)
            .build()
            .await?;
        let peer = bus.peer_creds().await?;
        if peer.process_id() != Some(self.child.id())
            || peer.unix_user_id() != Some(rustix::process::getuid().as_raw())
        {
            return Err(Error::Peer);
        }
        Ok(bus)
    }

    pub(super) async fn reserve(&self) -> Result<(Connection, MessageStream), Error> {
        let bus = self.connect().await?;
        let stream = MessageStream::from(&bus);
        let reply = bus
            .request_name_with_flags(DESTINATION, RequestNameFlags::DoNotQueue.into())
            .await?;
        let proxy = DBusProxy::new(&bus).await?;
        let owner = proxy.get_name_owner(DESTINATION.try_into()?).await?;
        if reply != RequestNameReply::PrimaryOwner || Some(&owner) != bus.unique_name() {
            return Err(Error::Peer);
        }
        let credentials = proxy.get_connection_credentials(owner.into()).await?;
        if credentials.process_fd().is_none() {
            return Err(super::IdentityError::NoProcess.into());
        }
        Ok((bus, stream))
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        if let Err(error) = self.child.kill() {
            if error.kind() != io::ErrorKind::InvalidInput {
                warn(format!("stopping private session bus: {error}"));
            }
        }
        if let Err(error) = self.child.wait() {
            warn(format!("waiting for private session bus: {error}"));
        }
    }
}
