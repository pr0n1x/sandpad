//! Translate only the file returned by a successful host request. The
//! sandbox init's root describes the mounted view, including shadowed binds.

use super::Error;
use percent_encoding::{percent_decode_str, percent_encode, AsciiSet, NON_ALPHANUMERIC};
use rustix::fs::{self, AtFlags, Mode, OFlags, ResolveFlags, CWD};
use rustix::io::Errno;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

/// URI paths retain separators and unreserved bytes.
const ESCAPE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'.')
    .remove(b'-')
    .remove(b'_')
    .remove(b'~');
/// Keep reads of app-controlled settings bounded even on a growing file.
const SETTINGS_LIMIT: u64 = 64 * 1024;
/// Limit collision searches in directories populated by the app.
const MAX_NAMES: u32 = 10_000;
/// Only this assignment matters. The file is data, never shell input.
const PICTURES: &str = "XDG_PICTURES_DIR=";
/// The sandbox mounts a separate tmpfs here on every launch.
const TEMP: &str = "/tmp";

pub(crate) struct Files {
    home: PathBuf,
    backing: PathBuf,
    aliases: Vec<(PathBuf, PathBuf)>,
    noninteractive: bool,
}

impl Files {
    pub(crate) fn new(
        home: &Path,
        backing: &Path,
        binds: &[crate::cli::Bind],
        noninteractive: bool,
    ) -> Self {
        Self {
            home: home.into(),
            backing: backing.into(),
            aliases: binds
                .iter()
                .filter_map(|bind| Some((bind.symlink_from.clone()?, bind.real.clone())))
                .collect(),
            noninteractive,
        }
    }

    pub(super) fn attach(self, init: i32) -> Result<View, Error> {
        // Pin procfs now, before a PID can be reused. bwrap finishes
        // constructing the root before it runs a requesting client.
        let process = File::open(format!("/proc/{init}"))?;
        let backing = File::open(&self.backing)?;
        Ok(View {
            files: self,
            process,
            backing,
        })
    }
}

pub(super) struct View {
    files: Files,
    process: File,
    backing: File,
}

impl View {
    pub(super) fn permits(&self, interactive: bool) -> bool {
        interactive || self.files.noninteractive
    }

    pub(super) fn translate(
        &self,
        uri: &str,
        cancelled: impl Fn() -> bool,
    ) -> Result<String, Error> {
        let path = local_path(uri).ok_or(Error::Response)?;
        let host = File::open("/")?;
        let alias = self
            .files
            .aliases
            .iter()
            .filter_map(|(alias, real)| {
                path.strip_prefix(alias)
                    .ok()
                    .map(|relative| (alias, real.join(relative)))
            })
            .max_by_key(|(alias, _)| alias.components().count());
        let mut source = match alias {
            Some((_, ref resolved)) => {
                // Only an explicit bind can authorize a symlink spelling.
                // Re-check the target in case the host alias was replaced.
                let source = regular(&host, resolved, ResolveFlags::NO_SYMLINKS)?;
                if !visible(&host, &path, &source) {
                    return Err(Error::Response);
                }
                source
            }
            None => regular(&host, &path, ResolveFlags::NO_SYMLINKS)?,
        };
        let root = File::from(
            fs::openat(
                &self.process,
                "root",
                OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(io::Error::from)?,
        );
        let home = &self.files.home;
        // Real paths are mounted at the same path. A path under the
        // backing home may instead be visible under the sandbox's HOME.
        if visible(&root, &path, &source) {
            return Ok(file_uri(&path));
        }
        if let Some((_, resolved)) = alias {
            if visible(&root, &resolved, &source) {
                return Ok(file_uri(&resolved));
            }
        }
        if let Ok(relative) = path.strip_prefix(&self.files.backing) {
            let mapped = home.join(relative);
            if visible(&root, &mapped, &source) {
                return Ok(file_uri(&mapped));
            }
        }
        let name = path.file_name().ok_or(Error::Response)?;
        let parent = path.parent().ok_or(Error::Response)?;
        let (base, dir, relative) = if !path.starts_with(home) && path.starts_with(TEMP) {
            let tmp = base_dir(&root, Path::new(TEMP))?;
            if tmp.metadata()?.dev() == std::fs::metadata(TEMP)?.dev()
                || fs::fstatfs(&tmp).map_err(io::Error::from)?.f_type != libc::TMPFS_MAGIC
            {
                return Err(Error::Destination);
            }
            (
                Path::new(TEMP),
                tmp,
                parent
                    .strip_prefix(TEMP)
                    .map_err(|_| Error::Destination)?
                    .to_owned(),
            )
        } else {
            let private = base_dir(&root, home)?;
            if !same(&private, &self.backing)? {
                return Err(Error::Destination);
            }
            let relative = match parent.strip_prefix(home) {
                Ok(relative) => relative.to_owned(),
                Err(_) => pictures(&private, home)
                    .or_else(|| pictures(&File::open(home).ok()?, home))
                    .unwrap_or_else(|| PathBuf::from("Pictures"))
                    .join("Screenshots"),
            };
            (home.as_path(), private, relative)
        };
        if cancelled() {
            return Err(Error::Disconnected);
        }
        let target = directories(dir, &relative)?;
        let (filename, copy) = publish(&mut source, &target, name, cancelled)?;
        let inside = base.join(relative).join(filename);
        if !visible(&root, &inside, &copy) {
            return Err(Error::Destination);
        }
        Ok(file_uri(&inside))
    }
}

fn local_path(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file://")?;
    let path = path
        .strip_prefix("localhost")
        .filter(|rest| rest.starts_with('/'))
        .unwrap_or(path);
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains(['?', '#'])
        || path
            .as_bytes()
            .split(|byte| *byte == b'%')
            .skip(1)
            .any(|chunk| chunk.len() < 2 || !chunk[..2].iter().all(u8::is_ascii_hexdigit))
    {
        return None;
    }
    let bytes = percent_decode_str(path).collect::<Vec<_>>();
    if bytes.contains(&0) || bytes.ends_with(b"/") {
        return None;
    }
    let path = PathBuf::from(OsString::from_vec(bytes));
    if path.components().any(|part| part == Component::ParentDir) {
        return None;
    }
    Some(path)
}

fn file_uri(path: &Path) -> String {
    format!(
        "file://{}",
        percent_encode(path.as_os_str().as_bytes(), ESCAPE)
    )
}

fn same(a: &File, b: &File) -> io::Result<bool> {
    let a = a.metadata()?;
    let b = b.metadata()?;
    Ok((a.dev(), a.ino()) == (b.dev(), b.ino()))
}

fn regular(root: &File, path: &Path, resolve: ResolveFlags) -> io::Result<File> {
    // Check type before opening for data. A FIFO or device substituted
    // under an untrusted path must never be opened by the owner.
    let fd = File::from(fs::openat2(
        root,
        path,
        OFlags::PATH | OFlags::CLOEXEC,
        Mode::empty(),
        resolve | ResolveFlags::IN_ROOT | ResolveFlags::NO_MAGICLINKS,
    )?);
    if !fd.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    File::open(format!("/proc/self/fd/{}", fd.as_raw_fd()))
}

fn visible(root: &File, path: &Path, source: &File) -> bool {
    regular(root, path, ResolveFlags::empty())
        .and_then(|file| same(&file, source))
        .unwrap_or(false)
}

fn base_dir(root: &File, path: &Path) -> io::Result<File> {
    Ok(File::from(fs::openat2(
        root,
        path,
        OFlags::PATH | OFlags::CLOEXEC | OFlags::DIRECTORY,
        Mode::empty(),
        ResolveFlags::IN_ROOT | ResolveFlags::NO_SYMLINKS,
    )?))
}

fn pictures(dir: &File, home: &Path) -> Option<PathBuf> {
    let mut settings = String::new();
    regular(
        dir,
        Path::new(".config/user-dirs.dirs"),
        ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
    )
    .ok()?
    .take(SETTINGS_LIMIT + 1)
    .read_to_string(&mut settings)
    .ok()?;
    if settings.len() as u64 > SETTINGS_LIMIT {
        return None;
    }
    settings.lines().find_map(|line| {
        let value = line
            .trim()
            .strip_prefix(PICTURES)?
            .strip_prefix('"')?
            .strip_suffix('"')?;
        let relative = if let Some(path) = value.strip_prefix("$HOME/") {
            Path::new(path)
        } else {
            Path::new(value).strip_prefix(home).ok()?
        };
        if relative.as_os_str().is_empty()
            || relative.to_str()?.contains(['$', '\x60', '\\', '"'])
            || !relative
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        {
            return None;
        }
        Some(relative.to_path_buf())
    })
}

fn directories(mut dir: File, path: &Path) -> io::Result<File> {
    for part in path.components() {
        let Component::Normal(name) = part else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        match fs::mkdirat(&dir, name, Mode::RWXU) {
            Ok(()) | Err(Errno::EXIST) => (),
            Err(error) => return Err(error.into()),
        }
        dir = File::from(fs::openat2(
            &dir,
            name,
            OFlags::PATH | OFlags::CLOEXEC | OFlags::DIRECTORY,
            Mode::empty(),
            ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
        )?);
    }
    Ok(dir)
}

fn numbered(name: &OsStr, index: u32) -> OsString {
    if index == 0 {
        return name.to_owned();
    }
    let path = Path::new(name);
    let mut candidate = path.file_stem().unwrap_or(name).to_owned();
    candidate.push(format!(" ({index})"));
    if let Some(ext) = path.extension() {
        candidate.push(".");
        candidate.push(ext);
    }
    candidate
}

fn publish(
    source: &mut impl Read,
    dir: &File,
    name: &OsStr,
    cancelled: impl Fn() -> bool,
) -> io::Result<(OsString, File)> {
    // An unnamed inode cannot be stolen, observed half-written or left
    // behind after a failed copy. linkat publishes it only at a free name.
    let mut copy = File::from(fs::openat(
        dir,
        ".",
        OFlags::TMPFILE | OFlags::WRONLY | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?);
    io::copy(source, &mut copy)?;
    copy.sync_all()?;
    let staged = format!("/proc/self/fd/{}", copy.as_raw_fd());
    for index in 0..MAX_NAMES {
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let candidate = numbered(name, index);
        match fs::linkat(CWD, &staged, dir, &candidate, AtFlags::SYMLINK_FOLLOW) {
            Ok(()) => return Ok((candidate, copy)),
            Err(Errno::EXIST) => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_local_file_uris_round_trip() {
        let path = Path::new("/tmp/a #/Изображения.png");
        assert_eq!(local_path(&file_uri(path)).as_deref(), Some(path));
        assert_eq!(
            local_path("file://localhost/tmp/a%20b").unwrap(),
            Path::new("/tmp/a b")
        );
        for uri in [
            "https://example.org/a",
            "file://host/a",
            "file:///tmp/%2e%2e/a",
            "file:///tmp/%00",
            "file:///tmp/half%2",
            "file:///tmp/a#fragment",
            "file:///tmp/a?query",
        ] {
            assert!(local_path(uri).is_none(), "{uri}");
        }
    }

    #[test]
    fn failed_and_cancelled_copies_never_publish() {
        let scratch = crate::util::scratch("shot-failure");
        let dir = File::open(&scratch).unwrap();
        let name = OsStr::new("shot.png");
        // Reading a directory fails after staging the destination file.
        let mut invalid = File::open(&scratch).unwrap();
        assert!(publish(&mut invalid, &dir, name, || false).is_err());
        assert_eq!(
            publish(&mut &b"pending"[..], &dir, name, || true)
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted
        );
        assert_eq!(fs::read_dir(&scratch).unwrap().count(), 0);
        fs::remove_dir_all(scratch).unwrap();
    }

    #[test]
    fn simultaneous_publications_keep_both_originals() {
        let scratch = crate::util::scratch("shot-collision");
        let dir = File::open(&scratch).unwrap();
        let name = OsStr::new("shot.png");
        fs::write(scratch.join(name), "original").unwrap();
        std::thread::scope(|scope| {
            for mut bytes in [&b"first"[..], &b"second"[..]] {
                let target = &dir;
                scope.spawn(move || {
                    let (filename, _file) = publish(&mut bytes, target, name, || false).unwrap();
                    assert_ne!(filename, name);
                });
            }
        });
        assert_eq!(fs::read_to_string(scratch.join(name)).unwrap(), "original");
        let mut contents = ["shot (1).png", "shot (2).png"]
            .map(|file| fs::read_to_string(scratch.join(file)).unwrap());
        contents.sort();
        assert_eq!(contents, ["first", "second"]);
        fs::remove_dir_all(scratch).unwrap();
    }

    #[test]
    fn pictures_settings_are_data_under_private_home() {
        let scratch = crate::util::scratch("shot-dirs");
        let dir = File::open(&scratch).unwrap();
        fs::create_dir(scratch.join(".config")).unwrap();
        let config = scratch.join(".config/user-dirs.dirs");
        for invalid in [
            "/etc",
            "$HOME/../escape",
            "$HOME//outside",
            "$HOME/$(id)",
            "$HOME/",
        ] {
            fs::write(&config, format!("XDG_PICTURES_DIR=\"{invalid}\"")).unwrap();
            assert!(pictures(&dir, &scratch).is_none());
        }
        fs::write(
            &config,
            format!("XDG_PICTURES_DIR=\"{}/Pictures\"", scratch.display()),
        )
        .unwrap();
        assert_eq!(pictures(&dir, &scratch).unwrap(), Path::new("Pictures"));
        fs::remove_dir_all(scratch).unwrap();
    }
}
