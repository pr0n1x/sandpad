//! Translate an entire URI list against the sandbox's live mount tree.
//! Input is untrusted on both sides. Match the directory entry as well as
//! its target, so moving a link never means moving the file it points at.

use super::{Direction, Error};
use crate::cli::Bind;
use crate::file_uri::{file_uri, local_path};
use rustix::fs::{self, Access, Mode, OFlags, ResolveFlags};
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// Bound the number of filesystem walks triggered by one offer.
const MAX_ITEMS: usize = 1024;
/// Limit both the supplied and expanded lists to one MiB per transfer.
pub(super) const MAX_BYTES: usize = 1024 * 1024;

pub(super) struct Mapping {
    home: PathBuf,
    backing: PathBuf,
    shares: Vec<PathBuf>,
    aliases: Vec<(PathBuf, PathBuf)>,
}

pub(super) struct View {
    mapping: Mapping,
    process: File,
}

pub(super) struct Selection {
    pub bytes: Vec<u8>,
    pub writable: bool,
    pub files: bool,
}

impl Mapping {
    pub fn new(home: &Path, backing: &Path, binds: &[Bind]) -> Self {
        Self {
            home: home.into(),
            backing: backing.into(),
            shares: binds.iter().map(|bind| bind.real.clone()).collect(),
            aliases: binds
                .iter()
                .filter_map(|bind| Some((bind.symlink_from.clone()?, bind.real.clone())))
                .collect(),
        }
    }

    pub fn attach(self, pid: i32) -> io::Result<View> {
        // Pin the process before bwrap is released. Its root is populated
        // later, by the time the first Wayland client can send a request.
        Ok(View {
            mapping: self,
            process: File::open(format!("/proc/{pid}"))?,
        })
    }

    fn resolve_alias(&self, path: &Path) -> PathBuf {
        self.aliases
            .iter()
            .filter_map(|(alias, real)| {
                path.strip_prefix(alias)
                    .ok()
                    .map(|tail| (alias, real.join(tail)))
            })
            .max_by_key(|(alias, _)| alias.components().count())
            .map_or_else(|| path.to_owned(), |(_, path)| path)
    }

    fn map(
        &self,
        roots: &Roots,
        direction: Direction,
        path: &Path,
    ) -> Result<(PathBuf, bool), Error> {
        let resolved = self.resolve_alias(path);
        let (source, destination, from, to) = match direction {
            Direction::ToHost => (&roots.inside, &roots.host, &self.home, &self.backing),
            Direction::ToBox => (&roots.host, &roots.inside, &self.backing, &self.home),
        };
        let shared = self.shares.iter().any(|share| resolved.starts_with(share));
        let private = resolved.strip_prefix(from).ok().map(|tail| {
            if tail.as_os_str().is_empty() {
                to.to_owned()
            } else {
                to.join(tail)
            }
        });
        if !shared && private.is_none() {
            return Err(Error::Unreachable);
        }
        let original = Item::open(source, path)?;
        if path != resolved && !original.same(&Item::open(source, &resolved)?) {
            return Err(Error::Unreachable);
        }
        let mut matched = None;
        for candidate in shared.then_some(resolved).into_iter().chain(private) {
            // Mount order, bind aliases and shadowing are reflected in the
            // kernel's lookup, including mounts below a writable parent.
            let Ok(item) = Item::open(destination, &candidate) else {
                continue;
            };
            if !original.same(&item) {
                continue;
            }
            if matched.is_some() {
                return Err(Error::Unreachable);
            }
            matched = Some((
                candidate,
                original.writable && item.writable && original.parent == item.parent,
            ));
        }
        matched.ok_or(Error::Unreachable)
    }
}

struct Roots {
    inside: File,
    host: File,
}

impl View {
    pub fn translate(&self, direction: Direction, bytes: Vec<u8>) -> Result<Selection, Error> {
        let roots = Roots {
            inside: File::from(fs::openat(
                &self.process,
                "root",
                OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
            )?),
            host: File::open("/")?,
        };
        translate(&bytes, |path| self.mapping.map(&roots, direction, path))
    }
}

fn translate(
    bytes: &[u8],
    mut map: impl FnMut(&Path) -> Result<(PathBuf, bool), Error>,
) -> Result<Selection, Error> {
    let list = std::str::from_utf8(bytes).map_err(|_| Error::Unreachable)?;
    let mut output = Vec::new();
    let mut writable = true;
    let mut files = false;
    let mut other = false;
    for (index, line) in list.lines().enumerate() {
        if index >= MAX_ITEMS || line.contains(['\0', '\r']) {
            return Err(Error::Unreachable);
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (scheme, _) = line.split_once(':').ok_or(Error::Unreachable)?;
        if !scheme.eq_ignore_ascii_case("file") {
            other = true;
            continue;
        }
        files = true;
        let path = local_path(line.strip_suffix('/').unwrap_or(line)).ok_or(Error::Unreachable)?;
        let (mapped, can_move) = map(&path)?;
        writable &= can_move;
        output.extend(file_uri(&mapped).bytes());
        output.extend(b"\r\n");
        if output.len() > MAX_BYTES {
            return Err(Error::Unreachable);
        }
    }
    if files == other {
        return Err(Error::Unreachable);
    }
    Ok(Selection {
        bytes: if files { output } else { bytes.to_vec() },
        writable,
        files,
    })
}

#[derive(PartialEq)]
struct Identity(u64, u64);

impl Identity {
    fn of(file: &File) -> io::Result<Self> {
        let meta = file.metadata()?;
        Ok(Self(meta.dev(), meta.ino()))
    }
}

struct Item {
    entry: Identity,
    target: Identity,
    parent: Identity,
    writable: bool,
}

impl Item {
    fn open(root: &File, path: &Path) -> Result<Self, Error> {
        let open = |path: &Path, flags| {
            fs::openat2(
                root,
                path,
                OFlags::PATH | OFlags::CLOEXEC | flags,
                Mode::empty(),
                ResolveFlags::IN_ROOT | ResolveFlags::NO_MAGICLINKS,
            )
            .map(File::from)
        };
        let entry = open(path, OFlags::NOFOLLOW)?;
        let target = open(path, OFlags::empty())?;
        let meta = target.metadata()?;
        let read = if meta.is_dir() {
            Access::READ_OK | Access::EXEC_OK
        } else if meta.is_file() {
            Access::READ_OK
        } else {
            return Err(Error::Unreachable);
        };
        // Follow the pinned descriptor so the access check includes the
        // read-only flag of the actual mount inside the box.
        let fd_path = |file: &File| format!("/proc/self/fd/{}", file.as_raw_fd());
        fs::access(fd_path(&target), read)?;
        let parent = open(path.parent().ok_or(Error::Unreachable)?, OFlags::DIRECTORY)?;
        let writable = fs::access(fd_path(&target), Access::WRITE_OK).is_ok()
            && fs::access(fd_path(&parent), Access::WRITE_OK | Access::EXEC_OK).is_ok();
        Ok(Self {
            entry: Identity::of(&entry)?,
            target: Identity::of(&target)?,
            parent: Identity::of(&parent)?,
            writable,
        })
    }

    fn same(&self, other: &Self) -> bool {
        self.entry == other.entry && self.target == other.target
    }
}
