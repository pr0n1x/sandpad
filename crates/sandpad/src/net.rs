//! -n: bwrap creates the namespaces (its AppArmor profile allows userns);
//! pasta only *attaches* to the sandbox netns via setns(), which the Ubuntu
//! userns restriction doesn't gate — so pasta needs no profile of its own.
//! The app is held on bwrap's --block-fd until pasta has configured the
//! network.

use crate::cli::Listen;
use crate::util::{output, run as run_tool, warn};
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant};

/// How starting a sandbox with its helpers fails, before the app has a
/// status of its own.
#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("pipe")]
    Pipe { source: io::Error },
    #[error("fcntl")]
    Fcntl { source: io::Error },
    #[error("no such interface: {iface}")]
    NoInterface { iface: String },
    #[error("cannot run bwrap")]
    Bwrap { source: io::Error },
    #[error("bwrap did not report a child pid")]
    NoChildPid,
    /// The first interface's pasta, the one every -n runs.
    #[error("pasta failed (is the passt package installed?)")]
    Pasta,
    /// The pasta of a further -n=IFACE.
    #[error("pasta failed for {iface}")]
    PastaVia { iface: String },
    #[error("--snap: cannot limit user namespaces in the sandbox")]
    SnapLimit,
    #[error("cannot run nsenter")]
    Nsenter { source: io::Error },
    #[error("waiting for bwrap")]
    WaitBwrap { source: io::Error },
}

/// A pipe, both ends close-on-exec as Rust makes everything it opens.
pub struct Pipe {
    pub read: OwnedFd,
    pub write: OwnedFd,
}

impl Pipe {
    fn new() -> Result<Pipe, NetError> {
        let mut fds = [0; 2];
        // SAFETY: valid array
        if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } < 0 {
            return Err(NetError::Pipe {
                source: io::Error::last_os_error(),
            });
        }
        // SAFETY: fresh fds we own
        unsafe {
            Ok(Pipe {
                read: OwnedFd::from_raw_fd(fds[0]),
                write: OwnedFd::from_raw_fd(fds[1]),
            })
        }
    }

    /// Let a child inherit `end` across exec (clears close-on-exec on it).
    fn inherit(end: &OwnedFd) -> Result<(), NetError> {
        // SAFETY: a valid fd we own
        if unsafe { libc::fcntl(end.as_raw_fd(), libc::F_SETFD, 0) } < 0 {
            return Err(NetError::Fcntl {
                source: io::Error::last_os_error(),
            });
        }
        Ok(())
    }

    /// A pipe the child reads from.
    fn to_child() -> Result<Pipe, NetError> {
        let p = Pipe::new()?;
        Pipe::inherit(&p.read)?;
        Ok(p)
    }

    /// A pipe the child writes to.
    fn from_child() -> Result<Pipe, NetError> {
        let p = Pipe::new()?;
        Pipe::inherit(&p.write)?;
        Ok(p)
    }
}

/// The pipes bwrap is handed, created before its argument list is built so
/// their numbers can go into it. Only the child-side ends are inheritable;
/// the parent drops them right after spawning bwrap, so later children
/// (pasta, nsenter) don't get them.
pub struct Pipes {
    /// `--json-status-fd`: bwrap reports the sandbox's pid here once the
    /// namespaces exist
    status: Pipe,
    /// `--block-fd`: bwrap reads this before starting the app — the read
    /// blocks until we write a byte, once pasta has set the network up
    block: Pipe,
    /// `--ro-bind-data`: the resolv.conf contents
    pub resolv: Pipe,
}

impl Pipes {
    pub fn new() -> Result<Pipes, NetError> {
        Ok(Pipes {
            status: Pipe::from_child()?,
            block: Pipe::to_child()?,
            resolv: Pipe::to_child()?,
        })
    }
}

/// What `run` sets up around bwrap.
pub struct Helpers<'a> {
    /// -n: pasta and the sysctls
    pub net: Option<&'a Net>,
    /// --snap where the uid is mapped to 0: how many user namespaces may
    /// still be created in the sandbox — the app's un-rooting one, or none
    pub userns_limit: Option<u32>,
    /// -p usb: the udev event relay
    pub usb: bool,
    /// -p root: the server for the sudo/pkexec shims inside
    pub askroot: Option<crate::askroot::Host>,
    /// Whether the command prefix creates a nested user namespace to map.
    pub unroot: bool,
    /// files bwrap reads from memory at start (--ro-bind-data): the
    /// rootshim, the ttyexec launcher
    pub data_fds: Vec<OwnedFd>,
    /// -Z, in the daemon: what stops the sandbox after its last run
    pub keep: Option<crate::join::Watcher>,
}

pub struct Net {
    /// -4, or nothing with -6 (pasta's defaults are both)
    pasta_ip: Vec<String>,
    /// -n=IFACE: mirror IFACE inside and pin pasta's sockets to it
    out_args: Vec<String>,
    /// DNS forwarding: pasta's resolver address inside, and how it forwards
    fwd_args: Vec<String>,
    dns_fwd: String,
    /// -l: inbound port forwarding; empty leaves pasta's `auto`
    listen_args: Vec<String>,
    /// further -n=IFACE: interfaces mirrored inside for their own routes
    via_ifs: Vec<String>,
}

/// A further -n=IFACE gets a pasta of its own, mirroring IFACE with its
/// routes (the default one is removed afterwards). Unlike the first
/// interface's, its sockets aren't pinned: the routes copied from the host
/// lead through IFACE there as well, and unpinned sockets reach the host's
/// loopback resolver — so this pasta is also the one forwarding DNS, split
/// DNS of a VPN included. Ports stay with the first pasta
fn via_args(iface: &str, first: bool, dns_fwd: &str) -> Vec<String> {
    let mut args = vec!["-i".to_string(), iface.into()];
    if first {
        args.extend(["--dns-forward".into(), dns_fwd.into()]);
    }
    args.extend(["-t", "none", "-u", "none", "-T", "none", "-U", "none"].map(String::from));
    args
}

/// pasta's -t/-u for -l. Listed ports are bound on the host's loopback
/// only. pasta would forward a TCP port's UDP twin too unless -u is given,
/// so both are always spelled out.
fn listen_args(listen: &Listen) -> Vec<String> {
    let spec = |ports: &[String]| match ports {
        [] => "none".to_string(),
        _ => format!("127.0.0.1/{}", ports.join(",")),
    };
    let (tcp, udp) = match listen {
        Listen::Auto => return Vec::new(),
        Listen::None => ("none".to_string(), "none".to_string()),
        Listen::Ports { tcp, udp } => (spec(tcp), spec(udp)),
    };
    vec!["-t".into(), tcp, "-u".into(), udp]
}

/// IFACE's own DNS servers, as addresses: what systemd-resolved has for
/// the link, else what NetworkManager got for it (DHCP's, a profile's).
/// resolved can have none while the link has some: with a VPN up,
/// NetworkManager may hand resolved only the VPN's servers and leave the
/// other links' out.
fn iface_dns(iface: &str) -> Vec<String> {
    let addresses = |text: &str| -> Vec<String> {
        text.split(|c: char| c.is_whitespace() || c == '|')
            .filter(|s| s.parse::<std::net::IpAddr>().is_ok())
            .map(String::from)
            .collect()
    };
    // "Link 2 (enp39s0): 192.168.0.1 ..."
    let resolved = output("resolvectl", &["dns", iface])
        .map(|o| addresses(o.split_once("):").map_or("", |(_, s)| s)))
        .unwrap_or_default();
    if !resolved.is_empty() {
        return resolved;
    }
    // "192.168.0.1 | 10.0.0.1", one line per IP version
    output("nmcli", &["-g", "IP4.DNS,IP6.DNS", "device", "show", iface])
        .map(|o| addresses(&o))
        .unwrap_or_default()
}

pub fn configure(
    out_if: Option<&str>,
    via_ifs: &[String],
    ipv6: bool,
    listen: &Listen,
) -> Result<Net, NetError> {
    let mut net = Net {
        listen_args: listen_args(listen),
        pasta_ip: if ipv6 { vec![] } else { vec!["-4".into()] },
        out_args: Vec::new(),
        fwd_args: vec!["--dns-forward".into(), "169.254.1.1".into()],
        dns_fwd: "169.254.1.1".into(),
        via_ifs: via_ifs.to_vec(),
    };
    let Some(iface) = out_if else { return Ok(net) };
    for iface in std::iter::once(iface).chain(via_ifs.iter().map(String::as_str)) {
        if !Path::new("/sys/class/net").join(iface).exists() {
            return Err(NetError::NoInterface {
                iface: iface.to_string(),
            });
        }
    }
    // SO_BINDTODEVICE pins pasta's host sockets to IFACE, so its traffic
    // bypasses e.g. a WireGuard fwmark default route and leaves through IFACE
    net.out_args = vec![
        "-i".into(),
        iface.into(),
        "--outbound-if4".into(),
        iface.into(),
    ];
    if ipv6 {
        net.out_args.extend(["--outbound-if6".into(), iface.into()]);
    }
    if !via_ifs.is_empty() {
        // DNS is the first further interface's pasta's, see via_args
        net.fwd_args.clear();
        return Ok(net);
    }
    // pinned sockets can't reach a loopback resolver (systemd-resolved's
    // 127.0.0.53 stub, pasta's default --dns-host from /etc/resolv.conf), so
    // forward DNS to IFACE's own upstream servers instead — not the global
    // list, which may hold servers only reachable through the tunnel being
    // bypassed. --dns-host takes one server per IP version
    let servers = iface_dns(iface);
    if servers.is_empty() {
        warn(format!(
            "no DNS server is known for {iface} (resolvectl, nmcli): names won't resolve inside"
        ));
    } else {
        let ns4 = servers.iter().find(|s| !s.contains(':'));
        let ns6 = servers.iter().find(|s| s.contains(':'));
        let pasta_has_dns_host = output("pasta", &["--help"])
            .or_else(|| {
                Command::new("pasta")
                    .arg("--help")
                    .output()
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stderr).into_owned())
            })
            .map(|h| h.contains("--dns-host"))
            .unwrap_or(false);
        if pasta_has_dns_host {
            if let Some(s) = ns4 {
                net.out_args.extend(["--dns-host".into(), s.clone()]);
            }
            if let (Some(s), true) = (ns6, ipv6) {
                net.out_args.extend(["--dns-host".into(), s.clone()]);
            }
        } else if let Some(s) = ns4 {
            // old pasta (< 2024_10_30, e.g. Ubuntu 24.04) can't retarget the
            // forwarder: point the sandbox resolv.conf straight at the upstream
            // server; --no-map-gw so a gateway-hosted DNS reaches the real
            // gateway instead of being remapped to the host; --dns none: no
            // "Couldn't get any nameserver" noise
            net.dns_fwd = s.clone();
            net.fwd_args = vec!["--no-map-gw".into(), "--dns".into(), "none".into()];
        }
    }
    Ok(net)
}

/// The pid of the running bwrap, or of a joined command, for the signal
/// handler; and whether the signal is for that process's whole group.
static CHILD: AtomicI32 = AtomicI32::new(0);
static GROUP: AtomicBool = AtomicBool::new(false);

/// How long bwrap may take to create the namespaces and report its child:
/// far beyond what it needs on a loaded machine, short enough that a bwrap
/// stuck before that point does not hold the run.
const STATUS_TIMEOUT: Duration = Duration::from_secs(10);

extern "C" fn forward_signal(sig: libc::c_int) {
    let pid = CHILD.load(Ordering::SeqCst);
    if pid > 0 {
        // SAFETY: plain syscalls. The group may not be one yet (the child
        // not that far), or ever (-i without a terminal)
        unsafe {
            if !GROUP.load(Ordering::SeqCst) || libc::kill(-pid, sig) < 0 {
                libc::kill(pid, sig);
            }
        }
    }
}

/// Make SIGINT/SIGTERM stop the sandbox (bwrap is in its own session with
/// --new-session, so a terminal's Ctrl-C only reaches us), and let the
/// normal exit path clean up.
pub fn forward_signals_to(child: &Child) {
    forward_signals_to_pid(child.id() as i32);
}

/// The same for a joined command, forked by us into a session or at
/// least a process group of its own: the signal goes to all of that
/// group, as a terminal's Ctrl-C does to the foreground one. A shell
/// waiting for a command ends on SIGINT only if the command did
/// (`sh -c 'sleep 9'` shrugs off one sent to it alone), and one that dies
/// alone, of SIGTERM, would leave the command behind in the sandbox.
pub fn forward_signals_to_group(pid: i32) {
    GROUP.store(true, Ordering::SeqCst);
    forward_signals_to_pid(pid);
}

/// The same for a child known by pid.
fn forward_signals_to_pid(pid: i32) {
    CHILD.store(pid, Ordering::SeqCst);
    for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: installing an async-signal-safe handler
        unsafe {
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = forward_signal as extern "C" fn(libc::c_int) as usize;
            sa.sa_flags = libc::SA_RESTART;
            libc::sigaction(sig, &sa, std::ptr::null_mut());
        }
    }
}

/// Exit status of a finished child as a shell would report it.
pub fn exit_code(status: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

/// The processes `run` started, stopped when it returns before the
/// sandbox has ended: bwrap and the sandbox's init until bwrap has been
/// waited for, and the udev relay, which outlives neither. Our own
/// children among them are reaped.
#[derive(Default)]
struct Started {
    bwrap: Option<i32>,
    /// bwrap's child, the sandbox's init: not ours to reap
    init: Option<i32>,
    /// -p usb: the udev event relay, forked by us
    relay: Option<i32>,
}

impl Started {
    /// bwrap has exited and been waited for, and the sandbox with it.
    fn sandbox_ended(&mut self) {
        self.bwrap = None;
        self.init = None;
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        for pid in [self.init, self.bwrap, self.relay].into_iter().flatten() {
            stop(pid);
        }
        for pid in [self.bwrap, self.relay].into_iter().flatten() {
            reap(pid);
        }
    }
}

/// Kill `pid`; one that is gone already has stopped.
fn stop(pid: i32) {
    // SAFETY: a plain syscall
    if unsafe { libc::kill(pid, libc::SIGKILL) } < 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ESRCH) {
            warn(format!("cannot stop process {pid}: {error}"));
        }
    }
}

/// Wait for our own child `pid` to end.
fn reap(pid: i32) {
    // SAFETY: our own child; its status is not wanted
    if unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) } < 0 {
        warn(format!(
            "waiting for process {pid}: {}",
            io::Error::last_os_error()
        ));
    }
}

/// Run bwrap with helpers that need its namespaces: spawn it held on the
/// block fd, attach pasta (-n), start the udev event relay (-p usb) and
/// the root server (-p root), set sysctls, release it, write the app's
/// nested uid map, wait. A failure on the way stops what was started.
pub fn run(
    bwrap_args: &[OsString],
    app_wrap: &[String],
    app: &Path,
    app_args: &[String],
    helpers: Helpers,
    pipes: Pipes,
) -> Result<i32, NetError> {
    let Helpers {
        net,
        userns_limit,
        usb,
        askroot,
        unroot,
        data_fds,
        keep,
    } = helpers;
    let Pipes {
        status,
        block,
        resolv,
    } = pipes;
    if let Some(net) = net {
        let mut w = fs::File::from(resolv.write);
        if let Err(error) = writeln!(w, "nameserver {}", net.dns_fwd) {
            warn(format!("cannot write the sandbox's resolv.conf: {error}"));
        }
    } // closed: bwrap reads the data up to EOF

    let mut child = Command::new("bwrap")
        .arg("--json-status-fd")
        .arg(status.write.as_raw_fd().to_string())
        .arg("--block-fd")
        .arg(block.read.as_raw_fd().to_string())
        .args(bwrap_args)
        .args(app_wrap)
        .arg(app)
        .args(app_args)
        .spawn()
        .map_err(|source| NetError::Bwrap { source })?;
    let mut started = Started {
        bwrap: Some(child.id() as i32),
        ..Started::default()
    };
    forward_signals_to(&child);
    // the child's ends: it has them, nobody spawned later should
    drop(status.write);
    drop(block.read);
    drop(resolv.read);
    drop(data_fds);

    // the first status message arrives once the namespaces exist; it also
    // carries namespace inode numbers, so pick the child-pid field specifically.
    // The pipe stays open until bwrap has exited: bwrap writes the app's exit
    // status there too, and a closed read end would kill it with SIGPIPE
    let status_read = fs::File::from(status.read);
    let line = read_line_timeout(&status_read, STATUS_TIMEOUT).unwrap_or_default();
    let child_pid = parse_child_pid(&line).ok_or(NetError::NoChildPid)?;
    started.init = Some(child_pid);

    if let Some(net) = net {
        let mut pasta = vec!["--config-net".to_string(), "--quiet".into()];
        pasta.extend(net.pasta_ip.iter().cloned());
        pasta.extend(net.out_args.iter().cloned());
        pasta.extend(net.fwd_args.iter().cloned());
        pasta.extend(net.listen_args.iter().cloned());
        pasta.extend([
            "--userns".into(),
            format!("/proc/{child_pid}/ns/user"),
            "--netns".into(),
            format!("/proc/{child_pid}/ns/net"),
        ]);
        let pasta_ref: Vec<&str> = pasta.iter().map(String::as_str).collect();
        if !run_tool("pasta", &pasta_ref) {
            return Err(NetError::Pasta);
        }
        let in_netns = |cmd: &[&str]| {
            Command::new("nsenter")
                .args(["--preserve-credentials", "-U", "-n", "-t"])
                .arg(child_pid.to_string())
                .args(cmd)
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        for (n, iface) in net.via_ifs.iter().enumerate() {
            let mut pasta = vec!["--config-net".to_string(), "--quiet".into()];
            pasta.extend(net.pasta_ip.iter().cloned());
            pasta.extend(via_args(iface, n == 0, &net.dns_fwd));
            pasta.extend([
                "--userns".into(),
                format!("/proc/{child_pid}/ns/user"),
                "--netns".into(),
                format!("/proc/{child_pid}/ns/net"),
            ]);
            let pasta_ref: Vec<&str> = pasta.iter().map(String::as_str).collect();
            if !run_tool("pasta", &pasta_ref) {
                return Err(NetError::PastaVia {
                    iface: iface.clone(),
                });
            }
            // the default route stays the first interface's; the host may
            // have several through this one (metrics), so until none is left
            for family in ["-4", "-6"] {
                while in_netns(&["ip", family, "route", "del", "default", "dev", iface]) {}
            }
            if n == 0 {
                in_netns(&["ip", "route", "add", &net.dns_fwd, "dev", iface]);
            }
        }

        // a fresh netns has net.ipv4.ping_group_range empty, and modern ping
        // drops its file caps and only tries unprivileged ICMP datagram
        // sockets, gated by that sysctl; /proc/sys/net follows the writer's
        // netns. Only gid 0 is mapped in the sandbox userns, so "0 0" is the
        // widest legal range
        if !in_netns(&["sh", "-c", "echo 0 0 > /proc/sys/net/ipv4/ping_group_range"]) {
            warn("cannot set net.ipv4.ping_group_range: ping will not work in the sandbox");
        }
    }
    // --snap: no user namespaces beyond the one that un-roots the app,
    // which its wrapper is about to create. The limit is the sandbox
    // namespace's and counts those below it too, so it holds inside the
    // un-rooted one; the app has no capabilities in the sandbox namespace
    // and can't gain any under no_new_privs, so it can't raise it back
    if let Some(limit) = userns_limit {
        let limited = Command::new("nsenter")
            .args([
                "--preserve-credentials",
                "-U",
                "-t",
                &child_pid.to_string(),
                "sh",
                "-c",
                &format!("echo {limit} > /proc/sys/user/max_user_namespaces"),
            ])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !limited {
            return Err(NetError::SnapLimit);
        }
    }
    if usb {
        started.relay = crate::uevent::forward(child_pid);
    }
    if let Some(host) = askroot {
        host.start(child_pid);
    }

    let sandbox_ns = crate::unroot::namespace_of(child_pid);
    // network is up; release the app
    if let Err(error) = fs::File::from(block.write).write_all(b"\n") {
        warn(format!("cannot release the app: {error}"));
    }
    // the released app now creates its nested userns and waits for its map
    if unroot {
        crate::unroot::map_or_warn(child_pid, sandbox_ns.as_deref())?;
    }
    // everything a run can join is there: from here on the runs are counted
    if let Some(keep) = keep {
        keep.watch(child.id() as i32);
    }
    let status = child
        .wait()
        .map_err(|source| NetError::WaitBwrap { source })?;
    started.sandbox_ended();
    drop(status_read);
    drop(started); // the relay
    Ok(exit_code(status))
}

/// The "child-pid" field of bwrap's JSON status line.
fn parse_child_pid(line: &str) -> Option<i32> {
    line.split("\"child-pid\":")
        .nth(1)
        .and_then(|s| s.trim_start().split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|s| s.parse().ok())
}

/// Read one line from a pipe, giving up after `timeout`.
fn read_line_timeout(mut f: &fs::File, timeout: Duration) -> Option<String> {
    let mut line = Vec::new();
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        let mut pfd = libc::pollfd {
            fd: f.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd
        let n = unsafe { libc::poll(&mut pfd, 1, left.as_millis() as i32) };
        if n <= 0 {
            return None;
        }
        let mut b = [0u8; 1];
        match f.read(&mut b) {
            Ok(0) => {
                return (!line.is_empty()).then(|| String::from_utf8_lossy(&line).into_owned())
            }
            Ok(_) if b[0] == b'\n' => return Some(String::from_utf8_lossy(&line).into_owned()),
            Ok(_) => line.push(b[0]),
            Err(_) => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn defaults_without_an_interface() {
        let n = configure(None, &[], false, &Listen::Auto).unwrap();
        assert!(n.listen_args.is_empty());
        assert_eq!(n.pasta_ip, ["-4"]);
        assert!(n.out_args.is_empty());
        assert_eq!(n.fwd_args, ["--dns-forward", "169.254.1.1"]);
        assert_eq!(n.dns_fwd, "169.254.1.1");
        assert!(configure(None, &[], true, &Listen::Auto)
            .unwrap()
            .pasta_ip
            .is_empty());
    }

    #[test]
    fn further_interfaces() {
        let n = configure(Some("lo"), &["lo".into()], false, &Listen::Auto).unwrap();
        assert_eq!(n.out_args, ["-i", "lo", "--outbound-if4", "lo"]);
        assert!(n.fwd_args.is_empty()); // DNS moves to the further interface
        assert_eq!(
            via_args("tun0", true, "169.254.1.1")[..4],
            ["-i", "tun0", "--dns-forward", "169.254.1.1"]
        );
        let later = via_args("tun1", false, "169.254.1.1");
        assert_eq!(later[..3], ["-i", "tun1", "-t"]);
        assert!(!later.contains(&"--dns-forward".to_string()));
    }

    #[test]
    fn an_unknown_interface_is_named() {
        let unknown = "sandpad-none0";
        match configure(Some("lo"), &[unknown.into()], false, &Listen::Auto) {
            Err(NetError::NoInterface { iface }) => assert_eq!(iface, unknown),
            other => panic!("expected NoInterface, got {:?}", other.map(|_| ())),
        }
    }

    #[test]
    fn listen_as_pasta_options() {
        assert_eq!(listen_args(&Listen::None), ["-t", "none", "-u", "none"]);
        let ports = Listen::Ports {
            tcp: vec!["8080:80".into(), "9000-9010".into()],
            udp: vec![],
        };
        assert_eq!(
            listen_args(&ports),
            ["-t", "127.0.0.1/8080:80,9000-9010", "-u", "none"]
        );
        let udp = Listen::Ports {
            tcp: vec![],
            udp: vec!["5353".into()],
        };
        assert_eq!(listen_args(&udp), ["-t", "none", "-u", "127.0.0.1/5353"]);
    }

    #[test]
    fn child_pid_from_status_line() {
        assert_eq!(
            parse_child_pid(r#"{ "child-pid": 4242, "ns": 1 }"#),
            Some(4242)
        );
        assert_eq!(parse_child_pid(r#"{"child-pid":7}"#), Some(7));
        assert_eq!(parse_child_pid(r#"{ "exit-code": 0 }"#), None);
        assert_eq!(parse_child_pid(""), None);
    }

    #[test]
    fn exit_codes_like_a_shell() {
        assert_eq!(exit_code(std::process::ExitStatus::from_raw(0)), 0);
        assert_eq!(exit_code(std::process::ExitStatus::from_raw(3 << 8)), 3);
        assert_eq!(
            exit_code(std::process::ExitStatus::from_raw(libc::SIGTERM)),
            143
        );
    }

    #[test]
    fn pipes_are_inheritable_on_the_child_side() {
        let p = Pipes::new().unwrap();
        let flags = |fd: &OwnedFd| unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFD) };
        for child_end in [&p.status.write, &p.block.read, &p.resolv.read] {
            assert_eq!(flags(child_end) & libc::FD_CLOEXEC, 0);
        }
        for our_end in [&p.status.read, &p.block.write, &p.resolv.write] {
            assert_ne!(flags(our_end) & libc::FD_CLOEXEC, 0);
        }
    }

    #[test]
    fn line_with_and_without_data() {
        let p = Pipe::new().unwrap();
        fs::File::from(p.write).write_all(b"hello\nrest").unwrap();
        let r = fs::File::from(p.read);
        assert_eq!(
            read_line_timeout(&r, Duration::from_secs(1)).as_deref(),
            Some("hello")
        );
        assert_eq!(
            read_line_timeout(&r, Duration::from_millis(50)).as_deref(),
            Some("rest") // the pipe stays usable: EOF without a newline still yields the data
        );
        let p = Pipe::new().unwrap(); // nothing ever written: times out
        assert_eq!(
            read_line_timeout(&fs::File::from(p.read), Duration::from_millis(50)),
            None
        );
    }
}
