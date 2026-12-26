//! sandpad: run an app inside strict bubblewrap isolation — own namespaces,
//! no network unless asked, a per-box home, and an optional writable system
//! layer. See README.md.

mod askroot;
mod boxdir;
pub mod cli;
mod dnd;
mod docker;
mod file_uri;
mod join;
mod net;
mod owned;
pub mod portal;
mod profile;
mod timezone;
mod tty;
mod uevent;
mod unroot;
mod util;

use cli::{Joining, Permission};
use std::ffi::OsString;
use std::fs;
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::io::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;
use util::{home, output, realpath_e, warn, which};

/// App PATH overrides must leave the startup wrappers' command lookup intact.
const ENV_PROGRAM: &str = "/usr/bin/env";

/// How a run fails before the app has a status of its own.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error(transparent)]
    Cli(#[from] cli::CliError),
    #[error(transparent)]
    Portal(#[from] portal::Error),
    #[error(transparent)]
    Docker(#[from] docker::DockerError),
    #[error(transparent)]
    Dnd(#[from] dnd::Error),
    #[error(transparent)]
    Profile(#[from] profile::ProfileError),
    #[error(transparent)]
    BoxDir(#[from] boxdir::BoxError),
    #[error(transparent)]
    Join(#[from] join::JoinError),
    #[error(transparent)]
    Net(#[from] net::NetError),
    #[error(transparent)]
    Util(#[from] util::UtilError),
    #[error(transparent)]
    AskRoot(#[from] askroot::RootError),
    #[error(transparent)]
    Timezone(#[from] timezone::TimezoneError),
    #[error("no X11 socket at {path}")]
    NoX11Socket { path: PathBuf },
    #[error("app not found: {name}")]
    AppNotFound { name: String },
    #[error("--snap: there is no /snap here")]
    NoSnap,
    #[error("XDG_RUNTIME_DIR is not set")]
    NoRuntimeDir,
    #[error("--detach: no running sandbox to leave the app in; with -Z one is started for it")]
    DetachNothing,
    #[error("cannot open {path}")]
    Open {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("fork")]
    Fork { source: std::io::Error },
    #[error("the sandbox didn't start\n{said}")]
    SandboxNotStarted { said: String },
    #[error("cannot run bwrap")]
    Bwrap { source: std::io::Error },
    #[error("waiting for bwrap")]
    WaitBwrap { source: std::io::Error },
}

impl RunError {
    /// A usage error has the status clap gives it; any other failure 1.
    pub fn exit_status(&self) -> ExitCode {
        match self {
            RunError::Cli(error) => exit_status(error.exit_status_code()),
            _ => ExitCode::FAILURE,
        }
    }
}

/// A status as the system keeps it: its low eight bits.
fn exit_status(code: i32) -> ExitCode {
    ExitCode::from(code.to_le_bytes()[0])
}

/// The `sandpad` command, on the process arguments: the app's status, or
/// why there is none.
pub fn run() -> Result<ExitCode, RunError> {
    let argv: Vec<String> = std::env::args().collect();
    let mut opts = cli::parse(argv.into_iter().skip(1).collect())?;
    let home = home()?;
    let profiles = (opts.profile.is_some() || opts.save_profile.is_some())
        .then(|| profile::Profiles::open(&home))
        .transpose()?;
    if let Some(profiles) = &profiles {
        if let Some(name) = opts.profile.take() {
            opts.inherit(profiles.load(&name)?);
            opts.validate()?;
        }
    }
    opts.app_id()?;
    if let Some(zone) = &opts.timezone {
        timezone::validate(zone)?;
    }
    if let (Some(profiles), Some(name)) = (profiles, opts.save_profile.take()) {
        profiles.save(&name, &opts)?;
        return Ok(ExitCode::SUCCESS);
    }
    let identify = opts.portal() || (opts.mediactl() && opts.app_id.is_some());
    if identify && !opts.cmd.is_empty() {
        portal::enter().map_err(portal::Error::from)?;
    }
    let bound = opts.binds()?;
    let own = opts.own();
    let mut args: Vec<OsString> = Vec::new();
    let push =
        |args: &mut Vec<OsString>, items: &[&str]| args.extend(items.iter().map(OsString::from));

    // -w/-W/-r at their real paths, the symlink as given recreated inside
    let mut bind_args: Vec<OsString> = Vec::new();
    for b in &bound {
        bind_args.extend([
            if b.ro { "--ro-bind" } else { "--bind" }.into(),
            b.real.clone().into(),
            b.real.clone().into(),
        ]);
        if let Some(from) = &b.symlink_from {
            bind_args.extend([
                "--symlink".into(),
                b.real.clone().into(),
                from.clone().into(),
            ]);
        }
    }
    if let Some(cd) = opts.start_dir() {
        bind_args.extend(["--chdir".into(), cd.into()]);
    }

    // --root, -n or -a root: map the real uid to 0 inside. With -n it's
    // required: pasta can only gain caps in the sandbox userns if its uid
    // maps to root there (its self-hardening blocks the join otherwise) —
    // like rootless podman/docker. With -a root it is what the approved
    // commands run as
    let mut net_args: Vec<OsString> = Vec::new();
    if opts.root || opts.net() || opts.askroot() {
        push(&mut net_args, &["--uid", "0", "--gid", "0"]);
    }
    // -x: the X11 socket and auth cookie; DISPLAY ":1" or "host:1.0" -> "1"
    let mut x11_args: Vec<OsString> = Vec::new();
    if opts.x11() {
        let display = std::env::var("DISPLAY").unwrap_or_else(|_| ":0".into());
        let num = display.split_once(':').map(|(_, d)| d).unwrap_or(&display);
        let num = num.split('.').next().unwrap_or(num);
        let sock = PathBuf::from(format!("/tmp/.X11-unix/X{num}"));
        if !fs::metadata(&sock)
            .map(|m| m.file_type().is_socket())
            .unwrap_or(false)
        {
            return Err(RunError::NoX11Socket { path: sock });
        }
        x11_args.extend([
            "--ro-bind".into(),
            sock.clone().into(),
            sock.into(),
            "--setenv".into(),
            "DISPLAY".into(),
            format!(":{num}").into(),
        ]);
        if let Some(auth) = std::env::var_os("XAUTHORITY") {
            x11_args.extend([
                "--ro-bind".into(),
                auth.clone(),
                auth.clone(),
                "--setenv".into(),
                "XAUTHORITY".into(),
                auth,
            ]);
        }
    }

    // -a camera: --dev gives a minimal /dev with no video nodes, so bind each
    // V4L2 device (and the media controller nodes some drivers pair with them)
    let mut camera_args: Vec<OsString> = Vec::new();
    if opts.camera() {
        if let Ok(rd) = fs::read_dir("/dev") {
            let mut devs: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    let n = p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    (n.starts_with("video") || n.starts_with("media"))
                        && fs::metadata(p)
                            .map(|m| m.file_type().is_char_device())
                            .unwrap_or(false)
                })
                .collect();
            devs.sort();
            for d in devs {
                camera_args.extend(["--dev-bind".into(), d.clone().into(), d.into()]);
            }
        }
        if camera_args.is_empty() {
            warn("-a camera: no /dev/video* devices found");
        }
    }

    // -a usb: the whole host /dev, so a device that re-enumerates while the
    // sandbox runs (a firmware update reboots the device into its bootloader,
    // with new USB and hidraw nodes) stays reachable; binding single nodes
    // at start can't follow that. /dev/shm is kept private, /run/udev read
    // only for libudev's property database. Replaces the minimal --dev
    let mut usb_args: Vec<OsString> = Vec::new();
    if opts.usb() {
        push(
            &mut usb_args,
            &[
                "--dev-bind",
                "/dev",
                "/dev",
                "--tmpfs",
                "/dev/shm",
                "--ro-bind-try",
                "/run/udev",
                "/run/udev",
            ],
        );
    }

    let netconf = if opts.net() {
        Some(net::configure(&opts, opts.dns_policy()?)?)
    } else {
        None
    };

    // the app: resolved like `which` does, so `sandpad ping` and
    // `sandpad /usr/bin/ping` run the same binary and share a box
    let (invoked, app_args) = match opts.cmd.split_first() {
        Some((name, rest)) => {
            let p = which(name).ok_or_else(|| RunError::AppNotFound { name: name.clone() })?;
            (Some(p), rest.to_vec())
        }
        None => (None, Vec::new()),
    };

    let identity = invoked
        .as_deref()
        .filter(|_| identify)
        .map(|path| portal::Application::from_launch(&opts, path))
        .transpose()
        .map_err(portal::Error::from)?;
    let app = invoked.map(|path| app_path(path, &bound));

    // --snap, on by itself for a snap's binary run directly (realpath
    // /snap/foo/current/...): expose /snap and forbid nested user namespaces,
    // for everything in the sandbox, so the option shapes it (join.rs). Snap
    // builds never run their own userns sandbox under snapd (AppArmor denies
    // it), and e.g. the firefox snap segfaults in every content process when
    // that path is reachable; with --disable-userns the app sees clone() fail
    // and falls back cleanly, as under Flatpak. --disable-userns works by
    // nesting a second userns, whose parent owns the netns — pasta can't
    // control that from inside the nested ns, and the app's un-rooting
    // (unroot.rs) is a nested userns itself. So where the uid is mapped to 0
    // (-n, -a root) the ban is a limit set from outside instead (net.rs):
    // one namespace, the un-rooting one, or none under --root
    let uid0 = opts.net() || opts.askroot();
    let snap_app = app
        .as_ref()
        .and_then(|a| a.to_str())
        .and_then(|a| a.strip_prefix("/snap/"));
    let snap = opts.snap || snap_app.is_some();
    let mut snap_args: Vec<OsString> = Vec::new();
    if snap {
        if !Path::new("/snap").is_dir() {
            return Err(RunError::NoSnap);
        }
        push(&mut snap_args, &["--ro-bind", "/snap", "/snap"]);
        if !uid0 {
            push(&mut snap_args, &["--unshare-user", "--disable-userns"]);
        }
    }
    if let Some(rest) = snap_app {
        // launcher scripts exec "$SNAP/...", which snapd normally provides. The
        // name vars matter too: e.g. firefox keys per-install profile selection
        // on them — without SNAP_INSTANCE_NAME it hashes its versioned
        // /snap/<name>/<rev> path as the install identity and orphans the
        // profile on every snap refresh
        let mut parts = rest.splitn(3, '/');
        let name = parts.next().unwrap_or("");
        let rev = parts.next().unwrap_or("");
        push(
            &mut snap_args,
            &[
                "--setenv",
                "SNAP",
                &format!("/snap/{name}/{rev}"),
                "--setenv",
                "SNAP_NAME",
                name,
                "--setenv",
                "SNAP_INSTANCE_NAME",
                name,
            ],
        );
    }

    // -n and -a root map the real uid to 0; un-root the app again unless
    // --root asks for root (see unroot.rs)
    let app_wrap: Vec<String> = if uid0 && !opts.root {
        unroot::wrapper()
    } else {
        Vec::new()
    };

    // a session bus of the sandbox's own: dbus-daemon started inside before
    // the app, listening where a session bus usually does. Nothing serves on
    // it, so it opens no door to the host; it lets the apps of one sandbox
    // talk to each other, as a second run joining the first does — Firefox
    // asks its running instance for a new window over it, and without a bus
    // on Wayland it has no other way and reports the instance "not
    // responding" at the profile lock. The daemon dies with the sandbox.
    // It gets a config of its own rather than --session: the stock session
    // config lists the host's service directories, and a bus that can
    // activate services starts the host's desktop inside the sandbox on
    // demand — the first name Chrome asks for brings up kwalletd6 (with
    // no wallet in the box, so its new-wallet wizard pops up and Chrome's
    // basic-store cookies and passwords stop decrypting), the portals,
    // at-spi, gvfs. Without service directories a name nobody owns just
    // doesn't exist, as on a bus-less sandbox before
    let managed_bus = identity.is_some() || opts.mediactl();
    let private_bus = !managed_bus && util::exists("dbus-daemon");
    let bus_wrap: Vec<String> = if private_bus {
        [
            "sh",
            "-c",
            "printf '%s\\n' \
               '<!DOCTYPE busconfig PUBLIC \"-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN\"' \
               ' \"http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd\">' \
               '<busconfig><type>session</type><keep_umask/><auth>EXTERNAL</auth>' \
               \"<listen>unix:path=$XDG_RUNTIME_DIR/bus</listen>\" \
               '<policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/>' \
               '<allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>' \
               > \"$XDG_RUNTIME_DIR/bus.conf\"; \
             dbus-daemon --config-file=\"$XDG_RUNTIME_DIR/bus.conf\" --fork --nopidfile --nosyslog \
               >/dev/null 2>&1; \
             exec \"$0\" \"$@\"",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    } else {
        Vec::new()
    };
    // mirror the binary's file capabilities (e.g. ping's cap_net_raw=ep), which
    // no_new_privs would silently drop at exec, as ambient caps in the sandbox userns
    let mut cap_args: Vec<OsString> = Vec::new();
    if let Some(a) = &app {
        if let Some(out) = output("getcap", &[&a.to_string_lossy()]) {
            let caps = out.split_whitespace().last().unwrap_or("");
            let caps = caps.split(['=', '+']).next().unwrap_or("");
            if caps.starts_with("cap_") {
                for c in caps.split(',') {
                    cap_args.extend(["--cap-add".into(), c.to_uppercase().into()]);
                }
            }
        }
    }

    let bx = boxdir::resolve(opts.box_.as_deref(), &home)?;
    if opts.reset {
        boxdir::reset_system(&bx)?;
        if app.is_none() {
            return Ok(ExitCode::SUCCESS);
        }
    }
    let app = app.expect("an app to run");
    let docker_socket = (opts.docker() || docker::is_client(&app))
        .then(|| docker::endpoint(&bound))
        .transpose()?;

    // Hold bwrap until the host helpers are ready. With -n a pipe also
    // supplies the sandbox's resolv.conf after the /etc bind.
    let pipes = (opts.net()
        || opts.usb()
        || opts.askroot()
        || opts.dndwhost()
        || docker_socket.is_some()
        || managed_bus)
        .then(net::Pipes::new)
        .transpose()?;

    // -a root mounts the --root view too: the root service writes the
    // system layer as uid 0, which the plain view's bookkeeping would deny
    let root_view = opts.root || opts.askroot();
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or(RunError::NoRuntimeDir)?);
    let timezone = opts
        .timezone
        .as_deref()
        .map(|zone| timezone::prepare(&runtime, zone))
        .transpose()?;
    let layered = boxdir::has_layer(&bx) || root_view;
    let mut layer = if layered {
        boxdir::mount_layer(
            &bx,
            root_view,
            timezone.as_ref().map(tempfile::TempDir::path),
        )?
    } else {
        boxdir::plain()
    };
    let mut cleanup = Cleanup {
        layer: layer.lock.take(),
        timezone,
        ro_file_mountpoint: Vec::new(),
        files: Vec::new(),
    };

    // an app outside everything the sandbox shows (the system dirs, /snap, the
    // -w/-W/-r binds): e.g. a binary built under the real home, which the box
    // home hides. Bind just the file, read-only, at its own path; what the
    // app needs next to it is the user's call (-r its directory). Under $HOME
    // the mountpoint lands in the box home on disk: note what bwrap will have
    // to create there, to remove it afterwards
    let mut app_bind_args: Vec<OsString> = Vec::new();
    let mut app_bound = false;
    {
        let mut shown: Vec<PathBuf> = bind_destinations(&layer.args);
        shown.extend(bind_destinations(&snap_args));
        shown.extend(bound.iter().map(|b| b.real.clone()));
        shown.extend(bound.iter().filter_map(|b| b.symlink_from.clone()));
        let real = realpath_e(&app).unwrap_or_else(|_| app.clone());
        if !shown
            .iter()
            .any(|d| app.starts_with(d) || real.starts_with(d))
        {
            app_bound = true;
            app_bind_args.extend([
                "--ro-bind".into(),
                app.clone().into_os_string(),
                app.clone().into_os_string(),
            ]);
            if let Ok(rel) = app.strip_prefix(&home) {
                let mut p = bx.home.join(rel);
                while p != bx.home && fs::symlink_metadata(&p).is_err() {
                    cleanup.ro_file_mountpoint.push(p.clone());
                    p.pop();
                }
            }
        }
    }

    let display = opts.permits(Permission::Wayland);
    let gpu = opts.permits(Permission::Gpu);
    let audio = opts.permits(Permission::Audio);
    let appearance = opts.permits(Permission::Appearance);
    let wayland = std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".into());
    let h = |rel: &str| home.join(rel).into_os_string();

    push(&mut args, &["--unshare-all"]);
    args.extend(net_args);
    args.extend(cap_args);
    push(&mut args, &["--die-with-parent"]);
    if opts.joining() != Joining::Interactive {
        push(&mut args, &["--new-session"]);
    }
    push(&mut args, &["--hostname", "sandpad"]);
    args.extend(layer.args.iter().cloned());
    // Keep the memory binds open until bwrap starts.
    let mut data_fds: Vec<OwnedFd> = Vec::new();
    if let (Some(zone), Some(dir)) = (&opts.timezone, &cleanup.timezone) {
        data_fds.push(timezone::install(&mut args, dir, zone, layered)?);
    }
    push(
        &mut args,
        &[
            "--symlink",
            "usr/bin",
            "/bin",
            "--symlink",
            "usr/sbin",
            "/sbin",
            "--symlink",
            "usr/lib",
            "/lib",
            "--symlink",
            "usr/lib64",
            "/lib64",
        ],
    );
    args.extend(snap_args);
    if let (Some(p), true) = (&pipes, opts.net()) {
        let resolv = layer.resolver_path()?;
        let dir = resolv.parent().unwrap_or(Path::new("/")).to_path_buf();
        args.extend([
            "--perms".into(),
            "0755".into(),
            "--dir".into(),
            dir.into(),
            "--ro-bind-data".into(),
            p.resolv.read.as_raw_fd().to_string().into(),
            resolv.into(),
        ]);
    }

    push(&mut args, &["--proc", "/proc"]);
    if opts.usb() {
        args.extend(usb_args);
    } else {
        push(&mut args, &["--dev", "/dev"]);
        if gpu {
            push(&mut args, &["--dev-bind", "/dev/dri", "/dev/dri"]);
        }
        args.extend(camera_args);
    }
    // securityfs hidden: Ubuntu's dbus-daemon mediates its clients through
    // AppArmor when it finds it, and the policy query writes to securityfs,
    // read-only here, so every connection would be refused. Without the
    // mount AppArmor reads as unavailable and the bus runs unmediated, as
    // the sandbox's own bus should (see bus_wrap)
    push(
        &mut args,
        &[
            "--ro-bind",
            "/sys",
            "/sys",
            "--tmpfs",
            "/sys/kernel/security",
            "--tmpfs",
            "/tmp",
        ],
    );
    if opts.x11() {
        args.extend(x11_args);
    } else {
        push(
            &mut args,
            &["--unsetenv", "DISPLAY", "--unsetenv", "XAUTHORITY"],
        );
    }
    args.extend([
        "--bind".into(),
        bx.home.clone().into_os_string(),
        home.clone().into_os_string(),
    ]);
    if appearance {
        // system appearance (dark/light theme): host toolkit configs, read-only.
        // GTK on Wayland takes theme and titlebar-button layout from GSettings,
        // which override settings.ini; dconf reads its db by mmap, so no D-Bus
        for rel in [
            ".config/kdeglobals",
            ".config/gtk-3.0/settings.ini",
            ".config/gtk-4.0/settings.ini",
            ".gtkrc-2.0",
            ".config/qt5ct",
            ".config/qt6ct",
            ".themes",
            ".icons",
            ".config/dconf/user",
        ] {
            args.extend(["--ro-bind-try".into(), h(rel), h(rel)]);
        }
    }
    args.extend(bind_args);
    args.extend(app_bind_args);
    // root's files that their readers insist on being root's or the
    // caller's (ssh's included configs, and what --own names), as copies
    // of the caller's: here the host's root is nobody. After every bind,
    // which it reads the files through and must not be buried by. The
    // --root view shows them as yours anyway
    if !root_view {
        let (fds, a) = owned::args(&args, &own)?;
        args.extend(a);
        data_fds.extend(fds);
    }
    args.extend([
        "--perms".into(),
        "0700".into(),
        "--dir".into(),
        runtime.clone().into_os_string(),
    ]);
    let wl = runtime.join(&wayland);
    push(&mut args, &["--unsetenv", "WAYLAND_SOCKET"]);
    if display {
        if !opts.dndwhost() {
            args.extend([
                "--ro-bind".into(),
                wl.clone().into_os_string(),
                wl.clone().into_os_string(),
            ]);
        }
        args.extend(["--setenv".into(), "WAYLAND_DISPLAY".into(), wayland.into()]);
    } else {
        push(&mut args, &["--unsetenv", "WAYLAND_DISPLAY"]);
    }
    if audio {
        for s in ["pipewire-0", "pulse"] {
            let p = runtime.join(s);
            args.extend([
                "--ro-bind-try".into(),
                p.clone().into_os_string(),
                p.into_os_string(),
            ]);
        }
    } else {
        for name in [
            "PIPEWIRE_REMOTE",
            "PIPEWIRE_RUNTIME_DIR",
            "PULSE_SERVER",
            "PULSE_RUNTIME_PATH",
            "PULSE_COOKIE",
        ] {
            push(&mut args, &["--unsetenv", name]);
        }
    }
    // --root / -a root: the rootshim, into the runtime dir
    if root_view {
        let (fd, a) = boxdir::rootshim_args(&runtime)?;
        args.extend(a);
        data_fds.push(fd);
    }
    // -i on a terminal: the app runs under the ttyexec launcher, so it
    // starts as the terminal's foreground group inside its own pid
    // namespace (see tty.rs); the terminal is handed back when it exits
    let terminal = (opts.joining() == Joining::Interactive)
        .then(|| tty::Terminal::capture(0))
        .flatten();
    let tty_wrap: Vec<String> = if terminal.is_some() {
        let (fd, a, inside) = tty::ttyexec_args(&runtime)?;
        args.extend(a);
        data_fds.push(fd);
        vec![inside.to_string_lossy().into_owned()]
    } else {
        Vec::new()
    };
    // -Z: the keeper a daemon's sandbox runs in place of an app (join.rs).
    // Not with -s: nobody joins that sandbox, it ends with its app anyway
    let daemon = opts.daemon && (!opts.separate || opts.zygote.is_some());
    let mut last_wrap = bus_wrap;
    if !daemon && !opts.env.is_empty() {
        last_wrap.push(ENV_PROGRAM.into());
        last_wrap.extend(
            opts.env
                .iter()
                .map(|(name, value)| format!("{name}={value}")),
        );
        // env treats even an absolute path containing '=' as another assignment.
        if app.as_os_str().as_encoded_bytes().contains(&b'=') {
            last_wrap.extend(["/bin/sh", "-c", r#"exec "$0" "$@""#].map(String::from));
        }
    }
    let keeper = if daemon {
        let (fd, a, inside) = join::keeper_args(&runtime)?;
        args.extend(a);
        data_fds.push(fd);
        Some(inside)
    } else {
        None
    };
    // -a root: the shim over sudo and pkexec, and the socket it reaches the
    // host by; the server behind it is bound once this run is known not to
    // join another sandbox (askroot_host below)
    let askroot_socket = opts.askroot().then(|| askroot::socket_path(&runtime));
    if let Some(sock) = &askroot_socket {
        args.extend(askroot::bwrap_args(sock, &runtime)?);
    }
    if docker_socket.is_some() {
        docker::environment(&mut args);
    }
    // the host's session bus and session manager are out of reach: point
    // at the sandbox's own bus, drop the manager (its socket is in the host's
    // /tmp; ICE would otherwise complain about a non-local host at startup).
    // gtk3-nocsd forces server-side titlebars onto every GTK app via env; the
    // preload works inside too (/usr is bound) and silently overrides the
    // app's own decoration setting (e.g. firefox's titlebar checkbox): strip
    // it. --root prepends the shim
    if !private_bus && !managed_bus {
        push(&mut args, &["--unsetenv", "DBUS_SESSION_BUS_ADDRESS"]);
    } else {
        push(
            &mut args,
            &[
                "--setenv",
                "DBUS_SESSION_BUS_ADDRESS",
                &if managed_bus {
                    portal::address(&runtime)
                } else {
                    format!("unix:path={}/bus", runtime.display())
                },
            ],
        );
    }
    push(
        &mut args,
        &["--unsetenv", "SESSION_MANAGER", "--unsetenv", "GTK_CSD"],
    );
    let host_preload = std::env::var("LD_PRELOAD").ok();
    let mut preload: Vec<String> = host_preload
        .iter()
        .flat_map(|s| s.split(':'))
        .filter(|l| !l.is_empty() && !l.contains("nocsd"))
        .map(str::to_string)
        .collect();
    if opts.root {
        preload.insert(
            0,
            boxdir::rootshim_inside(&runtime)
                .to_string_lossy()
                .into_owned(),
        );
    }
    if !preload.is_empty() {
        push(&mut args, &["--setenv", "LD_PRELOAD", &preload.join(":")]);
    } else if host_preload.is_some() {
        push(&mut args, &["--unsetenv", "LD_PRELOAD"]);
    }

    // a sandbox with the same box and the same shape already running gets
    // the command instead of a second sandbox (join.rs); -s opts out. What
    // shapes it: the options that decide what the app sees inside, not what
    // only concerns the command itself (chdir, the session, the environment).
    // What the app itself adds (its own bind) is matched by need.
    // -z ID names the sandbox instead: the name is all that has to match
    let provides = join::Provides {
        app: app_bound.then(|| app.clone()),
    };
    let needs = if opts.zygote.is_some() {
        join::Provides::default()
    } else {
        join::Provides {
            app: provides.app.clone(),
        }
    };
    // the options that shape the sandbox, as one would type them: hashed
    // into the key, and under -z recorded and compared with a later run's
    let shape = {
        let mut shape = vec![format!("-b {}", bx.path().display())];
        let mut flag = |on: bool, option: &str| {
            if on {
                shape.push(option.to_string())
            }
        };
        flag(opts.daemon, "--daemon");
        flag(opts.root, "--root");
        flag(snap, "--snap");
        flag(opts.askroot(), "-a root");
        flag(opts.mediactl(), "-a mediactl");
        for grant in opts.portal_grants() {
            flag(true, &format!("-a {grant}"));
        }
        if let Some(socket) = &docker_socket {
            flag(true, "-a docker");
            flag(true, &format!("DOCKER_HOST=unix://{}", socket.display()));
        }
        flag(
            opts.net(),
            &match opts.out_if() {
                Some(iface) => format!("-n={iface}"),
                None => "-n".to_string(),
            },
        );
        for via in &opts.via_ifs() {
            flag(true, &format!("-n={via}"));
        }
        flag(opts.ipv6, "-6");
        for (name, value) in opts.sandbox_options() {
            flag(true, &format!("{name} {value}"));
        }
        flag(opts.no_map_gw, "--no-map-gw");
        flag(opts.x11(), "-x");
        flag(opts.camera(), "-a camera");
        flag(opts.usb(), "-a usb");
        flag(opts.dndwhost(), "-a dndwhost");
        // An empty selection must also distinguish a sandbox with no desktop mounts.
        flag(
            !display && !gpu && !audio && !appearance,
            "no desktop mounts",
        );
        flag(display, "-a wayland");
        flag(gpu, "-a gpu");
        flag(audio, "-a audio");
        flag(appearance, "-a appearance");
        if display {
            flag(true, &format!("WAYLAND_DISPLAY={}", wl.display()));
        }
        let mut own: Vec<&Path> = own.iter().map(PathBuf::as_path).collect();
        own.sort();
        own.dedup();
        for path in own {
            flag(true, &format!("--own {}", path.display()));
        }
        match &opts.listen() {
            cli::Listen::Auto => {}
            cli::Listen::None => shape.push("-l none".into()),
            // pasta gets all specs as one comma-separated list, so they
            // are compared port by port, in no particular order
            cli::Listen::Ports { tcp, udp } => {
                let mut ports: Vec<String> = Vec::new();
                for (specs, suffix) in [(tcp, ""), (udp, "/udp")] {
                    for port in specs.iter().flat_map(|s| s.split(',')) {
                        ports.push(format!("-l {port}{suffix}"));
                    }
                }
                ports.sort();
                ports.dedup();
                shape.extend(ports);
            }
        }
        // the symlink a bind was given through is a part of its own: a path
        // may contain anything but NUL, which is what separates parts, so
        // joining the two in one could make different bind sets read the same
        let mut binds: Vec<(bool, &Path, Option<&Path>)> = bound
            .iter()
            .map(|b| (b.ro, b.real.as_path(), b.symlink_from.as_deref()))
            .collect();
        // The relay must see the same effective mounts on every join.
        if !opts.dndwhost() {
            binds.sort();
            binds.dedup();
        }
        for (ro, real, from) in binds {
            shape.push(format!(
                "{} {}",
                if ro { "-r" } else { "-w" },
                real.display()
            ));
            if let Some(from) = from {
                shape.push(format!("(through the symlink {})", from.display()));
            }
        }
        shape
    };
    let mut registry = if !opts.separate || opts.zygote.is_some() {
        let key = match &opts.zygote {
            Some(name) => join::key(&[format!("name={name}")]),
            None => join::key(&shape),
        };
        Some(join::Registry::open(&runtime, &key)?)
    } else {
        None
    };
    let named = opts.zygote.as_deref().map(|name| (name, shape.as_slice()));
    let nested = !app_wrap.is_empty();
    // the command in a sandbox that is up, instead of a sandbox of its own
    let join = |target: join::Target, terminal: Option<tty::Terminal>, cleanup: Option<Cleanup>| {
        if let Some(app) = &identity {
            portal::register(target.owner, app)?;
        }
        // what of the bwrap command line concerns the command itself
        let mut env: Vec<join::EnvEdit> = Vec::new();
        let mut caps: Vec<String> = Vec::new();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            if a == "--setenv" {
                if let (Some(k), Some(v)) = (it.next(), it.next()) {
                    env.push(join::EnvEdit::Set(k.clone(), v.clone()));
                }
            } else if a == "--unsetenv" {
                if let Some(k) = it.next() {
                    env.push(join::EnvEdit::Unset(k.clone()));
                }
            } else if a == "--cap-add" {
                if let Some(c) = it.next() {
                    caps.push(c.to_string_lossy().into_owned());
                }
            }
        }
        env.extend(
            opts.env
                .iter()
                .map(|(name, value)| join::EnvEdit::Set(name.into(), value.into())),
        );
        let chdir = opts.start_dir();
        let chdir = chdir.as_deref();
        let code = join::run(&target, &app, &app_args, &env, chdir, opts.joining(), &caps);
        drop(terminal);
        drop(cleanup);
        Ok(exit_status(code?))
    };
    let running = match &registry {
        Some(registry) => registry.find(nested, &needs, named, Duration::from_secs(5))?,
        None => None,
    };
    if let Some(target) = running {
        drop(registry); // the lock: others may look while we run
        return join(target, terminal, Some(cleanup));
    }
    // --detach: only a command that joins can be left behind; this run
    // would be the sandbox, and gone with it
    if opts.joining() == Joining::Detached && !daemon {
        return Err(RunError::DetachNothing);
    }
    // -Z: the sandbox is a daemon's, forked here, and this run joins it
    // like the ones after it. What a run undoes when it ends, the terminal
    // aside, is the daemon's to undo when the sandbox does
    let mut keep: Option<join::Watcher> = None;
    let mut terminal = terminal;
    match (registry.as_mut(), daemon) {
        (Some(r), true) => {
            let prepared = r.daemon(&provides)?;
            let log = fs::File::create(&prepared.log).map_err(|source| RunError::Open {
                path: prepared.log.clone(),
                source,
            })?;
            // SAFETY: no other thread exists yet; each side goes on with
            // what is its own
            let pid = unsafe { libc::fork() };
            if pid < 0 {
                return Err(RunError::Fork {
                    source: std::io::Error::last_os_error(),
                });
            }
            if pid > 0 {
                std::mem::forget(cleanup);
                drop(pipes);
                drop(data_fds);
                r.register(pid, &provides, &shape);
                // gone before it is up: the entry is stale, the wait over
                let Some(target) = r.find(nested, &needs, named, Duration::from_secs(60))? else {
                    let said = fs::read_to_string(&prepared.log).unwrap_or_default();
                    return Err(RunError::SandboxNotStarted {
                        said: said.trim_end().to_string(),
                    });
                };
                drop(registry);
                return join(target, terminal, None);
            }
            // the daemon: of no terminal and no session but its own, so it
            // outlives the first run and keeps none of its descriptors (a
            // pipe the caller reads to its end must end with the command)
            std::mem::forget(terminal.take());
            let null = fs::OpenOptions::new()
                .read(true)
                .open("/dev/null")
                .map_err(|source| RunError::Open {
                    path: "/dev/null".into(),
                    source,
                })?;
            // SAFETY: plain syscalls on descriptors of our own
            unsafe {
                libc::setsid();
                libc::dup2(null.as_raw_fd(), 0);
                libc::dup2(log.as_raw_fd(), 1);
                libc::dup2(log.as_raw_fd(), 2);
            }
            // listed as what it is, not as the first run it was forked from
            let mut line = String::from("sandpad-daemon");
            if let Some(name) = &opts.zygote {
                line += &format!(" -z {name}");
            }
            line += &format!(" -b {}", bx.path().display());
            util::name_process(c"sandpad-daemon", &line);
            keep = Some(prepared.into_watcher()?);
        }
        (Some(r), false) => {
            r.plain(&provides);
            r.register(std::process::id() as i32, &provides, &shape);
        }
        (None, _) => {}
    }
    drop(registry);
    if let Some(setting) = &opts.machine_id {
        layer.install_machine_id(setting, &bound, &mut args, &mut data_fds)?;
    }
    // what bwrap runs: the app, or for the daemon the keeper
    let (app, app_args, tty_wrap) = match (&keep, &keeper) {
        (Some(_), Some(keeper)) => (keeper.clone(), Vec::new(), Vec::new()),
        _ => (app, app_args, tty_wrap),
    };
    let app_prefix: Vec<String> = app_wrap
        .iter()
        .chain(&tty_wrap)
        .chain(&last_wrap)
        .cloned()
        .collect();
    let askroot_host = askroot_socket
        .map(|sock| {
            cleanup.files.push(sock.clone());
            let box_name = bx
                .path()
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            askroot::Host::bind(
                &sock,
                box_name,
                app.to_string_lossy().into_owned(),
                boxdir::rootshim_inside(&runtime),
            )
        })
        .transpose()?;

    let dnd = opts
        .dndwhost()
        .then(|| dnd::Relay::bind(&runtime, wl, &home, &bx.home, &bound, &mut args))
        .transpose()?;
    let docker = docker_socket
        .map(|socket| {
            docker::Proxy::bind(
                &runtime, socket, &home, &bx.home, &bound, layered, &mut args,
            )
        })
        .transpose()?;

    let portal = managed_bus
        .then(|| {
            portal::Bridge::bind(
                &runtime,
                identity.filter(|_| keep.is_none()),
                portal::Grants::from_cli(&opts),
                opts.screenshot()
                    .then(|| portal::Files::new(&home, &bx.home, &bound, opts.noninteractive())),
                opts.root,
                &mut args,
            )
        })
        .transpose()?;
    let code = match pipes {
        None => {
            if cleanup.is_empty() && terminal.is_none() && keep.is_none() {
                // nothing to clean up afterwards: become bwrap
                let source = Command::new("bwrap")
                    .args(&args)
                    .args(&last_wrap)
                    .arg(&app)
                    .args(&app_args)
                    .exec();
                return Err(RunError::Bwrap { source });
            }
            let mut child = Command::new("bwrap")
                .args(&args)
                .args(&tty_wrap)
                .args(&last_wrap)
                .arg(&app)
                .args(&app_args)
                .spawn()
                .map_err(|source| RunError::Bwrap { source })?;
            drop(data_fds); // bwrap has them
            net::forward_signals_to(&child);
            if let Some(keep) = keep {
                keep.watch(child.id() as i32);
            }
            net::exit_code(
                child
                    .wait()
                    .map_err(|source| RunError::WaitBwrap { source })?,
            )
        }
        Some(pipes) => net::run(
            &args,
            &app_prefix,
            &app,
            &app_args,
            net::Helpers {
                net: netconf.as_ref(),
                userns_limit: (snap && uid0).then_some(u32::from(!app_wrap.is_empty())),
                usb: opts.usb(),
                askroot: askroot_host,
                docker,
                dnd,
                portal,
                unroot: !app_wrap.is_empty(),
                data_fds,
                keep,
            },
            pipes,
        )?,
    };
    drop(terminal);
    drop(cleanup);
    Ok(exit_status(code))
}

/// A shared wrapper may locate its project by $0 and its helpers by
/// the link target. A link hidden by the box home still needs the target.
fn app_path(path: PathBuf, binds: &[cli::Bind]) -> PathBuf {
    if path.is_absolute() {
        return path;
    }
    let Ok(target) = realpath_e(&path) else {
        return path;
    };
    let invoked = util::absolute(&path);
    let shared = |p: &Path| {
        binds.iter().any(|bind| {
            p.starts_with(&bind.real)
                || bind
                    .symlink_from
                    .as_ref()
                    .is_some_and(|alias| p.starts_with(alias))
        })
    };
    // Lexically removing '..' after a symlink can select another file.
    if invoked != target
        && shared(&invoked)
        && shared(&target)
        && realpath_e(&invoked).is_ok_and(|real| real == target)
    {
        invoked
    } else {
        target
    }
}

/// Where a list of bwrap bind options mounts things: the destination of
/// every `--bind`/`--ro-bind`/`--ro-bind-try` in it.
fn bind_destinations(args: &[OsString]) -> Vec<PathBuf> {
    args.windows(3)
        .filter(|w| ["--bind", "--ro-bind", "--ro-bind-try"].contains(&w[0].to_str().unwrap_or("")))
        .map(|w| PathBuf::from(&w[2]))
        .collect()
}

/// What this run leaves behind, undone whichever way main() ends: its
/// share of the box's layers (the last one out unmounts them), the
/// mountpoint of the app's read-only file bind when
/// it lies in the box home (an empty file bwrap creates there, and the
/// directories down to it that didn't exist), deepest first, and files of
/// its own (the -a root socket).
struct Cleanup {
    layer: Option<boxdir::LayerLock>,
    timezone: Option<tempfile::TempDir>,
    ro_file_mountpoint: Vec<PathBuf>,
    files: Vec<PathBuf>,
}

impl Cleanup {
    fn is_empty(&self) -> bool {
        self.layer.is_none()
            && self.timezone.is_none()
            && self.ro_file_mountpoint.is_empty()
            && self.files.is_empty()
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        self.layer.take();
        if let Some(dir) = self.timezone.take() {
            if let Err(error) = dir.close() {
                warn(format!("cannot remove time zone directory: {error}"));
            }
        }
        let removed = |path: &Path, done: std::io::Result<()>| {
            if let Err(error) = util::absent_ok(done) {
                util::warn(format!("cannot remove {}: {error}", path.display()));
            }
        };
        for f in &self.files {
            removed(f, fs::remove_file(f));
        }
        for p in &self.ro_file_mountpoint {
            match fs::symlink_metadata(p) {
                // a directory that has something in it by now stays
                Ok(m) if m.is_dir() => match fs::remove_dir(p) {
                    Err(e) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty => {}
                    done => removed(p, done),
                },
                Ok(m) if m.is_file() && m.len() == 0 => removed(p, fs::remove_file(p)),
                _ => {}
            }
        }
    }
}
