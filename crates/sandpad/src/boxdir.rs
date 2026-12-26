//! The box: everything the app keeps, laid out like `/`. `<box>$HOME` is
//! bound as the sandbox home; `<box>/usr`, `/etc`, `/opt`, `/var` are the
//! writable upper layers of the system, once a `--root` run created them.

use crate::util::{
    absent_ok, exists, gid, has_mounts_under, has_xattr, is_mountpoint, mounts_under, realpath_m,
    run, set_xattr, uid, warn,
};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// The system dirs that get a layer.
const LAYERED: [&str; 4] = ["usr", "etc", "opt", "var"];

/// fuse-overlayfs' ownership record (xattr_permissions=2): "uid:gid:mode"
const OWNER_XATTR: &str = "user.containers.override_stat";

/// Compiled by build.rs from rootshim.c; see there for why --root needs it.
static ROOTSHIM: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rootshim.so"));
/// Where it is bound inside: under /usr, a path AppArmor lets every program
/// load libraries from (some coreutils applets are confined separately).
/// The shim's name under the sandbox's runtime dir (`rootshim_inside`).
pub const ROOTSHIM_NAME: &str = "sandpad-rootshim.so";

/// Where the shim is inside, given the runtime dir (the same path as on
/// the host: bwrap creates it there).
pub fn rootshim_inside(runtime: &Path) -> PathBuf {
    runtime.join(ROOTSHIM_NAME)
}

/// How preparing a box fails.
#[derive(Debug, thiserror::Error)]
pub enum BoxError {
    #[error("cannot create {path}")]
    Create { path: PathBuf, source: io::Error },
    #[error("{path} is in use (its layers are mounted); stop its sandboxes first")]
    InUse { path: PathBuf },
    #[error("cannot remove {path}")]
    Remove { path: PathBuf, source: io::Error },
    #[error("cannot open {path}")]
    Open { path: PathBuf, source: io::Error },
    #[error("cannot lock {path}")]
    Lock { path: PathBuf, source: io::Error },
    #[error(
        "this box has a system layer, which needs fuse-overlayfs (apt install fuse-overlayfs)"
    )]
    NoFuseOverlayfs,
    #[error("the box's /etc/localtime or /etc/timezone masks the requested time zone")]
    ZoneConflict,
    #[error("the box's /etc/resolv.conf symlink conflicts with the host resolver path")]
    ResolverConflict,
    #[error("--machine-id: cannot safely override {path} in this filesystem layout")]
    MachineIdConflict { path: PathBuf },
    #[error("fuse-overlayfs failed to mount {dir}")]
    Mount { dir: PathBuf },
    #[error(
        "--own: {path} is not in the sandbox (give its real path, without symlinked directories)"
    )]
    OwnOutside { path: PathBuf },
    #[error("--own: more than {max} files")]
    OwnTooMany { max: usize },
    #[error(transparent)]
    Memory(#[from] crate::util::UtilError),
}

pub struct BoxDir {
    path: PathBuf,
    /// `<box>$HOME`, bound as the sandbox $HOME
    pub home: PathBuf,
}

impl BoxDir {
    /// The box directory itself.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// -b: a bare NAME is a box under ~/sandpad, anything with a slash is a
/// directory; default: the shared box ~/sandpad/default.
pub fn resolve(opt: Option<&str>, home: &Path) -> Result<BoxDir, BoxError> {
    let boxes = home.join("sandpad");
    let path = match opt {
        Some(s) if s.contains('/') => realpath_m(Path::new(s)),
        Some(name) => boxes.join(name),
        None => boxes.join("default"),
    };
    let rel_home = home.strip_prefix("/").unwrap_or(home);
    let box_home = path.join(rel_home);
    fs::create_dir_all(&box_home).map_err(|source| BoxError::Create {
        path: box_home.clone(),
        source,
    })?;
    Ok(BoxDir {
        path,
        home: box_home,
    })
}

/// --reset-system: back to the host's system, home untouched. Not while a
/// sandbox runs on the box: its daemons would keep serving from
/// directories pulled away under them. The lock says who is on the box;
/// with nobody there, what is still mounted was left by a sandbox that
/// died without taking it down, and goes now — unless something holds it
/// (a sandbox from before the lock), which is in use after all.
pub fn reset_system(b: &BoxDir) -> Result<(), BoxError> {
    let lock = LayerLock::acquire(b)?;
    if !lock.alone() || !unmount_under(&b.path.join(".mnt")).is_empty() {
        return Err(BoxError::InUse {
            path: b.path.clone(),
        });
    }
    make_removable(&b.path.join(".work")); // overlay scratch dirs can be mode 000
    for d in LAYERED.iter().chain([".work", ".mnt"].iter()) {
        let p = b.path.join(d);
        if p.exists() {
            fs::remove_dir_all(&p).map_err(|source| BoxError::Remove { path: p, source })?;
        }
    }
    Ok(())
}

/// `chmod -R u+rwX`: give the owner access to everything under `dir`, so
/// it can be removed (the kernel overlay used to leave mode-000 work dirs).
fn make_removable(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(meta) = fs::symlink_metadata(dir) else {
        return;
    };
    if !meta.is_dir() {
        return;
    }
    let opened = |p: &Path, mode: u32| {
        if let Err(error) = fs::set_permissions(p, fs::Permissions::from_mode(mode)) {
            warn(format!("cannot make {} removable: {error}", p.display()));
        }
    };
    opened(dir, meta.mode() | 0o700);
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            match fs::symlink_metadata(&p) {
                Ok(m) if m.is_dir() => make_removable(&p),
                Ok(m) if m.is_file() => opened(&p, m.mode() | 0o600),
                _ => {}
            }
        }
    }
}

/// A box has a system layer once a --root run created it.
pub fn has_layer(b: &BoxDir) -> bool {
    LAYERED.iter().any(|d| b.path.join(d).is_dir())
}

pub struct Layer {
    /// The effective /etc, including the box's own resolver file.
    etc: PathBuf,
    /// Only a system layer brings a host D-Bus machine ID into /var.
    var: Option<PathBuf>,
    /// bwrap arguments binding the layered views (or the plain ro-binds)
    pub args: Vec<OsString>,
    /// this sandbox's share of the box's layers: held while it runs, and
    /// the last one dropped unmounts them
    pub lock: Option<LayerLock>,
}

impl Layer {
    /// Bind one read-only ID at both standard locations after user mounts.
    /// A conventional D-Bus symlink already follows the /etc override.
    pub fn install_machine_id(
        &self,
        setting: &str,
        binds: &[crate::cli::Bind],
        args: &mut Vec<OsString>,
        fds: &mut Vec<OwnedFd>,
    ) -> Result<(), BoxError> {
        let system = Path::new("/etc/machine-id");
        let dbus = Path::new("/var/lib/dbus/machine-id");
        for path in [system, dbus] {
            if binds.iter().any(|bind| {
                path.starts_with(&bind.real)
                    || bind
                        .symlink_from
                        .as_ref()
                        .is_some_and(|alias| path.starts_with(alias))
            }) {
                return Err(BoxError::MachineIdConflict { path: path.into() });
            }
        }
        if !fs::symlink_metadata(self.etc.join("machine-id")).is_ok_and(|meta| meta.is_file()) {
            return Err(BoxError::MachineIdConflict {
                path: system.into(),
            });
        }
        let id = if setting == crate::cli::RANDOM_MACHINE_ID {
            let path = Path::new("/proc/sys/kernel/random/uuid");
            fs::read_to_string(path)
                .map_err(|source| BoxError::Open {
                    path: path.into(),
                    source,
                })?
                .replace('-', "")
        } else {
            format!("{setting}\n")
        };
        let mut bind = |dest: &Path| -> Result<(), BoxError> {
            let (fd, mount) =
                crate::util::memfd_bind_args("sandpad-machine-id", id.as_bytes(), "0444", dest)?;
            fds.push(fd);
            args.extend(mount);
            Ok(())
        };
        bind(system)?;
        if let Some(var) = &self.var {
            // Avoid following a box-controlled parent symlink on the host or
            // creating persistent mountpoints in a layer with no D-Bus file.
            for entry in ["lib", "lib/dbus", "lib/dbus/machine-id"] {
                let path = var.join(entry);
                let meta = match fs::symlink_metadata(&path) {
                    Ok(meta) => meta,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                    Err(source) => return Err(BoxError::Open { path, source }),
                };
                if entry == "lib/dbus/machine-id" {
                    if meta.is_file() {
                        break;
                    }
                    if fs::read_link(path).is_ok_and(|target| {
                        target == system || target == Path::new("../../../etc/machine-id")
                    }) {
                        return Ok(());
                    }
                } else if meta.is_dir() {
                    continue;
                }
                return Err(BoxError::MachineIdConflict { path: dbus.into() });
            }
        }
        bind(dbus)
    }

    /// A box can replace the host's symlink with a regular file. Only
    /// follow a symlink when its target is also the host's resolver.
    pub fn resolver_path(&self) -> Result<PathBuf, BoxError> {
        let host = Path::new("/etc/resolv.conf");
        let effective = self.etc.join("resolv.conf");
        match fs::read_link(&effective) {
            Ok(link) if fs::read_link(host).is_ok_and(|target| target == link) => {
                Ok(realpath_m(host))
            }
            Ok(_) => Err(BoxError::ResolverConflict),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::InvalidInput | io::ErrorKind::NotFound
                ) =>
            {
                Ok(host.to_owned())
            }
            Err(source) => Err(BoxError::Open {
                path: effective,
                source,
            }),
        }
    }
}

/// Who is on the box's layers: `<box>/.mnt.lock`, locked by byte range.
///
/// Byte 1 is read-locked by every sandbox using the layers, from before it
/// looks at the mounts until it has exited: the one that can then
/// write-lock it is the last one out, and unmounts everything under
/// `.mnt` — not just what it mounted itself, so what a run left behind
/// (a plain `-z` run joining a --root sandbox mounts the plain view first,
/// then has no use for it) goes with the last user. Byte 0 is write-locked
/// while the layers are checked and mounted, and while the last one out
/// takes them down, so two starters can't both find a mountpoint missing
/// and stack two daemons over one upper dir, and a starter can't slip in
/// between "nobody else is here" and the unmounts.
///
/// Open file description locks: a forked helper's copy of the descriptor
/// is the same lock, not a conflicting one, and the lock lives exactly as
/// long as the description does.
pub struct LayerLock {
    file: fs::File,
    mnt: PathBuf,
    private_etc: Option<PathBuf>,
}

/// the lock's bytes
const SETUP: i64 = 0;
const USERS: i64 = 1;

impl LayerLock {
    /// Byte 0 exclusively, byte 1 shared: the box is ours to set up. Waits
    /// for a sandbox setting up or taking down.
    fn acquire(b: &BoxDir) -> Result<LayerLock, BoxError> {
        let path = b.path.join(".mnt.lock");
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|source| BoxError::Open {
                path: path.clone(),
                source,
            })?;
        // not a LayerLock yet: one that failed to lock has no layers to
        // take down when it goes
        for (byte, kind) in [(SETUP, libc::F_WRLCK), (USERS, libc::F_RDLCK)] {
            set_lock(&file, byte, kind, true).map_err(|source| BoxError::Lock {
                path: path.clone(),
                source,
            })?;
        }
        Ok(LayerLock {
            file,
            mnt: b.path.join(".mnt"),
            private_etc: None,
        })
    }

    /// Set up: let others start and stop. Still a user.
    fn setup_done(&self) {
        if let Err(error) = self.set(SETUP, libc::F_UNLCK, true) {
            warn(format!("cannot release the box's setup lock: {error}"));
        }
    }

    /// Is this the only sandbox on the box? Yes leaves byte 1 write-locked:
    /// nobody starts until this lock is dropped.
    fn alone(&self) -> bool {
        self.set(USERS, libc::F_WRLCK, false).is_ok()
    }

    fn set(&self, byte: i64, kind: i32, wait: bool) -> io::Result<()> {
        set_lock(&self.file, byte, kind, wait)
    }
}

/// Lock or unlock one byte of the lock file, as an open file description
/// lock; `wait` for whoever holds it.
fn set_lock(file: &fs::File, byte: i64, kind: i32, wait: bool) -> io::Result<()> {
    let fl = libc::flock {
        l_type: kind as i16,
        l_whence: libc::SEEK_SET as i16,
        l_start: byte,
        l_len: 1,
        l_pid: 0,
    };
    let cmd = if wait {
        libc::F_OFD_SETLKW
    } else {
        libc::F_OFD_SETLK
    };
    loop {
        // SAFETY: a valid descriptor and a filled-in flock
        if unsafe { libc::fcntl(file.as_raw_fd(), cmd, &fl) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

impl Drop for LayerLock {
    fn drop(&mut self) {
        if let Some(dir) = self.private_etc.take() {
            if is_mountpoint(&dir) && !fusermount(&["-u", "-z"], &dir) {
                warn(format!("cannot unmount {}", dir.display()));
            }
            if let Err(error) = fs::remove_dir(&dir) {
                warn(format!("cannot remove {}: {error}", dir.display()));
            }
        }
        // the last one out takes the layers down under the setup lock;
        // closing the file then releases both bytes. The lock says nobody
        // uses the layers, so they go outright; one something out of the
        // sandbox's reach still holds goes lazily, rather than stay
        if self.set(SETUP, libc::F_WRLCK, true).is_ok() && self.alone() {
            for m in unmount_under(&self.mnt) {
                fusermount(&["-u", "-z"], &m);
            }
        }
    }
}

/// Unmount everything under `.mnt`, outright; what is still held stays
/// mounted and is returned.
fn unmount_under(mnt: &Path) -> Vec<PathBuf> {
    mounts_under(mnt)
        .into_iter()
        .rev()
        .filter(|m| !fusermount(&["-u"], m))
        .collect()
}

fn fusermount(opts: &[&str], mnt: &Path) -> bool {
    std::process::Command::new("fusermount3")
        .args(opts)
        .arg(mnt)
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// The plain system binds /usr, /opt and /etc read-only.
pub fn plain() -> Layer {
    Layer {
        etc: "/etc".into(),
        var: None,
        args: [
            "--ro-bind",
            "/usr",
            "/usr",
            "--ro-bind-try",
            "/opt",
            "/opt",
            "--ro-bind",
            "/etc",
            "/etc",
        ]
        .iter()
        .map(OsString::from)
        .collect(),
        lock: None,
    }
}

/// Mount the box's system layer with fuse-overlayfs and return the binds.
///
/// The system dirs become fuse-overlayfs mounts — host dir as the read-only
/// lower layer, `<box>/DIR` as the writable upper, scratch space in
/// `<box>/.work` — so the app sees a writable system while the host never
/// changes. The mounts are made here on the host side, by this user through
/// the setuid fusermount3 like any sshfs, and bound into the sandbox: no
/// capability is needed inside, so Ubuntu's bwrap profile (which denies the
/// children all capabilities) stays as it is. `--root` adds squash_to_uid:
/// every file reports your uid, which the sandbox shows as root, so an
/// installer can edit, chown and replace whatever it can read (root-only
/// host files stay out of reach: nothing unprivileged reads them).
///
/// Ownership: inside, root and you are the same uid, so without bookkeeping
/// a file an installer creates would look like the app's own, writable. The
/// plain view is therefore mounted with xattr_permissions=2: fuse-overlayfs
/// records the owner of what the app creates or chowns in an xattr and
/// reports from it (and keeps the real file accessible to itself: it has no
/// capabilities, and a real mode-000 file would break lookups). The --root
/// view can't use that mode (the daemon would deny fake root wherever no
/// record says otherwise), so what --root runs install, like what is dropped
/// into the box from outside, carries no record — and before the plain view
/// is mounted everything unrecorded is labeled root's. Installed files are
/// thus read-only system files for the app; what the app creates is its.
///
/// A mount already present (another sandbox on this box, in the same mode:
/// the squashed and the plain view live under .mnt/root and .mnt/user) is
/// reused, not remounted; the last sandbox to leave the box unmounts
/// (LayerLock), and everything here runs under its setup lock, so the
/// mounts seen are the mounts there are.
pub fn mount_layer(b: &BoxDir, root: bool, timezone: Option<&Path>) -> Result<Layer, BoxError> {
    if !exists("fuse-overlayfs") {
        return Err(BoxError::NoFuseOverlayfs);
    }
    let mut lock = LayerLock::acquire(b)?;
    // Package managers need the layered /var.
    // dpkg's and apt's lock files are root-only on the host, so they can't be
    // copied up to be opened for writing; shadow them with empty box files
    for f in [
        "var/lib/dpkg/lock",
        "var/lib/dpkg/lock-frontend",
        "var/lib/dpkg/triggers/Lock",
        "var/lib/apt/lists/lock",
        "var/cache/apt/archives/lock",
    ] {
        let host = Path::new("/").join(f);
        let shadow = b.path.join(f);
        if host.exists() && fs::File::open(&host).is_err() && !shadow.exists() {
            let made = match shadow.parent() {
                Some(parent) => fs::create_dir_all(parent),
                None => Ok(()),
            }
            .and_then(|()| fs::File::create(&shadow).map(drop));
            if let Err(error) = made {
                warn(format!("cannot shadow /{f} in the box: {error}"));
            }
        }
    }
    work_dir(b);
    forget_old_rootshim(b);
    if !is_mountpoint(&b.path.join(".mnt/user/var"))
        && !is_mountpoint(&b.path.join(".mnt/root/var"))
    {
        rebuild_dpkg_status(b);
    }
    if !root {
        mark_root(b);
    }
    let mode = if root { "root" } else { "user" };
    let mut layer = Layer {
        etc: "/etc".into(),
        var: None,
        args: Vec::new(),
        lock: None,
    };
    for d in LAYERED {
        let dir = Path::new("/").join(d);
        if !dir.is_dir() {
            continue;
        }
        // Each override has its own lower directory. Only its sandbox
        // may see that mount, while writes still go to the box's upper.
        let zone = timezone.filter(|_| d == "etc");
        let mnt = if zone.is_some() {
            let path = tempfile::Builder::new()
                .prefix("etc-")
                .tempdir_in(&lock.mnt)
                .map_err(|source| BoxError::Create {
                    path: lock.mnt.clone(),
                    source,
                })?
                .keep();
            lock.private_etc = Some(path.clone());
            path
        } else {
            b.path.join(".mnt").join(mode).join(d)
        };
        let upper = b.path.join(d);
        let work = b.path.join(".work").join(d);
        for p in [&mnt, &upper, &work] {
            fs::create_dir_all(p).map_err(|source| BoxError::Create {
                path: p.clone(),
                source,
            })?;
        }
        if !is_mountpoint(&mnt) {
            let extra = zone
                .map(|path| format!("{}:", path.display()))
                .unwrap_or_default();
            let mut opts = format!(
                "lowerdir={extra}{},upperdir={},workdir={}",
                dir.display(),
                upper.display(),
                work.display()
            );
            if root {
                opts += &format!(",squash_to_uid={},squash_to_gid={}", uid(), gid());
            } else {
                opts += ",xattr_permissions=2";
            }
            if !run("fuse-overlayfs", &["-o", &opts, &mnt.to_string_lossy()]) {
                return Err(BoxError::Mount { dir });
            }
        }
        if let Some(zone) = zone {
            let expected =
                fs::read_link(zone.join("localtime")).map_err(|source| BoxError::Open {
                    path: zone.join("localtime"),
                    source,
                })?;
            if !fs::read_link(mnt.join("localtime")).is_ok_and(|target| target == expected)
                || !fs::symlink_metadata(mnt.join("timezone")).is_ok_and(|meta| meta.is_file())
            {
                return Err(BoxError::ZoneConflict);
            }
        }
        if d == "etc" {
            layer.etc = mnt.clone();
        } else if d == "var" {
            layer.var = Some(mnt.clone());
        }
        layer
            .args
            .extend(["--bind".into(), mnt.into_os_string(), dir.into_os_string()]);
    }
    lock.setup_done();
    layer.lock = Some(lock);
    Ok(layer)
}

/// --root: the shim, handed to bwrap from memory and bound inside under
/// the runtime dir, so the box holds no copy of it. The descriptor is
/// bwrap's to read (`--ro-bind-data` takes it to EOF); it must stay open,
/// and inheritable, until bwrap has started.
pub fn rootshim_args(runtime: &Path) -> Result<(OwnedFd, Vec<OsString>), BoxError> {
    let bound =
        crate::util::memfd_bind_args(ROOTSHIM_NAME, ROOTSHIM, "0755", &rootshim_inside(runtime))?;
    Ok(bound)
}

/// Earlier versions kept the shim in the box: a copy in `.work/` and an
/// empty mountpoint file in the system layer. Remove both, while the
/// layer is not mounted (a running fuse-overlayfs must not see its upper
/// dir change behind its back).
fn forget_old_rootshim(b: &BoxDir) {
    if has_mounts_under(&b.path.join(".mnt")) {
        return;
    }
    let forget = |p: &Path| {
        if let Err(error) = absent_ok(fs::remove_file(p)) {
            warn(format!("cannot remove {}: {error}", p.display()));
        }
    };
    forget(&b.path.join(".work/rootshim.so"));
    let placeholder = b.path.join("usr/lib").join(ROOTSHIM_NAME);
    if fs::symlink_metadata(&placeholder)
        .map(|m| m.is_file() && m.len() == 0)
        .unwrap_or(false)
    {
        forget(&placeholder);
    }
}

/// Before a plain mount: label everything unrecorded root's, real mode kept.
/// A stamp keeps the pass to what changed since the last one.
fn mark_root(b: &BoxDir) {
    work_dir(b);
    let stamp = b.path.join(".work/marked");
    let since = fs::metadata(&stamp)
        .ok()
        .map(|m| (m.mtime(), m.mtime_nsec()));
    /// The files that could not be labelled: how many, and the first.
    #[derive(Default)]
    struct Unlabelled {
        count: usize,
        first: Option<(PathBuf, io::Error)>,
    }
    impl Unlabelled {
        fn label(&mut self, p: &Path, mode: u32) {
            use std::os::unix::fs::PermissionsExt;
            let value = format!("0:0:{mode:o}");
            let labelled = set_xattr(p, OWNER_XATTR, &value).or_else(|error| {
                // a user xattr takes write access to the file itself: lend
                // it to a read-only one for the moment of the labelling
                if error.kind() != io::ErrorKind::PermissionDenied {
                    return Err(error);
                }
                let real = mode & 0o7777;
                fs::set_permissions(p, fs::Permissions::from_mode(real | 0o200))?;
                let set = set_xattr(p, OWNER_XATTR, &value);
                fs::set_permissions(p, fs::Permissions::from_mode(real)).and(set)
            });
            if let Err(error) = labelled {
                self.count += 1;
                self.first.get_or_insert_with(|| (p.to_path_buf(), error));
            }
        }
    }
    fn walk(dir: &Path, since: Option<(i64, i64)>, unlabelled: &mut Unlabelled) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            let Ok(m) = fs::symlink_metadata(&p) else {
                continue;
            };
            if m.is_dir() {
                walk(&p, since, unlabelled);
            }
            if !(m.is_dir() || m.is_file()) {
                continue;
            }
            if let Some((s, sn)) = since {
                if (m.ctime(), m.ctime_nsec()) <= (s, sn) {
                    continue;
                }
            }
            if !has_xattr(&p, OWNER_XATTR) {
                unlabelled.label(&p, m.mode());
            }
        }
    }
    let mut unlabelled = Unlabelled::default();
    for d in LAYERED {
        let top = b.path.join(d);
        if let Ok(m) = fs::symlink_metadata(&top) {
            let fresh = since
                .map(|(s, sn)| (m.ctime(), m.ctime_nsec()) > (s, sn))
                .unwrap_or(true);
            if fresh && !has_xattr(&top, OWNER_XATTR) {
                unlabelled.label(&top, m.mode());
            }
        }
        walk(&top, since, &mut unlabelled);
    }
    // the stamp says "all labelled up to here": the next run comes back to
    // what this one could not label
    match unlabelled.first {
        Some((path, error)) => warn(format!(
            "{} of the box's system files could not be labelled root's, the first {}: {error}",
            unlabelled.count,
            path.display()
        )),
        None => {
            if let Err(error) = fs::File::create(&stamp) {
                warn(format!("cannot write {}: {error}", stamp.display()));
            }
        }
    }
}

/// The box's `.work/`, where its layers keep their own files.
fn work_dir(b: &BoxDir) {
    let work = b.path.join(".work");
    if let Err(error) = fs::create_dir_all(&work) {
        warn(format!("cannot create {}: {error}", work.display()));
    }
}

/// dpkg's status is one file, so the first dpkg run in the box copies the
/// host's up and the copy then shadows it: packages the host installs or
/// upgrades later look missing inside. Rebuild it before mounting, when no
/// sandbox has the box mounted: the host's current status, with the
/// paragraphs of the packages the box installed itself (those have a file
/// list in the box's info/) replacing or appended.
fn rebuild_dpkg_status(b: &BoxDir) {
    let db = b.path.join("var/lib/dpkg");
    let Ok(box_status) = fs::read_to_string(db.join("status")) else {
        return;
    };
    let Ok(host_status) = fs::read_to_string("/var/lib/dpkg/status") else {
        return;
    };
    // the packages the box installed: pkg.list, or pkg:arch.list for non-native ones
    let box_pkgs: HashSet<String> = fs::read_dir(db.join("info"))
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter_map(|n| n.strip_suffix(".list").map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let tmp = db.join("status.tmp");
    let written = fs::write(&tmp, merge_status(&host_status, &box_status, &box_pkgs))
        .and_then(|()| fs::rename(&tmp, db.join("status")));
    if let Err(error) = written {
        warn(format!("cannot update the box's dpkg status: {error}"));
    }
}

/// The host's status with the box's paragraphs for `box_pkgs` replacing the
/// host's, or appended in the box's order when the host has none.
fn merge_status(host_status: &str, box_status: &str, box_pkgs: &HashSet<String>) -> String {
    // a paragraph's package as the two names its file list may have
    fn key(para: &str) -> (String, String) {
        let mut pkg = "";
        let mut arch = "";
        for line in para.lines() {
            if let Some(v) = line.strip_prefix("Package: ") {
                pkg = v
            }
            if let Some(v) = line.strip_prefix("Architecture: ") {
                arch = v
            }
        }
        (pkg.to_string(), format!("{pkg}:{arch}"))
    }
    let paragraphs = |s: &str| -> Vec<String> {
        s.split("\n\n")
            .map(str::trim_end)
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect()
    };
    let mut own: HashMap<String, String> = HashMap::new();
    let mut order: Vec<String> = Vec::new(); // keep box paragraphs in their own order when appended
    for p in paragraphs(box_status) {
        let (name, full) = key(&p);
        if box_pkgs.contains(&name) || box_pkgs.contains(&full) {
            if !own.contains_key(&full) {
                order.push(full.clone());
            }
            own.insert(full, p);
        }
    }
    let mut out = String::new();
    for p in paragraphs(host_status) {
        let (_, full) = key(&p);
        match own.remove(&full) {
            Some(ours) => {
                out += &ours;
            }
            None => {
                out += &p;
            }
        }
        out += "\n\n";
    }
    for full in order {
        if let Some(p) = own.remove(&full) {
            out += &p;
            out += "\n\n";
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    use crate::util::scratch;

    #[test]
    fn box_naming() {
        let d = scratch("box-naming");
        let home = d.join("home/user");
        let sb = home.join("sandpad");
        assert_eq!(resolve(None, &home).unwrap().path, sb.join("default"));
        assert_eq!(
            resolve(Some("mybox"), &home).unwrap().path,
            sb.join("mybox")
        );
        let explicit = d.join("elsewhere/box");
        assert_eq!(
            resolve(Some(explicit.to_str().unwrap()), &home)
                .unwrap()
                .path,
            explicit
        );
        // the sandbox home is <box>$HOME and gets created
        let b = resolve(Some("named"), &home).unwrap();
        assert_eq!(b.path, sb.join("named"));
        assert_eq!(
            b.home,
            sb.join("named")
                .join(home.strip_prefix("/").unwrap_or(&home))
        );
        assert!(b.home.is_dir());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn layer_detection_and_reset() {
        let d = scratch("box-reset");
        let b = resolve(
            Some(d.join("box").to_str().unwrap()),
            Path::new("/home/user"),
        )
        .unwrap();
        assert!(!has_layer(&b));
        fs::create_dir_all(b.path.join("etc/opt")).unwrap();
        fs::write(b.path.join("etc/opt/x"), "x").unwrap();
        fs::create_dir_all(b.path.join(".work/usr/work")).unwrap();
        fs::set_permissions(
            b.path.join(".work/usr/work"),
            fs::Permissions::from_mode(0o000),
        )
        .unwrap();
        fs::write(b.home.join("keep"), "k").unwrap();
        assert!(has_layer(&b));
        reset_system(&b).unwrap();
        assert!(!has_layer(&b));
        assert!(!b.path.join(".work").exists());
        assert_eq!(fs::read_to_string(b.home.join("keep")).unwrap(), "k");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn rootshim_comes_from_memory_and_lands_under_the_runtime_dir() {
        let runtime = Path::new("/run/user/1000");
        let (fd, args) = rootshim_args(runtime).unwrap();
        assert_eq!(args[0], "--perms");
        assert_eq!(args[1], "0755");
        assert_eq!(args[2], "--ro-bind-data");
        assert_eq!(
            args[3],
            std::os::fd::AsRawFd::as_raw_fd(&fd).to_string().as_str()
        );
        assert_eq!(args[4], "/run/user/1000/sandpad-rootshim.so");
        // what bwrap will read, from the start
        use std::io::Read;
        let mut got = Vec::new();
        fs::File::from(fd).read_to_end(&mut got).unwrap();
        assert_eq!(got, ROOTSHIM);
    }

    #[test]
    fn old_rootshim_files_are_removed_from_the_box() {
        let d = scratch("box-oldshim");
        let b = resolve(
            Some(d.join("box").to_str().unwrap()),
            Path::new("/home/user"),
        )
        .unwrap();
        fs::create_dir_all(b.path.join(".work")).unwrap();
        fs::create_dir_all(b.path.join("usr/lib")).unwrap();
        fs::write(b.path.join(".work/rootshim.so"), "old").unwrap();
        fs::write(b.path.join("usr/lib/sandpad-rootshim.so"), "").unwrap();
        fs::write(b.path.join("usr/lib/other"), "keep").unwrap();
        forget_old_rootshim(&b);
        assert!(!b.path.join(".work/rootshim.so").exists());
        assert!(!b.path.join("usr/lib/sandpad-rootshim.so").exists());
        assert!(b.path.join("usr/lib/other").is_file());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn marking_labels_unrecorded_files_only() {
        let d = scratch("box-mark");
        let b = resolve(
            Some(d.join("box").to_str().unwrap()),
            Path::new("/home/user"),
        )
        .unwrap();
        fs::create_dir_all(b.path.join("usr/bin")).unwrap();
        let installed = b.path.join("usr/bin/tool");
        fs::write(&installed, "x").unwrap();
        fs::set_permissions(&installed, fs::Permissions::from_mode(0o755)).unwrap();
        let read_only = b.path.join("usr/bin/fixed");
        fs::write(&read_only, "z").unwrap();
        fs::set_permissions(&read_only, fs::Permissions::from_mode(0o444)).unwrap();
        let apps_own = b.path.join("usr/bin/mine");
        fs::write(&apps_own, "y").unwrap();
        set_xattr(&apps_own, OWNER_XATTR, "1000:1000:100644").unwrap();
        mark_root(&b);
        let rec = |p: &Path| {
            let mut buf = vec![0u8; 64];
            let n = unsafe {
                libc::lgetxattr(
                    std::ffi::CString::new(p.to_str().unwrap())
                        .unwrap()
                        .as_ptr(),
                    c"user.containers.override_stat".as_ptr(),
                    buf.as_mut_ptr().cast(),
                    buf.len(),
                )
            };
            String::from_utf8_lossy(&buf[..n.max(0) as usize]).into_owned()
        };
        assert_eq!(rec(&installed), "0:0:100755");
        assert_eq!(
            rec(&b.path.join("usr/bin")),
            format!(
                "0:0:{:o}",
                fs::metadata(b.path.join("usr/bin")).unwrap().mode()
            )
        );
        assert_eq!(rec(&apps_own), "1000:1000:100644"); // untouched
        assert_eq!(rec(&read_only), "0:0:100444");
        assert_eq!(
            fs::metadata(&read_only).unwrap().mode() & 0o7777,
            0o444,
            "still read-only"
        );
        assert!(b.path.join(".work/marked").exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn status_merge() {
        let host = "Package: bash\nStatus: install ok installed\nArchitecture: amd64\n\n\
                    Package: libc6\nStatus: install ok installed\nArchitecture: i386\n\n\
                    Package: vendor-plugin\nStatus: deinstall ok config-files\nArchitecture: amd64\n";
        let boxs = "Package: bash\nStatus: deinstall ok config-files\nArchitecture: amd64\n\n\
                    Package: vendor-plugin\nStatus: install ok installed\nArchitecture: amd64\n\n\
                    Package: other-plugin\nStatus: install ok installed\nArchitecture: amd64\n\n\
                    Package: libc6\nStatus: install ok installed\nArchitecture: i386\n";
        let box_pkgs: HashSet<String> = ["vendor-plugin", "other-plugin"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let merged = merge_status(host, boxs, &box_pkgs);
        let paras: Vec<&str> = merged.split("\n\n").filter(|p| !p.is_empty()).collect();
        assert_eq!(paras.len(), 4);
        // host entries win for packages the box didn't install (bash's stale copy is dropped)
        assert!(paras[0].starts_with("Package: bash\nStatus: install ok installed"));
        assert!(paras[1].starts_with("Package: libc6"));
        // the box's record replaces the host's for a box-installed package
        assert!(paras[2].starts_with("Package: vendor-plugin\nStatus: install ok installed"));
        // and is appended when the host has none
        assert!(paras[3].starts_with("Package: other-plugin"));
        assert!(merged.ends_with("\n\n"));
        // foreign-arch file lists are named pkg:arch
        let only_i386: HashSet<String> = ["libc6:i386".to_string()].into();
        let m = merge_status(host, boxs, &only_i386);
        assert!(m.contains("Package: libc6\nStatus: install ok installed\nArchitecture: i386"));
    }
}
