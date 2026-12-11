//! `-p root`, the host side: the socket the shims inside reach the
//! `sandpad` process by, the bwrap arguments that put the socket and the
//! shim binary into the sandbox, and the runner that executes an approved
//! command as root in the sandbox. The protocol, the server and the
//! dialog are the `sandpad_askroot` crate's.
//!
//! "Root" is uid 0 of the sandbox's first user namespace — the one bwrap
//! makes with `--uid 0`, where the real uid is root and the app, un-rooted
//! in a nested namespace of its own, is not (unroot.rs). The runner gets
//! there the way a joined command does (join.rs): a fork, `setns` on the
//! sandbox's pidfd, and a second fork so the command is in the sandbox's
//! pid namespace too. It then runs capability-less like everything in the
//! sandbox, with the shim's descriptors, sudo's environment rules and
//! `rootshim.so` preloaded as `--root` runs have it, over the box's
//! `--root` view, which `-p root` mounts for the whole sandbox since the
//! plain view can't be written even by uid 0.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::io::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use sandpad_askroot::{helper_binary, AskError, Request, Runner, Server, Stdio, SHIM, SOCKET_NAME};

use crate::util::{gid, uid};

/// How `-p root` fails: setting it up, which ends the run, or running an
/// approved command, which the server reports to the shim.
#[derive(Debug, thiserror::Error)]
pub enum RootError {
    #[error("-p root")]
    Setup(#[from] AskError),
    #[error("fork")]
    Fork { source: io::Error },
    #[error("waitpid")]
    Wait { source: io::Error },
}

/// The status of a runner child that could not get to the command.
const CANNOT_ENTER: i32 = 125;

/// The status of a command that could not be started, as a shell has it.
const CANNOT_RUN: i32 = 127;

/// What sudo would put in PATH: its `secure_path`.
const SECURE_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// What sudo keeps of the caller's environment when not asked to keep it all.
const KEPT_ENV: &[&str] = &[
    "TERM",
    "COLORTERM",
    "LANG",
    "LANGUAGE",
    "HOME",
    "DISPLAY",
    "XAUTHORITY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "XDG_SESSION_TYPE",
    "DBUS_SESSION_BUS_ADDRESS",
];

/// The socket on the host: one per sandbox process, under the runtime dir.
pub fn socket_path(runtime: &Path) -> PathBuf {
    runtime
        .join("sandpad")
        .join(format!("askroot-{}.sock", std::process::id()))
}

/// The bwrap arguments: the socket bound (writable: connecting needs that)
/// at its name under the sandbox's runtime dir, and the shim over sudo,
/// pkexec and su — where each name resolves on the host, since
/// /usr/bin/sudo may be an alternatives symlink and bwrap can't mount over
/// a symlink; the chain inside then ends at the shim, and argv[0] still
/// names it sudo. /bin is usr/bin inside, so /bin/su is covered too.
pub fn bwrap_args(socket: &Path, runtime_inside: &Path) -> Result<Vec<OsString>, RootError> {
    let shim = helper_binary(SHIM).ok_or(AskError::NoHelper { name: SHIM })?;
    let mut args: Vec<OsString> = vec![
        "--bind".into(),
        socket.into(),
        runtime_inside.join(SOCKET_NAME).into(),
    ];
    for name in ["/usr/bin/sudo", "/usr/bin/pkexec", "/usr/bin/su"] {
        let dest = crate::util::realpath_e(Path::new(name)).unwrap_or_else(|_| PathBuf::from(name));
        args.extend([
            "--ro-bind".into(),
            shim.clone().into_os_string(),
            dest.into_os_string(),
        ]);
    }
    Ok(args)
}

/// The server, bound before bwrap starts (the socket must exist to be
/// bound in), serving once the sandbox's pid is known.
pub struct Host {
    server: Server,
    box_name: String,
    app: String,
    /// the rootshim's path inside, for the commands' LD_PRELOAD
    preload: PathBuf,
}

impl Host {
    pub fn bind(
        socket: &Path,
        box_name: String,
        app: String,
        preload: PathBuf,
    ) -> Result<Host, RootError> {
        Ok(Host {
            server: Server::bind(socket)?,
            box_name,
            app,
            preload,
        })
    }

    /// Serve, running approved commands in the sandbox whose init is
    /// `sandbox_pid` (bwrap's child, in the first user namespace).
    pub fn start(self, sandbox_pid: i32) {
        let preload = self.preload;
        let run: Box<Runner> = Box::new(move |req, stdio| {
            run_as_root(sandbox_pid, &preload, req, stdio).map_err(Into::into)
        });
        self.server.serve(self.box_name, self.app, run);
    }
}

/// Run the command as root in the sandbox; its exit status.
fn run_as_root(
    sandbox_pid: i32,
    preload: &Path,
    req: &Request,
    stdio: Stdio,
) -> Result<i32, RootError> {
    // SAFETY: the child only sets up its own process state, forks and execs
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return Err(RootError::Fork {
            source: io::Error::last_os_error(),
        });
    }
    if pid == 0 {
        // what goes wrong from here is the shim's business to show
        // SAFETY: plain syscall on our own process
        if unsafe { libc::dup2(stdio.stderr.as_raw_fd(), 2) } < 0 {
            eprintln!(
                "sandpad: cannot hand the command the shim's stderr: {}",
                io::Error::last_os_error()
            );
            // SAFETY: ending the forked child without the parent's exit code
            unsafe { libc::_exit(CANNOT_ENTER) }
        }
        // SAFETY: plain syscall on our own process
        if unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) } < 0 {
            eprintln!(
                "sandpad: cannot tie the command to the sandbox's owner: {}",
                io::Error::last_os_error()
            );
            // SAFETY: as above
            unsafe { libc::_exit(CANNOT_ENTER) }
        }
        if let Err(error) = crate::join::enter(sandbox_pid) {
            eprintln!(
                "sandpad: cannot enter the sandbox: {}: {}",
                error.call, error.source
            );
            // SAFETY: as above
            unsafe { libc::_exit(CANNOT_ENTER) }
        }
        // Save the requesting terminal's foreground group before the command
        // takes it. The command child is in the sandbox's PID namespace;
        // this waiting process retains host PIDs for the eventual hand-back.
        let terminal = crate::tty::Terminal::capture(stdio.stdin.as_raw_fd());
        let mut cmd = command(req, preload);
        cmd.stdin(stdio.stdin)
            .stdout(stdio.stdout)
            .stderr(stdio.stderr);
        let status = match cmd.status() {
            Ok(status) => crate::net::exit_code(status),
            Err(error) => {
                eprintln!("sandpad: {}: {error}", req.argv[0]);
                CANNOT_RUN
            }
        };
        drop(terminal);
        // SAFETY: as above
        unsafe { libc::_exit(status) }
    }
    drop(stdio); // the child has them
    let mut status = 0;
    // SAFETY: waiting for our own child
    while unsafe { libc::waitpid(pid, &mut status, 0) } < 0 {
        let source = io::Error::last_os_error();
        if source.kind() != io::ErrorKind::Interrupted {
            return Err(RootError::Wait { source });
        }
    }
    Ok(if libc::WIFEXITED(status) {
        libc::WEXITSTATUS(status)
    } else {
        128 + libc::WTERMSIG(status)
    })
}

/// The command as sudo would run it: a filtered environment unless `-E`,
/// `secure_path`, the `SUDO_*` variables, root's identity; plus the
/// rootshim. Capabilities are dropped the way bwrap does before the exec.
fn command(req: &Request, preload: &Path) -> Command {
    let mut cmd = Command::new(&req.argv[0]);
    cmd.args(&req.argv[1..]);
    cmd.env_clear();
    for (k, v) in &req.env {
        if req.preserve_env || KEPT_ENV.contains(&k.as_str()) || k.starts_with("LC_") {
            cmd.env(k, v);
        }
    }
    cmd.env("PATH", SECURE_PATH)
        .env("USER", "root")
        .env("LOGNAME", "root")
        .env("SUDO_USER", req.user())
        .env("SUDO_UID", uid().to_string())
        .env("SUDO_GID", gid().to_string())
        .env("SUDO_COMMAND", req.command())
        .env("LD_PRELOAD", preload);
    if req.login {
        let (home, _) = sandpad_askroot::root_account();
        cmd.env("HOME", home).env("SHELL", &req.argv[0]);
    }
    if fs::metadata(&req.cwd).map(|m| m.is_dir()).unwrap_or(false) {
        cmd.current_dir(&req.cwd);
    }
    // SAFETY: only prctl/capset syscalls between fork and exec
    unsafe {
        cmd.pre_exec(|| {
            crate::tty::foreground()?;
            crate::join::drop_caps(&[]);
            Ok(())
        });
    }
    cmd
}
