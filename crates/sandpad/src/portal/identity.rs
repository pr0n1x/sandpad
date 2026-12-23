//! A user scope follows forks and reparenting, including commands that
//! enter an existing sandbox. The bus supplies the caller's process fd.

use crate::cli::{Cli, CliError};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd};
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

impl Launches {
    /// Prepare a command prefix on the host before the launcher forks
    /// or enters the target namespaces. A new scope must never replace a
    /// live launch, even for a second invocation of the same application.
    pub fn prepare(&mut self, app: Application) -> Result<Command, IdentityError> {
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
        self.scopes.insert(unit, app);
        Ok(command)
    }

    /// The descriptor must come from the private bus's GetConnectionCredentials
    /// for the unique sender, never from a method argument supplied by the app.
    pub fn identify(&self, process: Option<BorrowedFd<'_>>) -> Result<&Application, IdentityError> {
        let process = process.ok_or(IdentityError::NoProcess)?;
        let groups = process_groups(process, |pid| {
            fs::read_to_string(format!("/proc/{pid}/cgroup"))
        })?;
        let unit = groups
            .lines()
            .find_map(|line| line.strip_prefix(UNIFIED))
            .and_then(|path| path.rsplit('/').next())
            .ok_or(IdentityError::UnknownLaunch)?;
        self.scopes.get(unit).ok_or(IdentityError::UnknownLaunch)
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
