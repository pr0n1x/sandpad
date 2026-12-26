//! Integration tests: the built binary runs real bwrap sandboxes on a
//! scratch box under `~/tmp/sandpad-tests`, with a throwaway `$HOME` and
//! runtime dir, so nothing touches the user's own boxes. Each test checks
//! what the app sees from inside (via `sh -c`) against what lands in the
//! box on disk. Tests whose host prerequisites are missing (user
//! namespaces, pasta, fuse-overlayfs) skip themselves with a
//! note on stderr instead of failing.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const SANDPAD: &str = env!("CARGO_BIN_EXE_sandpad");

/// The package whose binaries sandpad runs from beside itself: the root
/// helper's shim and dialog.
const HELPERS: &str = "sandpad-askroot";

/// Build the helper binaries next to the `sandpad` under test, once per
/// run. `cargo test` builds `sandpad` only, and would leave the tests to
/// whatever helpers an earlier `cargo build` put there, or to none.
fn build_helpers() {
    static BUILT: OnceLock<()> = OnceLock::new();
    BUILT.get_or_init(|| {
        let beside = Path::new(SANDPAD)
            .parent()
            .expect("sandpad is in a directory");
        let profile = match beside.file_name().and_then(|name| name.to_str()) {
            Some("debug") => "dev",
            Some(name) => name,
            None => panic!("no profile directory in {SANDPAD}"),
        };
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let status = Command::new(cargo)
            .args(["build", "--quiet", "--bins", "--package", HELPERS])
            .args(["--profile", profile])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .expect("runs cargo");
        assert!(status.success(), "cargo build of {HELPERS}: {status}");
        let shim = beside.join("sandpad-askroot-shim");
        assert!(shim.is_file(), "{} was not built", shim.display());
    });
}

/// Skip the test, with the reason, when a host prerequisite is missing.
macro_rules! require {
    ($cond:expr, $why:expr) => {
        if !$cond {
            eprintln!("skipped: {}", $why);
            return;
        }
    };
}

/// A throwaway environment for one test: `home/` is `$HOME` (so even the
/// default box lands here), `run/` is `XDG_RUNTIME_DIR` with a plain file
/// standing in for the Wayland socket (bwrap binds it like any file), and
/// `box/` is the box the test passes with `-b`. Removed afterwards unless
/// the test failed.
struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        build_helpers();
        let dir = PathBuf::from(std::env::var_os("HOME").expect("HOME is set"))
            .join("tmp/sandpad-tests")
            .join(format!("it-{name}-{}", std::process::id()));
        if let Err(e) = fs::remove_dir_all(&dir) {
            assert_eq!(
                e.kind(),
                std::io::ErrorKind::NotFound,
                "{}: {e}",
                dir.display()
            );
        }
        fs::create_dir_all(dir.join("home")).unwrap();
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::write(dir.join("run/wayland-0"), "").unwrap();
        // as /proc/self/mounts will show it: no `..` from the crate dir
        let dir = fs::canonicalize(dir).unwrap();
        Scratch { dir }
    }

    fn home(&self) -> PathBuf {
        self.dir.join("home")
    }

    fn box_dir(&self) -> PathBuf {
        self.dir.join("box")
    }

    /// `<box>$HOME`: where the sandbox's home lives on disk.
    fn box_home(&self) -> PathBuf {
        self.box_dir().join(self.home().strip_prefix("/").unwrap())
    }

    /// A path under the scratch dir, as a string for the command line.
    fn path(&self, rel: &str) -> String {
        self.dir.join(rel).to_str().unwrap().to_string()
    }

    /// The binary in this environment; the box is not chosen yet.
    fn sandpad(&self) -> Command {
        let mut c = Command::new(SANDPAD);
        c.env("HOME", self.home())
            .env("XDG_RUNTIME_DIR", self.dir.join("run"))
            .env("WAYLAND_DISPLAY", "wayland-0")
            .env_remove("LD_PRELOAD");
        c
    }

    /// `sandpad <opts> -b <box> sh -c <script>`, run to completion.
    fn sh(&self, opts: &[&str], script: &str) -> Output {
        self.sandpad()
            .args(opts)
            .arg("-b")
            .arg(self.box_dir())
            .args(["sh", "-c", script])
            .output()
            .expect("runs sandpad")
    }

    /// `sandpad -b <box> --reset-system`
    fn reset(&self) -> Output {
        self.sandpad()
            .arg("-b")
            .arg(self.box_dir())
            .arg("--reset-system")
            .output()
            .expect("runs sandpad")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // keep the evidence when the test failed
        if !std::thread::panicking() {
            if let Err(e) = fs::remove_dir_all(&self.dir) {
                eprintln!("left behind {}: {e}", self.dir.display());
            }
        }
    }
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// The run succeeded; its stdout as lines.
fn lines(o: &Output) -> Vec<String> {
    assert!(
        o.status.success(),
        "sandpad failed ({}): {}",
        o.status,
        stderr(o)
    );
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

fn have(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

/// Check that bwrap can create unprivileged namespaces on this host.
fn bwrap_works() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        Command::new("bwrap")
            .args(["--unshare-all", "--ro-bind", "/", "/", "/bin/true"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
}

/// -n needs pasta and the namespace tools, and a host with a default route
/// for pasta to pick its interface from.
fn net_works() -> bool {
    let default_route = fs::read_to_string("/proc/net/route")
        .map(|t| {
            t.lines()
                .any(|l| l.split_whitespace().nth(1) == Some("00000000"))
        })
        .unwrap_or(false);
    have("pasta") && have("nsenter") && have("unshare") && default_route
}

/// How many mounts are under `dir` (from /proc/self/mounts).
fn mounts_under(dir: &Path) -> usize {
    fs::read_to_string("/proc/self/mounts")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split(' ').nth(1))
        .filter(|m| Path::new(m).starts_with(dir))
        .count()
}

fn wait_for(child: &mut Child, timeout: Duration) -> ExitStatus {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return s;
        }
        assert!(Instant::now() < deadline, "sandpad did not exit in time");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn uid() -> String {
    // SAFETY: always succeeds
    unsafe { libc::getuid() }.to_string()
}

fn uid_name() -> String {
    std::env::var("USER").unwrap_or_default()
}

#[test]
fn home_is_the_box_and_the_real_one_is_hidden() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("home");
    fs::write(s.home().join("secret"), "").unwrap();
    let o = s.sh(
        &[],
        r#"echo "$HOME"; ls -A "$HOME" | wc -l; test -e "$HOME/secret" && echo visible || echo hidden; echo kept > "$HOME/kept"; id -u; id -g"#,
    );
    let out = lines(&o);
    assert_eq!(out[0], s.home().to_str().unwrap()); // $HOME is the same path...
    assert_eq!(out[1], "0"); // ...but empty: the box's, not the real one
    assert_eq!(out[2], "hidden");
    assert_eq!(out[3], uid());
    assert_eq!(out[4], unsafe { libc::getgid() }.to_string());
    // what the app wrote is in the box, laid out like /
    assert_eq!(
        fs::read_to_string(s.box_home().join("kept")).unwrap(),
        "kept\n"
    );
    assert!(!s.home().join("kept").exists());
}

#[test]
fn system_is_read_only_offline_and_renamed() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("system");
    let o = s.sh(
        &[],
        "cat /proc/sys/kernel/hostname; \
         tail -n +3 /proc/net/dev | cut -d: -f1 | tr -d ' '; \
         touch /usr/x 2>/dev/null && echo writable || echo read-only; \
         touch /etc/x 2>/dev/null && echo writable || echo read-only; \
         test -e /var && echo var || echo no-var; \
         ls -A /tmp | wc -l; \
         echo \"${DBUS_SESSION_BUS_ADDRESS-unset}\"; \
         echo \"${WAYLAND_DISPLAY-unset}\"; stat -c %a \"$XDG_RUNTIME_DIR\"; \
         test ! -e \"$XDG_RUNTIME_DIR/wayland-0\" && echo private",
    );
    let bus = if have("dbus-daemon") {
        format!("unix:path={}/bus", s.dir.join("run").display())
    } else {
        "unset".into()
    };
    assert_eq!(
        lines(&o),
        [
            "sandpad",
            "lo", // the only interface: no network
            "read-only",
            "read-only",
            "no-var", // only a box with a system layer has /var
            "0",      // a fresh tmpfs
            &bus,     // the sandbox's own session bus, not the host's
            "unset",
            "700",
            "private",
        ]
    );
}

#[test]
fn the_session_bus_is_private_and_works() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(
        have("dbus-daemon") && have("dbus-send"),
        "dbus-daemon/dbus-send are not installed"
    );
    let s = Scratch::new("bus");
    let id = "dbus-send --session --print-reply --dest=org.freedesktop.DBus / \
              org.freedesktop.DBus.GetId | tail -n1";
    // reachable, with nothing but the bus itself on it; two sandboxes have
    // two buses, and --root gets one too
    let o = s.sh(
        &[],
        &format!(
            "{id} > /tmp/id && echo bus; \
             dbus-send --session --print-reply --dest=org.freedesktop.DBus / \
               org.freedesktop.DBus.ListNames | grep -c 'string \"org' "
        ),
    );
    assert_eq!(lines(&o), ["bus", "1"]);
    let mut a = hold(
        &s,
        &["-z", "shared", "--app-id", "firefox-runet.desktop"],
        &format!("{id} > /tmp/id; echo ready; exec sleep 30"),
    );
    let o = s.sh(
        &["-z", "shared", "--app-id", "firefox-links"],
        &format!("[ \"$({id})\" = \"$(cat /tmp/id)\" ] && echo same || echo other"),
    );
    assert_eq!(lines(&o), ["same"], "a joined run is on the sandbox's bus");
    let o = s.sh(&["-s"], &format!("{id} > /dev/null && echo bus"));
    assert_eq!(lines(&o), ["bus"]);
    // SAFETY: our own child's pid
    unsafe { libc::kill(a.id() as i32, libc::SIGTERM) };
    wait_for(&mut a, Duration::from_secs(10));
}

#[test]
fn usb_permission_binds_the_whole_dev_with_a_private_shm() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(
        Path::new("/dev/bus/usb").is_dir(),
        "no /dev/bus/usb on this host"
    );
    let s = Scratch::new("usb");
    let script = "test -d /dev/bus/usb && echo usb || echo no-usb; \
                  ls /dev/hidraw* 2>/dev/null | wc -l; \
                  ls -A /dev/shm | wc -l; \
                  test -d /run/udev && echo udev || echo no-udev";
    // withheld by default: the minimal /dev
    assert_eq!(lines(&s.sh(&[], script))[0], "no-usb");
    // granted: the host's /dev as is, except a private /dev/shm
    let out = lines(&s.sh(&["-a", "usb"], script));
    let host_hidraws = fs::read_dir("/dev")
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("hidraw"))
        .count();
    assert_eq!(out[0], "usb");
    assert_eq!(out[1], host_hidraws.to_string());
    assert_eq!(out[2], "0");
    assert_eq!(
        out[3],
        if Path::new("/run/udev").is_dir() {
            "udev"
        } else {
            "no-udev"
        }
    );
}

#[test]
fn exit_status_stdin_and_stdout_pass_through() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("stdio");
    let o = s.sh(&[], "exit 7");
    assert_eq!(o.status.code(), Some(7));
    let mut child = s
        .sandpad()
        .arg("-b")
        .arg(s.box_dir())
        .args(["sh", "-c", "tr a-z A-Z"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"hello\n").unwrap();
    let o = child.wait_with_output().unwrap();
    assert_eq!(lines(&o), ["HELLO"]);
}

#[test]
fn binds_at_their_real_paths_with_the_symlink_recreated() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("binds");
    fs::create_dir(s.dir.join("shared")).unwrap();
    fs::create_dir(s.dir.join("ro")).unwrap();
    fs::write(s.dir.join("ro/data"), "data").unwrap();
    fs::create_dir(s.dir.join("private")).unwrap();
    std::os::unix::fs::symlink(s.dir.join("shared"), s.dir.join("link")).unwrap();
    let real = fs::canonicalize(s.dir.join("shared")).unwrap();
    // -W through the symlink: the app starts in the real dir, and the link
    // works inside too; -r is readable but not writable
    let o = s.sh(
        &["-W", &s.path("link"), "-r", &s.path("ro")],
        &format!(
            "pwd; echo made > f; test -L {link} && echo link; echo via-link > {link}/g; \
             cat {ro}/data; echo; touch {ro}/x 2>/dev/null && echo writable || echo read-only; \
             test -e {other} && echo visible || echo hidden",
            link = s.path("link"),
            ro = s.path("ro"),
            other = s.path("private") // the rest of the scratch dir is not bound
        ),
    );
    assert_eq!(
        lines(&o),
        [
            real.to_str().unwrap(),
            "link",
            "data",
            "read-only",
            "hidden"
        ]
    );
    assert_eq!(
        fs::read_to_string(s.dir.join("shared/f")).unwrap(),
        "made\n"
    );
    assert_eq!(
        fs::read_to_string(s.dir.join("shared/g")).unwrap(),
        "via-link\n"
    );
    assert!(!s.dir.join("ro/x").exists());
    // -c wins over -W's start dir
    let o = s.sh(&["-W", &s.path("shared"), "-c", "/usr"], "pwd");
    assert_eq!(lines(&o), ["/usr"]);
}

#[test]
fn relative_script_keeps_its_shared_symlink_as_the_invocation_path() {
    require!(bwrap_works(), "bubblewrap unavailable");
    let s = Scratch::new("script-link");
    let project = s.home().join("project=work");
    let link = project.join("stack/compose");
    let script = project.join("stack/context/compose");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(
        &script,
        "#!/bin/sh\necho \"$0\"; readlink -f \"$0\"; echo \"$1\"\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink("context/compose", &link).unwrap();
    std::os::unix::fs::symlink(&script, s.home().join("hidden")).unwrap();
    // Resolving current/.. reaches stack/context. Lexical cleanup alone
    // would select the different script at the project root.
    fs::create_dir(project.join("stack/context/sub")).unwrap();
    std::os::unix::fs::symlink("stack/context/sub", project.join("current")).unwrap();
    fs::copy(&script, project.join("compose")).unwrap();

    let launch = |name: &str| {
        let run = s
            .sandpad()
            .current_dir(&project)
            .arg("-b")
            .arg(s.box_dir())
            .arg("-W")
            .arg(&project)
            .args(["-e", "MODE=work", name, "--env"])
            .output()
            .unwrap();
        lines(&run)
    };
    let target = script.to_str().unwrap();
    assert_eq!(launch("../hidden"), [target, target, "--env"]);
    assert_eq!(launch("./current/../compose"), [target, target, "--env"]);
    assert_eq!(
        launch("./stack/compose"),
        [link.to_str().unwrap(), target, "--env"]
    );
}

#[test]
fn an_app_outside_every_bind_is_bound_read_only_by_itself() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("app-bind");
    // an executable in the scratch dir, which nothing binds; its sibling
    // must stay hidden and the file itself read-only
    fs::create_dir(s.dir.join("app")).unwrap();
    let exe = s.dir.join("app/run");
    fs::write(
        &exe,
        "#!/bin/sh\necho ran; echo x >> \"$0\" 2>/dev/null && echo writable || echo read-only; \
         test -e \"${0%/*}/sibling\" && echo visible || echo hidden\n",
    )
    .unwrap();
    fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    fs::write(s.dir.join("app/sibling"), "").unwrap();
    let run = |opts: &[&str]| {
        s.sandpad()
            .args(opts)
            .arg("-b")
            .arg(s.box_dir())
            .arg(&exe)
            .output()
            .expect("runs sandpad")
    };
    assert_eq!(lines(&run(&[])), ["ran", "read-only", "hidden"]);
    // under a -r bind the directory is already there, sibling included
    assert_eq!(
        lines(&run(&["-r", &s.path("app")])),
        ["ran", "read-only", "visible"]
    );
    // under the real home the mountpoint lands in the box home: bwrap's
    // empty file and the directories down to it are gone afterwards
    fs::create_dir_all(s.home().join("src/proj")).unwrap();
    let under_home = s.home().join("src/proj/run");
    fs::copy(&exe, &under_home).unwrap();
    let o = s
        .sandpad()
        .arg("-b")
        .arg(s.box_dir())
        .arg(&under_home)
        .output()
        .unwrap();
    assert_eq!(lines(&o), ["ran", "read-only", "hidden"]);
    assert!(!s.box_home().join("src").exists());
}

#[test]
fn default_and_named_boxes_are_created_under_home() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("boxes");
    let rel_home = s.home();
    let rel_home = rel_home.strip_prefix("/").unwrap();
    let boxes = s.home().join("sandpad");
    let o = s.sandpad().args(["sh", "-c", "true"]).output().unwrap();
    lines(&o);
    assert!(boxes.join("default").join(rel_home).is_dir());
    // -b NAME: under ~/sandpad
    let o = s
        .sandpad()
        .args(["-b", "named", "sh", "-c", "true"])
        .output()
        .unwrap();
    lines(&o);
    assert!(boxes.join("named").join(rel_home).is_dir());
}

#[test]
fn usage_errors_and_help_through_the_binary() {
    for flag in ["-h", "--help", "-V", "--version"] {
        let output = Command::new(SANDPAD).arg(flag).output().unwrap();
        assert!(output.status.success(), "{flag}: {}", stderr(&output));
        assert!(output.stderr.is_empty());
        let stdout = String::from_utf8_lossy(&output.stdout);
        if flag == "-h" || flag == "--help" {
            assert!(stdout.contains("Usage:"));
            assert!(stdout.contains("--reset-system"));
            assert!(stdout.contains("--net"));
        } else {
            assert_eq!(
                stdout.trim(),
                concat!("sandpad ", env!("CARGO_PKG_VERSION"))
            );
        }
    }
    for args in [
        &[][..],
        &["--bogus"][..],
        &["--box"][..],
        &["-id", "app"][..],
    ] {
        let output = Command::new(SANDPAD).args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        assert!(stderr(&output).contains("error:"));
    }
    let s = Scratch::new("usage");
    let o = s.sandpad().arg("no-such-app-here").output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("app not found: no-such-app-here"));
    let o = s
        .sandpad()
        .args(["-w", "/nonexistent/dir", "sh"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("bind dir not found: /nonexistent/dir"));
    // resetting a box without a layer is a no-op that succeeds
    let o = s.reset();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(s.box_home().is_dir());
}

#[test]
fn ssh_s_included_configs_are_the_caller_s() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let dir = Path::new("/etc/ssh/ssh_config.d");
    let any = fs::read_dir(dir)
        .map(|d| {
            d.flatten().any(|e| {
                use std::os::unix::fs::MetadataExt;
                fs::metadata(e.path()).is_ok_and(|m| m.is_file() && m.uid() == 0)
            })
        })
        .unwrap_or(false);
    require!(any, "no root-owned file in /etc/ssh/ssh_config.d");
    let s = Scratch::new("owned");
    // root's files are nobody's (65534) in the sandbox; these are copies,
    // owned by whoever the app runs as, with the host's contents
    let script = "for f in /etc/ssh/ssh_config.d/*; do \
                    test -f \"$f\" && echo \"$(stat -L -c %u \"$f\") $(cksum < \"$f\")\"; done";
    let host = Command::new("sh").args(["-c", script]).output().unwrap();
    let expected: Vec<String> = lines(&host)
        .iter()
        .map(|l| l.replacen("0 ", &format!("{} ", uid()), 1))
        .collect();
    assert_eq!(lines(&s.sh(&[], script)), expected);
    if net_works() {
        assert_eq!(lines(&s.sh(&["-n"], script)), expected);
    }
    if have("ssh") {
        let o = s.sh(&[], "ssh -G localhost >/dev/null");
        assert!(o.status.success(), "ssh: {}", stderr(&o));
    }
}

#[test]
fn own_shows_the_named_files_as_the_caller_s() {
    use std::os::unix::fs::MetadataExt;
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let root_s = |p: &str| fs::metadata(p).is_ok_and(|m| m.is_file() && m.uid() == 0);
    require!(
        root_s("/etc/passwd") && root_s("/etc/group"),
        "/etc/passwd and /etc/group aren't root's files"
    );
    let s = Scratch::new("own");
    // a directory stands for the files in it; one of the caller's needs
    // no copy and stays the file it is
    let dir = s.dir.join("conf");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("mine"), "mine\n").unwrap();
    fs::copy("/etc/passwd", dir.join("passwd")).unwrap();
    let dir = dir.to_str().unwrap();
    let script = format!(
        "stat -c '%u %a' /etc/passwd /etc/group; cmp /etc/passwd {dir}/passwd && echo same; \
         touch /etc/passwd 2>/dev/null || echo read-only; \
         echo more >> {dir}/mine; cat {dir}/mine"
    );
    let mode = format!("{:o}", fs::metadata("/etc/passwd").unwrap().mode() & 0o777);
    let mut opts = vec!["--own", "/etc/passwd", "--own=/etc/../etc/passwd"];
    opts.extend(["-w", dir, "--own", dir]);
    for extra in [None, net_works().then_some("-n")] {
        opts.extend(extra);
        assert_eq!(
            lines(&s.sh(&opts, &script)),
            [
                format!("{} {mode}", uid()).as_str(),
                "65534 644", // not named: root's, so nobody's
                "same",
                "read-only",
                "mine",
                "more",
            ]
        );
        fs::write(Path::new(dir).join("mine"), "mine\n").unwrap();
    }
    // a path the sandbox doesn't have ends the run
    let o = s.sh(&["--own", "/nonexistent"], "true");
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("--own: /nonexistent"), "{}", stderr(&o));
}

#[test]
fn a_run_that_fails_after_mounting_the_layers_unmounts_them() {
    require!(have("fuse-overlayfs"), "fuse-overlayfs is not installed");
    let s = Scratch::new("fail-unmounts");
    let o = s
        .sandpad()
        .env_remove("XDG_RUNTIME_DIR")
        .args(["--root", "-b"])
        .arg(s.box_dir())
        .arg("true")
        .output()
        .expect("runs sandpad");
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        "sandpad: XDG_RUNTIME_DIR is not set\n"
    );
    assert_eq!(mounts_under(&s.box_dir()), 0, "the layers are released");
}

#[test]
fn a_run_without_a_home_is_one_line() {
    let s = Scratch::new("no-home");
    let o = s
        .sandpad()
        .env_remove("HOME")
        .arg("true")
        .output()
        .expect("runs sandpad");
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(stderr(&o), "sandpad: HOME is not set\n");
}

#[test]
fn a_box_that_cannot_be_made_is_one_line_with_its_cause() {
    let s = Scratch::new("box-fails");
    let in_the_way = s.dir.join("file");
    fs::write(&in_the_way, "").unwrap();
    let o = s
        .sandpad()
        .arg("-b")
        .arg(in_the_way.join("box"))
        .arg("true")
        .output()
        .expect("runs sandpad");
    assert_eq!(o.status.code(), Some(1));
    let said = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(
        said.starts_with(&format!("sandpad: cannot create {}", in_the_way.display()))
            && said.trim_end().ends_with("Not a directory (os error 20)")
            && said.lines().count() == 1,
        "{said}"
    );
}

#[test]
fn system_layer_lifecycle() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(have("fuse-overlayfs"), "fuse-overlayfs is not installed");
    let s = Scratch::new("layer");
    let b = s.box_dir();

    // --root: fake root, the shim preloaded, the system writable. mkdir
    // mode 000 then chmod is what dpkg does for every directory; chown to
    // an id the sandbox doesn't have "succeeds"
    let o = s.sh(
        &["--root"],
        "id -u; echo \"$LD_PRELOAD\"; \
         mkdir -m 000 /opt/d && chmod 755 /opt/d && echo x > /opt/d/f && echo shim-ok; \
         chown 12345:12345 /opt/d/f && echo chown-ok; \
         echo marker > /usr/local/it-marker && echo installed; \
         test -d /var/lib && echo var",
    );
    let preload = format!("{}/sandpad-rootshim.so", s.path("run"));
    assert_eq!(
        lines(&o),
        [
            "0",
            preload.as_str(),
            "shim-ok",
            "chown-ok",
            "installed",
            "var"
        ]
    );
    // the changes are in the box, the host untouched, the mounts gone
    for d in ["usr", "etc", "opt", "var", ".work", ".mnt"] {
        assert!(b.join(d).is_dir(), "{d}");
    }
    assert_eq!(
        fs::read_to_string(b.join("usr/local/it-marker")).unwrap(),
        "marker\n"
    );
    assert_eq!(fs::read_to_string(b.join("opt/d/f")).unwrap(), "x\n");
    assert!(!Path::new("/usr/local/it-marker").exists());
    assert_eq!(mounts_under(&b.join(".mnt")), 0);

    // a plain run on the same box: the real uid again, the installed files
    // part of the read-only system (root's, not the app's), its own files its
    let o = s.sh(
        &[],
        "id -u; cat /usr/local/it-marker; stat -c %u /usr/local/it-marker; cat /opt/d/f; \
         echo y >> /usr/local/it-marker 2>/dev/null && echo writable || echo read-only; \
         touch /usr/local/new 2>/dev/null && echo writable || echo read-only; \
         echo own > \"$HOME/own\" && stat -c %u \"$HOME/own\"",
    );
    let out = lines(&o);
    assert_eq!(out[0], uid());
    assert_eq!(out[1], "marker");
    assert_ne!(out[2], uid(), "installed file must not be the app's");
    assert_eq!(out[3], "x");
    assert_eq!(out[4], "read-only");
    assert_eq!(out[5], "read-only");
    assert_eq!(out[6], uid());
    assert_eq!(mounts_under(&b.join(".mnt")), 0);
    assert_eq!(
        fs::read_to_string(b.join("usr/local/it-marker")).unwrap(),
        "marker\n"
    );

    // --reset-system: the layer goes, the home stays
    let o = s.reset();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    for d in ["usr", "etc", "opt", "var", ".work", ".mnt"] {
        assert!(!b.join(d).exists(), "{d} should be gone");
    }
    assert_eq!(
        fs::read_to_string(s.box_home().join("own")).unwrap(),
        "own\n"
    );
    // and the next plain run sees the host's system again
    let o = s.sh(
        &[],
        "test -e /usr/local/it-marker && echo still || echo gone",
    );
    assert_eq!(lines(&o), ["gone"]);
    assert!(!b.join("usr").exists());
}

#[test]
fn reset_is_refused_while_the_box_is_mounted() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(have("fuse-overlayfs"), "fuse-overlayfs is not installed");
    let s = Scratch::new("busy");
    let b = s.box_dir();
    let mut running = s
        .sandpad()
        .args(["--root", "-b"])
        .arg(&b)
        .args(["sh", "-c", "echo ready; exec sleep 30"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(running.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line.trim(), "ready");
    assert!(mounts_under(&b.join(".mnt")) > 0);

    let o = s.reset();
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("is in use"), "{}", stderr(&o));
    assert!(b.join("usr").is_dir());

    // SIGTERM to sandpad stops bwrap, and the layers are unmounted on the way out
    // SAFETY: our own child's pid
    unsafe { libc::kill(running.id() as i32, libc::SIGTERM) };
    let status = wait_for(&mut running, Duration::from_secs(10));
    assert!(!status.success());
    assert_eq!(mounts_under(&b.join(".mnt")), 0);
    let o = s.reset();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(!b.join("usr").exists());
}

#[test]
fn the_last_sandbox_on_a_box_unmounts_its_layers() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(have("fuse-overlayfs"), "fuse-overlayfs is not installed");
    let s = Scratch::new("last-out");
    let b = s.box_dir();
    // two names: the second run doesn't join the first
    let mut a = hold(&s, &["--root", "-z", "a"], "echo ready; exec sleep 30");
    let mounted = mounts_under(&b.join(".mnt"));
    assert!(mounted > 0);
    let mut c = hold(&s, &["--root", "-z", "c"], "echo ready; exec sleep 30");
    assert_eq!(
        mounts_under(&b.join(".mnt")),
        mounted,
        "reused, not stacked"
    );

    // the one that mounted leaves first: the layers stay, for real — a
    // third run finds and reuses them, and the box can't be reset
    // SAFETY: our own child's pid
    unsafe { libc::kill(a.id() as i32, libc::SIGTERM) };
    wait_for(&mut a, Duration::from_secs(10));
    assert_eq!(mounts_under(&b.join(".mnt")), mounted);
    let o = s.sh(&["--root", "-s"], "test -d /var/lib/dpkg && echo ok");
    assert_eq!(lines(&o), ["ok"]);
    assert_eq!(mounts_under(&b.join(".mnt")), mounted);
    let o = s.reset();
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("is in use"), "{}", stderr(&o));

    // the last one out takes them down
    // SAFETY: our own child's pid
    unsafe { libc::kill(c.id() as i32, libc::SIGTERM) };
    wait_for(&mut c, Duration::from_secs(10));
    assert_eq!(mounts_under(&b.join(".mnt")), 0);
    let o = s.reset();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
}

#[test]
fn reset_takes_down_what_a_dead_sandbox_left_mounted() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(have("fuse-overlayfs"), "fuse-overlayfs is not installed");
    let s = Scratch::new("orphans");
    let b = s.box_dir();
    let mut a = hold(&s, &["--root"], "echo ready; exec sleep 30");
    assert!(mounts_under(&b.join(".mnt")) > 0);
    // SIGKILL: no cleanup; bwrap dies with its parent, the mounts stay
    // SAFETY: our own child's pid
    unsafe { libc::kill(a.id() as i32, libc::SIGKILL) };
    wait_for(&mut a, Duration::from_secs(10));
    assert!(mounts_under(&b.join(".mnt")) > 0);
    // nobody holds the box: reset unmounts the orphans and goes ahead
    // (bwrap may still be on its way out for a moment)
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut o = s.reset();
    while o.status.code() != Some(0) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        o = s.reset();
    }
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(mounts_under(&b.join(".mnt")), 0);
    assert!(!b.join("usr").exists());
}

/// A sandbox held open on `script` (which must print "ready" once it is
/// up), with its stdout consumed up to that line.
fn hold(s: &Scratch, opts: &[&str], script: &str) -> Child {
    let mut c = s
        .sandpad()
        .args(opts)
        .arg("-b")
        .arg(s.box_dir())
        .args(["sh", "-c", script])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(c.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line.trim(), "ready");
    c
}

#[test]
fn desktop_grants_expose_only_the_requested_resources() {
    require!(bwrap_works(), "bubblewrap unavailable");
    let s = Scratch::new("desktop-grants");
    fs::create_dir(s.home().join(".config")).unwrap();
    fs::write(s.home().join(".config/kdeglobals"), "host").unwrap();
    fs::write(s.dir.join("run/pipewire-0"), "").unwrap();
    fs::create_dir(s.dir.join("run/pulse")).unwrap();
    let probe = r#"
        if test -e "$XDG_RUNTIME_DIR/wayland-0"; then echo "$WAYLAND_DISPLAY"; fi
        if test -e /dev/dri; then echo gpu; fi
        if test -e "$XDG_RUNTIME_DIR/pipewire-0"; then echo pipewire; fi
        if test -d "$XDG_RUNTIME_DIR/pulse"; then echo pulse; fi
        if grep -qs host "$HOME/.config/kdeglobals"; then echo appearance; fi
    "#;
    assert!(lines(&s.sh(&["--app-id", "org.example.App"], probe)).is_empty());
    assert_eq!(lines(&s.sh(&["-a", "wayland"], probe)), ["wayland-0"]);
    assert_eq!(lines(&s.sh(&["-a", "appearance"], probe)), ["appearance"]);
    fs::remove_file(s.dir.join("run/wayland-0")).unwrap();
    let offline = s
        .sandpad()
        .env("DISPLAY", ":42")
        .env("WAYLAND_SOCKET", "42")
        .env("PULSE_SERVER", "host")
        .env("PIPEWIRE_REMOTE", "host")
        .arg("-b")
        .arg(s.box_dir())
        .args([
            "sh",
            "-c",
            "test -z \"$DISPLAY$WAYLAND_DISPLAY$WAYLAND_SOCKET$PULSE_SERVER$PIPEWIRE_REMOTE\"",
        ])
        .output()
        .unwrap();
    assert!(offline.status.success(), "{}", stderr(&offline));
    fs::create_dir(s.home().join("sandpad")).unwrap();
    fs::write(
        s.home().join("sandpad/profile.toml"),
        "[browser]\nallow = ['desktop']\n",
    )
    .unwrap();
    assert_eq!(
        lines(&s.sh(&["-p", "browser", "-a", "audio"], probe)),
        ["pipewire", "pulse"]
    );
}

#[test]
fn desktop_bundle_matches_its_members_and_rejects_narrower_joins() {
    require!(
        bwrap_works() && Path::new("/dev/dri").exists(),
        "bubblewrap or GPU unavailable"
    );
    let s = Scratch::new("desktop-join");
    let mut running = hold(
        &s,
        &["-z", "app", "-a", "desktop"],
        "touch /tmp/shared; echo ready; exec sleep 30",
    );
    let joined = s.sh(&["-z", "app", "-a", "audio,wayland,appearance,gpu"],
        "test -e /tmp/shared && test -e /dev/dri && test -e \"$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY\" && echo joined");
    let denied = s.sh(&["-z", "app"], "echo unexpected");
    running.kill().unwrap();
    running.wait().unwrap();
    assert_eq!(lines(&joined), ["joined"]);
    assert_eq!(denied.status.code(), Some(1));
    assert!(stderr(&denied).contains("not joining"));
}

#[test]
fn a_run_like_a_running_sandbox_joins_it() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("join");
    let mut a = hold(&s, &[], "touch /tmp/from-a; echo ready; exec sleep 30");
    let entry = s.path("home/org.mozilla.firefox.runet.desktop");
    fs::write(&entry, "[Desktop Entry]\nName=Firefox\n").unwrap();
    let desktop = s.sh(
        &["--app-id", &entry],
        "test -e /tmp/from-a && test ! -e \"$HOME/org.mozilla.firefox.runet.desktop\" && echo shared",
    );
    assert_eq!(lines(&desktop), ["shared"]);
    // same box, same options: inside that sandbox — its /tmp, processes and
    // hostname; as the real uid, with bwrap's environment edits, without
    // capabilities, in the -c directory
    let o = s
        .sandpad()
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nowhere")
        .env("SESSION_MANAGER", "local/host:/nowhere")
        .args(["-c", "/usr", "-b"])
        .arg(s.box_dir())
        .args([
            "sh",
            "-c",
            "pwd; test -e /tmp/from-a && echo shared || echo own; cat /proc/sys/kernel/hostname; \
             id -u; echo ${SESSION_MANAGER:-unset} ${WAYLAND_DISPLAY-unset}; \
             test \"$DBUS_SESSION_BUS_ADDRESS\" = \"unix:path=$XDG_RUNTIME_DIR/bus\" && echo own-bus; \
             cat /proc/[0-9]*/comm | grep -c '^sleep$'; grep '^CapEff' /proc/self/status; \
             grep '^NoNewPrivs' /proc/self/status",
        ])
        .output()
        .unwrap();
    assert_eq!(
        lines(&o),
        [
            "/usr",
            "shared",
            "sandpad",
            &uid(),
            "unset unset",
            "own-bus",
            "1",
            "CapEff:\t0000000000000000",
            "NoNewPrivs:\t1"
        ]
    );
    // the command's exit status comes back
    assert_eq!(s.sh(&[], "exit 7").status.code(), Some(7));
    // -s, or options that shape the sandbox differently: one of its own
    assert_eq!(
        lines(&s.sh(&["-s"], "test -e /tmp/from-a && echo shared || echo own")),
        ["own"]
    );
    fs::create_dir(s.dir.join("ro")).unwrap();
    assert_eq!(
        lines(&s.sh(
            &["-r", &s.path("ro")],
            "test -e /tmp/from-a && echo shared || echo own"
        )),
        ["own"]
    );
    // an app the sandbox doesn't have (one outside every bind, bound in
    // by itself) gets a sandbox of its own, and the running one stays
    // joinable next to it; a shell joins the app's sandbox too
    fs::create_dir(s.dir.join("app")).unwrap();
    let exe = s.dir.join("app/run");
    fs::write(
        &exe,
        "#!/bin/sh\ntest -e /tmp/from-a && echo shared || echo own; \
         [ \"$1\" = hold ] && { touch /tmp/from-run; echo ready; exec sleep 30; }; true\n",
    )
    .unwrap();
    fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let run_exe = |hold: bool| {
        let mut c = s.sandpad();
        c.arg("-b").arg(s.box_dir()).arg(&exe);
        if hold {
            c.arg("hold");
        }
        c
    };
    assert_eq!(lines(&run_exe(false).output().unwrap()), ["own"]);
    assert_eq!(
        lines(&s.sh(&[], "test -e /tmp/from-a && echo shared || echo own")),
        ["shared"]
    );
    let mut r = run_exe(true).stdout(Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    let mut out = BufReader::new(r.stdout.take().unwrap());
    out.read_line(&mut line).unwrap(); // "own"
    line.clear();
    out.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "ready");
    // two sandboxes fit it now; either way a shell lands in one of them
    assert_eq!(
        lines(&s.sh(
            &[],
            "test -e /tmp/from-run && echo in-run || { test -e /tmp/from-a && echo in-a; }"
        ))
        .len(),
        1
    );
    // SAFETY: our own child's pid
    unsafe { libc::kill(r.id() as i32, libc::SIGTERM) };
    wait_for(&mut r, Duration::from_secs(10));
    assert_eq!(
        lines(&s.sh(&[], "test -e /tmp/from-a && echo shared || echo own")),
        ["shared"]
    );
    // -z ID: the name finds the sandbox, and the options must be its own
    let mut n = hold(
        &s,
        &["-z", "one"],
        "touch /tmp/from-one; echo ready; exec sleep 30",
    );
    let see = "test -e /tmp/from-one && echo one || { test -e /tmp/from-a && echo a || echo own; }";
    assert_eq!(lines(&s.sh(&["-zone"], see)), ["one"]);
    let o = s.sh(&["-zone", "-x", "-r", &s.path("ro")], see);
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stdout.is_empty(), "the command didn't run");
    let e = stderr(&o);
    assert!(
        e.contains("sandbox 'one' is running with other options"),
        "{e}"
    );
    assert!(e.contains("only the running one has: (nothing)"), "{e}");
    assert!(
        e.contains(&format!("only this run has: -x, -r {}", s.path("ro"))),
        "{e}"
    );
    assert_eq!(lines(&s.sh(&["--zygote=two"], see)), ["own"]);
    assert_eq!(lines(&s.sh(&["-s"], see)), ["own"]);
    assert_eq!(lines(&s.sh(&[], see)), ["a"]);
    // SAFETY: our own child's pid
    unsafe { libc::kill(n.id() as i32, libc::SIGTERM) };
    wait_for(&mut n, Duration::from_secs(10));
    // a joined command ends with the sandbox
    let mut j = hold(&s, &[], "echo ready; exec sleep 30");
    // SAFETY: our own child's pid
    unsafe { libc::kill(a.id() as i32, libc::SIGTERM) };
    assert!(!wait_for(&mut a, Duration::from_secs(10)).success());
    assert!(!wait_for(&mut j, Duration::from_secs(10)).success());
    // with the sandbox gone its record is stale: a new run starts one
    assert_eq!(
        lines(&s.sh(&[], "test -e /tmp/from-a && echo shared || echo own")),
        ["own"]
    );
}

#[test]
fn daemon_keeps_the_sandbox_for_the_commands_that_joined() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("daemon");
    let mut first = hold(
        &s,
        &["--daemon", "-z", "keep"],
        "touch /tmp/from-first; echo ready; sleep 1; exit 7",
    );
    let mut joined = hold(
        &s,
        &["-Zz", "keep"],
        "echo ready; sleep 4; test -e /tmp/from-first && touch \"$HOME/outlived\"",
    );
    // the first run ends with its own command, whatever else is running
    assert_eq!(wait_for(&mut first, Duration::from_secs(3)).code(), Some(7));
    assert!(joined.try_wait().unwrap().is_none(), "still running");
    // a run joining now finds the sandbox the first one started, and what
    // reads its output to the end isn't kept waiting by the sandbox
    let see = "test -e /tmp/from-first && echo kept || echo own";
    assert_eq!(lines(&s.sh(&["-Zz", "keep"], see)), ["kept"]);
    assert!(wait_for(&mut joined, Duration::from_secs(10)).success());
    assert!(s.box_home().join("outlived").exists());
    // the last run gone, so is the sandbox: the next one starts it anew
    assert_eq!(lines(&s.sh(&["-Zz", "keep"], see)), ["own"]);
    // a run reports its command's status; what the command left running
    // doesn't keep the sandbox up
    let o = s.sh(&["-Z"], "sleep 30 & exit 3");
    assert_eq!(o.status.code(), Some(3), "{}", stderr(&o));
}

#[test]
fn a_signal_to_a_joined_run_reaches_all_of_its_command() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("join-signal");
    let mut keep = hold(&s, &["-Zz", "sig"], "echo ready; exec sleep 30");
    let left = "ps -o args= -C sleep | grep -c 'sleep 77' || true";
    for (sig, status) in [(libc::SIGINT, 130), (libc::SIGTERM, 143)] {
        // a shell that waits for its command, not one that became it
        let mut run = hold(&s, &["-Zz", "sig"], "echo ready; sleep 77; true");
        assert_eq!(lines(&s.sh(&["-Zz", "sig"], left)), ["1"]);
        // SAFETY: our own child's pid
        unsafe { libc::kill(run.id() as i32, sig) };
        // the shell alone would ignore the one and orphan sleep on the other
        assert_eq!(
            wait_for(&mut run, Duration::from_secs(5)).code(),
            Some(status)
        );
        assert_eq!(lines(&s.sh(&["-Zz", "sig"], left)), ["0"]);
    }
    // SAFETY: our own child's pid
    unsafe { libc::kill(keep.id() as i32, libc::SIGTERM) };
    wait_for(&mut keep, Duration::from_secs(10));
}

#[test]
fn a_detached_command_is_left_in_the_sandbox_and_keeps_a_daemon_s_up() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("detach");
    // returns at once, though what reads its output to the end waits for it
    let started = std::time::Instant::now();
    let o = s.sh(
        &["-dZz", "det", "-e", "MODE=detached"],
        "touch /tmp/from-detached; sleep 3; echo \"$MODE\" > \"$HOME/done\"",
    );
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(started.elapsed() < Duration::from_secs(2));
    // it is the sandbox's only run, and the sandbox is there: its minder
    // a child of the sandbox's init
    // (the run is back once the command has started, not once it has
    // done anything)
    let see = "sleep 0.5; test -e /tmp/from-detached && echo kept || echo own; \
               ps -o ppid= -C sandpad-detach | tr -d ' ' | paste -sd,";
    assert_eq!(lines(&s.sh(&["-Zz", "det"], see)), ["kept", "1"]);
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(
        fs::read_to_string(s.box_home().join("done")).unwrap(),
        "detached\n"
    );
    // with the command the sandbox is gone
    assert_eq!(
        lines(&s.sh(
            &["-Zz", "det"],
            "test -e /tmp/from-detached && echo kept || echo own"
        )),
        ["own"]
    );
    // nothing to be left in, and nothing to be left on
    let o = s.sh(&["--detach"], "true");
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("no running sandbox"), "{}", stderr(&o));
    // joining a sandbox that is nobody's daemon works too
    let mut a = hold(&s, &[], "echo ready; exec sleep 30");
    let o = s.sh(&["--detach"], "touch \"$HOME/joined\"");
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    std::thread::sleep(Duration::from_millis(500));
    assert!(s.box_home().join("joined").exists());
    // SAFETY: our own child's pid
    unsafe { libc::kill(a.id() as i32, libc::SIGTERM) };
    wait_for(&mut a, Duration::from_secs(10));
}

#[test]
fn a_named_sandbox_is_joined_by_the_same_options_in_another_order() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("join-order");
    for d in ["rw", "ro", "more"] {
        fs::create_dir(s.dir.join(d)).unwrap();
    }
    let (rw, ro, more) = (s.path("rw"), s.path("ro"), s.path("more"));
    let mut a = hold(
        &s,
        &[
            "-z",
            "ord",
            "-w",
            &rw,
            "-r",
            &ro,
            "-w",
            &more,
            "-a",
            "camera,usb",
        ],
        "touch /tmp/from-first; echo ready; exec sleep 30",
    );
    let see = "test -e /tmp/from-first && echo joined || echo own";
    // binds and permissions shuffled, split and clustered differently
    let o = s.sh(
        &[
            "-a=usb",
            "-w",
            &more,
            "-r",
            &ro,
            "--allow=camera",
            "--bind",
            &rw,
            "-zord",
        ],
        see,
    );
    assert_eq!(lines(&o), ["joined"], "{}", stderr(&o));
    // the same order, one bind short: not the same options
    let o = s.sh(
        &["-z", "ord", "-w", &rw, "-r", &ro, "-a", "camera,usb"],
        see,
    );
    assert_eq!(o.status.code(), Some(1));
    assert!(
        stderr(&o).contains(&format!("only the running one has: -w {more}")),
        "{}",
        stderr(&o)
    );
    // SAFETY: our own child's pid
    unsafe { libc::kill(a.id() as i32, libc::SIGTERM) };
    wait_for(&mut a, Duration::from_secs(10));
}

#[test]
fn a_named_sandbox_is_joined_by_the_same_ports_in_another_order() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(
        net_works(),
        "pasta/nsenter/unshare or a default route is missing"
    );
    let s = Scratch::new("join-ports");
    let p = 29000 + (std::process::id() % 2000) as u16;
    let (one, two, three) = (p.to_string(), (p + 1).to_string(), format!("{}/udp", p + 2));
    let mut a = hold(
        &s,
        &[
            "-z",
            "ports",
            "-n",
            "-l",
            &format!("{one},{two}"),
            "-l",
            &three,
        ],
        "touch /tmp/from-first; echo ready; exec sleep 30",
    );
    let see = "test -e /tmp/from-first && echo joined || echo own";
    // the list split up and reversed, -n last
    let o = s.sh(
        &["-l", &three, "-l", &two, "-zports", "-l", &one, "-n"],
        see,
    );
    assert_eq!(lines(&o), ["joined"], "{}", stderr(&o));
    let o = s.sh(&["-z", "ports", "-n", "-l", &one, "-l", &three], see);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        stderr(&o).contains(&format!("only the running one has: -l {two}")),
        "{}",
        stderr(&o)
    );
    // SAFETY: our own child's pid
    unsafe { libc::kill(a.id() as i32, libc::SIGTERM) };
    wait_for(&mut a, Duration::from_secs(10));
}

#[test]
fn joining_under_net_lands_in_the_app_s_nested_namespace() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(
        net_works(),
        "pasta/nsenter/unshare or a default route is missing"
    );
    let s = Scratch::new("join-net");
    let mut a = hold(&s, &["-n"], "echo ready; exec sleep 30");
    let o = s.sh(
        &["-n"],
        "id -u; tail -n +3 /proc/net/dev | cut -d: -f1 | tr -d ' ' | grep -vc '^lo$'; \
         cat /proc/[0-9]*/comm | grep -c '^sleep$'",
    );
    assert_eq!(lines(&o), [uid().as_str(), "1", "1"]);
    // SAFETY: our own child's pid
    unsafe { libc::kill(a.id() as i32, libc::SIGTERM) };
    wait_for(&mut a, Duration::from_secs(10));
}

#[test]
fn net_gives_an_interface_and_keeps_the_real_uid() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(
        net_works(),
        "pasta/nsenter/unshare or a default route is missing"
    );
    let s = Scratch::new("net");
    let o = s.sh(
        &["-n"],
        "id -u; cat /etc/resolv.conf; tail -n +3 /proc/net/dev | cut -d: -f1 | tr -d ' ' | grep -vc '^lo$'; \
         echo f > \"$HOME/f\" && stat -c %u \"$HOME/f\"; exit 7",
    );
    // the app's exit status comes through (bwrap keeps reporting on the
    // status pipe until it exits)
    assert_eq!(o.status.code(), Some(7), "{}", stderr(&o));
    let out: Vec<&str> = std::str::from_utf8(&o.stdout).unwrap().lines().collect();
    assert_eq!(out[0], uid(), "un-rooted after pasta's root mapping");
    assert_eq!(out[1], "nameserver 169.254.1.1");
    assert_eq!(out[2], "1", "one interface besides lo");
    assert_eq!(out[3], uid(), "files stay the user's");
    assert_eq!(fs::read_to_string(s.box_home().join("f")).unwrap(), "f\n");
}

#[test]
fn root_permission_asks_the_host_and_runs_the_command_as_root() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(have("fuse-overlayfs"), "fuse-overlayfs is not installed");
    require!(
        have("nsenter") && have("unshare"),
        "nsenter/unshare missing"
    );
    let s = Scratch::new("askroot");
    // a dialog that records the prompt and answers as told
    let dialog = s.dir.join("dialog");
    fs::write(
        &dialog,
        format!(
            "#!/bin/sh\ncat > {}; echo $(cat {})\n",
            s.path("prompt"),
            s.path("answer")
        ),
    )
    .unwrap();
    fs::set_permissions(&dialog, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(s.path("answer"), "approve").unwrap();
    let o = s
        .sandpad()
        .env("SANDPAD_ASKROOT_DIALOG", &dialog)
        .args(["-a", "root", "-b"])
        .arg(s.box_dir())
        .args([
            "sh",
            "-c",
            "id -u; sudo id -u; sudo sh -c 'echo hi > /usr/local/ok; echo $SUDO_USER'; \
             cat /usr/local/ok; pkexec --user root sh -c 'echo $$ > /dev/null && echo in'; \
             echo x | sudo cat; sudo -v && echo validated; sudo false; echo $?; \
             su -c 'id -u'; echo 'id -u; case $PWD in /|/root) echo home;; esac' | su -l root; \
             su bob -c id; echo $?",
        ])
        .output()
        .unwrap();
    assert_eq!(
        lines(&o),
        [
            uid(),
            "0".into(),
            uid_name(),
            "hi".into(),
            "in".into(),
            "x".into(),
            "validated".into(),
            "1".into(),
            "0".into(),
            "0".into(),
            "home".into(),
            "1".into()
        ]
    );
    let prompt = fs::read_to_string(s.path("prompt")).unwrap();
    assert!(prompt.contains("command: /bin/sh -l\n"), "{prompt}");
    assert!(
        prompt.contains("app: /bin/sh\n") || prompt.contains("app: /usr/bin/sh\n"),
        "{prompt}"
    );
    assert_eq!(
        fs::read_to_string(s.box_dir().join("usr/local/ok")).unwrap(),
        "hi\n"
    );
    assert_eq!(mounts_under(&s.box_dir().join(".mnt")), 0);

    fs::write(s.path("answer"), "deny").unwrap();
    let o = s
        .sandpad()
        .env("SANDPAD_ASKROOT_DIALOG", &dialog)
        .args(["-a", "root", "-b"])
        .arg(s.box_dir())
        .args(["sh", "-c", "sudo id -u; echo $?"])
        .output()
        .unwrap();
    assert_eq!(lines(&o), ["1"]);
    assert!(stderr(&o).contains("denied"), "{}", stderr(&o));
}

#[test]
fn a_failed_root_request_is_one_line_and_status_1() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(have("fuse-overlayfs"), "fuse-overlayfs is not installed");
    require!(
        have("nsenter") && have("unshare"),
        "nsenter/unshare missing"
    );
    let s = Scratch::new("askroot-fails");
    let dialog = s.dir.join("no-dialog");
    let o = s
        .sandpad()
        .env("SANDPAD_ASKROOT_DIALOG", &dialog)
        .args(["-a", "root", "-b"])
        .arg(s.box_dir())
        .args([
            "sh",
            "-c",
            "sudo id -u; echo $?; sudo; echo $?; su -x; echo $?",
        ])
        .output()
        .unwrap();
    assert_eq!(lines(&o), ["1", "1", "1"]);
    let said = stderr(&o);
    let missing = format!(
        "cannot run {}: No such file or directory (os error 2)",
        dialog.display()
    );
    let said: Vec<&str> = said.lines().collect();
    assert_eq!(
        said,
        [
            format!("sandpad: askroot: {missing}"),
            format!("sudo: {missing}"),
            "usage: sudo [options] command [args...]".into(),
            "su: unknown option -x".into(),
        ],
    );
}

/// Whether a TCP connect to the host's 127.0.0.1:`port` succeeds.
fn connects(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_secs(2),
    )
    .is_ok()
}

#[test]
fn listen_picks_the_ports_forwarded_from_the_host() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(
        net_works(),
        "pasta/nsenter/unshare or a default route is missing"
    );
    require!(have("python3"), "python3 is missing");
    let (host, inside) = (27000 + (std::process::id() % 2000) as u16, 8000);
    let serve = format!(
        "python3 -m http.server {inside} >/dev/null 2>&1 & \
         python3 -m http.server {host} >/dev/null 2>&1 & \
         sleep 3; echo ready; exec sleep 30"
    );
    // the listed port is mapped in; the other one the app binds is not
    let s = Scratch::new("listen");
    let mut a = hold(&s, &["-n", "-l", &format!("{}:{inside}", host + 1)], &serve);
    assert!(connects(host + 1), "the mapped port reaches the app");
    assert!(!connects(host), "an unlisted port is not forwarded");
    // SAFETY: our own child's pid
    unsafe { libc::kill(a.id() as i32, libc::SIGTERM) };
    wait_for(&mut a, Duration::from_secs(10));
    // none: nothing; auto, the default: whatever the app binds
    let mut a = hold(&s, &["-s", "-n", "-l", "none"], &serve);
    assert!(!connects(host));
    // SAFETY: our own child's pid
    unsafe { libc::kill(a.id() as i32, libc::SIGTERM) };
    wait_for(&mut a, Duration::from_secs(10));
    let mut a = hold(&s, &["-s", "-n"], &serve);
    assert!(connects(host), "auto forwards a bound port");
    // SAFETY: our own child's pid
    unsafe { libc::kill(a.id() as i32, libc::SIGTERM) };
    wait_for(&mut a, Duration::from_secs(10));
}

#[test]
fn net_with_root_keeps_root() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(
        net_works(),
        "pasta/nsenter/unshare or a default route is missing"
    );
    require!(have("fuse-overlayfs"), "fuse-overlayfs is not installed");
    let s = Scratch::new("net-root");
    let o = s.sh(&["-n", "--root"], "id -u; cat /etc/resolv.conf");
    assert_eq!(lines(&o), ["0", "nameserver 169.254.1.1"]);
    assert_eq!(mounts_under(&s.box_dir().join(".mnt")), 0);
}

/// How long the processes of a sandbox that failed to start may take to
/// disappear from /proc once sandpad has exited: the init is reaped by
/// whoever inherits it.
const GONE_TIMEOUT: Duration = Duration::from_secs(10);

/// The pids of processes whose command line mentions `dir`.
fn processes_mentioning(dir: &Path) -> Vec<String> {
    let dir = dir.to_str().unwrap();
    fs::read_dir("/proc")
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.bytes().all(|b| b.is_ascii_digit()))
        })
        .filter(|entry| {
            fs::read(entry.path().join("cmdline"))
                .is_ok_and(|cmdline| String::from_utf8_lossy(&cmdline).contains(dir))
        })
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn a_network_that_cannot_be_set_up_is_one_line_and_stops_the_sandbox() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("pasta-fails");
    // a pasta that refuses every sandbox, found before the real one
    let bin = s.dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let pasta = bin.join("pasta");
    fs::write(&pasta, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&pasta, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let o = s
        .sandpad()
        .env("PATH", path)
        .args(["-n", "-b"])
        .arg(s.box_dir())
        .args(["sh", "-c", "echo started"])
        .output()
        .expect("runs sandpad");
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stderr(&o),
        "sandpad: pasta failed (is the passt package installed?)\n"
    );
    assert!(o.stdout.is_empty(), "the app never started");
    let deadline = Instant::now() + GONE_TIMEOUT;
    loop {
        let left = processes_mentioning(&s.box_dir());
        if left.is_empty() {
            break;
        }
        assert!(Instant::now() < deadline, "left running: {left:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A real controlling terminal, with a host shell in its initial foreground
/// group. The shell waits after the sandbox exits so the test can check the
/// hand-back while that group still exists.
struct Pty {
    master: fs::File,
    child: Child,
    output: String,
}

impl Pty {
    fn start(s: &Scratch, opts: &[&str]) -> Self {
        Self::command(s, opts, &["sh"])
    }

    fn command(s: &Scratch, opts: &[&str], command: &[&str]) -> Self {
        let (mut master, mut slave) = (-1, -1);
        // SAFETY: valid output pointers; default terminal settings and size.
        assert_eq!(
            unsafe {
                libc::openpty(
                    &mut master,
                    &mut slave,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                )
            },
            0
        );
        // SAFETY: these freshly allocated descriptors are ours.
        let (master, slave) =
            unsafe { (fs::File::from_raw_fd(master), fs::File::from_raw_fd(slave)) };
        // openpty doesn't set CLOEXEC; only the three standard descriptors
        // should reach the host shell, and neither end should leak into other
        // commands spawned by concurrent tests.
        for fd in [master.as_raw_fd(), slave.as_raw_fd()] {
            assert_eq!(
                unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) },
                0
            );
        }
        let mut cmd = Command::new("sh");
        cmd.args([
            "-c",
            "\"$@\"; result=$?; printf '\\nPTY_RESULT=%s\\n' \"$result\"; read finish",
            "sh",
            SANDPAD,
            "-i",
            "-b",
        ])
        .arg(s.box_dir())
        .args(opts)
        .args(command)
        .env("HOME", s.home())
        .env("XDG_RUNTIME_DIR", s.dir.join("run"))
        .env("WAYLAND_DISPLAY", "wayland-0")
        .env("PS1", "PTY_PROMPT> ")
        .env_remove("LD_PRELOAD")
        .stdin(slave.try_clone().unwrap())
        .stdout(slave.try_clone().unwrap())
        .stderr(slave);
        if s.dir.join("dialog").exists() {
            cmd.env("SANDPAD_ASKROOT_DIALOG", s.dir.join("dialog"));
        }
        // SAFETY: session/terminal syscalls only, in the new host shell.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd.spawn().unwrap();
        Pty {
            master,
            child,
            output: String::new(),
        }
    }

    fn send(&mut self, input: &str) {
        self.master.write_all(input.as_bytes()).unwrap();
    }

    /// Read until `marker` shows; a wait that gives up is reported at the
    /// caller's line.
    #[track_caller]
    fn until(&mut self, marker: &str) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !self.output.contains(marker) {
            assert!(
                Instant::now() < deadline,
                "waiting for {marker:?}: {}",
                self.output
            );
            let mut poll = libc::pollfd {
                fd: self.master.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: valid descriptor and buffer, with a bounded wait.
            if unsafe { libc::poll(&mut poll, 1, 100) } > 0 {
                let mut buffer = [0u8; 4096];
                let n = unsafe {
                    libc::read(
                        self.master.as_raw_fd(),
                        buffer.as_mut_ptr().cast(),
                        buffer.len(),
                    )
                };
                assert!(
                    n > 0,
                    "PTY closed while waiting for {marker:?}: {}",
                    self.output
                );
                self.output
                    .push_str(&String::from_utf8_lossy(&buffer[..n as usize]));
            }
        }
    }

    fn finish(mut self, status: i32) {
        self.until(&format!("PTY_RESULT={status}\r\n"));
        assert!(
            !self.output.contains("Cannot set tty process group"),
            "{}",
            self.output
        );
        assert!(!self.output.contains("can't access tty"), "{}", self.output);
        // The master can query the foreground group without belonging to the
        // slave's session; querying the slave from this test would be ENOTTY.
        assert_eq!(
            unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) },
            self.child.id() as i32,
            "terminal not returned to the host shell: {}",
            self.output
        );
        self.send("finish\n");
        assert!(wait_for(&mut self.child, Duration::from_secs(5)).success());
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        if self.child.try_wait().unwrap().is_none() {
            // Stop the foreground job too if an assertion failed mid-session.
            let group = unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) };
            if group > 0 && group != unsafe { libc::getpgrp() } {
                unsafe { libc::kill(-group, libc::SIGKILL) };
            }
            if let Err(e) = self.child.kill().and_then(|()| self.child.wait()) {
                eprintln!("the terminal's child is left running: {e}");
            }
        }
    }
}

#[test]
fn interactive_shell_preserves_status_and_returns_the_terminal() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("tty");
    let mut pty = Pty::start(&s, &[]);
    pty.until("PTY_PROMPT> ");
    // Interrupt a foreground external command, then keep using the shell.
    pty.send("sh -c 'echo SLEEP_READY; exec sleep 30'\n");
    pty.until("SLEEP_READY\r\n");
    pty.output.clear();
    pty.send("\u{3}");
    pty.until("PTY_PROMPT> ");
    pty.send("printf 'INTERRUPTED=%s\\n' \"$?\"\n");
    pty.until("INTERRUPTED=130\r\n");
    pty.send("exit 5\n");
    pty.finish(5);
}

#[test]
fn interactive_shell_killed_by_a_signal_returns_the_terminal() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("tty-signal");
    let mut pty = Pty::start(&s, &[]);
    pty.until("PTY_PROMPT> ");
    pty.send("kill -KILL $$\n");
    pty.finish(137);
}

#[test]
fn interactive_join_preserves_status_and_returns_the_terminal() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    let s = Scratch::new("tty-join");
    let mut running = hold(&s, &[], "echo ready; exec sleep 30");
    let mut pty = Pty::start(&s, &[]);
    pty.until("PTY_PROMPT> ");
    // A file in the existing sandbox's /tmp proves this shell joined it.
    pty.send("echo joined > /tmp/tty-joined; exit 5\n");
    pty.finish(5);
    assert_eq!(lines(&s.sh(&[], "cat /tmp/tty-joined")), ["joined"]);
    assert!(running.try_wait().unwrap().is_none());
    running.kill().unwrap();
    running.wait().unwrap();
}

#[test]
fn interactive_root_shell_returns_to_the_requesting_shell() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(have("fuse-overlayfs"), "fuse-overlayfs missing");
    require!(
        have("nsenter") && have("unshare"),
        "namespace tools missing"
    );
    let s = Scratch::new("tty-root");
    fs::write(
        s.dir.join("dialog"),
        "#!/bin/sh\ncat >/dev/null; echo approve\n",
    )
    .unwrap();
    fs::set_permissions(s.dir.join("dialog"), fs::Permissions::from_mode(0o755)).unwrap();
    let mut pty = Pty::start(&s, &["-a", "root"]);
    pty.until("PTY_PROMPT> ");
    // Both nested shells read the PTY and must hand it back to the shim,
    // which exits and lets the requesting shell resume its own job control.
    for command in ["sudo sh", "sudo -s", "su root", "sudo su", "sudo su -"] {
        let original = unsafe { libc::tcgetpgrp(pty.master.as_raw_fd()) };
        pty.output.clear();
        pty.send(&format!("{command}\n"));
        // sudo filters PS1, so use a marker printed by the root shell instead
        // of relying on its prompt. It cannot run until the handoff finishes.
        pty.send("printf 'ROOT_READY=%s\\n' \"$(id -u)\"\n");
        pty.until("ROOT_READY=0\r\n");
        pty.output.clear();
        pty.send("exit 7\n");
        pty.until("PTY_PROMPT> ");
        assert_eq!(unsafe { libc::tcgetpgrp(pty.master.as_raw_fd()) }, original);
        pty.send("printf 'ROOT_STATUS=%s\\n' \"$?\"\n");
        pty.until("ROOT_STATUS=7\r\n");
        assert!(
            !pty.output.contains("Cannot set tty process group"),
            "{}",
            pty.output
        );
    }
    pty.send("exit 5\n");
    pty.finish(5);
}

#[test]
fn sudo_login_starts_an_interactive_root_shell() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(have("fuse-overlayfs"), "fuse-overlayfs missing");
    require!(
        have("nsenter") && have("unshare"),
        "namespace tools missing"
    );
    let s = Scratch::new("sudo-login");
    fs::write(
        s.dir.join("dialog"),
        "#!/bin/sh\ncat >\"$0.prompt\"; echo approve\n",
    )
    .unwrap();
    fs::set_permissions(s.dir.join("dialog"), fs::Permissions::from_mode(0o755)).unwrap();
    // Root's shell and home must come from the box, not the caller's SHELL or
    // HOME. A custom profile also verifies login startup without relying on
    // the host's shell configuration.
    // /root isn't a persistent system directory; bind a fixture home for the
    // login shell, with the profile in a custom passwd home path.
    let root_home = s.dir.join("root-home");
    fs::create_dir_all(&root_home).unwrap();
    fs::write(root_home.join(".profile"), "echo LOGIN_READY\n").unwrap();
    let setup = s.sh(
        &["--root"],
        &format!(
            "sed -i 's|^root:[^:]*:0:0:[^:]*:[^:]*:.*|root:x:0:0:root:{}:/bin/sh|' /etc/passwd",
            root_home.display()
        ),
    );
    assert!(setup.status.success(), "{}", stderr(&setup));
    let home = root_home.to_str().unwrap();
    let mut pty = Pty::command(&s, &["-a", "root", "-w", home], &["sudo", "-i"]);
    pty.until("LOGIN_READY\r\n");
    pty.send("printf 'ROOT_UID=%s\\nROOT_HOME=%s\\nROOT_SHELL=%s\\nROOT_CWD=%s\\n' \"$(id -u)\" \"$HOME\" \"$SHELL\" \"$PWD\"\n");
    pty.until("ROOT_UID=0\r\n");
    pty.until(&format!("ROOT_HOME={home}\r\n"));
    pty.until("ROOT_SHELL=/bin/sh\r\n");
    pty.until(&format!("ROOT_CWD={home}\r\n"));
    pty.send("exit 5\n");
    pty.finish(5);
    let prompt = fs::read_to_string(s.dir.join("dialog.prompt")).unwrap();
    assert!(prompt.contains("command: /bin/sh -l\n"), "{prompt}");
    assert!(prompt.contains(&format!("cwd: {home}\n")), "{prompt}");
    // Supplying a command must execute it in the login shell rather than
    // opening an interactive shell or dropping arguments containing spaces.
    let output = s
        .sandpad()
        .env("SANDPAD_ASKROOT_DIALOG", s.dir.join("dialog"))
        .args(["-a", "root", "-b"])
        .arg(s.box_dir())
        .args([
            "-w", home, "sudo", "--login", "printf", "%s\\n", "a b", "x'y", "",
        ])
        .output()
        .unwrap();
    assert_eq!(lines(&output), ["LOGIN_READY", "a b", "x'y", ""]);
}

#[test]
fn interactive_network_shell_preserves_status() {
    require!(bwrap_works(), "bwrap can't create a sandbox here");
    require!(net_works(), "network prerequisites missing");
    let s = Scratch::new("tty-net");
    let mut pty = Pty::start(&s, &["-n"]);
    pty.until("PTY_PROMPT> ");
    pty.send("exit 5\n");
    pty.finish(5);
}

#[test]
fn fixed_machine_id_survives_separate_profile_launches() {
    require!(bwrap_works(), "bubblewrap unavailable");
    let s = Scratch::new("machine-id-fixed");
    let id = "0123456789abcdef0123456789abcdef";
    let saved = save_profile(
        &s,
        &[
            "--save-profile",
            "work",
            "-s",
            "--machine-id",
            &id.to_uppercase(),
        ],
        "yes\n",
    );
    assert!(saved.status.success(), "{}", stderr(&saved));
    let script = "test ! -w /etc/machine-id && test ! -w /var/lib/dbus/machine-id && \
                  cat /etc/machine-id /var/lib/dbus/machine-id";
    for opts in [vec!["-p", "work"], vec!["-p", "work", "--tz", "UTC"]] {
        let out = s.sh(&opts, script);
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(out.stdout, format!("{id}\n{id}\n").as_bytes());
    }
    let other = "fedcba9876543210fedcba9876543210";
    assert_eq!(
        lines(&s.sh(&["-p", "work", "--machine-id", other], script)),
        [other, other]
    );
    assert!(!s.box_dir().join("etc").exists());
    assert!(!s.box_dir().join("var").exists());
    let conflict = s.sh(&["-p", "work", "-r", "/etc"], "echo started");
    assert!(!conflict.status.success() && conflict.stdout.is_empty());
    assert!(stderr(&conflict).contains("--machine-id"));
    let plain = s.sh(&[], "cat /etc/machine-id");
    assert!(plain.status.success());
    assert!(plain.stdout == fs::read("/etc/machine-id").unwrap());
}

#[test]
fn random_machine_id_is_shared_only_within_the_sandbox() {
    require!(bwrap_works(), "bubblewrap unavailable");
    let s = Scratch::new("machine-id-join");
    let opts = ["-Z", "-z", "identity", "--machine-id", "random"];
    let mut owner = hold(
        &s,
        &opts,
        "cat /etc/machine-id > /tmp/owner-id && echo ready && exec sleep 30",
    );
    let joined = s.sh(
        &opts,
        "cat /tmp/owner-id /etc/machine-id /var/lib/dbus/machine-id",
    );
    let mismatch = s.sh(&["-Z", "-z", "identity"], "echo started");
    let separate = s.sh(&["-s", "--machine-id=random"], "cat /etc/machine-id");
    assert_eq!(unsafe { libc::kill(owner.id() as i32, libc::SIGTERM) }, 0);
    wait_for(&mut owner, GONE_TIMEOUT);
    let ids = lines(&joined);
    assert_eq!(ids.len(), 3);
    assert!(ids.iter().all(|id| id == &ids[0]));
    assert_eq!(ids[0].len(), 32);
    assert!(u128::from_str_radix(&ids[0], 16).unwrap() > 0);
    assert_ne!(ids[0], lines(&separate)[0]);
    assert!(!mismatch.status.success() && mismatch.stdout.is_empty());
    assert!(stderr(&mismatch).contains("--machine-id"));
}

#[test]
fn machine_id_preserves_layer_files_and_checks_dbus_links() {
    require!(
        bwrap_works() && have("fuse-overlayfs"),
        "layers unavailable"
    );
    let s = Scratch::new("machine-id-layer");
    let id = "0123456789abcdef0123456789abcdef";
    let system = s.box_dir().join("etc/machine-id");
    let dbus = s.box_dir().join("var/lib/dbus/machine-id");
    for path in [&system, &dbus] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "original\n").unwrap();
    }
    let read = "cat /etc/machine-id /var/lib/dbus/machine-id";
    let root = s.sh(&["--root", "--machine-id", id], read);
    assert_eq!(lines(&root), [id, id]);
    assert_eq!(fs::read_to_string(&system).unwrap(), "original\n");
    assert_eq!(fs::read_to_string(&dbus).unwrap(), "original\n");
    fs::remove_file(&dbus).unwrap();
    std::os::unix::fs::symlink("/etc/machine-id", &dbus).unwrap();
    let opts = ["--machine-id", id, "--tz", "UTC"];
    assert_eq!(lines(&s.sh(&opts, read)), [id, id]);
    fs::remove_file(&dbus).unwrap();
    std::os::unix::fs::symlink("/etc/hostname", &dbus).unwrap();
    let conflict = s.sh(&opts, "echo started");
    assert!(!conflict.status.success() && conflict.stdout.is_empty());
    assert!(stderr(&conflict).contains("--machine-id"));
    assert_eq!(mounts_under(&s.box_dir().join(".mnt")), 0);
}

#[test]
fn timezone_rejects_non_zones_before_start() {
    let s = Scratch::new("tz-invalid");
    for zone in [
        "Europe/Invalid",
        "../zoneinfo/UTC",
        "/etc/localtime",
        "zone.tab",
        "+03:00",
        "UTC0",
    ] {
        let o = s.sh(&["--tz", zone], "echo started");
        assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
        assert!(stderr(&o).contains(zone));
        assert!(o.stdout.is_empty());
    }
}

#[test]
fn timezone_is_private_and_part_of_join_identity() {
    require!(bwrap_works(), "bubblewrap unavailable");
    require!(Path::new("/usr/share/zoneinfo/UTC").exists(), "no UTC");
    let s = Scratch::new("tz-join");
    let script = "echo \"$TZ\"; cat /etc/timezone; readlink /etc/localtime";
    let view = ["UTC", "UTC", "/usr/share/zoneinfo/UTC"];
    let mut owner = hold(
        &s,
        &["--tz", "UTC", "-z", "tz"],
        "touch /tmp/marker; echo ready; exec sleep 30",
    );
    let same = s.sh(
        &["--timezone", "UTC", "-z", "tz"],
        &format!("test -e /tmp/marker || exit 1; {script}"),
    );
    let other = s.sh(&["--tz", "Etc/UTC", "-z", "tz"], "echo started");
    assert_eq!(unsafe { libc::kill(owner.id() as i32, libc::SIGTERM) }, 0);
    wait_for(&mut owner, GONE_TIMEOUT);
    assert_eq!(lines(&same), view);
    assert_eq!(other.status.code(), Some(1));
    assert!(stderr(&other).contains("Etc/UTC"));
    assert!(other.stdout.is_empty());
    let plain = s.sh(&["--tz", "UTC"], script);
    assert_eq!(lines(&plain), view);
    assert!(!s.box_dir().join("etc/timezone").exists());
}

#[test]
fn timezone_keeps_layer_writes_private_to_the_box() {
    require!(
        bwrap_works() && have("fuse-overlayfs"),
        "layers unavailable"
    );
    let s = Scratch::new("tz-layer");
    let output = s.sh(
        &["--root", "--tz", "UTC"],
        "echo saved >/etc/sandpad-zone-test && readlink /etc/localtime && cat /etc/timezone",
    );
    assert_eq!(lines(&output), ["/usr/share/zoneinfo/UTC", "UTC"]);
    assert_eq!(
        fs::read_to_string(s.box_dir().join("etc/sandpad-zone-test")).unwrap(),
        "saved\n"
    );
    assert!(!s.box_dir().join("etc/timezone").exists());
    assert_eq!(mounts_under(&s.box_dir().join(".mnt")), 0);
    let link = s.box_dir().join("etc/localtime");
    std::os::unix::fs::symlink("/usr/share/zoneinfo/Etc/UTC", &link).unwrap();
    let conflict = s.sh(&["--root", "--tz", "UTC"], "echo started");
    assert!(!conflict.status.success());
    assert!(conflict.stdout.is_empty());
    assert!(stderr(&conflict).contains("masks the requested time zone"));
    assert_eq!(
        fs::read_link(link).unwrap(),
        Path::new("/usr/share/zoneinfo/Etc/UTC")
    );
    assert_eq!(mounts_under(&s.box_dir().join(".mnt")), 0);
}

/// Use the host's default link and, when available, a second IPv4 subnet.
/// No packets are sent. The kernel reports the route it would take.
#[test]
fn pinned_dns_and_routes() {
    require!(
        bwrap_works() && net_works() && have("ip"),
        "network prerequisites missing"
    );
    let routes = lines(
        &Command::new("ip")
            .args(["-4", "route", "show", "default"])
            .output()
            .unwrap(),
    );
    let Some(primary) = routes
        .iter()
        .find_map(|line| line.split_once(" dev ")?.1.split_whitespace().next())
    else {
        eprintln!("skipped: no IPv4 default");
        return;
    };
    let s = Scratch::new("pinned-dns");
    for (tool, script) in [
        ("resolvectl", "echo \"Link 1 ($2): $RESOLVED\""),
        ("nmcli", "echo \"$NM\""),
    ] {
        let path = s.dir.join(tool);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:{}", s.dir.display(), std::env::var("PATH").unwrap());
    let mut args = vec![
        format!("-n={primary}"),
        "-l".into(),
        "none".into(),
        "--ip-route".into(),
        "192.0.2.1".into(),
        "--no-map-gw".into(),
    ];
    let check = |args: &[String], server: &str| {
        for (policy, resolved, nm, enabled) in [
            ("inherit", server, "192.0.2.12", true),
            ("inherit", "", server, true),
            (server, "192.0.2.12", "", true),
            ("inherit", "", "", false),
            ("none", server, server, false),
        ] {
            let o = s.sandpad().env("PATH", &path).env("RESOLVED", resolved).env("NM", nm)
                .arg("-b").arg(s.box_dir()).args(args).args(["--dns", policy, "sh", "-c",
                    &format!("ip -4 route show default; ip -4 route get {server} | head -1; cat /etc/resolv.conf")])
                .output().unwrap();
            let out = lines(&o);
            assert!(
                out[0].starts_with(&format!("default via 192.0.2.1 dev {primary}")),
                "{out:?}"
            );
            assert!(out[0].contains("onlink"), "{out:?}");
            if enabled {
                assert!(out[1].contains(&format!("dev {primary} ")), "{out:?}");
                assert_eq!(out[2..], [format!("nameserver {server}")]);
            } else {
                assert_eq!(out.len(), 2, "{out:?}");
            }
            assert_eq!(
                stderr(&o).contains(&format!("no DNS server is known for {primary}")),
                !enabled && policy == "inherit",
                "{}",
                stderr(&o)
            );
        }
    };
    check(&args, "198.51.100.53");
    let links = lines(
        &Command::new("ip")
            .args(["-4", "-o", "address", "show", "scope", "global"])
            .output()
            .unwrap(),
    );
    for line in links {
        let mut fields = line.split_whitespace();
        let name = fields.nth(1).unwrap().split('@').next().unwrap();
        let (address, prefix) = fields.nth(1).unwrap().split_once('/').unwrap();
        if name != primary && prefix.parse::<u8>().unwrap() <= 24 {
            args.push(format!("-n={name}"));
            let (subnet, host) = address.rsplit_once('.').unwrap();
            check(
                &args,
                &format!("{subnet}.{}", if host == "53" { 54 } else { 53 }),
            );
            break;
        }
    }
}

fn default_interface() -> String {
    fs::read_to_string("/proc/net/route")
        .unwrap()
        .lines()
        .find(|line| line.split_whitespace().nth(1) == Some("00000000"))
        .expect("net_works checked the default route")
        .split_whitespace()
        .next()
        .unwrap()
        .to_owned()
}

#[test]
fn a_named_sandbox_checks_routes_dns_and_gateway_mapping() {
    require!(
        bwrap_works() && net_works() && have("ip"),
        "network prerequisites missing"
    );
    let s = Scratch::new("join-network");
    let link = format!("-n={}", default_interface());
    let base = [
        "-z",
        "routes",
        &link,
        "-l",
        "none",
        "--ip-route",
        "192.0.2.1",
    ];
    let mut owner = hold(&s, &base, "touch /tmp/marker; echo ready; exec sleep 30");
    let mut inherit = base.to_vec();
    inherit.extend(["--dns", "inherit"]);
    let joined = s.sh(&inherit, "test -e /tmp/marker && echo joined");
    let mut changed = base;
    changed[6] = "192.0.2.2";
    let route = s.sh(&changed, "echo started");
    let mut disabled = base.to_vec();
    disabled.extend(["--dns", "none"]);
    let dns = s.sh(&disabled, "echo started");
    let mut unmapped = base.to_vec();
    unmapped.push("--no-map-gw");
    let mapping = s.sh(&unmapped, "echo started");
    assert_eq!(unsafe { libc::kill(owner.id() as i32, libc::SIGTERM) }, 0);
    wait_for(&mut owner, GONE_TIMEOUT);
    assert_eq!(lines(&joined), ["joined"]);
    for (run, difference) in [
        (route, "--ip-route 192.0.2.2"),
        (dns, "--dns none"),
        (mapping, "--no-map-gw"),
    ] {
        assert_eq!(run.status.code(), Some(1), "{}", stderr(&run));
        assert!(run.stdout.is_empty());
        assert!(stderr(&run).contains(difference), "{}", stderr(&run));
    }
}

#[test]
fn failed_route_keeps_the_app_blocked() {
    require!(
        bwrap_works() && net_works(),
        "network prerequisites missing"
    );
    let s = Scratch::new("route-fails");
    let iface = default_interface();
    let ip = s.dir.join("ip");
    fs::write(&ip, "#!/bin/sh\necho 'test route failure' >&2\nexit 1\n").unwrap();
    fs::set_permissions(&ip, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", s.dir.display(), std::env::var("PATH").unwrap());
    let o = s
        .sandpad()
        .env("PATH", path)
        .arg("-b")
        .arg(s.box_dir())
        .args([
            &format!("-n={iface}"),
            "-l",
            "none",
            "--ip-route",
            "192.0.2.1",
            "--dns",
            "none",
            "sh",
            "-c",
            "echo started",
        ])
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(o.stdout.is_empty());
    assert!(stderr(&o).contains("test route failure"), "{}", stderr(&o));
}

#[test]
fn dns_overrides_a_layered_resolver_for_one_run() {
    require!(
        bwrap_works() && net_works() && have("fuse-overlayfs"),
        "network or layers unavailable"
    );
    let s = Scratch::new("dns-layer");
    let resolver = s.box_dir().join("etc/resolv.conf");
    fs::create_dir_all(resolver.parent().unwrap()).unwrap();
    fs::write(&resolver, "nameserver 192.0.2.2\n").unwrap();
    let o = s.sh(
        &["-n", "-l", "none", "--dns", "none"],
        "cat /etc/resolv.conf",
    );
    assert!(lines(&o).is_empty());
    assert_eq!(
        fs::read_to_string(resolver).unwrap(),
        "nameserver 192.0.2.2\n"
    );
}

fn save_profile(s: &Scratch, args: &[&str], reply: &str) -> Output {
    let mut child = s
        .sandpad()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(reply.as_bytes())
        .unwrap();
    wait_for(&mut child, GONE_TIMEOUT);
    child.wait_with_output().unwrap()
}

#[test]
fn app_id_is_checked_after_profile_overrides() {
    let s = Scratch::new("desktop-profile");
    let file = s.home().join("sandpad/profile.toml");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "[work]\napp-id = 'bad/id'\n").unwrap();
    let bad = s.sh(&["-p", "work"], "exit 0");
    assert_eq!(bad.status.code(), Some(2));
    assert!(stderr(&bad).contains("--app-id"));
    assert!(!s.box_dir().exists());
    let entry = "file:///My%20Apps/org.mozilla.firefox.runet.desktop";
    let saved = save_profile(
        &s,
        &["--app-id", entry, "-p", "work", "--save-profile", "copy"],
        "yes\n",
    );
    assert!(saved.status.success(), "{}", stderr(&saved));
    assert!(fs::read_to_string(file)
        .unwrap()
        .contains(&format!("app-id = \"{entry}\"")));
}

#[test]
fn handwritten_profile_and_preview_use_named_fields() {
    let s = Scratch::new("named-settings");
    let file = s.home().join("sandpad/profile.toml");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let input = r#"[vpnina101]
network = "vpnina101"
ip-route = "10.9.0.1"
dns = "1.1.1.1"
allow = ["camera", "usb"]
"#;
    fs::write(&file, format!("# local profile\n{input}")).unwrap();
    let args = ["-p", "vpnina101", "--save-profile", "copy", "--dns", "none"];
    let copied = save_profile(&s, &args, "yes\n");
    assert!(copied.status.success(), "{}", stderr(&copied));
    let expected = input
        .replace("[vpnina101]", "[copy]")
        .replace("1.1.1.1", "none");
    assert!(stderr(&copied).contains(&expected));
    let output = fs::read_to_string(file).unwrap();
    assert_eq!(output, format!("# local profile\n{input}\n{expected}"));
}

#[test]
fn profiles_need_confirmation_and_preserve_unrelated_settings() {
    let s = Scratch::new("profile-save");
    let file = s.home().join("sandpad/profile.toml");
    let args = [
        "--save-profile",
        "test.vpn",
        "-a=usb,camera",
        "-b",
        "a box",
        "-n=tun0",
        "--dns",
        "1.1.1.1",
        "app",
        "private-argument",
    ];
    for reply in ["", "no\n", "\n", "perhaps\n"] {
        let o = save_profile(&s, &args, reply);
        assert!(!o.status.success());
        assert!(stderr(&o).contains("Warning: this will create profile 'test.vpn'"));
        assert!(!file.exists());
    }
    let o = save_profile(&s, &args, "yes\n");
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(!stderr(&o).contains("private-argument"));
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o077, 0);
    let initial = fs::read_to_string(&file).unwrap();
    assert!(initial.contains(r#"allow = ["camera", "usb"]"#));
    assert!(initial.contains(r#"["test.vpn"]"#));
    assert!(initial.contains("a box"));
    assert!(!initial.contains("private-argument"));
    assert!(!s.home().join("sandpad/a box").exists());

    let variant = [
        "--dns",
        "none",
        "-a=root",
        "--profile",
        "test.vpn",
        "--save-profile",
        "other",
    ];
    let copied = save_profile(&s, &variant, "Y\n");
    assert!(copied.status.success(), "{}", stderr(&copied));
    let before = fs::read_to_string(&file).unwrap();
    let doc = before.parse::<toml_edit::DocumentMut>().unwrap();
    let saved = &doc["other"];
    assert_eq!(saved["box"].as_str(), Some("a box"));
    assert_eq!(saved["network"].as_str(), Some("tun0"));
    assert_eq!(saved["dns"].as_str(), Some("none"));
    assert_eq!(saved["allow"][0].as_str(), Some("root"));
    assert_eq!(saved["allow"].as_array().unwrap().len(), 1);
    assert_eq!(doc["test.vpn"]["dns"].as_str(), Some("1.1.1.1"));
    let declined = save_profile(&s, &args, "n\n");
    assert!(stderr(&declined).contains("replace profile 'test.vpn'"));
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    let replaced = save_profile(&s, &["--save-profile", "test.vpn", "-a=usb"], "y\n");
    assert!(replaced.status.success(), "{}", stderr(&replaced));
    let text = fs::read_to_string(file).unwrap();
    assert!(text.contains(r#"allow = ["usb"]"#));
    assert!(!text.contains("camera"));
    assert!(text.contains(r#"allow = ["root"]"#));
}

#[test]
fn profiles_reject_actions_bad_data_and_missing_names() {
    let s = Scratch::new("profile-errors");
    let dir = s.home().join("sandpad");
    let file = dir.join("profile.toml");
    let missing = s.sh(&["-p", "root"], "echo started");
    assert_eq!(missing.status.code(), Some(1));
    assert!(stderr(&missing).contains("profile 'root' not found"));
    fs::create_dir_all(&dir).unwrap();
    for entry in [
        "reset-system = true",
        r#"profile = "bad""#,
        r#"save-profile = "bad""#,
        r#"command = "sh""#,
        "bogus = true",
        r#"allow = "unknown""#,
        r#"allow = ["camera", "unknown"]"#,
        r#"allow = ["camera", false]"#,
        r#"allow = ["usb,root"]"#,
        r#"network = ["eth0"]"#,
        r#"env = ["A=x"]"#,
        r#"env = { A = 42 }"#,
        r#"env = { "A=B" = "value" }"#,
        r#"env = { "BAD KEY" = "value" }"#,
        r#"machine-id = "00000000000000000000000000000000""#,
        "machine-id = 42",
        r#"network = """#,
        r#"ipv6 = "true""#,
        "network = false\nnetwork-2 = \"eth0\"",
        "dns = 42",
        "dns = [",
    ] {
        let content = format!("[bad]\n{entry}\n");
        fs::write(&file, &content).unwrap();
        let o = s.sh(&["--profile=bad"], "echo started");
        assert!(!o.status.success(), "{entry}");
        assert!(o.stdout.is_empty());
        assert_eq!(fs::read_to_string(&file).unwrap(), content);
    }
    let bad = save_profile(&s, &["--save-profile", "bad"], "yes\n");
    assert!(!bad.status.success());
    assert_eq!(fs::read_to_string(&file).unwrap(), "[bad]\ndns = [\n");
    let reset = s
        .sandpad()
        .args(["--reset-system", "--save-profile", "bad"])
        .output()
        .unwrap();
    assert_eq!(reset.status.code(), Some(2));
}

#[test]
fn command_environment_stays_with_each_run() {
    require!(bwrap_works(), "bubblewrap unavailable");
    let s = Scratch::new("command-env");
    let saved = save_profile(
        &s,
        &[
            "--save-profile",
            "work",
            "-e",
            "A=original",
            "--env",
            "B=x=y, $HOME",
        ],
        "yes\n",
    );
    assert!(saved.status.success(), "{}", stderr(&saved));
    let mut owner = hold(
        &s,
        &["-p", "work", "-z", "env", "-e", "PATH=/empty"],
        r#"echo "$A $B $PATH" > /tmp/owner; echo ready; exec /bin/sleep 30"#,
    );
    let joined = s.sh(
        &["-e", "A=joined", "-p", "work", "-z", "env", "--env=B="],
        r#"cat /tmp/owner; echo "$A [${B-unset}]""#,
    );
    assert_eq!(unsafe { libc::kill(owner.id() as i32, libc::SIGTERM) }, 0);
    wait_for(&mut owner, GONE_TIMEOUT);
    assert_eq!(lines(&joined), ["original x=y, $HOME /empty", "joined []"]);
}

#[test]
fn profile_settings_and_direct_options_share_a_sandbox() {
    require!(bwrap_works(), "bubblewrap unavailable");
    require!(Path::new("/usr/share/zoneinfo/UTC").exists(), "no UTC");
    let s = Scratch::new("profile-join");
    let saved = save_profile(
        &s,
        &["--save-profile", "work", "-b", "work", "--tz", "UTC"],
        "y\n",
    );
    assert!(saved.status.success(), "{}", stderr(&saved));
    let mut owner = hold(
        &s,
        &["--tz", "UTC"],
        "touch /tmp/from-owner; echo ready; exec sleep 30",
    );
    let run = s.sh(&["-p", "work"], r#"test -f /tmp/from-owner && echo "$TZ""#);
    assert_eq!(unsafe { libc::kill(owner.id() as i32, libc::SIGTERM) }, 0);
    wait_for(&mut owner, GONE_TIMEOUT);
    assert_eq!(lines(&run), ["UTC"]);
    let own = s
        .sandpad()
        .args([
            "-p",
            "work",
            "sh",
            "-c",
            r#"echo "$TZ"; touch "$HOME/from-profile"; echo "$1""#,
            "sh",
            "-a=usb",
        ])
        .output()
        .unwrap();
    assert_eq!(lines(&own), ["UTC", "-a=usb"]);
    assert!(s
        .home()
        .join("sandpad/work")
        .join(s.home().strip_prefix("/").unwrap())
        .join("from-profile")
        .exists());
}

/// Bound waits for each HTTP exchange with the stand-in Docker daemon.
const DOCKER_TIMEOUT: Duration = Duration::from_secs(10);

fn docker_request(
    listener: &std::os::unix::net::UnixListener,
) -> BufReader<std::os::unix::net::UnixStream> {
    let mut poll = libc::pollfd {
        fd: listener.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    assert_eq!(
        unsafe { libc::poll(&mut poll, 1, DOCKER_TIMEOUT.as_millis() as i32) },
        1,
        "waiting for the Docker proxy"
    );
    let (stream, _) = listener.accept().unwrap();
    stream.set_read_timeout(Some(DOCKER_TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(DOCKER_TIMEOUT)).unwrap();
    BufReader::new(stream)
}

#[test]
fn docker_maps_raw_api_requests_and_relays_upgrades() {
    use std::io::Read;
    use std::os::unix::net::UnixListener;

    require!(bwrap_works(), "bubblewrap unavailable");
    require!(have("python3"), "python3 is missing");
    let s = Scratch::new("docker");
    let socket = s.path("daemon.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let share = s.path("home/share");
    fs::create_dir(&share).unwrap();
    let client = r#"
import http.client, json, os, socket
assert os.environ["DOCKER_HOST"] == "unix:///run/docker.sock"
assert "DOCKER_CONTEXT" not in os.environ
assert os.path.samefile("/run/docker.sock", "/var/run/docker.sock")
c = http.client.HTTPConnection("localhost")
c.sock = socket.socket(socket.AF_UNIX)
c.sock.settimeout(8)
c.sock.connect("/var/run/docker.sock")
home = os.environ["HOME"]
os.mkdir(home + "/project")
with open(home + "/project/proof", "w") as f:
    f.write("private")
def create(path, body, chunked=False):
    data = json.dumps({"HostConfig":body}).encode()
    c.request("POST", path, [data] if chunked else data, {"Content-Type":"application/json"}, encode_chunked=chunked)
    r = c.getresponse()
    message = r.read()
    return r.status, message
status, message = create("/containers/create", {"Binds":["/etc:/test"]})
assert status == 400 and b"sandpad" in message, (status, message)
for chunked in (False, True):
    status, message = create("/v1.51/containers/create?name=example", {
        "Binds":[home + "/project:/data:rw", "cache:/cache"],
        "Mounts":[{"Type":"bind","Source":home + "/share","Target":"/share"}]
    }, chunked)
    assert status == 201, (status, message)
c.request("POST", "/v1.51/containers/example/attach", b"", {"Connection":"Upgrade","Upgrade":"tcp"})
assert c.getresponse().status == 101
c.sock.sendall(b"stdin")
assert c.sock.recv(6, socket.MSG_WAITALL) == b"stdout"
"#;
    let mut child = s
        .sandpad()
        .env("DOCKER_HOST", format!("unix://{socket}"))
        .env("DOCKER_CONTEXT", "other")
        .arg("-b")
        .arg(s.box_dir())
        .args(["-a", "docker", "-r", &share, "python3", "-c", client])
        .spawn()
        .unwrap();
    for _ in 0..2 {
        let mut reader = docker_request(&listener);
        let mut headers = reader
            .by_ref()
            .lines()
            .map(Result::unwrap)
            .take_while(|line| !line.is_empty());
        assert_eq!(
            headers.next().unwrap(),
            "POST /v1.51/containers/create?name=example HTTP/1.1"
        );
        let length = headers
            .find_map(|line| {
                line.to_ascii_lowercase()
                    .strip_prefix("content-length: ")
                    .map(str::to_string)
            })
            .unwrap();
        headers.for_each(drop);
        let mut bytes = vec![0; length.parse().unwrap()];
        reader.read_exact(&mut bytes).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let project = s.box_home().join("project");
        assert_eq!(
            fs::read_to_string(project.join("proof")).unwrap(),
            "private"
        );
        assert_eq!(
            body["HostConfig"]["Binds"],
            serde_json::json!([format!("{}:/data:rw", project.display()), "cache:/cache"])
        );
        assert_eq!(
            body["HostConfig"]["Mounts"][0],
            serde_json::json!({"Type":"bind","Source":share,"Target":"/share","ReadOnly":true})
        );
        reader
            .get_mut()
            .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 2\r\n\r\n{}")
            .unwrap();
    }
    let mut reader = docker_request(&listener);
    let mut headers = reader
        .by_ref()
        .lines()
        .map(Result::unwrap)
        .take_while(|line| !line.is_empty());
    assert_eq!(
        headers.next().unwrap(),
        "POST /v1.51/containers/example/attach HTTP/1.1"
    );
    headers.for_each(drop);
    reader
        .get_mut()
        .write_all(
            b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: tcp\r\n\r\n",
        )
        .unwrap();
    let mut input = [0; 5];
    reader.read_exact(&mut input).unwrap();
    assert_eq!(&input, b"stdin");
    reader.get_mut().write_all(b"stdout").unwrap();
    assert!(wait_for(&mut child, DOCKER_TIMEOUT).success());
    assert!(!fs::read_dir(s.dir.join("run")).unwrap().any(|entry| entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with("sandpad-docker-")));
    assert!(lines(&s.sh(
        &[],
        "test ! -S /run/docker.sock && test ! -S /var/run/docker.sock"
    ))
    .is_empty());
}

#[test]
fn docker_rejects_remote_endpoints_and_direct_daemon_binds() {
    let s = Scratch::new("docker-endpoints");
    let socket = s.path("daemon.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let run = |host: &str, extra: &[&str]| {
        s.sandpad()
            .env("DOCKER_HOST", host)
            .args(["-a", "docker"])
            .args(extra)
            .arg("true")
            .output()
            .unwrap()
    };
    let remote = run("tcp://localhost:2375", &[]);
    assert!(!remote.status.success());
    assert!(
        stderr(&remote).contains("local unix"),
        "{}",
        stderr(&remote)
    );
    let direct = run(&format!("unix://{socket}"), &["-r", &socket]);
    assert!(!direct.status.success());
    assert!(stderr(&direct).contains("directly"), "{}", stderr(&direct));
}

#[test]
fn docker_permission_and_daemon_are_part_of_the_sandbox_identity() {
    require!(bwrap_works(), "bubblewrap unavailable");
    let s = Scratch::new("docker-join");
    let socket = s.path("one");
    let other = s.path("two");
    let _first = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let _second = std::os::unix::net::UnixListener::bind(&other).unwrap();
    let command = |path: &str| {
        let mut command = s.sandpad();
        command
            .env("DOCKER_HOST", format!("unix://{path}"))
            .arg("-b")
            .arg(s.box_dir())
            .args(["-z", "studio", "-a", "docker"]);
        command
    };
    let mut owner = command(&socket)
        .args([
            "sh",
            "-c",
            "touch /tmp/from-owner; echo ready; exec sleep 30",
        ])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut ready = String::new();
    BufReader::new(owner.stdout.take().unwrap())
        .read_line(&mut ready)
        .unwrap();
    assert_eq!(ready.trim(), "ready");
    let joined = command(&socket)
        .args([
            "sh",
            "-c",
            r#"test -f /tmp/from-owner && test -S /run/docker.sock && echo "$DOCKER_HOST""#,
        ])
        .output()
        .unwrap();
    if Path::new("/usr/bin/docker").is_file() {
        for app in ["docker", "/usr/bin/docker"] {
            let client = s
                .sandpad()
                .env("DOCKER_HOST", format!("unix://{socket}"))
                .env("PATH", "/usr/bin:/bin")
                .arg("-b")
                .arg(s.box_dir())
                .args(["-z", "studio", app, "--version"])
                .output()
                .unwrap();
            assert!(client.status.success(), "{app}: {}", stderr(&client));
        }
    }
    let different = command(&other).arg("true").output().unwrap();
    let absent = s.sh(&["-z", "studio"], "true");
    assert_eq!(unsafe { libc::kill(owner.id() as i32, libc::SIGTERM) }, 0);
    wait_for(&mut owner, DOCKER_TIMEOUT);
    assert_eq!(lines(&joined), ["unix:///run/docker.sock"]);
    assert!(!different.status.success() && stderr(&different).contains("DOCKER_HOST"));
    assert!(!absent.status.success() && stderr(&absent).contains("-a docker"));
}

#[test]
fn docker_in_arguments_or_a_project_path_does_not_grant_daemon_access() {
    require!(bwrap_works(), "bubblewrap unavailable");
    let s = Scratch::new("docker-namesake");
    let script = "test ! -S /run/docker.sock && test ! -S /var/run/docker.sock";
    let project = s.dir.join("docker");
    fs::write(&project, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&project, fs::Permissions::from_mode(0o755)).unwrap();
    for args in [vec!["docker"], vec!["sh", "-c", script, "/usr/bin/docker"]] {
        let run = s
            .sandpad()
            .env("PATH", format!("{}:/usr/bin:/bin", s.dir.display()))
            .env("DOCKER_HOST", "tcp://localhost:2375")
            .arg("-b")
            .arg(s.box_dir())
            .args(args)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", stderr(&run));
    }
}

/// Transfer the private bus's actual ProcessFD to the test harness. A
/// grandchild connects only after its intermediate parent has exited.
const PORTAL_PEER: &str = r#"
import array, dbus, os, socket, sys, time
timeout = float(sys.argv[2])
if sys.argv[3] == 'orphan':
    parent = os.fork()
    if parent:
        os.waitpid(parent, 0)
        sys.exit(0)
    if os.fork():
        os._exit(0)
    deadline = time.monotonic() + timeout
    while os.getppid() != 1:
        assert time.monotonic() < deadline
        time.sleep(0.01)
bus = dbus.SessionBus()
if sys.argv[3] != 'probe':
    # Confirm that joins share the owner's bus while keeping distinct identities.
    bus_id = bus.call_blocking('org.freedesktop.DBus', '/org/freedesktop/DBus',
        'org.freedesktop.DBus', 'GetId', '', ())
    marker = os.path.join(os.path.dirname(sys.argv[1]), 'bus-id')
    if sys.argv[3] == 'owner':
        with open(marker, 'w') as out:
            out.write(bus_id)
    else:
        with open(marker) as source:
            assert source.read() == bus_id
credentials = bus.call_blocking('org.freedesktop.DBus', '/org/freedesktop/DBus',
    'org.freedesktop.DBus', 'GetConnectionCredentials', 's', (bus.get_unique_name(),))
if sys.argv[3] == 'probe':
    sys.exit(0 if 'ProcessFD' in credentials else 1)
fd = credentials['ProcessFD'].take()
with socket.socket(socket.AF_UNIX) as sock:
    sock.settimeout(timeout)
    sock.connect(sys.argv[1])
    sock.sendmsg([b'p'], [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array.array('i', [fd]))])
    assert sock.recv(1) == b'x'
"#;

#[test]
fn portal_identity_survives_joins_detach_and_reparenting() {
    use rustix::net::{recvmsg, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};
    use sandpad::portal::{Application, IdentityError, Launches};
    use std::io::IoSliceMut;
    use std::mem::MaybeUninit;
    use std::os::fd::AsFd;
    use std::os::unix::net::{UnixListener, UnixStream};

    require!(bwrap_works(), "bubblewrap unavailable");
    require!(
        have("dbus-run-session") && have("systemd-run"),
        "no private bus or systemd-run"
    );
    let mut probe = Command::new("systemd-run")
        .args([
            "--user",
            "--scope",
            "--quiet",
            "--expand-environment=no",
            "--",
            "dbus-run-session",
            "--",
            "/usr/bin/python3",
            "-c",
            PORTAL_PEER,
            "",
            &GONE_TIMEOUT.as_secs().to_string(),
            "probe",
        ])
        .spawn()
        .unwrap();
    require!(
        wait_for(&mut probe, GONE_TIMEOUT).success(),
        "no systemd user manager, python-dbus or private bus ProcessFD support"
    );

    let s = Scratch::new("portal-id");
    let shared = s.dir.join("share");
    fs::create_dir(&shared).unwrap();
    let socket = shared.join("peer");
    let listener = UnixListener::bind(&socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    let receive = || {
        let deadline = Instant::now() + GONE_TIMEOUT;
        let connection: UnixStream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(
                        Instant::now() < deadline,
                        "private bus peer did not connect"
                    );
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("accepting test client: {error}"),
            }
        };
        connection.set_read_timeout(Some(GONE_TIMEOUT)).unwrap();
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let mut tag = [0];
        let message = recvmsg(
            &connection,
            &mut [IoSliceMut::new(&mut tag)],
            &mut control,
            RecvFlags::CMSG_CLOEXEC,
        )
        .unwrap();
        assert_eq!(message.bytes, 1);
        assert_eq!(&tag, b"p");
        let Some(RecvAncillaryMessage::ScmRights(mut fds)) = control.drain().next() else {
            panic!("missing ProcessFD");
        };
        let fd = fds.next().unwrap();
        connection.set_write_timeout(Some(GONE_TIMEOUT)).unwrap();
        (connection, fd)
    };

    for daemon in [false, true] {
        let mut launches = Launches::default();
        let start = |launches: &mut Launches, name: &str, mode: &str| {
            let mut args = Vec::new();
            if mode != "orphan" {
                args.extend(["--app-id".to_owned(), format!("{name}.desktop")]);
            }
            args.push("/usr/bin/python3".to_owned());
            let options = sandpad::cli::parse(args.clone()).unwrap();
            let identity = Application::from_launch(&options, Path::new(&options.cmd[0])).unwrap();
            let mut command = launches.prepare(identity).unwrap();
            command
                .arg("env")
                .arg(format!("HOME={}", s.home().display()))
                .arg(format!("XDG_RUNTIME_DIR={}", s.path("run")))
                .arg("WAYLAND_DISPLAY=wayland-0")
                .arg(SANDPAD)
                .arg("-w")
                .arg(&shared)
                .arg("-b")
                .arg(s.box_dir())
                .args(["-z", if daemon { "keeper" } else { "plain" }]);
            if daemon {
                command.arg("-Z");
            }
            if mode == "detached" {
                command.arg("-d");
            }
            command
                .args(args)
                .args(["-c", PORTAL_PEER])
                .arg(&socket)
                .arg(GONE_TIMEOUT.as_secs().to_string())
                .arg(mode)
                .spawn()
                .unwrap()
        };
        let mut owner = start(&mut launches, "original", "owner");
        let (mut owner_socket, first) = receive();
        assert_eq!(
            launches.identify(Some(first.as_fd())).unwrap(),
            &Application::Desktop("original".into())
        );
        assert!(matches!(
            Launches::default().identify(Some(first.as_fd())),
            Err(IdentityError::UnknownLaunch)
        ));
        for mode in ["joined", "orphan", "detached"] {
            let mut joined = start(&mut launches, mode, mode);
            let (mut peer, process) = receive();
            let expected = if mode == "orphan" {
                Application::Invocation("/usr/bin/python3".into())
            } else {
                Application::Desktop(mode.into())
            };
            let mut verify_peer = || {
                assert_eq!(launches.identify(Some(process.as_fd())).unwrap(), &expected);
                assert_eq!(
                    launches.identify(Some(first.as_fd())).unwrap(),
                    &Application::Desktop("original".into())
                );
                peer.write_all(b"x").unwrap();
            };
            if mode == "joined" {
                verify_peer();
                assert!(wait_for(&mut joined, GONE_TIMEOUT).success());
                assert!(matches!(
                    launches.identify(Some(process.as_fd())),
                    Err(IdentityError::NoProcess)
                ));
            } else {
                assert!(wait_for(&mut joined, GONE_TIMEOUT).success());
                verify_peer();
            }
        }
        owner_socket.write_all(b"x").unwrap();
        assert!(wait_for(&mut owner, GONE_TIMEOUT).success());
    }
}

#[test]
fn portal_capture_filters_private_clients_and_recovers_on_a_mock_bus() {
    require!(bwrap_works(), "bubblewrap unavailable");
    require!(
        have("dbus-run-session")
            && have("systemd-run")
            && Command::new("/usr/bin/python3")
                .args(["-c", "import dbus, gi"])
                .status()
                .is_ok_and(|status| status.success()),
        "D-Bus test programs unavailable"
    );
    let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") else {
        return;
    };
    let manager = Path::new(&runtime).join("systemd/private");
    require!(manager.exists(), "systemd user manager unavailable");
    let s = Scratch::new("picker");
    // systemd-run uses the user's manager. The portal uses only the mock bus.
    fs::create_dir(s.dir.join("run/systemd")).unwrap();
    std::os::unix::fs::symlink(manager, s.dir.join("run/systemd/private")).unwrap();
    let config = s.dir.join("mock.conf");
    fs::write(&config,format!(r#"<busconfig>
        <type>session</type><auth>EXTERNAL</auth><apparmor mode="disabled"/>
        <listen>unix:path={}</listen>
        <policy context="default"><allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/></policy>
        </busconfig>"#,s.path("mock"))).unwrap();
    let mut test = Command::new("dbus-run-session")
        .arg(format!("--config-file={}", config.display()))
        .args([
            "--",
            "/usr/bin/python3",
            "-c",
            include_str!("portal_host.py"),
            SANDPAD,
        ])
        .arg(&s.dir)
        .arg(include_str!("portal_client.py"))
        .arg(include_str!("screenshot_client.py"))
        .arg(include_str!("screencast_client.py"))
        .arg(GONE_TIMEOUT.as_secs().to_string())
        .spawn()
        .unwrap();
    // Several launches exercise a shared owner and two host portal owners.
    const SCENARIO_LIMIT: Duration = Duration::from_secs(90);
    let status = wait_for(&mut test, SCENARIO_LIMIT);
    assert!(status.success(), "mock portal: {status}");
}

#[test]
fn wayland_file_drops_through_a_private_compositor() {
    require!(bwrap_works(), "bubblewrap unavailable");
    require!(
        Path::new("/usr/bin/python3").is_file(),
        "Python unavailable"
    );
    let s = Scratch::new("dnd");
    const FIXTURE: &str = include_str!("dnd.py");
    // Run the two halves of the fixture across the actual sandbox boundary.
    let mut test = Command::new("/usr/bin/python3")
        .args(["-c", FIXTURE, SANDPAD])
        .arg(&s.dir)
        .arg(GONE_TIMEOUT.as_secs().to_string())
        .arg(FIXTURE)
        .spawn()
        .unwrap();
    const SCENARIO_LIMIT: Duration = Duration::from_secs(60);
    let status = wait_for(&mut test, SCENARIO_LIMIT);
    assert!(status.success(), "Wayland compositor: {status}");
}

#[test]
fn mediactl_publishes_only_playback_controls_on_a_mock_bus() {
    media_scenario("media", false);
}

#[test]
fn mediactl_identifies_each_launch_on_a_mock_bus() {
    media_scenario("media-id", true);
}

fn media_scenario(name: &str, desktop: bool) {
    require!(bwrap_works(), "bubblewrap unavailable");
    require!(
        have("dbus-daemon")
            && Command::new("/usr/bin/python3")
                .args(["-c", "import dbus, gi"])
                .status()
                .is_ok_and(|status| status.success()),
        "D-Bus test programs unavailable"
    );
    let s = Scratch::new(name);
    if desktop {
        let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") else {
            return;
        };
        let manager = Path::new(&runtime).join("systemd/private");
        require!(
            manager.exists() && have("systemd-run"),
            "systemd user manager unavailable"
        );
        fs::create_dir(s.dir.join("run/systemd")).unwrap();
        std::os::unix::fs::symlink(manager, s.dir.join("run/systemd/private")).unwrap();
    }
    let mut test = Command::new("/usr/bin/python3")
        .args(["-c", include_str!("media_host.py"), SANDPAD])
        .arg(&s.dir)
        .arg(include_str!("media_player.py"))
        .arg(if desktop { "desktop" } else { "controls" })
        .arg(GONE_TIMEOUT.as_secs().to_string())
        .spawn()
        .unwrap();
    // Includes two desktop bus starts, multiple sandboxes and a daemon teardown.
    const SCENARIO_LIMIT: Duration = Duration::from_secs(60);
    assert!(wait_for(&mut test, SCENARIO_LIMIT).success());
}
