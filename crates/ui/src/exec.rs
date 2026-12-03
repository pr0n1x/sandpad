//! The `Exec=` line of a sandboxed launcher, as the UI sees it:
//!
//! ```text
//! env K=V ... sandpad [sandpad options] PROGRAM [args...] [%u]
//! ```
//!
//! Parsed into a [`Launch`] and written back from one. The sandpad options
//! are the same table as `sandpad`'s own `cli.rs`, but kept as text: nothing
//! is resolved against the filesystem, so a launcher whose bind dir is gone
//! still loads and can be fixed here.

/// Split a desktop `Exec` value into arguments: space-separated, a
/// double-quoted argument may hold spaces and the escapes `\"`, `` \` ``,
/// `\$`, `\\`. Field codes (`%u`) are ordinary arguments.
pub fn split(exec: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_arg = false;
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => {
                if in_arg {
                    args.push(std::mem::take(&mut cur));
                    in_arg = false;
                }
            }
            '"' => {
                in_arg = true;
                while let Some(q) = chars.next() {
                    match q {
                        '"' => break,
                        '\\' => {
                            if let Some(e) = chars.next() {
                                cur.push(e);
                            }
                        }
                        _ => cur.push(q),
                    }
                }
            }
            _ => {
                in_arg = true;
                cur.push(c);
            }
        }
    }
    if in_arg {
        args.push(cur);
    }
    args
}

/// Quote one argument for an `Exec` line, only when it needs it.
pub fn quote(arg: &str) -> String {
    let reserved = |c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\''
                    | '\\'
                    | '>'
                    | '<'
                    | '~'
                    | '|'
                    | '&'
                    | ';'
                    | '$'
                    | '*'
                    | '?'
                    | '#'
                    | '('
                    | ')'
                    | '`'
            )
    };
    if !arg.is_empty() && !arg.chars().any(reserved) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    for c in arg.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

pub fn join(args: &[String]) -> String {
    args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")
}

/// The names the sandpad binary goes by on a command line: the binary, and
/// the symlink the earlier name left behind.
const SANDPAD_NAMES: &[&str] = &["sandpad", "sandbox"];

fn is_sandpad_word(word: &str) -> bool {
    let base = word.rsplit('/').next().unwrap_or(word);
    SANDPAD_NAMES.contains(&base)
}

pub fn is_sandpad_exec(exec: &str) -> bool {
    Launch::parse(exec).is_some()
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
    pub fn flag(self) -> &'static str {
        match self {
            BindKind::Rw => "-w",
            BindKind::Ro => "-r",
            BindKind::Workdir => "-W",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            BindKind::Rw => "read-write",
            BindKind::Ro => "read-only",
            BindKind::Workdir => "workdir",
        }
    }

    pub const ALL: [BindKind; 3] = [BindKind::Rw, BindKind::Ro, BindKind::Workdir];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bind {
    pub kind: BindKind,
    pub dir: String,
}

/// Which box the sandbox uses.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum BoxChoice {
    /// no -b: ~/sandpad/default
    #[default]
    Default,
    /// -b NAME, or -b DIR when it has a slash
    Named(String),
}

/// What a launcher's -l specs amount to, as sandpad reads them: `auto` and
/// `none` replace what came before, port specs add up. The mode (0 auto,
/// 1 none, 2 listed ports) and the port specs.
pub fn listen_mode(specs: &[String]) -> (usize, Vec<String>) {
    let mut mode = 0;
    let mut ports = Vec::new();
    for s in specs {
        match s.as_str() {
            "auto" | "none" => {
                mode = usize::from(s == "none");
                ports.clear();
            }
            _ => {
                mode = 2;
                ports.push(s.clone());
            }
        }
    }
    (mode, ports)
}

/// The -l specs of a mode and the editor's port field (specs separated by
/// spaces). "Listed ports" with nothing listed forwards nothing, rather
/// than falling back to everything.
pub fn listen_specs(mode: usize, ports: &str) -> Vec<String> {
    let listed: Vec<String> = ports.split_whitespace().map(String::from).collect();
    match mode {
        0 => Vec::new(),
        2 if !listed.is_empty() => listed,
        _ => vec!["none".into()],
    }
}

/// How a run stands to its command: -i, --detach, or neither. Mirrors
/// `Joining` in crates/sandpad/src/cli.rs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Joining {
    #[default]
    Attached,
    Interactive,
    Detached,
}

/// sandpad's options, as text. Mirrors `Opts` in crates/sandpad/src/cli.rs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SandpadOpts {
    pub joining: Joining,
    pub separate: bool,
    pub zygote: Option<String>,
    /// -Z
    pub daemon: bool,
    pub box_: BoxChoice,
    pub binds: Vec<Bind>,
    pub chdir: Option<String>,
    pub net: bool,
    pub out_if: Option<String>,
    /// further -nIFACE: interfaces whose own routes are reachable as well
    pub via_ifs: Vec<String>,
    pub ipv6: bool,
    /// -l specs, verbatim and in order
    pub listen: Vec<String>,
    pub x11: bool,
    pub camera: bool,
    pub usb: bool,
    pub askroot: bool,
    pub root: bool,
    pub snap: bool,
    /// --own paths, verbatim and in order
    pub own: Vec<String>,
}

impl SandpadOpts {
    /// Parse the sandpad options at the front of `args`; returns them and the
    /// index of the program. `None` when an option is unknown or lacks its
    /// value, or when no program follows.
    pub fn parse(args: &[String]) -> Option<(SandpadOpts, usize)> {
        let mut o = SandpadOpts::default();
        let mut i = 0;
        while i < args.len() {
            let arg = &args[i];
            if arg == "--" {
                i += 1;
                break;
            }
            if !arg.starts_with('-') || arg == "-" {
                break;
            }
            i += 1;
            if let Some(long) = arg.strip_prefix("--") {
                let (name, attached) = match long.split_once('=') {
                    Some((n, v)) => (n, Some(v.to_string())),
                    None => (long, None),
                };
                let mut value = || -> Option<String> {
                    attached.clone().or_else(|| {
                        let v = args.get(i).cloned();
                        if v.is_some() {
                            i += 1;
                        }
                        v
                    })
                };
                match name {
                    "interactive" => o.join(Joining::Interactive)?,
                    "detach" => o.join(Joining::Detached)?,
                    "separate" => o.separate = true,
                    "zygote" => o.zygote = Some(value()?),
                    "daemon" => o.daemon = true,
                    "bind" => o.binds.push(Bind {
                        kind: BindKind::Rw,
                        dir: value()?,
                    }),
                    "workdir" => o.binds.push(Bind {
                        kind: BindKind::Workdir,
                        dir: value()?,
                    }),
                    "ro-bind" => o.binds.push(Bind {
                        kind: BindKind::Ro,
                        dir: value()?,
                    }),
                    "chdir" => o.chdir = Some(value()?),
                    "box" => o.box_ = BoxChoice::Named(value()?),
                    "net" => {
                        o.net = true;
                        o.net_if(attached.filter(|s| !s.is_empty()));
                    }
                    "ipv6" => o.ipv6 = true,
                    "listen" => o.listen.push(value()?),
                    "x11" => o.x11 = true,
                    "permissions" => o.permissions(&value()?)?,
                    "root" => o.root = true,
                    "snap" => o.snap = true,
                    "own" => o.own.push(value()?),
                    _ => return None, // --reset-system has no launcher; anything else is unknown
                }
                continue;
            }
            let shorts: Vec<char> = arg[1..].chars().collect();
            let mut k = 0;
            while k < shorts.len() {
                let c = shorts[k];
                let rest: String = shorts[k + 1..].iter().collect();
                let attached = (!rest.is_empty()).then_some(rest);
                let takes_value = matches!(c, 'w' | 'W' | 'r' | 'c' | 'b' | 'p' | 'z' | 'l');
                let mut value = || -> Option<String> {
                    attached.clone().or_else(|| {
                        let v = args.get(i).cloned();
                        if v.is_some() {
                            i += 1;
                        }
                        v
                    })
                };
                match c {
                    'i' => o.join(Joining::Interactive)?,
                    's' => o.separate = true,
                    'z' => o.zygote = Some(value()?),
                    'Z' => o.daemon = true,
                    '6' => o.ipv6 = true,
                    'l' => o.listen.push(value()?),
                    'x' => o.x11 = true,
                    'n' => {
                        o.net = true;
                        o.net_if(attached);
                        break; // -nIFACE: the rest of the cluster is the interface
                    }
                    'w' => o.binds.push(Bind {
                        kind: BindKind::Rw,
                        dir: value()?,
                    }),
                    'W' => o.binds.push(Bind {
                        kind: BindKind::Workdir,
                        dir: value()?,
                    }),
                    'r' => o.binds.push(Bind {
                        kind: BindKind::Ro,
                        dir: value()?,
                    }),
                    'c' => o.chdir = Some(value()?),
                    'd' => o.join(Joining::Detached)?,
                    'b' => o.box_ = BoxChoice::Named(value()?),
                    'p' => o.permissions(&value()?)?,
                    _ => return None,
                }
                if takes_value {
                    break;
                }
                k += 1;
            }
        }
        (i < args.len()).then_some((o, i))
    }

    /// -nIFACE: the first interface carries the default route, the ones
    /// after it only their own routes; a bare -n adds nothing
    fn net_if(&mut self, iface: Option<String>) {
        let Some(iface) = iface else { return };
        if self.out_if.is_none() {
            self.out_if = Some(iface);
        } else if self.out_if.as_ref() != Some(&iface) && !self.via_ifs.contains(&iface) {
            self.via_ifs.push(iface);
        }
    }

    fn permissions(&mut self, list: &str) -> Option<()> {
        for p in list.split(',') {
            match p {
                "camera" => self.camera = true,
                "usb" => self.usb = true,
                "x11" => self.x11 = true,
                "root" => self.askroot = true,
                "" => {}
                _ => return None,
            }
        }
        Some(())
    }

    /// -i or --detach: one of them, as sandpad itself has it.
    fn join(&mut self, how: Joining) -> Option<()> {
        if self.joining != Joining::Attached && self.joining != how {
            return None;
        }
        self.joining = how;
        Some(())
    }

    /// The options as arguments, in a fixed order.
    pub fn to_args(&self) -> Vec<String> {
        let mut a = Vec::new();
        if self.joining == Joining::Interactive {
            a.push("-i".into());
        }
        if self.separate {
            a.push("-s".into());
        }
        if self.joining == Joining::Detached {
            a.push("-d".into());
        }
        if let Some(z) = &self.zygote {
            a.push("-z".into());
            a.push(z.clone());
        }
        if self.daemon {
            a.push("-Z".into());
        }
        match &self.box_ {
            BoxChoice::Default => {}
            BoxChoice::Named(name) => {
                a.push("-b".into());
                a.push(name.clone());
            }
        }
        if self.net {
            a.push(format!("-n{}", self.out_if.as_deref().unwrap_or("")));
            // without a first interface a further one would become it
            if self.out_if.is_some() {
                a.extend(self.via_ifs.iter().map(|i| format!("-n{i}")));
            }
        }
        if self.ipv6 {
            a.push("-6".into());
        }
        for l in &self.listen {
            a.push("-l".into());
            a.push(l.clone());
        }
        if self.x11 {
            a.push("-x".into());
        }
        let perms: Vec<&str> = [
            (self.camera, "camera"),
            (self.usb, "usb"),
            (self.askroot, "root"),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, p)| *p)
        .collect();
        if !perms.is_empty() {
            a.push("-p".into());
            a.push(perms.join(","));
        }
        if self.root {
            a.push("--root".into());
        }
        if self.snap {
            a.push("--snap".into());
        }
        for p in &self.own {
            a.push("--own".into());
            a.push(p.clone());
        }
        for b in &self.binds {
            a.push(b.kind.flag().into());
            a.push(b.dir.clone());
        }
        if let Some(d) = &self.chdir {
            a.push("-c".into());
            a.push(d.clone());
        }
        a
    }
}

/// A sandboxed launch, the whole Exec line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Launch {
    /// `env K=V` pairs in front of sandpad
    pub env: Vec<(String, String)>,
    /// the sandpad word as written: `sandpad`, or a path to it
    pub sandpad: String,
    pub opts: SandpadOpts,
    pub program: String,
    /// the program's arguments, field codes included
    pub args: Vec<String>,
}

impl Launch {
    pub fn parse(exec: &str) -> Option<Launch> {
        let words = split(exec);
        let mut i = 0;
        let mut env = Vec::new();
        if words.first().map(String::as_str) == Some("env") {
            i = 1;
            while let Some((k, v)) = words.get(i).and_then(|w| w.split_once('=')) {
                env.push((k.to_string(), v.to_string()));
                i += 1;
            }
        }
        let sandpad = words.get(i)?;
        if !is_sandpad_word(sandpad) {
            return None;
        }
        let rest = &words[i + 1..];
        let (opts, at) = SandpadOpts::parse(rest)?;
        Some(Launch {
            env,
            sandpad: sandpad.clone(),
            opts,
            program: rest[at].clone(),
            args: rest[at + 1..].to_vec(),
        })
    }

    pub fn to_exec(&self) -> String {
        let mut words = Vec::new();
        if !self.env.is_empty() {
            words.push("env".to_string());
            for (k, v) in &self.env {
                words.push(format!("{k}={v}"));
            }
        }
        words.push(if self.sandpad.is_empty() {
            "sandpad".into()
        } else {
            self.sandpad.clone()
        });
        words.extend(self.opts.to_args());
        words.push(self.program.clone());
        words.extend(self.args.iter().cloned());
        join(&words)
    }

    /// The arguments without field codes (`%u`, `%U`, `%f`, `%F`...), and the
    /// field code found, if any.
    pub fn plain_args(&self) -> (Vec<String>, Option<String>) {
        let mut code = None;
        let args = self
            .args
            .iter()
            .filter(|a| {
                if is_field_code(a) {
                    code = Some((*a).clone());
                    false
                } else {
                    true
                }
            })
            .cloned()
            .collect();
        (args, code)
    }
}

/// The command an `Exec` line runs when nothing is opened with it: its
/// arguments without the field codes, `%%` read as a percent sign.
pub fn command(exec: &str) -> Vec<String> {
    split(exec)
        .into_iter()
        .filter(|a| !is_field_code(a))
        .map(|a| a.replace("%%", "%"))
        .collect()
}

pub fn is_field_code(arg: &str) -> bool {
    arg.len() == 2 && arg.starts_with('%') && !arg.starts_with("%%")
}

pub const FIELD_CODES: [(&str, &str); 5] = [
    ("", "none"),
    ("%u", "%u  one URL or file"),
    ("%U", "%U  URLs or files"),
    ("%f", "%f  one file"),
    ("%F", "%F  files"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn command_drops_field_codes() {
        assert_eq!(
            command("env A=1 sandpad -b \"my box\" app --zoom=50%% %U"),
            ["env", "A=1", "sandpad", "-b", "my box", "app", "--zoom=50%"]
        );
        assert!(command("%f").is_empty());
    }

    #[test]
    fn split_and_quote() {
        assert_eq!(
            split(r#"env A=1 sandpad -w "/home/me/My Dir" app "a \"q\"" %u"#),
            s(&[
                "env",
                "A=1",
                "sandpad",
                "-w",
                "/home/me/My Dir",
                "app",
                "a \"q\"",
                "%u"
            ])
        );
        assert_eq!(quote("plain"), "plain");
        assert_eq!(quote("has space"), "\"has space\"");
        assert_eq!(quote("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote("%u"), "%u");
    }

    #[test]
    fn further_interfaces_round_trip() {
        let l = Launch::parse("sandpad -neth0 --net=tun0 -n -ntun0 -neth0 -nwg0 app").unwrap();
        assert_eq!(l.opts.out_if.as_deref(), Some("eth0"));
        assert_eq!(l.opts.via_ifs, s(&["tun0", "wg0"]));
        assert_eq!(l.opts.to_args(), s(&["-neth0", "-ntun0", "-nwg0"]));
        let mut o = l.opts.clone();
        o.out_if = None;
        assert_eq!(o.to_args(), s(&["-n"]));
    }

    #[test]
    fn own_round_trips() {
        let l = Launch::parse("sandpad --own /etc/a --own=/etc/b.d -n app").unwrap();
        assert_eq!(l.opts.own, s(&["/etc/a", "/etc/b.d"]));
        assert_eq!(
            l.opts.to_args(),
            s(&["-n", "--own", "/etc/a", "--own", "/etc/b.d"])
        );
    }

    #[test]
    fn listen_and_daemon_round_trip() {
        let l = Launch::parse("sandpad -Z -n -l 8080 --listen=80,443 -l 5353/udp app").unwrap();
        assert!(l.opts.daemon && l.opts.net);
        assert_eq!(l.opts.listen, s(&["8080", "80,443", "5353/udp"]));
        assert_eq!(
            l.opts.to_args(),
            s(&["-Z", "-n", "-l", "8080", "-l", "80,443", "-l", "5353/udp"])
        );
        assert_eq!(listen_specs(0, "80"), s(&[]));
        assert_eq!(listen_specs(1, "80"), s(&["none"]));
        assert_eq!(listen_specs(2, " 80  81/udp "), s(&["80", "81/udp"]));
        assert_eq!(listen_specs(2, "  "), s(&["none"]));
        assert_eq!(listen_mode(&[]), (0, vec![]));
        assert_eq!(listen_mode(&s(&["80", "auto"])), (0, vec![]));
        assert_eq!(listen_mode(&s(&["80", "none"])), (1, vec![]));
        assert_eq!(
            listen_mode(&s(&["none", "80", "81/udp"])),
            (2, s(&["80", "81/udp"]))
        );
    }

    #[test]
    fn chrome_launcher() {
        let exec = "env CHROME_DESKTOP=google-chrome-runet.desktop sandpad -b runet -nenp39s0 -x -p camera /opt/google/chrome/google-chrome --no-sandbox --class=google-chrome-runet %U";
        let l = Launch::parse(exec).expect("parses");
        assert_eq!(
            l.env,
            vec![(
                "CHROME_DESKTOP".into(),
                "google-chrome-runet.desktop".into()
            )]
        );
        assert_eq!(l.opts.box_, BoxChoice::Named("runet".into()));
        assert!(l.opts.net && l.opts.x11 && l.opts.camera);
        assert_eq!(l.opts.out_if.as_deref(), Some("enp39s0"));
        assert_eq!(l.program, "/opt/google/chrome/google-chrome");
        assert_eq!(
            l.args,
            s(&["--no-sandbox", "--class=google-chrome-runet", "%U"])
        );
        assert_eq!(l.to_exec(), exec);
        let (args, code) = l.plain_args();
        assert_eq!(args, s(&["--no-sandbox", "--class=google-chrome-runet"]));
        assert_eq!(code.as_deref(), Some("%U"));
    }

    #[test]
    fn binds_and_paths() {
        let exec = "/home/me/bin/sandpad -b runet -nenp39s0 -w /home/me/Видео -w /home/me/Soft -c /home/me /bin/qbittorrent %U";
        let l = Launch::parse(exec).expect("parses");
        assert_eq!(l.sandpad, "/home/me/bin/sandpad");
        assert_eq!(l.opts.binds.len(), 2);
        assert_eq!(l.opts.binds[0].kind, BindKind::Rw);
        assert_eq!(l.opts.chdir.as_deref(), Some("/home/me"));
        assert_eq!(l.to_exec(), exec);
        let exec = "sandpad -n -p camera,usb -b wault -r /opt/x /opt/x/AppRun --no-sandbox";
        let l = Launch::parse(exec).expect("parses");
        assert!(l.opts.usb && l.opts.out_if.is_none());
        assert_eq!(l.opts.binds[0].kind, BindKind::Ro);
        assert_eq!(
            l.to_exec(),
            "sandpad -b wault -n -p camera,usb -r /opt/x /opt/x/AppRun --no-sandbox"
        );
    }

    #[test]
    fn not_sandpad() {
        assert!(Launch::parse("firefox %u").is_none());
        assert!(Launch::parse("env A=1 firefox").is_none());
        assert!(Launch::parse("sandpad --bogus app").is_none());
        assert!(Launch::parse("sandpad -b x").is_none()); // no program
        assert!(is_sandpad_exec("sandbox -b runet max %U"));
    }
}
