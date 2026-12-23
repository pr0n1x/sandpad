//! -n: bwrap creates the namespaces (its AppArmor profile allows userns);
//! pasta only *attaches* to the sandbox netns via setns(), which the Ubuntu
//! userns restriction doesn't gate — so pasta needs no profile of its own.
//! The app is held on bwrap's --block-fd until pasta has configured the
//! network.

use crate::cli::{Cli, Dns, Listen};
use crate::util::{output, run as run_tool, warn};
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::net::IpAddr;
use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant};

/// How starting a sandbox with its helpers fails, before the app has a
/// status of its own.
#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error(transparent)]
    Docker(#[from] crate::docker::DockerError),
    #[error(transparent)]
    Dnd(#[from] crate::dnd::Error),
    #[error(transparent)]
    Portal(#[from] crate::portal::Error),
    #[error("pipe")]
    Pipe { source: io::Error },
    #[error("fcntl")]
    Fcntl { source: io::Error },
    #[error("no such interface: {iface}")]
    NoInterface { iface: String },
    #[error("cannot configure {iface}: ip {operation}: {reason}")]
    Route {
        iface: String,
        operation: String,
        reason: String,
    },
    #[error("cannot inspect the host default routes")]
    Gateways,
    #[error("cannot inspect addresses on {iface}")]
    Addresses { iface: String },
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
    /// -a usb: the udev event relay
    pub usb: bool,
    /// -a root: the server for the sudo/pkexec shims inside
    pub askroot: Option<crate::askroot::Host>,
    pub docker: Option<crate::docker::Proxy>,
    pub dnd: Option<crate::dnd::Relay>,
    pub portal: Option<crate::portal::Bridge>,
    /// Whether the command prefix creates a nested user namespace to map.
    pub unroot: bool,
    /// files bwrap reads from memory at start (--ro-bind-data): the
    /// rootshim, the ttyexec launcher and the time zone name
    pub data_fds: Vec<OwnedFd>,
    /// -Z, in the daemon: what stops the sandbox after its last run
    pub keep: Option<crate::join::Watcher>,
}

/// Plain networking uses pasta's link-local alias for the host resolver.
const FORWARDER: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(169, 254, 1, 1));

/// For a mapped IPv6 gateway use a unique-local address. A link-local
/// destination would also need a scope in resolv.conf.
const FORWARDER6: IpAddr = IpAddr::V6(std::net::Ipv6Addr::new(0xfd00, 0, 0, 0, 0, 0, 0, 0x53));

/// pasta needs a link-local router to start IPv6 on a point-to-point
/// interface with only a global address. Remove its temporary default
/// before the sandbox can run.
const LINK_LOCAL_ROUTER: &str = "fe80::1";

pub struct Net {
    primary: Option<String>,
    via: Vec<String>,
    ipv6: bool,
    no_map_gw: bool,
    gateways: Vec<(&'static str, String)>,
    listen: Vec<String>,
    dns: Dns,
    /// Only servers that would be translated to host loopback need an alias.
    aliases: Vec<(IpAddr, IpAddr)>,
}

impl Net {
    fn pasta_args(&self, iface: Option<&str>, primary: bool, ipv6: bool) -> Vec<String> {
        let mut args = vec!["--config-net".into(), "--quiet".into()];
        if !ipv6 {
            args.push("-4".into());
        }
        if let Some(name) = iface {
            args.extend([
                "-i".into(),
                name.into(),
                "--outbound-if4".into(),
                name.into(),
            ]);
            if ipv6 {
                args.extend(["--outbound-if6".into(), name.into()]);
            }
        }
        if self.no_map_gw {
            args.push("--no-map-gw".into());
        } else if primary {
            for (_, address) in &self.gateways {
                args.extend(["--map-host-loopback".into(), address.clone()]);
            }
        }
        if primary && self.dns == Dns::Inherit {
            args.extend(["--dns-forward".into(), FORWARDER.to_string()]);
        } else if primary && !self.aliases.is_empty() {
            for (alias, server) in &self.aliases {
                args.extend([
                    "--dns-forward".into(),
                    alias.to_string(),
                    "--dns-host".into(),
                    server.to_string(),
                ]);
            }
        } else {
            args.extend(["--dns".into(), "none".into()]);
        }
        if primary {
            args.extend(self.listen.iter().cloned());
        } else {
            args.extend(["-t", "none", "-u", "none", "-T", "none", "-U", "none"].map(String::from));
        }
        args
    }

    fn resolv_conf(&self) -> String {
        match &self.dns {
            Dns::Inherit => format!("nameserver {FORWARDER}\n"),
            Dns::None => String::new(),
            Dns::Servers(servers) => servers
                .iter()
                .map(|ip| format!("nameserver {ip}\n"))
                .collect(),
        }
    }

    fn attach(&self, pid: i32, iface: Option<&str>, primary: bool) -> Result<(), NetError> {
        let mut ipv6 = self.ipv6;
        let mut temporary_router = false;
        if let Some(name) = iface.filter(|_| ipv6) {
            let addresses = output("ip", &["-6", "-o", "address", "show", "dev", name])
                .ok_or_else(|| NetError::Addresses { iface: name.into() })?;
            ipv6 = addresses.contains("scope global");
            temporary_router = ipv6 && !addresses.contains("scope link");
        }
        let mut args = self.pasta_args(iface, primary, ipv6);
        let inherit_v6 = primary && !self.gateways.iter().any(|(family, _)| *family == "-6");
        if ipv6 && (temporary_router || !inherit_v6) {
            args.push("--no-ra".into());
        }
        if temporary_router {
            args.extend(["-g".into(), LINK_LOCAL_ROUTER.into()]);
        }
        args.extend([
            "--userns".into(),
            format!("/proc/{pid}/ns/user"),
            "--netns".into(),
            format!("/proc/{pid}/ns/net"),
        ]);
        if !run_tool(
            "pasta",
            &args.iter().map(String::as_str).collect::<Vec<_>>(),
        ) {
            return Err(if primary {
                NetError::Pasta
            } else {
                NetError::PastaVia {
                    iface: iface.expect("secondary interface").into(),
                }
            });
        }
        if let Some(name) = iface.filter(|_| temporary_router && inherit_v6) {
            flush_defaults(pid, "-6", name)?;
            // An explicit -g makes pasta synthesize a default instead of
            // copying the tunnel's own, which can be a device route.
            for line in host_defaults("-6", Some(name))?.lines() {
                let mut route = vec!["-6", "route", "add", "default", "dev", name];
                let fields: Vec<_> = line.split_whitespace().collect();
                for pair in fields.windows(2) {
                    if matches!(pair[0], "via" | "metric") {
                        route.extend_from_slice(pair);
                    }
                }
                ip(pid, name, &route)?;
            }
        }
        Ok(())
    }

    fn start(&self, pid: i32) -> Result<(), NetError> {
        self.attach(pid, self.primary.as_deref(), true)?;
        let Some(primary) = self.primary.as_deref() else {
            return Ok(());
        };
        for iface in &self.via {
            self.attach(pid, Some(iface), false)?;
            for family in ["-4", "-6"] {
                if family == "-4" || self.ipv6 {
                    flush_defaults(pid, family, iface)?;
                }
            }
        }
        for (family, gateway) in &self.gateways {
            let addresses = ip(
                pid,
                primary,
                &[
                    family, "-o", "address", "show", "dev", primary, "scope", "global",
                ],
            )?;
            if addresses.is_empty() {
                return Err(NetError::Route {
                    iface: primary.into(),
                    operation: format!("{family} route via {gateway}"),
                    reason: "no address for this family".into(),
                });
            }
            flush_defaults(pid, family, primary)?;
            ip(
                pid,
                primary,
                &[
                    family, "route", "add", "default", "via", gateway, "dev", primary, "onlink",
                ],
            )?;
        }
        // A more specific route on a secondary link would otherwise
        // take priority over the primary's default route.
        if !self.via.is_empty() {
            if let Dns::Servers(servers) = &self.dns {
                for server in servers {
                    let family = if server.is_ipv4() { "-4" } else { "-6" };
                    ip(
                        pid,
                        primary,
                        &[
                            family,
                            "route",
                            "replace",
                            &server.to_string(),
                            "dev",
                            primary,
                        ],
                    )?;
                }
            }
        }
        Ok(())
    }
}

fn in_network(pid: i32) -> Command {
    let mut command = Command::new("nsenter");
    command
        .args(["--preserve-credentials", "-U", "-n", "-t"])
        .arg(pid.to_string());
    command
}

fn ip(pid: i32, iface: &str, args: &[&str]) -> Result<Vec<u8>, NetError> {
    let result = in_network(pid)
        .arg("ip")
        .args(args)
        .output()
        .map_err(|source| NetError::Nsenter { source })?;
    if !result.status.success() {
        let reason = String::from_utf8_lossy(&result.stderr);
        return Err(NetError::Route {
            iface: iface.into(),
            operation: args.join(" "),
            reason: reason
                .lines()
                .next()
                .map(str::to_owned)
                .unwrap_or_else(|| result.status.to_string()),
        });
    }
    Ok(result.stdout)
}

fn flush_defaults(pid: i32, family: &str, iface: &str) -> Result<(), NetError> {
    ip(
        pid,
        iface,
        &[family, "route", "flush", "exact", "default", "dev", iface],
    )?;
    Ok(())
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
fn iface_dns(iface: &str) -> Vec<IpAddr> {
    let addresses = |text: &str| -> Vec<IpAddr> {
        text.split(|c: char| c.is_whitespace() || c == '|')
            .filter_map(|s| s.parse().ok())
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
    output(
        "nmcli",
        &[
            "--escape",
            "no",
            "-g",
            "IP4.DNS,IP6.DNS",
            "device",
            "show",
            iface,
        ],
    )
    .map(|o| addresses(&o))
    .unwrap_or_default()
}

fn host_defaults(family: &str, iface: Option<&str>) -> Result<String, NetError> {
    let mut query = vec![family, "route", "show", "default"];
    if let Some(name) = iface {
        query.extend(["dev", name]);
    }
    output("ip", &query).ok_or(NetError::Gateways)
}

/// pasta maps connections to a gateway to host loopback, including
/// port 53. Its DNS forwarder can target the gateway itself. There is
/// one forwarder per family, so keep the remaining servers direct.
fn dns_aliases(opts: &Cli, dns: &mut Dns) -> Result<Vec<(IpAddr, IpAddr)>, NetError> {
    let Dns::Servers(servers) = dns else {
        return Ok(Vec::new());
    };
    let mut aliases = Vec::new();
    if opts.no_map_gw {
        return Ok(aliases);
    }
    for (family, custom, first) in [
        ("-4", &opts.ip_route, FORWARDER),
        ("-6", &opts.ip6_route, FORWARDER6),
    ] {
        if !servers.iter().any(|s| s.is_ipv4() == first.is_ipv4()) {
            continue;
        }
        let gateway = if let Some(address) = custom {
            address.parse().ok()
        } else {
            host_defaults(family, opts.out_if())?
                .lines()
                .find_map(|line| {
                    line.strip_prefix("default via ")?
                        .split_whitespace()
                        .next()?
                        .parse()
                        .ok()
                })
        };
        let Some(gateway) = gateway.filter(|ip| servers.contains(ip)) else {
            continue;
        };
        let mut alias = first;
        while servers.contains(&alias) {
            alias = match alias {
                IpAddr::V4(ip) => IpAddr::V4((u32::from(ip) + 1).into()),
                IpAddr::V6(ip) => IpAddr::V6((u128::from(ip) + 1).into()),
            };
        }
        for server in servers.iter_mut().filter(|s| **s == gateway) {
            *server = alias;
        }
        aliases.push((alias, gateway));
    }
    Ok(aliases)
}

pub fn configure(opts: &Cli, dns: Dns) -> Result<Net, NetError> {
    let via = opts.via_ifs();
    let mut dns = dns;
    if let Some(primary) = opts.out_if() {
        for iface in std::iter::once(primary).chain(via.iter().map(String::as_str)) {
            if iface.contains('/')
                || matches!(iface, "." | "..")
                || !Path::new("/sys/class/net").join(iface).exists()
            {
                return Err(NetError::NoInterface {
                    iface: iface.into(),
                });
            }
        }
        if dns == Dns::Inherit {
            let servers: Vec<_> = iface_dns(primary)
                .into_iter()
                .filter(|ip| {
                    (opts.ipv6 || ip.is_ipv4())
                        && !ip.is_loopback()
                        && !ip.is_unspecified()
                        && !ip.is_multicast()
                })
                .collect();
            dns = if servers.is_empty() {
                warn(format!("no DNS server is known for {primary} (resolvectl, nmcli): names won't resolve inside"));
                Dns::None
            } else {
                Dns::Servers(servers)
            };
        }
    }
    let gateways = [("-4", &opts.ip_route), ("-6", &opts.ip6_route)]
        .into_iter()
        .filter_map(|(family, address)| address.as_ref().map(|value| (family, value.clone())))
        .collect();
    let aliases = dns_aliases(opts, &mut dns)?;
    Ok(Net {
        aliases,
        primary: opts.out_if().map(str::to_owned),
        via,
        ipv6: opts.ipv6,
        no_map_gw: opts.no_map_gw,
        gateways,
        listen: listen_args(&opts.listen()),
        dns,
    })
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
    /// -a usb: the udev event relay, forked by us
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
/// block fd, attach pasta (-n), start the udev event relay (-a usb) and
/// the root server (-a root), set sysctls, release it, write the app's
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
        docker,
        dnd,
        portal,
        unroot,
        data_fds,
        keep,
    } = helpers;
    let Pipes {
        status,
        block,
        resolv,
    } = pipes;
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

    // A long list of servers may exceed the pipe capacity. Start the
    // reader first and close our read end so a failed bwrap breaks the write.
    if let Some(net) = net {
        let mut w = fs::File::from(resolv.write);
        if let Err(error) = w.write_all(net.resolv_conf().as_bytes()) {
            warn(format!("cannot write the sandbox's resolv.conf: {error}"));
        }
    } // closed: bwrap reads the data up to EOF

    // the first status message arrives once the namespaces exist; it also
    // carries namespace inode numbers, so pick the child-pid field specifically.
    // The pipe stays open until bwrap has exited: bwrap writes the app's exit
    // status there too, and a closed read end would kill it with SIGPIPE
    let status_read = fs::File::from(status.read);
    let line = read_line_timeout(&status_read, STATUS_TIMEOUT).unwrap_or_default();
    let child_pid = parse_child_pid(&line).ok_or(NetError::NoChildPid)?;
    started.init = Some(child_pid);

    if let Some(net) = net {
        net.start(child_pid)?;

        // a fresh netns has net.ipv4.ping_group_range empty, and modern ping
        // drops its file caps and only tries unprivileged ICMP datagram
        // sockets, gated by that sysctl; /proc/sys/net follows the writer's
        // netns. Only gid 0 is mapped in the sandbox userns, so "0 0" is the
        // widest legal range
        if !in_network(child_pid)
            .args(["sh", "-c", "echo 0 0 > /proc/sys/net/ipv4/ping_group_range"])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
        {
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
    let _portal_exit_on_drop = portal
        .map(|bridge| bridge.start(&child, child_pid))
        .transpose()?;
    let _dnd_exit_on_drop = dnd.map(|relay| relay.start(child_pid)).transpose()?;
    let _docker_exit_on_drop = docker.map(|s| s.start()).transpose()?;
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
pub(crate) fn read_line_timeout(mut f: &fs::File, timeout: Duration) -> Option<String> {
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
    fn host_forwarding_is_only_for_plain_inheritance() {
        let plain = configure(&Cli::default(), Dns::Inherit).unwrap();
        assert_eq!(plain.resolv_conf(), "nameserver 169.254.1.1\n");
        assert!(plain
            .pasta_args(None, true, false)
            .contains(&"--dns-forward".to_string()));
        let mut opts = Cli::default();
        opts.ipv6 = true;
        opts.no_map_gw = true;
        let net = configure(&opts, Dns::None).unwrap();
        assert!(net.resolv_conf().is_empty());
        for primary in [true, false] {
            let args = net.pasta_args(Some("tun0"), primary, true);
            for pin in ["--outbound-if4", "--outbound-if6"] {
                assert!(args.windows(2).any(|pair| pair == [pin, "tun0"]));
            }
            assert!(args.contains(&"--no-map-gw".into()));
            assert!(!args.contains(&"--dns-forward".into()));
        }
    }

    #[test]
    fn gateway_dns_bypasses_loopback_translation_only_for_dns() {
        let mut opts = Cli::default();
        opts.ip_route = Some("192.0.2.1".into());
        opts.dns = Some("169.254.1.1,192.0.2.1,192.0.2.53".into());
        let net = configure(&opts, opts.dns_policy().unwrap()).unwrap();
        assert_eq!(
            net.resolv_conf(),
            "nameserver 169.254.1.1\nnameserver 169.254.1.2\nnameserver 192.0.2.53\n"
        );
        let args = net.pasta_args(Some("tun0"), true, false);
        assert!(args
            .windows(2)
            .any(|p| p == ["--map-host-loopback", "192.0.2.1"]));
        assert!(args.windows(2).any(|p| p == ["--dns-host", "192.0.2.1"]));
        assert!(args
            .windows(2)
            .any(|p| p == ["--dns-forward", "169.254.1.2"]));
        assert!(!args.contains(&"--dns".to_string()));
        opts.no_map_gw = true;
        let direct = configure(&opts, opts.dns_policy().unwrap()).unwrap();
        assert!(direct.aliases.is_empty());
        assert!(direct.resolv_conf().contains("nameserver 192.0.2.1\n"));
    }

    #[test]
    fn an_unknown_interface_is_named() {
        let unknown = "sandpad-none0";
        let mut opts = Cli::default();
        opts.net_ifs = vec!["lo".into(), unknown.into()];
        assert!(
            matches!(configure(&opts,Dns::None), Err(NetError::NoInterface {iface}) if iface == unknown)
        );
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
