//! System files a program refuses unless root or its user owns them, shown
//! as copies of yours.
//!
//! Why: the sandbox's user namespace maps one uid, yours. Every other
//! owner, the host's root included, reads as the overflow id 65534
//! (nobody) — and no unprivileged namespace can map the host's root. To
//! most programs that is only cosmetic, but a few check who owns what they
//! are about to trust: ssh reads the files its system config includes
//! (`/etc/ssh/ssh_config.d/`) only if root or the caller owns them, and
//! quits with "Bad owner or permissions" on anything else, whatever it was
//! asked to do.
//!
//! How: each such file is bound over with its own contents from memory
//! (bwrap's `--ro-bind-data`). The copy is created by bwrap as the
//! sandbox's uid, which is yours on the host and so "the caller" for the
//! app, also where the app is un-rooted (unroot.rs); the mode is kept.
//!
//! `--own PATH` adds files of the user's choice to the built-in ones, for
//! whatever else checks owners.
//!
//! Not in the `--root` view of a system layer: there every file already
//! reports your uid, and a bind would be in the way of an installer
//! replacing the file.

use crate::util::{absolute, die, memfd_bind_args, uid, warn};
use std::ffi::OsString;
use std::fs;
use std::os::fd::OwnedFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// Directories whose files are checked for their owner by what reads them.
const DIRS: [&str; 1] = ["/etc/ssh/ssh_config.d"];

/// More copies than this is not what the mechanism is for: each is a
/// descriptor and a mount of its own.
const MAX: usize = 256;

/// The bwrap arguments binding the copies, and the descriptors they name
/// (see `memfd_bind_args`). `mounts` is the bwrap arguments so far: the
/// files are read from where its binds take them, so a box's system layer
/// is seen as the app will see it, and the result must come after them on
/// the command line. `asked` is the --own paths, each a file or a
/// directory standing for the files in it.
///
/// What is built in is best effort and only root's files. What was asked
/// for is anything not yours, and has to be there.
pub fn args(mounts: &[OsString], asked: &[PathBuf]) -> (Vec<OwnedFd>, Vec<OsString>) {
    let binds: Vec<(PathBuf, PathBuf)> = mounts
        .windows(3)
        .filter(|w| ["--bind", "--ro-bind", "--ro-bind-try"].contains(&w[0].to_str().unwrap_or("")))
        .map(|w| (PathBuf::from(&w[1]), PathBuf::from(&w[2])))
        .collect();
    // (path inside, on the host, asked for)
    let mut files: Vec<(PathBuf, PathBuf, bool)> = Vec::new();
    let mut add = |path: &Path, asked: bool| {
        let found = resolve(&binds, path);
        if asked && found.is_none() {
            warn(format!("--own: {} is not a file", path.display()));
        }
        if let Some((inside, host)) = found {
            if !files.iter().any(|(i, ..)| *i == inside) {
                files.push((inside, host, asked));
            }
        }
    };
    let listed = |dir: &Path| -> Option<Vec<PathBuf>> {
        let mut names: Vec<OsString> = fs::read_dir(on_host(&binds, dir)?)
            .ok()?
            .flatten()
            .map(|e| e.file_name())
            .collect();
        names.sort();
        Some(names.iter().map(|n| dir.join(n)).collect())
    };
    for path in asked {
        match on_host(&binds, path).map(fs::metadata) {
            Some(Ok(m)) if m.is_dir() => {
                for f in listed(path).unwrap_or_default() {
                    // what else is in a directory is not an error
                    if resolve(&binds, &f).is_some() {
                        add(&f, true);
                    }
                }
            }
            Some(Ok(_)) => add(path, true),
            _ => die(
                1,
                format!(
                    "--own: {} is not in the sandbox (give its real path, without symlinked directories)",
                    path.display()
                ),
            ),
        }
    }
    for dir in DIRS {
        for f in listed(Path::new(dir)).unwrap_or_default() {
            add(&f, false);
        }
    }
    let mut fds = Vec::new();
    let mut args = Vec::new();
    for (inside, host, asked) in files {
        let Ok(meta) = fs::metadata(&host) else {
            continue;
        };
        // root's are the ones accepted on the host and refused here; one
        // of yours needs no copy
        if meta.uid() == uid() || (!asked && meta.uid() != 0) {
            continue;
        }
        let Ok(bytes) = fs::read(&host) else {
            // unreadable: it stays as it is
            if asked {
                warn(format!("--own: cannot read {}", inside.display()));
            }
            continue;
        };
        if fds.len() == MAX {
            die(1, format!("--own: more than {MAX} files"));
        }
        let perms = format!("{:04o}", meta.mode() & 0o777);
        let (fd, a) = memfd_bind_args("sandpad-owned", &bytes, &perms, &inside);
        fds.push(fd);
        args.extend(a);
    }
    (fds, args)
}

/// Where a path of the sandbox is on the host: under the source of the
/// bind with the longest destination containing it.
fn on_host(binds: &[(PathBuf, PathBuf)], inside: &Path) -> Option<PathBuf> {
    binds
        .iter()
        .filter_map(|(src, dest)| Some((dest, src.join(inside.strip_prefix(dest).ok()?))))
        .max_by_key(|(dest, _)| dest.components().count())
        .map(|(_, host)| host)
}

/// The regular file a path of the sandbox leads to, following symlinks the
/// way the sandbox will (an absolute target is the sandbox's, not the
/// host's): its path inside and on the host. Only the last component is
/// followed, which is all a config directory's entries need.
fn resolve(binds: &[(PathBuf, PathBuf)], path: &Path) -> Option<(PathBuf, PathBuf)> {
    let mut inside = path.to_path_buf();
    for _ in 0..8 {
        let host = on_host(binds, &inside)?;
        let meta = fs::symlink_metadata(&host).ok()?;
        if meta.file_type().is_symlink() {
            inside = absolute(&inside.parent()?.join(fs::read_link(&host).ok()?));
        } else {
            return meta.is_file().then_some((inside, host));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_found_under_the_deepest_bind() {
        let binds = vec![
            (PathBuf::from("/box/.mnt/user/etc"), PathBuf::from("/etc")),
            (PathBuf::from("/elsewhere"), PathBuf::from("/etc/ssh")),
            (PathBuf::from("/usr"), PathBuf::from("/usr")),
        ];
        let host = |p: &str| on_host(&binds, Path::new(p));
        assert_eq!(
            host("/etc/passwd"),
            Some("/box/.mnt/user/etc/passwd".into())
        );
        assert_eq!(host("/etc/ssh/x"), Some("/elsewhere/x".into()));
        assert_eq!(host("/usr/lib/x"), Some("/usr/lib/x".into()));
        assert_eq!(host("/var/x"), None);
    }
}
