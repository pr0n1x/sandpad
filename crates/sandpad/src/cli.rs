//! Clap argument parsing and conversion to sandbox options. Options stop at
//! the app so its arguments pass through verbatim.

use crate::util::{absolute, realpath_e, realpath_m};
use clap::{error::ErrorKind, CommandFactory, FromArgMatches, Parser};
use percent_encoding::percent_decode_str;
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[error(transparent)]
    Arguments(#[from] clap::Error),
    /// A -w/-W/-r directory that doesn't exist.
    #[error("bind dir not found: {dir}")]
    BindNotFound { dir: String },
}

impl CliError {
    /// Options that are each fine but not together.
    fn conflict(message: &str) -> CliError {
        CliError::Arguments(Cli::command().error(ErrorKind::ArgumentConflict, message))
    }

    /// Usage errors exit with 2, bad paths with 1, help and version with 0.
    pub fn exit_status_code(&self) -> i32 {
        match self {
            CliError::Arguments(error) => error.exit_code(),
            CliError::BindNotFound { .. } => 1,
        }
    }
}

/// The command line, as typed: nothing in it is resolved against the
/// filesystem, so a launcher whose directory is gone still reads (sandpad-ui
/// edits them). Options that stand by themselves are read as fields; what
/// several of them say together (-i and -d, repeated -n and -l, -x and
/// -a x11) and what needs the filesystem (binds, paths) through the methods.
/// [`Cli::to_args`] writes it back.
/// Help is wrapped by hand: `-h` descriptions fit an 80-column terminal next
/// to the option column, `--help` paragraphs fit under its indent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Parser)]
#[command(
    name = "sandpad",
    version,
    term_width = 80,
    override_usage = "sandpad [OPTIONS] APP [ARGS]...
       sandpad [OPTIONS] --save-profile NAME
       sandpad [-b NAME|DIR] --reset-system",
    about = "Run an app inside strict bubblewrap isolation",
    long_about = "Run an app inside strict bubblewrap isolation: own namespaces, no network,
read-only system, a private home and opt-in desktop access.
Everything the app keeps lives in its box, ~/sandpad/<name>/, laid out
like the root filesystem:
  home/$USER              bound as $HOME
  usr/ etc/ opt/ var/     the app's changes to the system, once a --root
                          run created them (fuse-overlayfs layers over
                          the host's dirs; a box without them sees the
                          host's system read-only)
See README.md for details.",
    after_help = "Options stop at the app: everything after it is passed through verbatim.",
    args_override_self = true
)]
pub struct Cli {
    /// Use an application ID or local desktop entry
    #[arg(
        long,
        value_name = "ID|FILE",
        long_help = "Use an application ID, local .desktop path or file URI.
Use --app-id %k in the launcher's Exec line. The ID is used by
screencast, screenshot, colorpick and mediactl. This grants no
access to the file or the host session bus."
    )]
    pub app_id: Option<String>,

    /// Use NAME from ~/sandpad/profile.toml
    #[arg(short = 'p', long, value_name = "NAME", value_parser = profile_name)]
    pub profile: Option<String>,

    /// Confirm and save these options, then exit
    #[arg(long, value_name = "NAME", value_parser = profile_name, conflicts_with = "reset")]
    pub save_profile: Option<String>,

    /// Set an app variable, repeatable
    #[arg(
        short = 'e',
        long = "env",
        value_name = "NAME=VALUE",
        value_parser = assignment,
        long_help = "Set a variable for the app. Repeat for more variables.
The last value for each name wins, including over a profile.
Use NAME= for an empty value. Arguments and saved settings
can expose values, so keep secrets out of them."
    )]
    assignments: Vec<(String, String)>,

    /// Effective command environment overrides, independent of sandbox identity.
    #[arg(skip)]
    pub env: BTreeMap<String, String>,

    /// Keep the terminal session, for job control
    #[arg(
        short = 'i',
        long,
        long_help = "Keep the terminal session for job control, like 'docker run -i'
(drops bwrap's --new-session). Not with -d."
    )]
    pub interactive: bool,

    /// A sandbox of its own, never joined
    #[arg(
        short = 's',
        long,
        long_help = "A sandbox of its own, never joined. By default a run whose box
and options match a sandbox already running joins it, like
'docker exec': the command shares that sandbox's processes, /tmp,
IPC and network, and ends with it."
    )]
    pub separate: bool,

    /// Join the sandbox named ID, or start it
    #[arg(
        short = 'z',
        long,
        value_name = "ID",
        long_help = "The sandbox named ID: joined if it is running, started under that
name otherwise. A later run with the same ID must give the same
options: with other ones it stops, reporting the difference."
    )]
    pub zygote: Option<String>,

    /// Keep the sandbox until its last command exits
    #[arg(
        short = 'Z',
        long,
        long_help = "Keep the sandbox until its last command exits: a daemon holds it,
the first run joins it like the later ones, and each returns when
its own command does. Without it the sandbox ends with its first
app, taking the joined commands along."
    )]
    pub daemon: bool,

    /// Start the app off the terminal and return at once
    #[arg(
        short = 'd',
        long,
        long_help = "Start the app in the sandbox and return at once: it runs there on
its own, off the terminal, with no input or output, and counts as
a run for as long as it lives. For a sandbox that is running, or
with -Z one that is started for it. Not with -i."
    )]
    pub detach: bool,

    /// Bind DIR read-write at its real path; repeatable
    #[arg(short = 'w', long = "bind", value_name = "DIR")]
    bind_dirs: Vec<String>,

    /// Like -w, and start the app there
    #[arg(
        short = 'W',
        long = "workdir",
        value_name = "DIR",
        long_help = "Bind DIR read-write at its real path and start the app there (in
the last one if repeated)."
    )]
    workdir_dirs: Vec<String>,

    /// Bind DIR read-only at its real path; repeatable
    #[arg(short = 'r', long = "ro-bind", value_name = "DIR")]
    ro_bind_dirs: Vec<String>,

    /// -w/-W/-r in the order given, which clap keeps apart; set by `parse`
    #[arg(skip)]
    pub bind_args: Vec<BindArg>,

    /// Start the app in DIR (overrides -W's)
    #[arg(short = 'c', long, value_name = "DIR")]
    pub chdir: Option<String>,

    /// Use the box ~/sandpad/NAME, or DIR
    #[arg(
        short = 'b',
        long = "box",
        value_name = "NAME|DIR",
        long_help = "Use the box ~/sandpad/NAME, or the directory DIR (default: the
shared box ~/sandpad/default)."
    )]
    pub box_: Option<String>,

    /// Outbound networking via pasta; -n=IFACE pins it
    #[arg(
        short = 'n',
        long = "net",
        value_name = "IFACE",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "",
        long_help = "Outbound networking via pasta (rootless NAT). With an attached
IFACE (-n=enp39s0 / --net=enp39s0) traffic is pinned to that
interface, bypassing e.g. a WireGuard default route; further
-n=IFACE (-n=enp39s0 -n=tun0) add the routes of those interfaces,
e.g. a VPN's subnets. IFACE comes after '=' only: a bare -n never
takes the next argument."
    )]
    pub net_ifs: Vec<String>,

    /// With -n: also enable IPv6 (default: IPv4 only)
    #[arg(short = '6', long)]
    pub ipv6: bool,

    /// Time zone, e.g. Europe/Berlin
    #[arg(long, visible_alias = "tz", value_name = "ZONE")]
    pub timezone: Option<String>,

    /// Private machine ID, or random per sandbox
    #[arg(
        long,
        value_name = "ID",
        long_help = "Set the sandbox machine ID to 32 hexadecimal digits (not all
zero) or 'random' for a fresh ID per sandbox. Joined commands
see the same ID. Omit to keep the system files as they are."
    )]
    pub machine_id: Option<String>,

    /// IPv4 default gateway on the first -n=IFACE
    #[arg(long, value_name = "GATEWAY")]
    pub ip_route: Option<String>,

    /// IPv6 default gateway on the first -n=IFACE (-6)
    #[arg(long, value_name = "GATEWAY")]
    pub ip6_route: Option<String>,

    /// With -n: inherit, none or comma-separated IPs
    #[arg(long, value_name = "MODE")]
    pub dns: Option<String>,

    /// With -n: disable gateway to host loopback mapping
    #[arg(long)]
    pub no_map_gw: bool,

    /// With -n: ports to forward: auto, none or PORTS
    #[arg(
        short = 'l',
        long = "listen",
        value_name = "SPEC",
        value_parser = listen_spec,
        long_help = "With -n: which ports the app may listen on, as seen from the host;
repeatable. SPEC is one of
  auto     every port the app binds, on all of the host's
           addresses (the default)
  none     no ports
  PORTS    only these, on the host's 127.0.0.1: 8080, 8000-8010,
           80,443, 8080:80 (host port 8080 to the app's 80),
           8000-8010:9000-9010, 8000-8100,~8050 (all but 8050);
           TCP, or UDP with a /udp suffix (5353/udp)"
    )]
    pub listen_specs: Vec<ListenSpec>,

    /// Pass the X11 socket and auth cookie through
    #[arg(
        short = 'x',
        long = "x11",
        long_help = "Pass the X11 socket and auth cookie through, for X11-only apps
(weakens isolation: X clients can snoop each other)."
    )]
    pub x11_flag: bool,

    /// Grant access to devices and host services
    #[arg(
        short = 'a',
        long = "allow",
        value_name = "LIST",
        value_enum,
        value_delimiter = ',',
        hide_possible_values = true,
        long_help = "Grant extra access to host resources, comma-separated; repeatable.
Known permissions:
  desktop  wayland, gpu, audio and appearance together
  wayland  host Wayland display
  gpu      graphics devices under /dev/dri
  audio    PipeWire and PulseAudio sockets
  appearance  read-only host toolkit settings, themes and icons
  camera   the webcam(s): /dev/video* and /dev/media*
  usb      USB and HID devices: the whole host /dev, live, and
           udev hot-plug events relayed in
  x11      same as -x
  root     sudo, pkexec and su inside ask you, on the host,
           whether the command may run as root in the sandbox (a
           dialog per request); root means the box's own system
           layer, never the host
  mediactl  let the desktop play and pause sandbox media via MPRIS
  colorpick  pick a color through the desktop portal
  screenshot  interactive screenshots and color picking
  screenshot:noninteractive  also accept non-interactive requests
  screencast  share a screen or window through the desktop portal
  screencast:persistent  allow restoration across sandbox restarts
  dndwhost  translate file drops through a Wayland relay
  docker   Docker API proxy with box bind paths. Trusted apps only,
           the daemon can control the host. Automatic for the
           system Docker CLI launched directly."
    )]
    pub permissions: Vec<Permission>,

    /// Run as root inside, on the box's own system layer
    #[arg(
        long,
        long_help = "Run as root inside: uid 0 in the sandbox is your own uid outside,
so it grants no host privileges; files it creates are yours. Gives
the box a system layer (/usr, /etc, /opt, /var writable, changes
kept in the box, never reaching the host) that shows every system
file as root's, so installers can change anything readable; e.g.
'sandpad --root -b mybox dpkg -i x.deb'."
    )]
    pub root: bool,

    /// Show PATH's files as copies owned by you
    #[arg(
        long,
        value_name = "PATH",
        long_help = "Show the file PATH, or the files in the directory PATH, as copies
owned by you; repeatable. Root's files read as nobody's in the
sandbox, and some programs refuse a config that neither root nor
the caller owns. (ssh's /etc/ssh/ssh_config.d is done by itself;
not needed under --root.)"
    )]
    pub own: Vec<String>,

    /// A sandbox for snap programs
    #[arg(
        long,
        long_help = "A sandbox for snap programs: /snap bound read-only and new user
namespaces forbidden (snap builds crash where they can be
created). On by itself for an app under /snap; give it to the
other runs of the sandbox to have them join it."
    )]
    pub snap: bool,

    /// Reset the box's system to the host's
    #[arg(
        long = "reset-system",
        long_help = "Reset the box's system to the host's, keeping its home: removes
the system layer (usr/ etc/ opt/ var/ and the overlay's scratch
dirs). Refused while a sandbox runs on the box."
    )]
    pub reset: bool,

    /// The app and its arguments, passed through verbatim
    #[arg(
        value_name = "APP",
        num_args = 1..,
        trailing_var_arg = true,
        long_help = "The app and its arguments, passed through verbatim. Put -- before
an app whose name starts with '-'."
    )]
    pub cmd: Vec<String>,
}

/// -a NAME[,NAME...]: named grants of host resources, so new ones don't each
/// need an option letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Permission {
    Camera,
    Usb,
    X11,
    /// sudo/pkexec shims and the root service, asking the host
    Root,
    Docker,
    Desktop,
    Wayland,
    Gpu,
    Audio,
    Appearance,
    Dndwhost,
    Mediactl,
    Colorpick,
    Screenshot,
    #[value(name = "screenshot:noninteractive")]
    ScreenshotNoninteractive,
    Screencast,
    #[value(name = "screencast:persistent")]
    ScreencastPersistent,
}

impl Permission {
    /// The spelling accepted by --allow, also used in the launcher editor.
    pub fn name(self) -> String {
        clap::ValueEnum::to_possible_value(&self)
            .expect("all permissions have a CLI spelling")
            .get_name()
            .to_owned()
    }

    fn implies(self) -> &'static [Self] {
        use Permission::*;
        match self {
            Desktop => &[Wayland, Gpu, Audio, Appearance],
            Dndwhost => &[Wayland],
            ScreenshotNoninteractive => &[Screenshot],
            Screenshot => &[Colorpick],
            ScreencastPersistent => &[Screencast],
            _ => &[],
        }
    }

    /// Whether this selection grants the requested access directly or transitively.
    pub fn grants(self, requested: Self) -> bool {
        self == requested || self.implies().iter().any(|grant| grant.grants(requested))
    }
}

/// One -l: `auto` and `none` replace what came before, port specs add up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListenSpec {
    Auto,
    None,
    /// in pasta's port syntax
    Tcp(String),
    Udp(String),
}

impl std::str::FromStr for ListenSpec {
    type Err = String;

    fn from_str(spec: &str) -> Result<ListenSpec, String> {
        match spec {
            "auto" => Ok(ListenSpec::Auto),
            "none" => Ok(ListenSpec::None),
            _ => {
                let (ports, udp) = match spec.strip_suffix("/udp") {
                    Some(p) => (p, true),
                    None => (spec.strip_suffix("/tcp").unwrap_or(spec), false),
                };
                if !valid_ports(ports) {
                    return Err(
                        "auto, none, or ports like 8080, 8000-8010, 8080:80, 80,443, 5353/udp"
                            .into(),
                    );
                }
                Ok(if udp {
                    ListenSpec::Udp(ports.into())
                } else {
                    ListenSpec::Tcp(ports.into())
                })
            }
        }
    }
}

impl std::fmt::Display for ListenSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            ListenSpec::Auto => f.write_str("auto"),
            ListenSpec::None => f.write_str("none"),
            ListenSpec::Tcp(ports) => f.write_str(ports),
            ListenSpec::Udp(ports) => write!(f, "{ports}/udp"),
        }
    }
}

/// The filename stem shared by the launcher and the desktop editor.
pub fn valid_desktop_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with(['.', '-'])
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c))
}

fn application_id(location: &str) -> Option<String> {
    if !location.ends_with(".desktop") && valid_desktop_id(location) {
        return Some(location.to_owned());
    }
    let name = location.rsplit('/').next()?;
    let name = match location.split_once(':') {
        Some((scheme, path)) if scheme.eq_ignore_ascii_case("file") => {
            if !path.starts_with('/') || path.contains(['?', '#']) {
                return None;
            }
            if let Some(authority) = path.strip_prefix("//") {
                let (host, _) = authority.split_once('/')?;
                if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
                    return None;
                }
            }
            // Decode only the last segment so an escaped slash cannot change the ID.
            percent_decode_str(name).decode_utf8().ok()?
        }
        Some((scheme, _)) if !scheme.contains('/') => return None,
        _ => name.into(),
    };
    let id = name.strip_suffix(".desktop")?;
    valid_desktop_id(id).then(|| id.to_owned())
}

fn assignment(text: &str) -> Result<(String, String), &'static str> {
    let (name, value) = text.split_once('=').ok_or("expected NAME=VALUE")?;
    let mut bytes = name.bytes();
    if !bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        || !bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err("expected a variable name matching [A-Za-z_][A-Za-z0-9_]*");
    }
    if value.contains('\0') {
        return Err("environment values cannot contain NUL");
    }
    Ok((name.into(), value.into()))
}

fn profile_name(name: &str) -> Result<String, String> {
    if name.trim().is_empty() || name.contains(char::is_control) {
        return Err("expected a nonblank profile name without control characters".into());
    }
    Ok(name.into())
}

fn listen_spec(spec: &str) -> Result<ListenSpec, String> {
    spec.parse()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindKind {
    /// -w: read-write
    Rw,
    /// -r: read-only
    Ro,
    /// -W: read-write, and the app starts there
    Workdir,
}

impl BindKind {
    pub const ALL: [BindKind; 3] = [BindKind::Rw, BindKind::Ro, BindKind::Workdir];

    pub fn flag(self) -> &'static str {
        match self {
            BindKind::Rw => "-w",
            BindKind::Ro => "-r",
            BindKind::Workdir => "-W",
        }
    }
}

/// A -w/-W/-r as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindArg {
    pub kind: BindKind,
    pub dir: String,
}

/// How the sandbox selects upstream resolvers.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Dns {
    Inherit,
    None,
    Servers(Vec<IpAddr>),
}

/// The name of the default policy on the command line.
const INHERIT: &str = "inherit";

/// Keep the request in profiles and sandbox keys so joins reuse the owner's ID.
pub(crate) const RANDOM_MACHINE_ID: &str = "random";

/// A Linux machine ID encodes 128 bits as two hex digits per byte.
const MACHINE_ID_DIGITS: usize = 32;

impl Cli {
    pub(crate) fn validate(&self) -> Result<(), CliError> {
        self.validate_network()?;
        if let (Some(zone), Some(tz)) = (&self.timezone, self.env.get("TZ")) {
            if zone != tz {
                return Err(CliError::conflict("--env TZ must agree with --timezone"));
            }
        }
        if self.interactive && self.detach {
            return Err(CliError::conflict(
                "--detach leaves the app no terminal: not with -i",
            ));
        }
        if !self.listen_specs.is_empty()
            && self.listen() != Listen::Auto
            && !self.net()
            && self.profile.is_none()
        {
            return Err(CliError::conflict("-l/--listen needs -n"));
        }
        Ok(())
    }

    /// The caller supplies the command and any one-off actions.
    pub(crate) fn inherit(&mut self, defaults: Cli) {
        for (name, value) in defaults.env {
            self.env.entry(name).or_insert(value);
        }
        self.app_id = self.app_id.take().or(defaults.app_id);
        self.box_ = self.box_.take().or(defaults.box_);
        self.zygote = self.zygote.take().or(defaults.zygote);
        self.chdir = self.chdir.take().or(defaults.chdir);
        self.timezone = self.timezone.take().or(defaults.timezone);
        self.machine_id = self.machine_id.take().or(defaults.machine_id);
        self.ip_route = self.ip_route.take().or(defaults.ip_route);
        self.ip6_route = self.ip6_route.take().or(defaults.ip6_route);
        self.dns = self.dns.take().or(defaults.dns);
        self.separate |= defaults.separate;
        self.daemon |= defaults.daemon;
        self.ipv6 |= defaults.ipv6;
        self.no_map_gw |= defaults.no_map_gw;
        self.root |= defaults.root;
        self.snap |= defaults.snap;
        if !self.interactive && !self.detach {
            self.interactive = defaults.interactive;
            self.detach = defaults.detach;
        }
        if !self.x11_flag && self.permissions.is_empty() {
            self.permissions = defaults.permissions;
            self.x11_flag = defaults.x11_flag;
        }
        if self.net_ifs.is_empty() {
            self.net_ifs = defaults.net_ifs;
        }
        if self.listen_specs.is_empty() {
            self.listen_specs = defaults.listen_specs;
        }
        if self.bind_args.is_empty() {
            self.bind_args = defaults.bind_args;
        }
        if self.own.is_empty() {
            self.own = defaults.own;
        }
    }

    pub(crate) fn dns_policy(&self) -> Result<Dns, CliError> {
        match self.dns.as_deref().unwrap_or(INHERIT) {
            INHERIT => Ok(Dns::Inherit),
            "none" => Ok(Dns::None),
            list => {
                let mut servers = Vec::new();
                for address in list.split(',') {
                    let ip = address.parse::<IpAddr>().map_err(|_| CliError::conflict(
                        &format!("--dns: invalid server '{address}' (expected inherit, none or IP addresses)")
                    ))?;
                    if ip.is_ipv6() && !self.ipv6 && self.profile.is_none() {
                        return Err(CliError::conflict("--dns with an IPv6 server needs -6"));
                    }
                    servers.push(ip);
                }
                Ok(Dns::Servers(servers))
            }
        }
    }

    /// Check the draft as well as a parsed command before using network options.
    pub fn validate_network(&self) -> Result<(), CliError> {
        if self.ip6_route.is_some() && !self.ipv6 && self.profile.is_none() {
            return Err(CliError::conflict("--ip6-route needs -6"));
        }
        if (self.ip_route.is_some() || self.ip6_route.is_some())
            && self.out_if().is_none()
            && self.profile.is_none()
        {
            return Err(CliError::conflict(
                "--ip-route and --ip6-route need -n=IFACE",
            ));
        }
        if let Some(ip) = &self.ip_route {
            if ip.parse::<Ipv4Addr>().is_err() {
                return Err(CliError::conflict(&format!(
                    "--ip-route: invalid IPv4 gateway '{ip}'"
                )));
            }
        }
        if let Some(ip) = &self.ip6_route {
            if ip.parse::<Ipv6Addr>().is_err() {
                return Err(CliError::conflict(&format!(
                    "--ip6-route: invalid IPv6 gateway '{ip}'"
                )));
            }
        }
        if self.profile.is_none() && !self.net() && (self.no_map_gw || self.dns.is_some()) {
            return Err(CliError::conflict("--dns and --no-map-gw need -n"));
        }
        self.dns_policy()?;
        Ok(())
    }

    /// Check the machine ID in a launcher draft or parsed profile before use.
    pub fn validate_machine_id(&self) -> Result<(), CliError> {
        if let Some(id) = &self.machine_id {
            if id != RANDOM_MACHINE_ID
                && (id.len() != MACHINE_ID_DIGITS
                    || !id.bytes().all(|b| b.is_ascii_hexdigit())
                    || id.bytes().all(|b| b == b'0'))
            {
                return Err(CliError::Arguments(Cli::command().error(
                    ErrorKind::ValueValidation,
                    "--machine-id expects 'random' or 32 hexadecimal digits (not all zero)",
                )));
            }
        }
        Ok(())
    }

    pub(crate) fn sandbox_options(&self) -> impl Iterator<Item = (&'static str, &str)> {
        [
            ("--timezone", self.timezone.as_deref()),
            ("--machine-id", self.machine_id.as_deref()),
            ("--ip-route", self.ip_route.as_deref()),
            ("--ip6-route", self.ip6_route.as_deref()),
            (
                "--dns",
                self.dns
                    .as_deref()
                    .filter(|value| *value != INHERIT || self.profile.is_some()),
            ),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.map(|value| (name, value)))
    }

    /// -i, --detach, or neither
    pub fn joining(&self) -> Joining {
        if self.interactive {
            Joining::Interactive
        } else if self.detach {
            Joining::Detached
        } else {
            Joining::Attached
        }
    }

    /// -w/-W/-r resolved, in the order given: it matters where they overlap
    pub fn binds(&self) -> Result<Vec<Bind>, CliError> {
        self.bind_args
            .iter()
            .map(|b| bind(b.kind == BindKind::Ro, &b.dir))
            .collect()
    }

    /// Where the app starts: -c, which need not exist outside, or else the
    /// last -W
    pub fn start_dir(&self) -> Option<PathBuf> {
        if let Some(dir) = &self.chdir {
            return Some(realpath_m(&PathBuf::from(dir)));
        }
        let workdir = self
            .bind_args
            .iter()
            .rfind(|b| b.kind == BindKind::Workdir)?;
        realpath_e(&PathBuf::from(&workdir.dir)).ok()
    }

    /// Resolve after profile selection and desktop field expansion. The
    /// entry's own filename identifies the launcher even for a symlink.
    pub fn app_id(&self) -> Result<Option<String>, CliError> {
        self.app_id
            .as_deref()
            .map(|location| {
                application_id(location).ok_or_else(|| {
                    CliError::Arguments(Cli::command().error(
                        ErrorKind::ValueValidation,
                        "--app-id expects an application ID, local .desktop path or file URI",
                    ))
                })
            })
            .transpose()
    }

    /// --own PATH: paths of the sandbox, absolute
    pub fn own(&self) -> Vec<PathBuf> {
        self.own
            .iter()
            .map(|path| absolute(&PathBuf::from(path)))
            .collect()
    }

    /// -n, with an interface or without
    pub fn net(&self) -> bool {
        !self.net_ifs.is_empty()
    }

    /// The -n=IFACE interfaces, each once; a bare -n adds nothing
    pub(crate) fn ifaces(&self) -> Vec<&str> {
        let mut ifaces: Vec<&str> = Vec::new();
        for iface in &self.net_ifs {
            if !iface.is_empty() && !ifaces.contains(&iface.as_str()) {
                ifaces.push(iface);
            }
        }
        ifaces
    }

    /// The first -n=IFACE: it carries the default route
    pub fn out_if(&self) -> Option<&str> {
        self.ifaces().first().copied()
    }

    /// Further -n=IFACE: interfaces whose own routes are reachable as well
    pub fn via_ifs(&self) -> Vec<String> {
        self.ifaces()
            .iter()
            .skip(1)
            .map(|i| i.to_string())
            .collect()
    }

    /// -l: which of the sandbox's ports the host forwards in
    pub fn listen(&self) -> Listen {
        let mut listen = Listen::Auto;
        for spec in &self.listen_specs {
            let (ports, is_udp) = match spec {
                ListenSpec::Auto => {
                    listen = Listen::Auto;
                    continue;
                }
                ListenSpec::None => {
                    listen = Listen::None;
                    continue;
                }
                ListenSpec::Tcp(ports) => (ports, false),
                ListenSpec::Udp(ports) => (ports, true),
            };
            if !matches!(listen, Listen::Ports { .. }) {
                listen = Listen::Ports {
                    tcp: Vec::new(),
                    udp: Vec::new(),
                };
            }
            if let Listen::Ports { tcp, udp } = &mut listen {
                if is_udp { udp } else { tcp }.push(ports.clone());
            }
        }
        listen
    }

    /// Effective access after applying permission implications and the X11 shortcut.
    pub fn permits(&self, permission: Permission) -> bool {
        (permission == Permission::X11 && self.x11_flag)
            || self
                .permissions
                .iter()
                .any(|grant| grant.grants(permission))
    }

    /// -x or -a x11
    pub fn x11(&self) -> bool {
        self.permits(Permission::X11)
    }

    pub fn camera(&self) -> bool {
        self.permits(Permission::Camera)
    }

    pub fn colorpick(&self) -> bool {
        self.permits(Permission::Colorpick)
    }

    pub fn screenshot(&self) -> bool {
        self.permits(Permission::Screenshot)
    }

    pub fn noninteractive(&self) -> bool {
        self.permits(Permission::ScreenshotNoninteractive)
    }

    pub fn screencast(&self) -> bool {
        self.permits(Permission::Screencast)
    }

    pub fn persistent_screencast(&self) -> bool {
        self.permits(Permission::ScreencastPersistent)
    }

    pub(crate) fn portal(&self) -> bool {
        self.colorpick() || self.screencast()
    }

    fn screencast_grant(&self) -> Option<&'static str> {
        if self.persistent_screencast() {
            Some("screencast:persistent")
        } else {
            self.screencast().then_some("screencast")
        }
    }

    pub(crate) fn portal_grants(&self) -> impl Iterator<Item = &'static str> {
        self.capture_grant()
            .into_iter()
            .chain(self.screencast_grant())
    }

    fn capture_grant(&self) -> Option<&'static str> {
        if self.noninteractive() {
            Some("screenshot:noninteractive")
        } else if self.screenshot() {
            Some("screenshot")
        } else {
            self.colorpick().then_some("colorpick")
        }
    }

    pub fn mediactl(&self) -> bool {
        self.permits(Permission::Mediactl)
    }

    pub fn dndwhost(&self) -> bool {
        self.permits(Permission::Dndwhost)
    }

    pub fn docker(&self) -> bool {
        self.permits(Permission::Docker)
    }

    pub fn usb(&self) -> bool {
        self.permits(Permission::Usb)
    }

    /// -a root: sudo/pkexec shims and the root service, asking the host
    pub fn askroot(&self) -> bool {
        self.permits(Permission::Root)
    }

    /// Grants other than X11, which has a dedicated CLI switch.
    pub(crate) fn grants(&self) -> Vec<&'static str> {
        [
            (self.permissions.contains(&Permission::Desktop), "desktop"),
            (self.permissions.contains(&Permission::Wayland), "wayland"),
            (self.permissions.contains(&Permission::Gpu), "gpu"),
            (self.permissions.contains(&Permission::Audio), "audio"),
            (
                self.permissions.contains(&Permission::Appearance),
                "appearance",
            ),
            (self.camera(), "camera"),
            (self.usb(), "usb"),
            (self.askroot(), "root"),
            (self.docker(), "docker"),
            (self.dndwhost(), "dndwhost"),
            (self.mediactl(), "mediactl"),
        ]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .chain(self.portal_grants())
        .collect()
    }

    /// The options as arguments, in a fixed order, without the app:
    /// `parse` reads them back to the same thing.
    pub fn to_args(&self) -> Vec<String> {
        let mut a: Vec<String> = Vec::new();
        // Keep a value starting with '-' attached so it cannot become
        // another option when a saved profile or launcher is parsed.
        let pair = |args: &mut Vec<String>, flag: &str, value: &str| {
            if value.starts_with('-') {
                args.push(format!("{flag}={value}"));
            } else {
                args.extend([flag.into(), value.into()]);
            }
        };
        if let Some(id) = &self.app_id {
            pair(&mut a, "--app-id", id);
        }
        if let Some(name) = &self.profile {
            pair(&mut a, "-p", name);
        }
        if let Some(name) = &self.save_profile {
            pair(&mut a, "--save-profile", name);
        }
        for (name, value) in &self.env {
            pair(&mut a, "-e", &format!("{name}={value}"));
        }
        for (on, option) in [
            (self.joining() == Joining::Interactive, "-i"),
            (self.separate, "-s"),
            (self.joining() == Joining::Detached, "-d"),
        ] {
            if on {
                a.push(option.into());
            }
        }
        if let Some(zygote) = &self.zygote {
            pair(&mut a, "-z", zygote);
        }
        if self.daemon {
            a.push("-Z".into());
        }
        if let Some(name) = &self.box_ {
            pair(&mut a, "-b", name);
        }
        if self.net() {
            let ifaces = self.ifaces();
            if ifaces.is_empty() {
                a.push("-n".into());
            }
            a.extend(ifaces.iter().map(|iface| format!("-n={iface}")));
        }
        if self.ipv6 {
            a.push("-6".into());
        }
        for (name, value) in self.sandbox_options() {
            pair(&mut a, name, value);
        }
        if self.no_map_gw {
            a.push("--no-map-gw".into());
        }
        for spec in &self.listen_specs {
            a.extend(["-l".into(), spec.to_string()]);
        }
        if self.x11() {
            a.push("-x".into());
        }
        let grants = self.grants();
        if !grants.is_empty() {
            a.push(format!("-a={}", grants.join(",")));
        }
        for (on, option) in [
            (self.root, "--root"),
            (self.snap, "--snap"),
            (self.reset, "--reset-system"),
        ] {
            if on {
                a.push(option.into());
            }
        }
        for path in &self.own {
            pair(&mut a, "--own", path);
        }
        for b in &self.bind_args {
            pair(&mut a, b.kind.flag(), &b.dir);
        }
        if let Some(dir) = &self.chdir {
            pair(&mut a, "-c", dir);
        }
        a
    }
}

/// A -w/-W/-r bind: DIR's real path, bound at itself; if DIR was given
/// through a symlink, that symlink is recreated inside so the path as
/// given keeps working.
#[derive(Debug, Clone)]
pub struct Bind {
    pub ro: bool,
    pub real: PathBuf,
    pub symlink_from: Option<PathBuf>,
}

/// -l: which of the sandbox's ports the host forwards in.
#[derive(Debug, Default, Clone, PartialEq)]
pub enum Listen {
    /// whatever the app binds, on every host address (pasta's default)
    #[default]
    Auto,
    None,
    /// only these, on the host's loopback; in pasta's port syntax
    Ports {
        tcp: Vec<String>,
        udp: Vec<String>,
    },
}

/// How a run stands to its command: -i, --detach, or neither.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Joining {
    /// waits for the command and returns its status; the command is in a
    /// session of its own, off the terminal's job control
    #[default]
    Attached,
    /// -i: the same, the command keeping the terminal session
    Interactive,
    /// --detach: the command on its own in the sandbox, this run not waiting
    Detached,
}

fn bind(ro: bool, dir: &str) -> Result<Bind, CliError> {
    let given = PathBuf::from(dir);
    let real = realpath_e(&given).map_err(|_| CliError::BindNotFound { dir: dir.into() })?;
    let orig = absolute(&given);
    Ok(Bind {
        ro,
        real: real.clone(),
        symlink_from: (orig != real).then_some(orig),
    })
}

pub fn parse(args: Vec<String>) -> Result<Cli, CliError> {
    let cli = parse_options(args)?;
    if cli.cmd.is_empty() && !cli.reset && cli.save_profile.is_none() {
        return Err(CliError::Arguments(Cli::command().error(
            ErrorKind::MissingRequiredArgument,
            "an application is required",
        )));
    }
    cli.validate()?;
    Ok(cli)
}

/// Parse the saved options without requiring an application or looking
/// up a profile. Only the combined settings must satisfy dependencies.
pub(crate) fn parse_options(args: Vec<String>) -> Result<Cli, CliError> {
    let matches = Cli::command()
        .try_get_matches_from(std::iter::once("sandpad".to_string()).chain(args))
        .map_err(CliError::Arguments)?;
    let mut cli = Cli::from_arg_matches(&matches).map_err(CliError::Arguments)?;
    cli.validate_machine_id()?;
    if let Some(id) = &mut cli.machine_id {
        id.make_ascii_lowercase();
    }
    cli.env.extend(cli.assignments.drain(..));
    // Clap keeps each kind of bind by itself: put them back in the order
    // given.
    let mut binds = Vec::new();
    for (name, kind, dirs) in [
        (
            "bind_dirs",
            BindKind::Rw,
            std::mem::take(&mut cli.bind_dirs),
        ),
        (
            "workdir_dirs",
            BindKind::Workdir,
            std::mem::take(&mut cli.workdir_dirs),
        ),
        (
            "ro_bind_dirs",
            BindKind::Ro,
            std::mem::take(&mut cli.ro_bind_dirs),
        ),
    ] {
        if let Some(indices) = matches.indices_of(name) {
            binds.extend(indices.zip(dirs).map(|(index, dir)| (index, kind, dir)));
        }
    }
    binds.sort_by_key(|(index, _, _)| *index);
    cli.bind_args = binds
        .into_iter()
        .map(|(_, kind, dir)| BindArg { kind, dir })
        .collect();
    Ok(cli)
}

/// A comma-separated list of PORT, FIRST-LAST, either with :TARGET of the
/// same length, and ~exclusions — pasta's syntax, minus the bind address.
/// Exclusions alone would mean "every other port", so one inclusion is needed.
fn valid_ports(spec: &str) -> bool {
    // FIRST[-LAST] within 1..=65535; its length
    fn range(r: &str) -> Option<u32> {
        let (a, b) = r.split_once('-').unwrap_or((r, r));
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
        if !digits(a) || !digits(b) {
            return None;
        }
        let (a, b): (u32, u32) = (a.parse().ok()?, b.parse().ok()?);
        (1 <= a && a <= b && b <= 65535).then(|| b - a + 1)
    }
    let mut included = false;
    spec.split(',').all(|part| {
        if let Some(excluded) = part.strip_prefix('~') {
            return range(excluded).is_some();
        }
        included = true;
        match part.split_once(':') {
            Some((host, inside)) => range(host).is_some() && range(host) == range(inside),
            None => range(part).is_some(),
        }
    }) && included
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn parse_ok(args: &[&str]) -> Cli {
        parse(args.iter().map(|s| s.to_string()).collect()).expect("parses")
    }

    fn parse_err(args: &[&str]) -> CliError {
        parse(args.iter().map(|s| s.to_string()).collect()).expect_err("fails")
    }

    use crate::util::scratch;

    #[test]
    fn machine_id_normalizes_hex_and_overrides_a_profile() {
        let upper = "0123456789ABCDEF0123456789ABCDEF";
        let lower = "0123456789abcdef0123456789abcdef";
        let mut opts = parse_ok(&["--machine-id", upper, "-p", "work", "app"]);
        opts.inherit(parse_ok(&["--machine-id=random", "app"]));
        assert_eq!(opts.machine_id.as_deref(), Some(lower));
        assert!(opts
            .sandbox_options()
            .any(|pair| pair == ("--machine-id", lower)));
        for id in [
            "",
            "abc",
            "00000000000000000000000000000000",
            "0123456789abcdef0123456789abcdeg",
            "0123456789abcdef0123456789abcdef0",
        ] {
            let error = parse_err(&["--machine-id", id, "--save-profile", "bad"]);
            assert_eq!(error.exit_status_code(), 2);
            assert!(error.to_string().contains("--machine-id"));
        }
    }

    #[test]
    fn application_identity_accepts_ids_and_local_desktop_entries() {
        for location in [
            "org.mozilla.firefox.runet",
            "org.mozilla.firefox.runet.desktop",
            "/My Apps/org.mozilla.firefox.runet.desktop",
            "file:///My%20Apps/org.mozilla.%66irefox.runet.desktop",
            "file://localhost/apps/org.mozilla.firefox.runet.desktop",
        ] {
            let opts = parse_ok(&["--app-id", location, "firefox", "--app-id", "app"]);
            assert_eq!(
                opts.app_id().unwrap().as_deref(),
                Some("org.mozilla.firefox.runet")
            );
            assert_eq!(opts.cmd, ["firefox", "--app-id", "app"]);
            assert_eq!(opts.to_args(), ["--app-id", location]);
        }
        for invalid in [
            "",
            "%k",
            ".desktop",
            "/path/to/app",
            "file:///apps/app",
            "foo.desktop/",
            "file://remote/a.desktop",
            "https://example.org/a.desktop",
            "file:///a%2Fb.desktop",
            "file:///a.desktop?query=b.desktop",
            "/apps/%66oo.desktop",
        ] {
            let opts = parse_ok(&["--app-id", invalid, "app"]);
            assert!(opts.app_id().is_err(), "{invalid}");
        }
    }

    #[test]
    fn sandbox_settings_round_trip() {
        let options = parse_ok(&[
            "--tz",
            "US/Eastern",
            "-n=tun0",
            "-6",
            "--ip-route",
            "10.1.1.1",
            "--ip6-route",
            "fd00::1",
            "--dns",
            "1.1.1.1,fd00::2",
            "--no-map-gw",
            "app",
        ]);
        let mut args = options.to_args();
        args.push("app".into());
        assert_eq!(parse(args).unwrap(), options);
        assert_eq!(
            parse_ok(&["-n", "--dns", "inherit", "app"]).to_args(),
            ["-n"]
        );
        for invalid in [
            &["--dns", "none", "app"][..],
            &["-n", "--dns", "1.1.1.1,", "app"],
            &["-n", "--dns", "::1", "app"],
            &["--no-map-gw", "app"],
            &["-n", "--ip-route", "1.1.1.1", "app"],
            &["-n=wg", "--ip6-route", "fd00::1", "app"],
            &["-n=wg", "--ip-route", "::1", "app"],
            &["-n=wg", "-6", "--ip6-route", "10.9.0.1", "app"],
        ] {
            assert_eq!(parse_err(invalid).exit_status_code(), 2);
        }
    }

    #[test]
    fn options_and_app() {
        let o = parse_ok(&[
            "-b",
            "mybox",
            "-n=enp39s0",
            "-x",
            "--root",
            "app",
            "--flag",
            "-x",
        ]);
        assert_eq!(o.box_.as_deref(), Some("mybox"));
        assert!(o.net());
        assert_eq!(o.out_if(), Some("enp39s0"));
        assert!(o.x11() && o.root && !o.snap);
        assert!(parse_ok(&["--snap", "app"]).snap);
        assert_eq!(
            parse_ok(&["--own", "/etc/a/../b", "--own=/c", "app"]).own(),
            [PathBuf::from("/etc/b"), PathBuf::from("/c")]
        );
        parse_err(&["--own"]);
        assert_eq!(o.joining(), Joining::Attached);
        assert_eq!(
            parse_ok(&["--detach", "-Z", "--detach", "app"]).joining(),
            Joining::Detached
        );
        parse_err(&["--detach", "-i", "app"]);
        parse_err(&["-i", "--detach", "app"]);
        // -d takes no value: what follows it in a cluster is more options
        let d = parse_ok(&["-dZz", "ff", "app"]);
        assert!(d.joining() == Joining::Detached && d.daemon && d.zygote.as_deref() == Some("ff"));
        parse_err(&["-di", "app"]);
        assert_eq!(o.cmd, ["app", "--flag", "-x"]); // the app's flags are its own
        assert!(!o.separate && o.zygote.is_none() && !o.daemon);
        assert!(parse_ok(&["--daemon", "-z", "ff", "app"]).daemon);
        let o = parse_ok(&["-iZz", "ff", "app"]);
        assert!(
            o.daemon && o.joining() == Joining::Interactive && o.zygote.as_deref() == Some("ff")
        );
        assert!(parse_ok(&["-s", "app"]).separate);
        assert!(parse_ok(&["--separate", "app"]).separate);
        assert_eq!(parse_ok(&["-zff", "app"]).zygote.as_deref(), Some("ff"));
        assert_eq!(parse_ok(&["-z", "ff", "app"]).zygote.as_deref(), Some("ff"));
        let o = parse_ok(&["-isz", "ff", "app"]);
        assert!(
            o.joining() == Joining::Interactive && o.separate && o.zygote.as_deref() == Some("ff")
        );
        let o = parse_ok(&["--zygote=ff", "app"]);
        assert_eq!(o.zygote.as_deref(), Some("ff"));
        assert_eq!(
            parse_ok(&["--zygote", "ff", "app"]).zygote.as_deref(),
            Some("ff")
        );
    }

    #[test]
    fn net_interface_forms() {
        assert_eq!(parse_ok(&["-n", "app"]).out_if(), None);
        assert_eq!(parse_ok(&["--net", "app"]).out_if(), None);
        assert_eq!(parse_ok(&["--net=eth0", "app"]).out_if(), Some("eth0"));
        // the first interface is the default route, later ones add their routes
        let o = parse_ok(&["-n=eth0", "--net=tun0", "-n", "-n=tun0", "-n=eth0", "app"]);
        assert_eq!(o.out_if(), Some("eth0"));
        assert_eq!(o.via_ifs(), ["tun0"]);
        // -n takes only an attached interface: "-n eth0" means the app is eth0
        assert_eq!(parse_ok(&["-n", "eth0"]).cmd, ["eth0"]);
        assert_eq!(parse_ok(&["--net", "eth0"]).cmd, ["eth0"]);
        let o = parse_ok(&["-in=eth0", "app"]);
        assert_eq!(o.joining(), Joining::Interactive);
        assert_eq!(o.out_if(), Some("eth0"));
        assert!(parse_ok(&["--net=", "app"]).net());
    }

    #[test]
    fn app_arguments_are_verbatim() {
        let cmd = ["app", "--help", "--version", "-neth0", "--", "--root", ""];
        let o = parse_ok(&cmd);
        assert_eq!(o.cmd, cmd);
        assert!(!o.net() && !o.root);
        assert_eq!(parse_ok(&["-", "-neth0"]).cmd, ["-", "-neth0"]);
        assert_eq!(
            parse_ok(&["--", "-neth0", "--help"]).cmd,
            ["-neth0", "--help"]
        );
    }

    #[test]
    fn repeated_options_and_flag_values() {
        let o = parse_ok(&[
            "-iixx",
            "-bfirst",
            "--box=-nbox",
            "-zfirst",
            "--zygote=last",
            "app",
        ]);
        assert_eq!(o.joining(), Joining::Interactive);
        assert!(o.x11() && !o.net());
        assert_eq!(o.box_.as_deref(), Some("-nbox"));
        assert_eq!(o.zygote.as_deref(), Some("last"));
    }

    #[test]
    fn clap_definition_and_version() {
        Cli::command().debug_assert();
        for flag in ["-V", "--version"] {
            assert!(matches!(parse_err(&[flag]), CliError::Arguments(error)
                if error.kind() == ErrorKind::DisplayVersion && error.exit_code() == 0
                    && error.to_string().contains(env!("CARGO_PKG_VERSION"))));
        }
        // Flags cannot silently accept values.
        for flag in ["--root=yes", "--detach=no", "--interactive=true"] {
            assert_eq!(parse_err(&[flag, "app"]).exit_status_code(), 2);
        }
    }

    #[test]
    fn listen_specs() {
        assert_eq!(parse_ok(&["-n", "app"]).listen(), Listen::Auto);
        assert_eq!(
            parse_ok(&["-n", "-l", "none", "app"]).listen(),
            Listen::None
        );
        assert_eq!(
            parse_ok(&["-nl", "none", "-l", "auto", "app"]).listen(),
            Listen::Auto
        );
        let o = parse_ok(&[
            "-n",
            "-l8080",
            "--listen=80,443,8000-8010:9000-9010,~8005",
            "--listen",
            "5353/udp",
            "-l",
            "22:2222/tcp",
            "app",
        ]);
        assert_eq!(
            o.listen(),
            Listen::Ports {
                tcp: vec![
                    "8080".into(),
                    "80,443,8000-8010:9000-9010,~8005".into(),
                    "22:2222".into()
                ],
                udp: vec!["5353".into()],
            }
        );
        // a keyword drops the ports before it
        let o = parse_ok(&["-n", "-l", "80", "-l", "none", "-l", "81", "app"]);
        assert_eq!(
            o.listen(),
            Listen::Ports {
                tcp: vec!["81".into()],
                udp: vec![]
            }
        );
        for bad in [
            "",
            "0",
            "65536",
            "80-70",
            "80:",
            "80-82:90",
            "~80",
            "a",
            "80,,81",
            "1.2.3.4/80",
            "127.0.0.1:80",
            "+80",
            "80/sctp",
        ] {
            assert!(
                matches!(parse_err(&["-n", "-l", bad, "app"]), CliError::Arguments(error) if error.kind() == ErrorKind::ValueValidation
                    && error.to_string().contains("--listen <SPEC>")),
                "{bad}"
            );
        }
        assert!(
            matches!(parse_err(&["-l", "80", "app"]), CliError::Arguments(error) if error.to_string().contains("needs -n"))
        );
    }

    #[test]
    fn clustered_shorts() {
        let o = parse_ok(&["-ix", "app"]);
        assert!(o.joining() == Joining::Interactive && o.x11());
        let o = parse_ok(&["-ibmybox", "app"]); // a value option eats the rest
        assert!(o.joining() == Joining::Interactive);
        assert_eq!(o.box_.as_deref(), Some("mybox"));
        let o = parse_ok(&["-i6", "-b", "x", "app"]);
        assert!(o.joining() == Joining::Interactive && o.ipv6);
    }

    #[test]
    fn command_environment_keeps_literal_values_and_stops_at_the_app() {
        let opts = parse_ok(&[
            "-e",
            "A=old",
            "--env=A=x=y, $HOME",
            "-e",
            "_2=",
            "app",
            "-e",
            "A=arg",
        ]);
        assert_eq!(opts.env["A"], "x=y, $HOME");
        assert_eq!(opts.env["_2"], "");
        assert_eq!(opts.cmd, ["app", "-e", "A=arg"]);
        for invalid in ["A", "=v", "1A=v", "A-B=v", "A=x\0y"] {
            parse_err(&["-e", invalid, "app"]);
        }
        parse_err(&["--tz", "UTC", "-e", "TZ=Europe/Paris", "app"]);
    }

    #[test]
    fn profile_overrides_are_grouped_before_validation() {
        let defaults = parse_ok(&[
            "-n=tun0",
            "-n=eth0",
            "-6",
            "-l",
            "9999",
            "-a=usb,root,mediactl",
            "-x",
            "-i",
            "-w",
            "/a",
            "--own",
            "/old",
            "app",
        ]);
        let mut run = parse_ok(&[
            "--dns",
            "::1",
            "-p",
            "vpn",
            "-n=eth1",
            "-l",
            "none",
            "-a=camera",
            "-d",
            "-r",
            "/b",
            "--own",
            "/new",
            "app",
        ]);
        run.profile = None;
        run.inherit(defaults);
        run.validate().unwrap();
        assert_eq!(run.out_if(), Some("eth1"));
        assert!(run.via_ifs().is_empty());
        assert_eq!(run.listen(), Listen::None);
        assert!(!run.mediactl());
        assert!(run.camera() && !run.usb() && !run.askroot() && !run.x11());
        assert_eq!(run.joining(), Joining::Detached);
        assert_eq!(run.bind_args.len(), 1);
        assert_eq!(run.bind_args[0].dir, "/b");
        assert_eq!(run.own, ["/new"]);
        let mut bad = parse_ok(&["-p", "offline", "--dns", "none", "app"]);
        bad.profile = None;
        bad.inherit(Cli::default());
        assert!(bad.validate().is_err());
    }

    #[test]
    fn desktop_permissions_do_not_enable_unrelated_grants() {
        let desktop = parse_ok(&["-a", "desktop", "app"]);
        assert!(!desktop.portal() && !desktop.mediactl() && !desktop.dndwhost());
        assert!(!desktop.x11() && !desktop.camera() && !desktop.usb());
        let relay = parse_ok(&["-a", "dndwhost", "app"]);
        assert!(relay.permits(super::Permission::Wayland));
        assert!(!relay.permits(super::Permission::Audio) && !relay.permits(super::Permission::Gpu));
        assert_eq!(relay.to_args(), ["-a=dndwhost"]);
    }

    #[test]
    fn capture_permissions_keep_only_the_strongest_grant() {
        for value in ["colorpick", "screenshot", "screenshot:noninteractive"] {
            let opts = parse_ok(&["-a", value, "-a", "colorpick", "app"]);
            assert!(opts.colorpick());
            assert_eq!(opts.grants(), [value]);
            assert_eq!(opts.screenshot(), value != "colorpick");
            assert_eq!(opts.noninteractive(), value == "screenshot:noninteractive");
        }
        let opts = parse_ok(&["-a", "screenshot:noninteractive,screenshot", "app"]);
        assert_eq!(opts.grants(), ["screenshot:noninteractive"]);
        assert_eq!(
            parse_err(&["-a", "screenshot:silent", "app"]).exit_status_code(),
            2
        );
    }

    #[test]
    fn screencast_grants_are_independent_of_screenshots() {
        let transient = parse_ok(&["-a=screencast", "app"]);
        assert!(transient.screencast() && !transient.persistent_screencast());
        assert!(!transient.colorpick());
        let all = parse_ok(&[
            "-a=screencast:persistent,screenshot,screencast,colorpick",
            "app",
        ]);
        assert_eq!(all.grants(), ["screenshot", "screencast:persistent"]);
        assert_eq!(
            parse_err(&["-a=screencast:always", "app"]).exit_status_code(),
            2
        );
    }

    #[test]
    fn permissions_list() {
        let o = parse_ok(&["-a", "camera,x11", "app"]);
        assert!(o.camera() && o.x11());
        let o = parse_ok(&["-a", "camera", "--allow", "x11", "app"]);
        assert!(o.camera() && o.x11());
        let both = parse_ok(&["-a=usb,camera", "app"]);
        assert!(both.camera() && both.usb());
        let o = parse_ok(&["-a=usb", "app"]);
        assert!(o.usb() && !o.camera());
        match parse_err(&["-a", "nfc", "app"]) {
            CliError::Arguments(error) => {
                assert!(
                    error.kind() == ErrorKind::InvalidValue
                        && error.to_string().contains("'nfc'")
                        && error.to_string().contains("camera, usb, x11, root")
                )
            }
            e => panic!("{e:?}"),
        }
    }

    #[test]
    fn errors() {
        for args in [&[][..], &["-x"][..]] {
            assert!(matches!(parse_err(args), CliError::Arguments(error)
                if error.kind() == ErrorKind::MissingRequiredArgument));
        }
        for arg in ["-h", "--help"] {
            assert!(matches!(parse_err(&[arg]), CliError::Arguments(error)
                if error.kind() == ErrorKind::DisplayHelp));
        }
        for arg in ["--bogus", "-q"] {
            assert!(
                matches!(parse_err(&[arg, "app"]), CliError::Arguments(error)
                if error.kind() == ErrorKind::UnknownArgument && error.to_string().contains(arg))
            );
        }
        // a missing value: whatever clap calls it, it names the option
        for arg in ["-b", "--box"] {
            let error = parse_err(&[arg]);
            assert_eq!(error.exit_status_code(), 2);
            assert!(matches!(error, CliError::Arguments(error)
                if error.to_string().contains("--box <NAME|DIR>")));
        }
        for args in [&["-i", "-d", "app"][..], &["-di", "app"][..]] {
            assert!(matches!(parse_err(args), CliError::Arguments(error)
                if error.kind() == ErrorKind::ArgumentConflict
                    && error.to_string().contains("--detach leaves the app no terminal")));
        }
        assert!(
            matches!(parse_ok(&["-w", "/nonexistent/dir", "app"]).binds().unwrap_err(),
            CliError::BindNotFound { dir } if dir == "/nonexistent/dir")
        );
    }

    #[test]
    fn exit_status_codes() {
        assert_eq!(parse_err(&["-h"]).exit_status_code(), 0);
        assert_eq!(parse_err(&["--bogus"]).exit_status_code(), 2);
        assert_eq!(parse_err(&[]).exit_status_code(), 2);
        assert_eq!(
            parse_ok(&["-w", "/nonexistent", "app"])
                .binds()
                .unwrap_err()
                .exit_status_code(),
            1
        );
    }

    #[test]
    fn reset_needs_no_app() {
        let o = parse_ok(&["-b", "x", "--reset-system"]);
        assert!(o.reset && o.cmd.is_empty());
        let o = parse_ok(&["--reset-system", "app"]);
        assert!(o.reset);
        assert_eq!(o.cmd, ["app"]);
    }

    #[test]
    fn double_dash_ends_options() {
        let o = parse_ok(&["-x", "--", "-b"]);
        assert!(o.x11());
        assert_eq!(o.cmd, ["-b"]);
    }

    #[test]
    fn binds_resolve_and_keep_symlinks() {
        let d = scratch("cli-binds");
        let real = d.join("real");
        fs::create_dir(&real).unwrap();
        let link = d.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let o = parse_ok(&[
            "-w",
            real.to_str().unwrap(),
            "-r",
            link.to_str().unwrap(),
            "app",
        ]);
        assert_eq!(o.binds().unwrap().len(), 2);
        assert!(!o.binds().unwrap()[0].ro && o.binds().unwrap()[0].symlink_from.is_none());
        assert_eq!(o.binds().unwrap()[0].real, real.canonicalize().unwrap());
        assert!(o.binds().unwrap()[1].ro);
        assert_eq!(o.binds().unwrap()[1].real, real.canonicalize().unwrap());
        assert_eq!(
            o.binds().unwrap()[1].symlink_from.as_deref(),
            Some(link.as_path())
        );
        // Interleaving bind kinds must preserve mount order; the last -W
        // chooses the working directory even when other binds follow it.
        let o = parse_ok(&[
            "-r",
            link.to_str().unwrap(),
            "-W",
            d.to_str().unwrap(),
            "-w",
            real.to_str().unwrap(),
            "-W",
            real.to_str().unwrap(),
            "-r",
            d.to_str().unwrap(),
            "-c",
            "/override",
            "app",
        ]);
        assert_eq!(
            o.binds().unwrap().iter().map(|b| b.ro).collect::<Vec<_>>(),
            [true, false, false, false, true]
        );
        assert_eq!(o.binds().unwrap()[1].real, d.canonicalize().unwrap());
        assert_eq!(o.binds().unwrap()[2].real, real.canonicalize().unwrap());
        assert_eq!(o.binds().unwrap()[4].real, d.canonicalize().unwrap());
        assert_eq!(o.start_dir(), Some(PathBuf::from("/override")));
        let mut o = o;
        o.chdir = None;
        assert_eq!(o.start_dir(), Some(real.canonicalize().unwrap()));
        // -W binds and remembers the dir; -c wins over it and may not exist
        let o = parse_ok(&["-W", real.to_str().unwrap(), "app"]);
        assert_eq!(o.start_dir(), Some(real.canonicalize().unwrap()));
        let o = parse_ok(&["-c", &format!("{}/missing/../gone", d.display()), "app"]);
        assert_eq!(o.start_dir(), Some(d.canonicalize().unwrap().join("gone")));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn edge_cases() {
        // a value that looks like an option has to be attached: detached, it
        // is the next option, and the one before it lacks its value
        for args in [
            &["-b", "-x", "app"][..],
            &["-b", "--", "app"][..],
            &["-z", "-h", "app"][..],
            &["--box", "--help", "app"][..],
            &["--zygote", "--net", "app"][..],
            &["-c", "-n", "app"][..],
            &["--own", "-x", "app"][..],
            &["-b", "-h"][..],
        ] {
            let error = parse_err(args);
            assert_eq!(error.exit_status_code(), 2, "{args:?}");
            assert!(
                matches!(error, CliError::Arguments(error)
                    if error.to_string().contains("a value is required")),
                "{args:?}"
            );
        }
        assert_eq!(parse_ok(&["-b-x", "app"]).box_.as_deref(), Some("-x"));
        assert_eq!(
            parse_ok(&["--zygote=--net", "app"]).zygote.as_deref(),
            Some("--net")
        );
        let o = parse_ok(&["-c=-n", "app"]);
        assert!(!o.net() && o.chdir.as_deref() == Some("-n"));
        assert!(matches!(parse_ok(&["-wn", "app"]).binds().unwrap_err(),
            CliError::BindNotFound { dir } if dir == "n"));
        assert_eq!(parse_ok(&["-b", "", "app"]).box_.as_deref(), Some(""));

        // -n in clusters is a flag like the others
        let o = parse_ok(&["-6n", "app"]);
        assert!(o.net() && o.ipv6 && o.out_if().is_none());
        let o = parse_ok(&["-n6", "app"]);
        assert!(o.net() && o.ipv6 && o.out_if().is_none());
        let o = parse_ok(&["-ni", "app"]);
        assert_eq!(o.joining(), Joining::Interactive);
        assert!(o.net() && o.out_if().is_none());
        let o = parse_ok(&["-xn=eth0", "app"]);
        assert!(o.x11());
        assert_eq!(o.out_if(), Some("eth0"));
        // the interface comes after "=": without it the letters are options
        for (arg, kind) in [
            ("-neth0", ErrorKind::ValueValidation), // -n -e th0
            ("-n\u{e9}th0", ErrorKind::UnknownArgument),
        ] {
            assert!(
                matches!(parse_err(&[arg, "app"]), CliError::Arguments(error)
                if error.kind() == kind)
            );
        }
        let o = parse_ok(&["-in", "app"]);
        assert_eq!(o.joining(), Joining::Interactive);
        assert!(o.net() && o.out_if().is_none());
        let o = parse_ok(&["-xn", "app", "-x"]);
        assert!(o.net() && o.x11() && o.out_if().is_none());
        assert_eq!(o.cmd, ["app", "-x"]);
        let o = parse_ok(&["-zid", "-n", "app"]);
        assert_eq!(o.zygote.as_deref(), Some("id"));
        assert_eq!(o.joining(), Joining::Attached);
        assert!(o.net());
        // a bare -n takes nothing, be it another option or "--"
        let o = parse_ok(&["-n", "-6", "app"]);
        assert!(o.net() && o.ipv6 && o.out_if().is_none());
        let o = parse_ok(&["-n", "-n", "app"]);
        assert!(o.net() && o.out_if().is_none() && o.via_ifs().is_empty());
        for net in ["-n", "--net"] {
            let o = parse_ok(&[net, "--", "-app", "-x"]);
            assert!(o.net() && !o.x11() && o.out_if().is_none());
            assert_eq!(o.cmd, ["-app", "-x"]);
        }
        assert!(parse_ok(&["-n=", "app"]).out_if().is_none());
        assert_eq!(parse_ok(&["-n=eth0", "app"]).out_if(), Some("eth0"));
        assert_eq!(parse_ok(&["-n=a=b", "app"]).out_if(), Some("a=b"));
        let o = parse_ok(&["--net=a", "--net=b", "-n=c", "app"]);
        assert_eq!(o.out_if(), Some("a"));
        assert_eq!(o.via_ifs(), ["b", "c"]);
        // not only ASCII
        let o = parse_ok(&["-bé", "-n=éth0", "app"]);
        assert_eq!(o.box_.as_deref(), Some("é"));
        assert_eq!(o.out_if(), Some("éth0"));
        assert!(
            matches!(parse_err(&["-én", "app"]), CliError::Arguments(error)
            if error.kind() == ErrorKind::UnknownArgument)
        );

        // the app, and everything from it on
        assert_eq!(parse_ok(&["", "arg"]).cmd, ["", "arg"]);
        let o = parse_ok(&["app", "-n", "-h"]);
        assert_eq!(o.cmd, ["app", "-n", "-h"]);
        assert!(!o.net());
        assert_eq!(parse_ok(&["-x", "--", "--", "app"]).cmd, ["--", "app"]);

        // options in any order, repeated; long ones in full only
        let o = parse_ok(&["-l", "none", "-n", "app"]);
        assert!(o.net() && o.listen() == Listen::None);
        let o = parse_ok(&["-a", "root", "-a", "usb,camera", "app"]);
        assert!(o.usb() && o.camera());
        assert_eq!(parse_ok(&["-d", "-d", "app"]).joining(), Joining::Detached);
        assert!(
            matches!(parse_err(&["--ne", "app"]), CliError::Arguments(error)
            if error.kind() == ErrorKind::UnknownArgument)
        );

        // help and version win wherever they stand among the options
        for args in [
            &["-h", "app"][..],
            &["-xh"][..],
            &["-x", "--help", "app"][..],
        ] {
            assert!(matches!(parse_err(args), CliError::Arguments(error)
                if error.kind() == ErrorKind::DisplayHelp));
        }
        assert!(
            matches!(parse_err(&["-b", "x", "-V"]), CliError::Arguments(error)
            if error.kind() == ErrorKind::DisplayVersion)
        );
    }

    /// Both helps fit an 80-column terminal and keep both usage forms.
    #[test]
    fn help_fits_the_terminal() {
        for flag in ["-h", "--help"] {
            let CliError::Arguments(error) = parse_err(&[flag]) else {
                panic!("{flag}")
            };
            let help = error.to_string();
            assert!(help.contains("sandpad [OPTIONS] APP [ARGS]..."), "{help}");
            assert!(
                help.contains("sandpad [-b NAME|DIR] --reset-system"),
                "{help}"
            );
            for line in help.lines() {
                assert!(line.chars().count() <= 80, "{flag}: {line}");
            }
        }
    }

    /// What sandpad-ui relies on: a command line reads without the
    /// filesystem, and what `to_args` writes reads back the same.
    #[test]
    fn to_args_round_trips() {
        let typed = [
            "-d",
            "-s",
            "--zygote=z",
            "-Z",
            "-b",
            "box",
            "-n=eth0",
            "--net=tun0",
            "-n",
            "-6",
            "-l",
            "8080",
            "-l",
            "5353/udp",
            "-a",
            "x11,camera",
            "-a",
            "root",
            "--root",
            "--snap",
            "--own",
            "rel/../path",
            "-r",
            "/gone/ro",
            "-W",
            "/gone/work",
            "-w",
            "rel dir",
            "-c",
            "/gone/../start",
            "app",
            "--flag",
        ];
        let o = parse_ok(&typed);
        let written = [
            "-s",
            "-d",
            "-z",
            "z",
            "-Z",
            "-b",
            "box",
            "-n=eth0",
            "-n=tun0",
            "-6",
            "-l",
            "8080",
            "-l",
            "5353/udp",
            "-x",
            "-a=camera,root",
            "--root",
            "--snap",
            "--own",
            "rel/../path",
            "-r",
            "/gone/ro",
            "-W",
            "/gone/work",
            "-w",
            "rel dir",
            "-c",
            "/gone/../start",
        ];
        assert_eq!(o.to_args(), written);
        let mut again: Vec<&str> = written.to_vec();
        again.extend(["app", "--flag"]);
        let reread = parse_ok(&again);
        assert_eq!(reread.to_args(), written);
        assert_eq!(reread.cmd, ["app", "--flag"]);
        assert_eq!(reread.bind_args, o.bind_args);
        // nothing here exists, and nothing had to
        assert!(o.binds().is_err());
        assert_eq!(parse_ok(&["-n", "app"]).to_args(), ["-n"]);
        assert!(parse_ok(&["app"]).to_args().is_empty());
        assert_eq!(
            parse_ok(&["-i", "-l", "none", "-n", "app"]).to_args(),
            ["-i", "-n", "-l", "none"]
        );
    }
}
