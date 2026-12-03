//! Command line: getopt-compatible (`+`: options stop at the first
//! non-option, so the app's own flags pass through), with the same help text
//! the script had.

use crate::util::{absolute, realpath_e, realpath_m};
use std::path::PathBuf;

/// Why parsing stopped short of a runnable command line.
#[derive(Debug, PartialEq)]
pub enum CliError {
    /// -h/--help
    Help,
    /// the command line itself is wrong: an unknown option, a missing value,
    /// no app; `message` is empty when the usage line says it all
    Usage { message: String },
    /// a -w/-W/-r directory that doesn't exist
    BindNotFound { dir: String },
}

impl CliError {
    fn usage(message: impl Into<String>) -> CliError {
        CliError::Usage {
            message: message.into(),
        }
    }

    /// What the process exits with: getopt's 2 for a usage error, 1 for a
    /// bad path, 0 for help.
    pub fn exit_status_code(&self) -> i32 {
        match self {
            CliError::Help => 0,
            CliError::Usage { .. } => 2,
            CliError::BindNotFound { .. } => 1,
        }
    }

    /// What to print: the help on stdout, everything else on stderr.
    pub fn report(&self) {
        match self {
            CliError::Help => print!("{}", help()),
            CliError::Usage { message } => {
                if !message.is_empty() {
                    eprintln!("sandpad: {message}");
                }
                eprintln!("{USAGE}");
            }
            CliError::BindNotFound { dir } => eprintln!("sandpad: bind dir not found: {dir}"),
        }
    }
}

const USAGE: &str = "usage: sandpad [-i|--interactive] [-s|--separate] [-z|--zygote ID] [-Z|--daemon] [-d|--detach] [-w|--bind DIR]... [-W|--workdir DIR]... [-r|--ro-bind DIR]... [-c|--chdir DIR] [-b|--box NAME|DIR] [-n|--net[IFACE]]... [-6|--ipv6] [-l|--listen SPEC]... [-x|--x11] [-p|--permissions LIST]... [--own PATH]... [--root] [--snap] /usr/bin/someapp [args...]
       sandpad [-b NAME|DIR] --reset-system";

fn help() -> String {
    let user = std::env::var("USER").unwrap_or_else(|_| "user".into());
    format!(
        "usage: sandpad [options] /usr/bin/someapp [args...]
       sandpad [-b NAME|DIR] --reset-system

Run an app inside strict bubblewrap isolation: own namespaces, no network,
read-only system, a private home, Wayland/GPU/sound passed through.
Everything the app keeps lives in its box, ~/sandpad/<name>/, laid out
like the root filesystem:
  home/{user:<18}    bound as $HOME
  usr/ etc/ opt/ var/     the app's changes to the system, once a --root
                          run created them (fuse-overlayfs layers over
                          the host's dirs; a box without them sees the
                          host's system read-only)
See README.md for details.

options:
  -i, --interactive   keep the terminal session for job control, like
                      'docker run -i' (drops bwrap's --new-session)
  -s, --separate      a sandbox of its own, never joined. By default a run
                      whose box and options match a sandbox already
                      running joins it, like 'docker exec': the command
                      shares that sandbox's processes, /tmp, IPC and
                      network, and ends with it
  -z, --zygote ID     the sandbox named ID: joined if it is running,
                      started under that name otherwise. A later run with
                      the same ID must give the same options: with other
                      ones it stops, reporting the difference
  -Z, --daemon        keep the sandbox until its last command exits: a
                      daemon holds it, the first run joins it like the
                      later ones, and each returns when its own command
                      does. Without it the sandbox ends with its first
                      app, taking the joined commands along
  -d, --detach        start the app in the sandbox and return at once: it
                      runs there on its own, off the terminal, with no
                      input or output, and counts as a run for as long as
                      it lives. For a sandbox that is running, or with -Z
                      one that is started for it. Not with -i
  -w, --bind DIR      rw-bind DIR at its real path; repeatable
  -W, --workdir DIR   rw-bind DIR at its real path and start the app there
                      (in the last one if repeated)
  -r, --ro-bind DIR   ro-bind DIR at its real path; repeatable
  -c, --chdir DIR     start the app in DIR (overrides -W's chdir)
  -b, --box NAME|DIR  use box ~/sandpad/NAME, or the directory DIR
                      (default: the shared box ~/sandpad/default)
  -n, --net[IFACE]    outbound networking via pasta (rootless NAT). With
                      an attached IFACE (-nenp39s0 / --net=enp39s0)
                      traffic is pinned to that interface, bypassing e.g.
                      a WireGuard default route;
                      further -nIFACE (-nenp39s0 -ntun0) add the routes of
                      those interfaces, e.g. a VPN's subnets
  -6, --ipv6          with -n: also enable IPv6 (default is IPv4-only)
  -l, --listen SPEC   with -n: which ports the app may listen on, as seen
                      from the host; repeatable. SPEC is one of
                        auto     every port the app binds, on all of the
                                 host's addresses (the default)
                        none     no ports
                        PORTS    only these, on the host's 127.0.0.1:
                                 8080, 8000-8010, 80,443, 8080:80 (host
                                 port 8080 to the app's 80), 8000-8010:9000-9010,
                                 8000-8100,~8050 (all but 8050); TCP, or
                                 UDP with a /udp suffix (5353/udp)
  -x, --x11           pass the X11 socket and auth cookie through, for
                      X11-only apps (weakens isolation: X clients can snoop
                      each other)
  -p, --permissions LIST
                      grant extra access to host resources, comma-separated;
                      repeatable. Known permissions:
                        camera   the webcam(s): /dev/video* and /dev/media*
                        usb      USB and HID devices: the whole host /dev,
                                 live, and udev hot-plug events relayed in
                        x11      same as -x
                        root     sudo, pkexec and su inside ask you, on the host,
                                 whether the command may run as root in the
                                 sandbox (a dialog per request); root means
                                 the box's own system layer, never the host
  --root              run as root inside: uid 0 in the sandbox is your own
                      uid outside, so it grants no host privileges; files it
                      creates are yours. Gives the box a system layer (/usr,
                      /etc, /opt, /var writable, changes kept in the box,
                      never reaching the host) that shows every system file
                      as root's, so installers can change anything readable;
                      e.g. 'sandpad --root -b mybox dpkg -i x.deb'
  --own PATH          show the file PATH, or the files in the directory
                      PATH, as copies owned by you; repeatable. Root's
                      files read as nobody's in the sandbox, and some
                      programs refuse a config that neither root nor
                      the caller owns. (ssh's /etc/ssh/ssh_config.d is
                      done by itself; not needed under --root)
  --snap              a sandbox for snap programs: /snap bound read-only
                      and new user namespaces forbidden (snap builds crash
                      where they can be created). On by itself for an app
                      under /snap; give it to the other runs of the
                      sandbox to have them join it
  --reset-system      reset the box's system to the host's, keeping its
                      home: removes the system layer (usr/ etc/ opt/ var/
                      and the overlay's scratch dirs). Refused while a
                      sandbox runs on the box
  -h, --help          show this help
"
    )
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

#[derive(Debug, Default)]
pub struct Opts {
    pub joining: Joining,
    pub separate: bool,
    /// -z ID: the name under which this sandbox is joined
    pub zygote: Option<String>,
    /// -Z: the sandbox outlives its first app while commands are joined
    pub daemon: bool,
    pub binds: Vec<Bind>,
    pub workdir: Option<PathBuf>,
    pub chdir: Option<PathBuf>,
    pub box_: Option<String>,
    pub net: bool,
    pub out_if: Option<String>,
    /// further -nIFACE: interfaces whose own routes are reachable as well
    pub via_ifs: Vec<String>,
    pub ipv6: bool,
    pub listen: Listen,
    pub x11: bool,
    pub camera: bool,
    pub usb: bool,
    /// -p root: sudo/pkexec shims and the root service, asking the host
    pub askroot: bool,
    pub root: bool,
    /// --snap: a snap sandbox, whatever the app
    pub snap: bool,
    /// --own PATH: files shown as copies owned by the caller (owned.rs);
    /// paths of the sandbox, absolute
    pub own: Vec<PathBuf>,
    pub reset: bool,
    /// the app and its arguments, verbatim
    pub cmd: Vec<String>,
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

pub fn parse(args: Vec<String>) -> Result<Opts, CliError> {
    let mut o = Opts::default();
    let mut it = args.into_iter().peekable();
    // value of an option that takes one: attached ("-bNAME", "--box=NAME") or the next arg
    fn value(
        attached: Option<String>,
        it: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
        name: &str,
    ) -> Result<String, CliError> {
        attached
            .or_else(|| it.next())
            .ok_or_else(|| CliError::usage(format!("option requires an argument -- '{name}'")))
    }
    while let Some(arg) = it.peek().cloned() {
        if arg == "--" {
            it.next();
            break;
        }
        if !arg.starts_with('-') || arg == "-" {
            break; // the app: stop here, its flags are its own
        }
        it.next();
        if let Some(long) = arg.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (long, None),
            };
            match name {
                "help" => return Err(CliError::Help),
                "interactive" => joining(&mut o, Joining::Interactive)?,
                "detach" => joining(&mut o, Joining::Detached)?,
                "bind" => o.binds.push(bind(false, &value(attached, &mut it, name)?)?),
                "workdir" => {
                    let b = bind(false, &value(attached, &mut it, name)?)?;
                    o.workdir = Some(b.real.clone());
                    o.binds.push(b)
                }
                "ro-bind" => o.binds.push(bind(true, &value(attached, &mut it, name)?)?),
                "chdir" => {
                    o.chdir = Some(realpath_m(&PathBuf::from(value(attached, &mut it, name)?)))
                }
                "box" => o.box_ = Some(value(attached, &mut it, name)?),
                "separate" => o.separate = true,
                "zygote" => o.zygote = Some(value(attached, &mut it, name)?),
                "daemon" => o.daemon = true,
                "net" => {
                    o.net = true;
                    net_if(&mut o, attached.filter(|s| !s.is_empty()))
                } // IFACE only attached: --net=IFACE
                "ipv6" => o.ipv6 = true,
                "listen" => listen(&mut o, &value(attached, &mut it, name)?)?,
                "x11" => o.x11 = true,
                "permissions" => permissions(&mut o, &value(attached, &mut it, name)?)?,
                "root" => o.root = true,
                "snap" => o.snap = true,
                "own" => o
                    .own
                    .push(absolute(&PathBuf::from(value(attached, &mut it, name)?))),
                "reset-system" => o.reset = true,
                _ => return Err(CliError::usage(format!("unrecognized option '--{name}'"))),
            }
            continue;
        }
        // short options, possibly clustered ("-ix"); a value option takes the
        // rest of the cluster as its value ("-bNAME") or the next arg
        let shorts: Vec<char> = arg[1..].chars().collect();
        let mut i = 0;
        while i < shorts.len() {
            let c = shorts[i];
            let rest: String = shorts[i + 1..].iter().collect();
            let attached = (!rest.is_empty()).then_some(rest);
            let takes_value = matches!(c, 'w' | 'W' | 'r' | 'c' | 'b' | 'p' | 'z' | 'l');
            match c {
                'h' => return Err(CliError::Help),
                'i' => joining(&mut o, Joining::Interactive)?,
                's' => o.separate = true,
                'z' => o.zygote = Some(value(attached, &mut it, "z")?),
                'Z' => o.daemon = true,
                '6' => o.ipv6 = true,
                'x' => o.x11 = true,
                'n' => {
                    o.net = true;
                    net_if(&mut o, attached);
                    i = shorts.len();
                    continue;
                } // -nIFACE: the rest is the interface
                'w' => o.binds.push(bind(false, &value(attached, &mut it, "w")?)?),
                'W' => {
                    let b = bind(false, &value(attached, &mut it, "W")?)?;
                    o.workdir = Some(b.real.clone());
                    o.binds.push(b)
                }
                'r' => o.binds.push(bind(true, &value(attached, &mut it, "r")?)?),
                'c' => o.chdir = Some(realpath_m(&PathBuf::from(value(attached, &mut it, "c")?))),
                'd' => joining(&mut o, Joining::Detached)?,
                'b' => o.box_ = Some(value(attached, &mut it, "b")?),
                'p' => permissions(&mut o, &value(attached, &mut it, "p")?)?,
                'l' => listen(&mut o, &value(attached, &mut it, "l")?)?,
                _ => return Err(CliError::usage(format!("invalid option -- '{c}'"))),
            }
            if takes_value {
                break;
            } // the value consumed the rest of the cluster
            i += 1;
        }
    }
    o.cmd = it.collect();
    if o.cmd.is_empty() && !o.reset {
        return Err(CliError::usage(""));
    }
    if o.listen != Listen::Auto && !o.net {
        return Err(CliError::usage("-l/--listen needs -n"));
    }
    Ok(o)
}

/// -i or --detach: one of them, any number of times
fn joining(o: &mut Opts, how: Joining) -> Result<(), CliError> {
    if o.joining != Joining::Attached && o.joining != how {
        return Err(CliError::usage(
            "--detach leaves the app no terminal: not with -i",
        ));
    }
    o.joining = how;
    Ok(())
}

/// -nIFACE: the first interface carries the default route, the ones after
/// it only their own routes; a bare -n adds nothing
fn net_if(o: &mut Opts, iface: Option<String>) {
    let Some(iface) = iface else { return };
    if o.out_if.is_none() {
        o.out_if = Some(iface);
    } else if o.out_if.as_ref() != Some(&iface) && !o.via_ifs.contains(&iface) {
        o.via_ifs.push(iface);
    }
}

/// -l auto|none|PORTS[/udp]: `auto` and `none` replace what came before,
/// port specs add up.
fn listen(o: &mut Opts, spec: &str) -> Result<(), CliError> {
    match spec {
        "auto" => o.listen = Listen::Auto,
        "none" => o.listen = Listen::None,
        _ => {
            let (ports, is_udp) = match spec.strip_suffix("/udp") {
                Some(p) => (p, true),
                None => (spec.strip_suffix("/tcp").unwrap_or(spec), false),
            };
            if !valid_ports(ports) {
                return Err(CliError::usage(format!(
                    "bad --listen spec: {spec} (auto, none, or ports like 8080, 8000-8010, 8080:80, 80,443, 5353/udp)"
                )));
            }
            if !matches!(o.listen, Listen::Ports { .. }) {
                o.listen = Listen::Ports {
                    tcp: Vec::new(),
                    udp: Vec::new(),
                };
            }
            if let Listen::Ports { tcp, udp } = &mut o.listen {
                if is_udp { udp } else { tcp }.push(ports.to_string());
            }
        }
    }
    Ok(())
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

/// -p NAME[,NAME...]: named grants of host resources, so new ones don't each
/// need an option letter
fn permissions(o: &mut Opts, list: &str) -> Result<(), CliError> {
    for perm in list.split(',') {
        match perm {
            "camera" => o.camera = true,
            "usb" => o.usb = true,
            "x11" => o.x11 = true,
            "root" => o.askroot = true,
            "" => {}
            other => {
                return Err(CliError::usage(format!(
                    "unknown permission: {other} (known: camera, usb, x11, root)"
                )))
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn parse_ok(args: &[&str]) -> Opts {
        parse(args.iter().map(|s| s.to_string()).collect()).expect("parses")
    }

    fn parse_err(args: &[&str]) -> CliError {
        parse(args.iter().map(|s| s.to_string()).collect()).expect_err("fails")
    }

    /// a scratch dir under ~/tmp/sandpad-tests, on a real filesystem
    fn scratch(name: &str) -> PathBuf {
        let d = crate::util::home()
            .join("tmp/sandpad-tests")
            .join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn options_and_app() {
        let o = parse_ok(&[
            "-b",
            "mybox",
            "-nenp39s0",
            "-x",
            "--root",
            "app",
            "--flag",
            "-x",
        ]);
        assert_eq!(o.box_.as_deref(), Some("mybox"));
        assert!(o.net);
        assert_eq!(o.out_if.as_deref(), Some("enp39s0"));
        assert!(o.x11 && o.root && !o.snap);
        assert!(parse_ok(&["--snap", "app"]).snap);
        assert_eq!(
            parse_ok(&["--own", "/etc/a/../b", "--own=/c", "app"]).own,
            [PathBuf::from("/etc/b"), PathBuf::from("/c")]
        );
        parse_err(&["--own"]);
        assert_eq!(o.joining, Joining::Attached);
        assert_eq!(
            parse_ok(&["--detach", "-Z", "--detach", "app"]).joining,
            Joining::Detached
        );
        parse_err(&["--detach", "-i", "app"]);
        parse_err(&["-i", "--detach", "app"]);
        // -d takes no value: what follows it in a cluster is more options
        let d = parse_ok(&["-dZz", "ff", "app"]);
        assert!(d.joining == Joining::Detached && d.daemon && d.zygote.as_deref() == Some("ff"));
        parse_err(&["-di", "app"]);
        assert_eq!(o.cmd, ["app", "--flag", "-x"]); // the app's flags are its own
        assert!(!o.separate && o.zygote.is_none() && !o.daemon);
        assert!(parse_ok(&["--daemon", "-z", "ff", "app"]).daemon);
        let o = parse_ok(&["-iZz", "ff", "app"]);
        assert!(o.daemon && o.joining == Joining::Interactive && o.zygote.as_deref() == Some("ff"));
        assert!(parse_ok(&["-s", "app"]).separate);
        assert!(parse_ok(&["--separate", "app"]).separate);
        assert_eq!(parse_ok(&["-zff", "app"]).zygote.as_deref(), Some("ff"));
        assert_eq!(parse_ok(&["-z", "ff", "app"]).zygote.as_deref(), Some("ff"));
        let o = parse_ok(&["-isz", "ff", "app"]);
        assert!(
            o.joining == Joining::Interactive && o.separate && o.zygote.as_deref() == Some("ff")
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
        assert_eq!(parse_ok(&["-n", "app"]).out_if, None);
        assert_eq!(parse_ok(&["--net", "app"]).out_if, None);
        assert_eq!(
            parse_ok(&["--net=eth0", "app"]).out_if.as_deref(),
            Some("eth0")
        );
        // the first interface is the default route, later ones add their routes
        let o = parse_ok(&["-neth0", "--net=tun0", "-n", "-ntun0", "-neth0", "app"]);
        assert_eq!(o.out_if.as_deref(), Some("eth0"));
        assert_eq!(o.via_ifs, ["tun0"]);
        // -n takes only an attached interface: "-n eth0" means the app is eth0
        assert_eq!(parse_ok(&["-n", "eth0"]).cmd, ["eth0"]);
    }

    #[test]
    fn listen_specs() {
        assert_eq!(parse_ok(&["-n", "app"]).listen, Listen::Auto);
        assert_eq!(parse_ok(&["-n", "-l", "none", "app"]).listen, Listen::None);
        assert_eq!(
            parse_ok(&["-nl", "none", "-l", "auto", "app"]).listen,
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
            o.listen,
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
            o.listen,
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
                matches!(parse_err(&["-n", "-l", bad, "app"]), CliError::Usage { message } if message.contains("bad --listen")),
                "{bad}"
            );
        }
        assert!(
            matches!(parse_err(&["-l", "80", "app"]), CliError::Usage { message } if message.contains("needs -n"))
        );
    }

    #[test]
    fn clustered_shorts() {
        let o = parse_ok(&["-ix", "app"]);
        assert!(o.joining == Joining::Interactive && o.x11);
        let o = parse_ok(&["-ibmybox", "app"]); // a value option eats the rest
        assert!(o.joining == Joining::Interactive);
        assert_eq!(o.box_.as_deref(), Some("mybox"));
        let o = parse_ok(&["-i6", "-b", "x", "app"]);
        assert!(o.joining == Joining::Interactive && o.ipv6);
    }

    #[test]
    fn permissions_list() {
        let o = parse_ok(&["-p", "camera,x11", "app"]);
        assert!(o.camera && o.x11);
        let o = parse_ok(&["-p", "camera", "--permissions", "x11", "app"]);
        assert!(o.camera && o.x11);
        let o = parse_ok(&["-p", "usb", "app"]);
        assert!(o.usb && !o.camera);
        match parse_err(&["-p", "nfc", "app"]) {
            CliError::Usage { message } => assert!(message.contains("unknown permission: nfc")),
            e => panic!("{e:?}"),
        }
    }

    #[test]
    fn errors() {
        assert_eq!(parse_err(&[]), CliError::usage(""));
        assert_eq!(parse_err(&["-x"]), CliError::usage(""));
        assert_eq!(parse_err(&["-h"]), CliError::Help);
        assert_eq!(parse_err(&["--help"]), CliError::Help);
        assert!(
            matches!(parse_err(&["--bogus", "app"]), CliError::Usage { message } if message.contains("--bogus"))
        );
        assert!(
            matches!(parse_err(&["-q", "app"]), CliError::Usage { message } if message.contains("'q'"))
        );
        assert!(
            matches!(parse_err(&["-b"]), CliError::Usage { message } if message.contains("requires an argument"))
        );
        assert!(
            parse_err(&["-w", "/nonexistent/dir", "app"])
                == CliError::BindNotFound {
                    dir: "/nonexistent/dir".into()
                }
        );
    }

    #[test]
    fn exit_status_codes() {
        assert_eq!(parse_err(&["-h"]).exit_status_code(), 0);
        assert_eq!(parse_err(&["--bogus"]).exit_status_code(), 2);
        assert_eq!(parse_err(&[]).exit_status_code(), 2);
        assert_eq!(
            parse_err(&["-w", "/nonexistent", "app"]).exit_status_code(),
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
        assert!(o.x11);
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
        assert_eq!(o.binds.len(), 2);
        assert!(!o.binds[0].ro && o.binds[0].symlink_from.is_none());
        assert_eq!(o.binds[0].real, real.canonicalize().unwrap());
        assert!(o.binds[1].ro);
        assert_eq!(o.binds[1].real, real.canonicalize().unwrap());
        assert_eq!(o.binds[1].symlink_from.as_deref(), Some(link.as_path()));
        // -W binds and remembers the dir; -c wins over it and may not exist
        let o = parse_ok(&["-W", real.to_str().unwrap(), "app"]);
        assert_eq!(o.workdir, Some(real.canonicalize().unwrap()));
        let o = parse_ok(&["-c", &format!("{}/missing/../gone", d.display()), "app"]);
        assert_eq!(o.chdir, Some(d.canonicalize().unwrap().join("gone")));
        let _ = fs::remove_dir_all(&d);
    }
}
