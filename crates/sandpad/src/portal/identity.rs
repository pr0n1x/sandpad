//! A user scope follows forks and reparenting, including commands that
//! enter an existing sandbox. The bus supplies the caller's process fd.

use crate::cli::{Cli, CliError};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The unified cgroup hierarchy is the only one managed by user scopes.
const UNIFIED: &str = "0::";

/// Linux shows the PID in the namespace of the procfs reader.
const PID_FIELD: &str = "Pid:";

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error(transparent)]
    Cli(#[from] CliError),
    #[error("cannot establish the portal client's launch")]
    Process(#[from] io::Error),
    #[error("cannot start the portal user scope with systemd-run")]
    Scope { source: io::Error },
    #[error("portal request has no live process descriptor")]
    NoProcess,
    #[error("portal client belongs to no registered launch")]
    UnknownLaunch,
}

/// The fallback path is local to Sandpad. Only a desktop ID may be
/// registered with the host portal.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Application {
    Desktop(String),
    Invocation(PathBuf),
}

impl Application {
    /// Pass the result of PATH lookup before resolving executable symlinks.
    pub fn from_launch(options: &Cli, invoked: &Path) -> Result<Self, IdentityError> {
        match options.desktop_id()? {
            Some(id) => Ok(Self::Desktop(id)),
            None => Ok(Self::Invocation(std::path::absolute(invoked)?)),
        }
    }
}

/// One table per zygote. A scope identifies a launch, while the value
/// identifies the application across multiple launches.
#[derive(Default)]
pub struct Launches {
    scopes: HashMap<String, Application>,
}

/// Only the launcher consumes this re-exec guard. The kernel supplies the
/// actual scope and all client identities.
const SCOPE_ENV: &str = "SANDPAD_STARTING_SCOPE";

fn scope_command() -> Result<(String, Command), IdentityError> {
    let nonce = fs::read_to_string("/proc/sys/kernel/random/uuid")?;
    let unit = format!("sandpad-{}.scope", nonce.trim_end());
    let mut command = Command::new("systemd-run");
    command.args([
        "--user",
        "--scope",
        "--quiet",
        "--collect",
        "--expand-environment=no",
        "--unit",
        &unit,
        "--",
    ]);
    Ok((unit, command))
}

/// Enter a fresh scope before creating resources or taking any locks.
pub(crate) fn enter() -> Result<(), IdentityError> {
    if let Some(expected) = std::env::var_os(SCOPE_ENV) {
        std::env::remove_var(SCOPE_ENV);
        let groups = fs::read_to_string("/proc/self/cgroup")?;
        let actual = unit(&groups)?;
        if expected != actual {
            return Err(IdentityError::UnknownLaunch);
        }
        return Ok(());
    }
    let (unit, mut command) = scope_command()?;
    let source = command
        .env(SCOPE_ENV, unit)
        .arg(std::env::current_exe()?)
        .args(std::env::args_os().skip(1))
        .exec();
    Err(IdentityError::Scope { source })
}

fn group(groups: &str) -> Result<&str, IdentityError> {
    groups
        .lines()
        .find_map(|line| line.strip_prefix(UNIFIED))
        .filter(|path| path.starts_with('/'))
        .ok_or(IdentityError::UnknownLaunch)
}

fn unit(groups: &str) -> Result<&str, IdentityError> {
    group(groups)?
        .rsplit('/')
        .next()
        .filter(|name| name.starts_with("sandpad-") && name.ends_with(".scope"))
        .ok_or(IdentityError::UnknownLaunch)
}

fn groups_of(process: BorrowedFd<'_>) -> Result<String, IdentityError> {
    process_groups(process, |pid| {
        fs::read_to_string(format!("/proc/{pid}/cgroup"))
    })
}

impl Launches {
    pub(super) fn record(
        &mut self,
        process: BorrowedFd<'_>,
        app: Application,
    ) -> Result<(), IdentityError> {
        let groups = groups_of(process)?;
        let name = unit(&groups)?;
        let path = group(&groups)?;
        self.scopes
            .retain(|key, _| Path::new("/sys/fs/cgroup").join(key).exists());
        if self
            .scopes
            .keys()
            .any(|key| key.rsplit('/').next() == Some(name))
        {
            return Err(IdentityError::UnknownLaunch);
        }
        self.scopes.insert(path.trim_start_matches('/').into(), app);
        Ok(())
    }

    /// Prepare a command prefix on the host before the launcher forks
    /// or enters the target namespaces. A new scope must never replace a
    /// live launch, even for a second invocation of the same application.
    pub fn prepare(&mut self, app: Application) -> Result<Command, IdentityError> {
        let (unit, command) = scope_command()?;
        self.scopes.insert(unit, app);
        Ok(command)
    }

    /// The descriptor must come from the private bus's GetConnectionCredentials
    /// for the unique sender, never from a method argument supplied by the app.
    pub fn identify(&self, process: Option<BorrowedFd<'_>>) -> Result<&Application, IdentityError> {
        let process = process.ok_or(IdentityError::NoProcess)?;
        let groups = groups_of(process)?;
        let path = group(&groups)?.trim_start_matches('/');
        self.scopes
            .get(path)
            .or_else(|| self.scopes.get(unit(&groups).ok()?))
            .ok_or(IdentityError::UnknownLaunch)
    }
}

fn process_groups(
    process: BorrowedFd<'_>,
    lookup: impl FnOnce(u32) -> io::Result<String>,
) -> Result<String, IdentityError> {
    let pid = live_pid(process)?;
    let groups = lookup(pid)?;
    // A numeric PID can be reused during the procfs lookup. Recheck the
    // original descriptor, which cannot start pointing at the new process.
    if live_pid(process)? != pid {
        return Err(IdentityError::NoProcess);
    }
    Ok(groups)
}

fn live_pid(process: BorrowedFd<'_>) -> Result<u32, IdentityError> {
    let path = format!("/proc/self/fdinfo/{}", process.as_raw_fd());
    fs::read_to_string(path)?
        .lines()
        .find_map(|line| line.strip_prefix(PID_FIELD))
        .and_then(|pid| pid.trim().parse::<u32>().ok())
        .filter(|&pid| pid != 0)
        .ok_or(IdentityError::NoProcess)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::AsFd;
    use std::os::unix::fs::symlink;

    #[test]
    fn snap_revision_is_independent_of_invocation_identity() {
        let dir = crate::util::scratch("portal-snap");
        let current = dir.join("current");
        let binary = current.join("firefox");
        let options = Cli::default();
        for revision in ["100", "101"] {
            fs::create_dir(dir.join(revision)).unwrap();
            fs::write(dir.join(revision).join("firefox"), revision).unwrap();
            symlink(revision, &current).unwrap();
            assert_eq!(fs::read_to_string(&binary).unwrap(), revision);
            assert_eq!(
                Application::from_launch(&options, &binary).unwrap(),
                Application::Invocation(binary.clone())
            );
            fs::remove_file(&current).unwrap();
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reaped_peer_cannot_acquire_a_replacement_process_scope() {
        use rustix::process::{pidfd_open, Pid, PidfdFlags};
        // Bound the child lifetime even if the test aborts before the lookup.
        const LIFETIME_SECONDS: &str = "10";
        let mut peer = Command::new("sleep").arg(LIFETIME_SECONDS).spawn().unwrap();
        let process = pidfd_open(Pid::from_child(&peer), PidfdFlags::empty()).unwrap();
        let result = process_groups(process.as_fd(), |pid| {
            assert_eq!(pid, peer.id());
            peer.kill()?;
            peer.wait()?;
            // Simulate /proc/<pid>/cgroup belonging to a replacement.
            Ok("0::/app.slice/replacement.scope".into())
        });
        assert!(matches!(result, Err(IdentityError::NoProcess)));
    }

    #[test]
    fn missing_or_non_process_descriptors_are_rejected() {
        let launches = Launches::default();
        let file = fs::File::open("/dev/null").unwrap();
        for fd in [None, Some(file.as_fd())] {
            assert!(matches!(
                launches.identify(fd),
                Err(IdentityError::NoProcess)
            ));
        }
    }
}
