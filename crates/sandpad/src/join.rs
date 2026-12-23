//! Running a command in a sandbox that is already up, instead of a second
//! one next to it: processes of both then share namespaces — pids, /tmp,
//! IPC, the network — and can talk to each other as they would on the host
//! (a browser's second window, a shell next to an app for a look inside).
//!
//! Which sandbox is "the same": one started with the same box and the same
//! options that shape it (binds, network, X11, permissions, --root), hashed
//! into a key. What the sandbox has because of its app — an app outside
//! every bind bound by itself — is recorded with it instead, and a command
//! joins if the sandbox has what it needs: a shell can join such an app's
//! sandbox, the app can't join a shell's. A starting sandbox registers
//! its own pid in `$XDG_RUNTIME_DIR/sandpad/<key>-<what it has>`; the
//! process either becomes bwrap or stays its parent, so a later run finds
//! bwrap by descending from that pid, bwrap's init inside the sandbox below
//! it, and the app below that. The app's namespaces are the ones to join: with -n
//! it sits in a nested user namespace of its own (unroot.rs). Entries are
//! never removed; a dead or reused pid, told by the process start time
//! recorded with it, is simply a stale one.
//!
//! Joining is what nsenter does: one setns() on the app's pidfd naming
//! every namespace at once. One call, not one per namespace, because the
//! kernel then checks each of them against our host credentials, which own
//! the sandbox's user namespace (we created it) and so hold CAP_SYS_ADMIN
//! over all of them — the nested one of -n included. Joining the user
//! namespace first and the others after it is refused on Ubuntu
//! (`kernel.apparmor_restrict_unprivileged_unconfined`: once inside, an
//! unconfined process is treated as unprivileged and the later checks get
//! EPERM); nsenter falls back to the one-call form for the same reason.
//! The joined process then holds every capability the namespace grants;
//! the child that becomes the command gives them up the way bwrap's does
//! (bounding set and inheritable cleared, no_new_privs), keeping only the
//! app binary's file capabilities as ambient ones, and takes the same
//! session, working directory and environment bwrap would have given it.
//! One difference remains: bwrap's children run under Ubuntu's bwrap
//! AppArmor profile, a joined command doesn't.
//!
//! A sandbox normally is its first app's and ends with it, the joined
//! commands killed. With -Z/--daemon it is nobody's: the first run forks a
//! daemon that starts the sandbox around a keeper doing nothing (keeper.c),
//! and then joins it like every later run, so each run ends with its own
//! command and returns its status. The daemon counts the runs by a lock
//! file next to the registry entry, `<entry>.users`: every run holds a
//! shared lock on it from before it joins until it has exited, however it
//! exits; the daemon waits for the exclusive one, which it gets when the
//! last run is gone, and then stops the sandbox. It keeps the lock while
//! it takes things down, so a run arriving meanwhile can tell, waits for
//! the daemon to go and starts a sandbox anew. What the daemon and its
//! helpers print goes to `<entry>.log`.

use crate::cli::Joining;
use crate::util::{absent_ok, warn};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::io::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Compiled by build.rs from keeper.c: --daemon's keeper, which a daemon's
/// sandbox runs in place of an app.
static KEEPER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/keeper"));

/// The keeper's name under the sandbox's runtime dir.
pub const KEEPER_NAME: &str = "sandpad-keeper";

/// Compiled by build.rs from detach.c: --detach's minder, which stands in
/// the sandbox for the run that has returned.
static DETACH: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/detach"));

/// The minder's name as a process.
const DETACH_NAME: &str = "sandpad-detach";

/// The status of a --detach whose command did not start: a shell's
/// "command not found", which README.md names.
const DETACH_NOT_STARTED: i32 = 127;

/// The keeper, handed to bwrap from memory and bound inside under the
/// runtime dir; its path inside, to run there as the app.
pub fn keeper_args(
    runtime: &Path,
) -> Result<(std::os::fd::OwnedFd, Vec<OsString>, PathBuf), JoinError> {
    let inside = runtime.join(KEEPER_NAME);
    let (fd, args) = crate::util::memfd_bind_args(KEEPER_NAME, KEEPER, "0755", &inside)?;
    Ok((fd, args, inside))
}

/// How finding a running sandbox, or running a command in one, fails.
#[derive(Debug, thiserror::Error)]
pub enum JoinError {
    #[error("cannot create {path}")]
    CreateDir { path: PathBuf, source: io::Error },
    #[error("cannot open {path}")]
    Open { path: PathBuf, source: io::Error },
    #[error("cannot lock {path}")]
    Lock { path: PathBuf, source: io::Error },
    /// A sandbox of the name is running, shaped by other options.
    #[error("{listing}")]
    Mismatch { listing: String },
    #[error("memfd_create")]
    Memfd { source: io::Error },
    #[error("writing the minder to memory")]
    WriteMinder { source: io::Error },
    #[error("pipe")]
    Pipe { source: io::Error },
    #[error("cannot join the running sandbox")]
    Enter(#[from] EnterError),
    #[error(transparent)]
    Memory(#[from] crate::util::UtilError),
    #[error("fork")]
    Fork { source: io::Error },
    #[error("waiting for the command")]
    Wait { source: io::Error },
}

/// The system call that kept this process out of a sandbox's namespaces.
#[derive(Debug, thiserror::Error)]
#[error("{call}")]
pub struct EnterError {
    pub call: &'static str,
    pub source: io::Error,
}

/// A --daemon sandbox whose daemon is taking it down.
struct GoingDown;

/// The running sandbox: its app, whose namespaces are the ones to join
/// (with --daemon that process is the keeper), and this run's share of a
/// --daemon sandbox, held for as long as this process lives.
pub struct Target {
    pub owner: i32,
    pub app: i32,
    share: Option<fs::File>,
}

/// A --daemon sandbox's lock file (see above), of the registry entry `entry`.
fn users_file(entry: &Path) -> PathBuf {
    let mut name = entry.as_os_str().to_owned();
    name.push(".users");
    PathBuf::from(name)
}

/// `flock()` that is not given up on a signal.
fn flock(file: &fs::File, how: libc::c_int) -> io::Result<()> {
    loop {
        // SAFETY: a valid descriptor
        if unsafe { libc::flock(file.as_raw_fd(), how) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// A share of the sandbox behind `entry`, if it is a --daemon one: `None`
/// when it isn't.
fn share(entry: &Path) -> Result<Option<fs::File>, GoingDown> {
    let Ok(file) = fs::File::open(users_file(entry)) else {
        return Ok(None);
    };
    match flock(&file, libc::LOCK_SH | libc::LOCK_NB) {
        Ok(()) => Ok(Some(file)),
        // its daemon holds the lock exclusively
        Err(_) => Err(GoingDown),
    }
}

/// A --daemon sandbox about to be started: the first run's share of it,
/// taken before the daemon exists, and where the daemon's output goes.
pub struct Daemon {
    users: PathBuf,
    _share: fs::File,
    pub log: PathBuf,
}

impl Daemon {
    /// In the daemon: its own handle on the lock file, to wait for the
    /// runs with. The share inherited from the first run is that run's
    /// and is let go here.
    pub fn into_watcher(self) -> Result<Watcher, JoinError> {
        let file = fs::File::open(&self.users).map_err(|source| JoinError::Open {
            path: self.users.clone(),
            source,
        })?;
        Ok(Watcher { file })
    }
}

/// The daemon's end of a --daemon sandbox's lock file.
pub struct Watcher {
    file: fs::File,
}

impl Watcher {
    /// Stop the sandbox, bwrap `pid`, once no run is left in it. The lock
    /// that says so is kept until this process is gone.
    pub fn watch(self, pid: i32) {
        std::thread::spawn(move || {
            if flock(&self.file, libc::LOCK_EX).is_ok() {
                // SAFETY: our own child's pid
                unsafe { libc::kill(pid, libc::SIGTERM) };
            }
            std::mem::forget(self.file);
        });
    }
}

/// An environment change bwrap was told to make (`--setenv`/`--unsetenv`).
pub enum EnvEdit {
    Set(OsString, OsString),
    Unset(OsString),
}

/// A sandbox's key: FNV-1a over what shapes it, as a hex file name.
pub fn key(parts: &[String]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for p in parts {
        for b in p.as_bytes().iter().chain(b"\0") {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    format!("{h:016x}")
}

/// What a sandbox has because of its app, beyond the key: /snap bound,
/// an app bound in by itself.
#[derive(Default, PartialEq)]
pub struct Provides {
    pub app: Option<PathBuf>,
}

impl Provides {
    fn covers(&self, needs: &Provides) -> bool {
        needs.app.is_none() || needs.app == self.app
    }
}

/// Bind order can change which mount is visible even if both lists
/// contain exactly the same arguments.
fn mismatch(name: &str, running: &[String], ours: &[String]) -> String {
    let only = |a: &[String], b: &[String]| {
        let v: Vec<&str> = a
            .iter()
            .filter(|o| !b.contains(o))
            .map(String::as_str)
            .collect();
        (!v.is_empty()).then(|| v.join(", "))
    };
    let difference = match (only(running, ours), only(ours, running)) {
        (None, None) => format!(
            "option order or repetitions differ\n  running: {}\n  requested: {}",
            running.join(", "),
            ours.join(", ")
        ),
        (old, new) => format!(
            "only the running one has: {}\n  only this run has: {}",
            old.as_deref().unwrap_or("(nothing)"),
            new.as_deref().unwrap_or("(nothing)")
        ),
    };
    format!(
        "sandbox '{name}' is running with other options; not joining it\n  \
         {difference}\n\
         give the same options, stop that sandbox, or use another -z name"
    )
}

/// The registry entries of a key, locked while they are read or written:
/// one file per sandbox shape, `<key>-<what it has>`, holding the sandbox
/// process's pid and start time, what it has, and on the lines after the
/// first the options that shape it, NUL-separated.
pub struct Registry {
    dir: PathBuf,
    key: String,
    _lock: fs::File,
}

impl Registry {
    pub fn open(runtime: &Path, key: &str) -> Result<Registry, JoinError> {
        let dir = runtime.join("sandpad");
        if let Err(source) = fs::create_dir(&dir) {
            if source.kind() != io::ErrorKind::AlreadyExists {
                return Err(JoinError::CreateDir { path: dir, source });
            }
        }
        let path = dir.join(format!("{key}.lock"));
        let lock = fs::File::create(&path).map_err(|source| JoinError::Open {
            path: path.clone(),
            source,
        })?;
        // the lock goes with the file (closed at exec)
        flock(&lock, libc::LOCK_EX).map_err(|source| JoinError::Lock { path, source })?;
        Ok(Registry {
            dir,
            key: key.into(),
            _lock: lock,
        })
    }

    /// The key's entries: path, pid, start time, what the sandbox has, its
    /// shaping options.
    fn entries(&self) -> Vec<(PathBuf, i32, u64, Provides, Vec<String>)> {
        let prefix = format!("{}-", self.key);
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            // "<key>-<what it has>"; not that entry's ".users" or ".log"
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with(&prefix) || name.contains('.') {
                continue;
            }
            let parse = |s: String| {
                let (head, shape) = s.split_once('\n').unwrap_or((&s, ""));
                let shape: Vec<String> = shape
                    .split('\0')
                    .filter(|o| !o.is_empty())
                    .map(String::from)
                    .collect();
                let mut it = head.split_whitespace();
                let pid = it.next()?.parse::<i32>().ok()?;
                let start = it.next()?.parse::<u64>().ok()?;
                let app = it
                    .next()?
                    .strip_prefix("app=")
                    .filter(|a| !a.is_empty())
                    .map(PathBuf::from);
                Some((pid, start, Provides { app }, shape))
            };
            if let Some((pid, start, has, shape)) =
                fs::read_to_string(entry.path()).ok().and_then(parse)
            {
                out.push((entry.path(), pid, start, has, shape));
            }
        }
        out
    }

    /// A sandbox of this key that is up and has what the command `needs`:
    /// its process must be the one recorded (same start time; a stale entry
    /// is removed), and bwrap, its init and the app below it must exist.
    /// One still starting, or a --daemon one going down, is waited for,
    /// as long as `wait` at most. With `nested`, the
    /// app is expected in a user namespace of its own (the -n un-rooting)
    /// and is waited for until it is. With `named` (-z: the name and this
    /// run's shaping options), a running sandbox shaped by other options
    /// is not joined: the difference is the error.
    pub fn find(
        &self,
        nested: bool,
        needs: &Provides,
        named: Option<(&str, &[String])>,
        wait: Duration,
    ) -> Result<Option<Target>, JoinError> {
        let deadline = Instant::now() + wait;
        loop {
            let mut starting = false;
            for (path, pid, start, has, shape) in self.entries() {
                if !has.covers(needs) {
                    continue;
                }
                if starttime(pid) != Some(start) {
                    // gone, or the pid reused
                    if let Err(error) = absent_ok(fs::remove_file(&path)) {
                        warn(format!("cannot remove {}: {error}", path.display()));
                    }
                    continue;
                }
                if let Some((name, ours)) = named {
                    if shape != ours {
                        return Err(JoinError::Mismatch {
                            listing: mismatch(name, &shape, ours),
                        });
                    }
                }
                let share = match share(&path) {
                    Ok(share) => share,
                    Err(GoingDown) => {
                        starting = true; // gone soon
                        continue;
                    }
                };
                match target(pid, nested) {
                    Some(app) => {
                        return Ok(Some(Target {
                            owner: pid,
                            app,
                            share,
                        }))
                    }
                    None => starting = true,
                }
            }
            if !starting || Instant::now() >= deadline {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The entry of a sandbox of the key that has `has`.
    fn entry(&self, has: &Provides) -> PathBuf {
        let app = has.app.as_deref().unwrap_or(Path::new("")).display();
        self.dir
            .join(format!("{}-{}", self.key, key(&[format!("app={app}")])))
    }

    /// Record the process `pid` (this one, or the daemon just forked) as a
    /// sandbox of the key, with what it has and the options that shape it.
    pub fn register(&mut self, pid: i32, has: &Provides, shape: &[String]) {
        let start = starttime(pid).unwrap_or(0);
        let app = has.app.as_deref().unwrap_or(Path::new("")).display();
        let recorded = fs::write(
            self.entry(has),
            format!("{pid} {start} app={app}\n{}", shape.join("\0")),
        );
        if let Err(error) = recorded {
            warn(format!(
                "cannot record the sandbox, so later runs will not join it: {error}"
            ));
        }
    }

    /// A sandbox that is this run's alone to end: not a --daemon one,
    /// whatever one with the same entry was before.
    pub fn plain(&mut self, has: &Provides) {
        let users = users_file(&self.entry(has));
        if let Err(error) = absent_ok(fs::remove_file(&users)) {
            warn(format!("cannot remove {}: {error}", users.display()));
        }
    }

    /// Prepare a --daemon sandbox with `has`: its lock file with the
    /// first run's share taken, and an empty log.
    pub fn daemon(&mut self, has: &Provides) -> Result<Daemon, JoinError> {
        let entry = self.entry(has);
        let users = users_file(&entry);
        let file = fs::File::create(&users).map_err(|source| JoinError::Open {
            path: users.clone(),
            source,
        })?;
        flock(&file, libc::LOCK_SH).map_err(|source| JoinError::Lock {
            path: users.clone(),
            source,
        })?;
        let mut log = entry.into_os_string();
        log.push(".log");
        Ok(Daemon {
            users,
            _share: file,
            log: PathBuf::from(log),
        })
    }
}

/// The app of the sandbox whose process is `pid`, once it is there: bwrap
/// (that process itself, or its child), bwrap's init below it, the app
/// below that.
fn target(pid: i32, nested: bool) -> Option<i32> {
    let is_bwrap = |p: &i32| comm(*p).as_deref() == Some("bwrap");
    let bwrap = if is_bwrap(&pid) {
        pid
    } else {
        children(pid).into_iter().find(is_bwrap)?
    };
    let init = children(bwrap).into_iter().find(is_bwrap)?;
    let app = *children(init).first()?;
    (!nested || userns(app) != userns(init)).then_some(app)
}

fn comm(pid: i32) -> Option<String> {
    fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|s| s.trim().to_string())
}

fn children(pid: i32) -> Vec<i32> {
    fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))
        .map(|s| {
            s.split_whitespace()
                .filter_map(|c| c.parse().ok())
                .collect()
        })
        .unwrap_or_default()
}

fn userns(pid: i32) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{pid}/ns/user")).ok()
}

/// The process's start time (clock ticks since boot), field 22 of
/// /proc/PID/stat, counted after the parenthesized command name. None for
/// one that has exited and only awaits its parent (a daemon's first run
/// may live on long after it).
fn starttime(pid: i32) -> Option<u64> {
    let s = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let mut fields = s[s.rfind(')')? + 1..].split_whitespace();
    if fields.next()? == "Z" {
        return None;
    }
    fields.nth(18)?.parse().ok()
}

/// The command as bwrap would have started it: its arguments, the
/// directory (`chdir`, else `cwd` if the sandbox has it, else /) and the
/// environment edits.
fn command(
    app: &Path,
    app_args: &[String],
    env: &[EnvEdit],
    chdir: Option<&Path>,
    cwd: Option<PathBuf>,
) -> Command {
    let dir = match chdir {
        Some(d) => d.to_path_buf(),
        None => cwd
            .filter(|d| d.is_dir())
            .unwrap_or_else(|| PathBuf::from("/")),
    };
    let mut cmd = Command::new(app);
    cmd.args(app_args).current_dir(&dir).env("PWD", &dir);
    for e in env {
        match e {
            EnvEdit::Set(k, v) => cmd.env(k, v),
            EnvEdit::Unset(k) => cmd.env_remove(k),
        };
    }
    cmd
}

/// --detach: enter the sandbox, leave the command running there and
/// return: 0 once it has started, 127 with the reason if it couldn't.
///
/// Between this process and the command is a minder (detach.c): started
/// inside the sandbox from memory, in a session of its own, of no terminal
/// and none of the caller's descriptors, it starts the command and waits
/// for it (detach.c). The sandbox's init adopts it, and it is the minder
/// that counts as the run: it holds the share of a --daemon sandbox this
/// process took, for exactly as long as the command lives — not the
/// command itself, whose children would inherit the share and keep the
/// sandbox up after it.
fn run_detached(
    t: &Target,
    app: &Path,
    app_args: &[String],
    env: &[EnvEdit],
    chdir: Option<&Path>,
    caps: &[String],
) -> Result<i32, JoinError> {
    use std::io::{Read, Seek, Write};
    use std::os::fd::FromRawFd;
    /// where detach.c expects them
    const SAY: libc::c_int = 3;
    const SHARE: libc::c_int = 4;
    let cwd = std::env::current_dir().ok();
    // the minder, to be run from memory: no sandbox has to have it
    let name = std::ffi::CString::new(DETACH_NAME).unwrap_or_default();
    // SAFETY: a fresh memfd, ours alone
    let minder = unsafe { libc::memfd_create(name.as_ptr(), libc::MFD_CLOEXEC) };
    if minder < 0 {
        return Err(JoinError::Memfd {
            source: io::Error::last_os_error(),
        });
    }
    // SAFETY: the descriptor just created
    let mut minder = unsafe { fs::File::from_raw_fd(minder) };
    minder
        .write_all(DETACH)
        .and_then(|_| minder.rewind())
        .map_err(|source| JoinError::WriteMinder { source })?;
    // how the minder says the command couldn't be started: closed without
    // a word once it has
    let (mut said, say) = io::pipe().map_err(|source| JoinError::Pipe { source })?;
    enter(t.app)?;
    // SAFETY: the child only sets up its own process state, then execs
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return Err(JoinError::Fork {
            source: io::Error::last_os_error(),
        });
    }
    if pid == 0 {
        drop(said);
        // once more, and the one in between gone: an orphan goes to the
        // init of its parent's pid namespace, and this process is outside
        // the sandbox's — only its children are in it
        // SAFETY: as above
        match unsafe { libc::fork() } {
            0 => {}
            // SAFETY: ending the forked child without running the parent's exit code
            n => unsafe { libc::_exit(if n < 0 { 1 } else { 0 }) },
        }
        let mut say = fs::File::from(std::os::fd::OwnedFd::from(say));
        let fail = |say: &mut fs::File, msg: String| -> ! {
            if let Err(error) = say.write_all(msg.as_bytes()) {
                eprintln!("sandpad: {msg} (and it could not be reported: {error})");
            }
            // SAFETY: ending the forked child without running the parent's exit code
            unsafe { libc::_exit(127) }
        };
        let null = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/null")
            .unwrap_or_else(|error| fail(&mut say, format!("/dev/null: {error}")));
        // the descriptors to their places: first out of the way of those
        // places, whatever is there now going with the exec or right here
        let up = |fd: libc::c_int| -> libc::c_int {
            // SAFETY: duplicating a descriptor of our own
            unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 10) }
        };
        let (exe, say_up) = (up(minder.as_raw_fd()), up(say.as_raw_fd()));
        let share_up = t.share.as_ref().map(|s| up(s.as_raw_fd()));
        if exe < 0 || say_up < 0 || share_up.is_some_and(|s| s < 0) {
            fail(&mut say, format!("dup: {}", io::Error::last_os_error()));
        }
        // SAFETY: plain syscalls on our own process and descriptors
        unsafe {
            libc::setsid();
            for fd in 0..3 {
                libc::dup2(null.as_raw_fd(), fd);
            }
            libc::dup2(say_up, SAY);
            match share_up {
                Some(share) => libc::dup2(share, SHARE),
                None => libc::close(SHARE),
            };
            for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
                libc::signal(sig, libc::SIG_DFL);
            }
        }
        drop_caps(caps);
        let mut args = vec![app.to_string_lossy().into_owned()];
        args.extend(app_args.iter().cloned());
        let err = command(
            Path::new(&format!("/proc/self/fd/{exe}")),
            &args,
            env,
            chdir,
            cwd,
        )
        .arg0(DETACH_NAME)
        .exec();
        // SAFETY: the descriptor put there above
        let mut say = unsafe { fs::File::from_raw_fd(SAY) };
        fail(&mut say, format!("the minder: {err}"))
    }
    drop(say);
    // SAFETY: reaping our own child, the one in between
    unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) };
    let mut msg = String::new();
    if let Err(error) = said.read_to_string(&mut msg) {
        msg = format!("cannot tell whether the detached run started: {error}");
    }
    if msg.is_empty() {
        Ok(0)
    } else {
        warn(msg);
        Ok(DETACH_NOT_STARTED)
    }
}

/// Enter the sandbox and run the command there; returns its exit code as a
/// shell would report it — or, detached, whether it started. `caps` are the binary's file capabilities to keep
/// (`CAP_NET_RAW`), `chdir` the directory asked for, else the current one
/// if the sandbox has it, else /.
pub fn run(
    t: &Target,
    app: &Path,
    app_args: &[String],
    env: &[EnvEdit],
    chdir: Option<&Path>,
    joining: Joining,
    caps: &[String],
) -> Result<i32, JoinError> {
    if joining == Joining::Detached {
        return run_detached(t, app, app_args, env, chdir, caps);
    }
    let new_session = joining != Joining::Interactive;
    let cwd = std::env::current_dir().ok();
    enter(t.app)?;

    // SAFETY: the child only sets up its own process state, then execs
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return Err(JoinError::Fork {
            source: io::Error::last_os_error(),
        });
    }
    if pid == 0 {
        // SAFETY: plain syscalls on our own process
        unsafe {
            if new_session {
                libc::setsid();
            }
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
        }
        if !new_session {
            if let Err(error) = crate::tty::foreground() {
                eprintln!("sandpad: taking the terminal foreground group: {error}");
                // SAFETY: ending only the forked command child.
                unsafe { libc::_exit(125) }
            }
        }
        drop_caps(caps);
        let err = command(app, app_args, env, chdir, cwd).exec();
        eprintln!("sandpad: {}: {err}", app.display());
        // SAFETY: ending the forked child without running the parent's exit code
        unsafe { libc::_exit(127) }
    }
    crate::net::forward_signals_to_group(pid);
    let mut status = 0;
    loop {
        // SAFETY: waiting for our own child
        if unsafe { libc::waitpid(pid, &mut status, 0) } >= 0 {
            break;
        }
        let source = io::Error::last_os_error();
        if source.kind() != io::ErrorKind::Interrupted {
            return Err(JoinError::Wait { source });
        }
    }
    Ok(if libc::WIFEXITED(status) {
        libc::WEXITSTATUS(status)
    } else {
        128 + libc::WTERMSIG(status)
    })
}

/// Enter the namespaces of `pid`, all at once (see above). The caller
/// must be single-threaded; its later children are in the pid namespace.
pub fn enter(pid: i32) -> Result<(), EnterError> {
    // SAFETY: plain syscall
    let pidfd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) } as libc::c_int;
    if pidfd < 0 {
        return Err(EnterError {
            call: "pidfd_open",
            source: io::Error::last_os_error(),
        });
    }
    let mut flags = libc::CLONE_NEWUSER
        | libc::CLONE_NEWIPC
        | libc::CLONE_NEWUTS
        | libc::CLONE_NEWNET
        | libc::CLONE_NEWPID
        | libc::CLONE_NEWNS;
    // --unshare-all only tries cgroup; the host's own can't be "joined"
    let ns_of = |pid: &str| fs::read_link(format!("/proc/{pid}/ns/cgroup")).ok();
    if ns_of(&pid.to_string()) != ns_of("self") {
        flags |= libc::CLONE_NEWCGROUP;
    }
    // SAFETY: a valid pidfd and flags
    let r = unsafe { libc::setns(pidfd, flags) };
    let source = io::Error::last_os_error();
    // SAFETY: closing the fd we opened
    unsafe { libc::close(pidfd) };
    if r < 0 {
        return Err(EnterError {
            call: "setns",
            source,
        });
    }
    Ok(())
}

/// Names and numbers from linux/capability.h.
const CAPS: &[(&str, u32)] = &[
    ("CAP_CHOWN", 0),
    ("CAP_DAC_OVERRIDE", 1),
    ("CAP_DAC_READ_SEARCH", 2),
    ("CAP_FOWNER", 3),
    ("CAP_FSETID", 4),
    ("CAP_KILL", 5),
    ("CAP_SETGID", 6),
    ("CAP_SETUID", 7),
    ("CAP_SETPCAP", 8),
    ("CAP_LINUX_IMMUTABLE", 9),
    ("CAP_NET_BIND_SERVICE", 10),
    ("CAP_NET_BROADCAST", 11),
    ("CAP_NET_ADMIN", 12),
    ("CAP_NET_RAW", 13),
    ("CAP_IPC_LOCK", 14),
    ("CAP_IPC_OWNER", 15),
    ("CAP_SYS_MODULE", 16),
    ("CAP_SYS_RAWIO", 17),
    ("CAP_SYS_CHROOT", 18),
    ("CAP_SYS_PTRACE", 19),
    ("CAP_SYS_PACCT", 20),
    ("CAP_SYS_ADMIN", 21),
    ("CAP_SYS_BOOT", 22),
    ("CAP_SYS_NICE", 23),
    ("CAP_SYS_RESOURCE", 24),
    ("CAP_SYS_TIME", 25),
    ("CAP_SYS_TTY_CONFIG", 26),
    ("CAP_MKNOD", 27),
    ("CAP_LEASE", 28),
    ("CAP_AUDIT_WRITE", 29),
    ("CAP_AUDIT_CONTROL", 30),
    ("CAP_SETFCAP", 31),
    ("CAP_MAC_OVERRIDE", 32),
    ("CAP_MAC_ADMIN", 33),
    ("CAP_SYSLOG", 34),
    ("CAP_WAKE_ALARM", 35),
    ("CAP_BLOCK_SUSPEND", 36),
    ("CAP_AUDIT_READ", 37),
    ("CAP_PERFMON", 38),
    ("CAP_BPF", 39),
    ("CAP_CHECKPOINT_RESTORE", 40),
];

#[repr(C)]
struct CapHeader {
    version: u32,
    pid: i32,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct CapData {
    effective: u32,
    permitted: u32,
    inheritable: u32,
}
const CAP_VERSION_3: u32 = 0x20080522;
const PR_CAP_AMBIENT_RAISE: libc::c_ulong = 2;

/// What bwrap does for the app: no capabilities but the ones asked for,
/// which survive exec as ambient ones; no_new_privs. Joining the user
/// namespace gave this process all of them.
pub fn drop_caps(keep: &[String]) {
    let mut wanted: Vec<u32> = Vec::new();
    for name in keep {
        match CAPS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
            Some((_, c)) => wanted.push(*c),
            None => warn(format!("unknown capability {name} not kept")),
        }
    }
    let mut hdr = CapHeader {
        version: CAP_VERSION_3,
        pid: 0,
    };
    let mut data = [CapData::default(); 2];
    // SAFETY: the structs match the kernel ABI for version 3
    unsafe {
        if libc::syscall(libc::SYS_capget, &mut hdr, data.as_mut_ptr()) == 0 {
            data[0].inheritable = 0;
            data[1].inheritable = 0;
            for c in &wanted {
                data[(c / 32) as usize].inheritable |= 1 << (c % 32);
            }
            libc::syscall(libc::SYS_capset, &hdr, data.as_ptr());
        }
        for c in &wanted {
            libc::prctl(
                libc::PR_CAP_AMBIENT,
                PR_CAP_AMBIENT_RAISE,
                libc::c_ulong::from(*c),
                0,
                0,
            );
        }
        for c in 0..64u32 {
            if !wanted.contains(&c)
                && libc::prctl(libc::PR_CAPBSET_DROP, libc::c_ulong::from(c)) < 0
            {
                break; // past the last capability
            }
        }
        libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_is_stable_and_order_sensitive() {
        let a = key(&["box=/x".into(), "net=true".into()]);
        assert_eq!(a, key(&["box=/x".into(), "net=true".into()]));
        assert_ne!(a, key(&["net=true".into(), "box=/x".into()]));
        assert_ne!(a, key(&["box=/x".into()]));
        assert_eq!(a.len(), 16);
    }

    #[test]
    fn mismatch_names_what_each_side_alone_has() {
        let s = |v: &[&str]| v.iter().map(|o| o.to_string()).collect::<Vec<_>>();
        let m = mismatch(
            "ff",
            &s(&["-b /b", "-n", "-x"]),
            &s(&["-b /b", "-a camera"]),
        );
        assert!(m.contains("sandbox 'ff'"));
        assert!(m.contains("only the running one has: -n, -x\n"));
        assert!(m.contains("only this run has: -a camera\n"));
        let m = mismatch("ff", &s(&["-n"]), &s(&[]));
        assert!(m.contains("only this run has: (nothing)"));
    }

    #[test]
    fn a_sandbox_covers_a_command_needing_no_more() {
        let none = Provides::default();
        let app = Provides {
            app: Some("/home/u/bin/x".into()),
        };
        assert!(none.covers(&none) && app.covers(&none));
        assert!(app.covers(&app) && !none.covers(&app));
        let other = Provides {
            app: Some("/home/u/bin/y".into()),
        };
        assert!(!other.covers(&app));
    }

    #[test]
    fn own_process_is_found_in_proc() {
        let me = std::process::id() as i32;
        assert!(starttime(me).is_some());
        assert_eq!(starttime(me), starttime(me));
        assert!(comm(me).is_some());
        assert!(userns(me).is_some());
    }
}
