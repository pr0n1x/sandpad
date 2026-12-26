//! The `Exec=` line of a sandboxed launcher, as the UI sees it:
//!
//! ```text
//! env K=V ... sandpad [sandpad options] PROGRAM [args...] [%u]
//! ```
//!
//! Parsed into a [`Launch`] and written back from one. The sandpad options
//! are sandpad's own [`Cli`], which keeps them as typed: nothing is resolved
//! against the filesystem, so a launcher whose bind dir is gone still loads
//! and can be fixed here.

use sandpad::cli::{self, Cli, Listen, ListenSpec};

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

/// The fourth radio option forces auto even if the profile restricts ports.
pub const EXPLICIT_AUTO: usize = 3;

/// What a launcher's -l specs amount to, for the editor: the mode (0 auto,
/// 1 none, 2 listed ports) and the port specs.
pub fn listen_mode(opts: &Cli) -> (usize, Vec<String>) {
    match &opts.listen() {
        Listen::Auto if opts.profile.is_some() && !opts.listen_specs.is_empty() => {
            (EXPLICIT_AUTO, Vec::new())
        }
        Listen::Auto => (0, Vec::new()),
        Listen::None => (1, Vec::new()),
        Listen::Ports { tcp, udp } => (
            2,
            tcp.iter()
                .cloned()
                .chain(udp.iter().map(|ports| format!("{ports}/udp")))
                .collect(),
        ),
    }
}

/// The -l specs of a mode and the editor's port field (specs separated by
/// spaces; what is no port spec is left out). "Listed ports" with nothing
/// listed forwards nothing, rather than falling back to everything.
pub fn listen_specs(mode: usize, ports: &str) -> Vec<ListenSpec> {
    let listed: Vec<ListenSpec> = ports
        .split_whitespace()
        .filter_map(|spec| spec.parse().ok())
        .filter(|spec| !matches!(spec, ListenSpec::Auto | ListenSpec::None))
        .collect();
    match mode {
        EXPLICIT_AUTO => vec![ListenSpec::Auto],
        0 => Vec::new(),
        2 if !listed.is_empty() => listed,
        _ => vec![ListenSpec::None],
    }
}

/// A sandboxed launch, the whole Exec line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Launch {
    /// `env K=V` pairs in front of sandpad
    pub env: Vec<(String, String)>,
    /// the sandpad word as written: `sandpad`, or a path to it
    pub sandpad: String,
    /// sandpad's options; its `cmd` is empty, held in `program` and `args`
    pub opts: Cli,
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
        let mut opts = cli::parse(words[i + 1..].to_vec()).ok()?;
        // One-off administrative actions have no desktop launcher.
        if opts.reset || opts.save_profile.is_some() {
            return None;
        }
        let mut cmd = std::mem::take(&mut opts.cmd).into_iter();
        Some(Launch {
            env,
            sandpad: sandpad.clone(),
            opts,
            program: cmd.next()?,
            args: cmd.collect(),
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

fn expand(arg: &str, desktop: &str) -> Option<String> {
    match arg {
        "%k" => Some(desktop.to_owned()),
        code if is_field_code(code) => None,
        _ => Some(arg.replace("%%", "%")),
    }
}

/// Check the same value that the desktop will pass to the launcher.
pub fn app_id(mut opts: Cli, target: &std::path::Path) -> Result<Option<String>, cli::CliError> {
    if let Some(location) = &mut opts.app_id {
        *location = expand(location, &target.to_string_lossy()).unwrap_or_default();
    }
    opts.app_id()
}

/// Test launches have a desktop entry, even when no files or URLs are opened.
pub fn command(exec: &str, desktop: &str) -> Vec<String> {
    split(exec)
        .into_iter()
        .filter_map(|arg| expand(&arg, desktop))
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
    use sandpad::cli::BindKind;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn command_drops_field_codes() {
        assert_eq!(
            command(
                "env A=1 sandpad -b \"my box\" app --zoom=50%% %U",
                "test.desktop"
            ),
            ["env", "A=1", "sandpad", "-b", "my box", "app", "--zoom=50%"]
        );
        assert!(command("%f", "test.desktop").is_empty());
    }

    #[test]
    fn desktop_entry_expands_once_only_at_launch() {
        let exec = "sandpad --app-id %k -p runet firefox %U";
        let saved = Launch::parse(exec).unwrap().to_exec();
        assert_eq!(saved, exec);
        let path = "/home/me/Apps %%/org.mozilla.firefox.runet.desktop";
        let launch = Launch::parse(&saved).unwrap();
        assert_eq!(
            app_id(launch.opts, path.as_ref()).unwrap().as_deref(),
            Some("org.mozilla.firefox.runet")
        );
        assert_eq!(
            command(&saved, path),
            ["sandpad", "--app-id", path, "-p", "runet", "firefox"]
        );
        assert_eq!(command("app %%k %F", path), ["app", "%k"]);
    }

    #[test]
    fn direct_id_and_explicit_desktop_grants_survive_edits() {
        let exec = "sandpad --app-id org.example.App -a=desktop,audio app %U";
        let launch = Launch::parse(exec).unwrap();
        assert_eq!(launch.to_exec(), exec);
        assert_eq!(
            app_id(launch.opts, "other.desktop".as_ref())
                .unwrap()
                .as_deref(),
            Some("org.example.App")
        );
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
        let l = Launch::parse("sandpad -n=eth0 --net=tun0 -n -n=tun0 -xn=eth0 -n=wg0 app").unwrap();
        assert_eq!(l.opts.out_if(), Some("eth0"));
        assert_eq!(l.opts.via_ifs(), s(&["tun0", "wg0"]));
        assert_eq!(l.opts.to_args(), s(&["-n=eth0", "-n=tun0", "-n=wg0", "-x"]));
        let mut o = l.opts.clone();
        o.net_ifs = s(&[""]);
        assert_eq!(o.to_args(), s(&["-n", "-x"]));
    }

    #[test]
    fn machine_id_round_trips_with_a_profile() {
        let launch = Launch::parse("sandpad -p work --machine-id=random app %U").unwrap();
        assert_eq!(launch.opts.machine_id.as_deref(), Some("random"));
        assert_eq!(Launch::parse(&launch.to_exec()).unwrap(), launch);
    }

    #[test]
    fn command_environment_is_distinct_from_the_launcher_prefix() {
        let launch =
            Launch::parse(r#"env MODE=host sandpad -e "MODE=app value" app -e X=arg"#).unwrap();
        assert_eq!(launch.opts.env["MODE"], "app value");
        assert_eq!(Launch::parse(&launch.to_exec()).unwrap(), launch);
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
        assert!(l.opts.daemon && l.opts.net());
        assert_eq!(
            listen_mode(&l.opts),
            (2, s(&["8080", "80,443", "5353/udp"]))
        );
        assert_eq!(
            l.opts.to_args(),
            s(&["-Z", "-n", "-l", "8080", "-l", "80,443", "-l", "5353/udp"])
        );
        let specs = |mode, ports| -> Vec<String> {
            listen_specs(mode, ports)
                .iter()
                .map(ToString::to_string)
                .collect()
        };
        assert_eq!(specs(0, "80"), s(&[]));
        assert_eq!(specs(1, "80"), s(&["none"]));
        assert_eq!(specs(2, " 80  81/udp "), s(&["80", "81/udp"]));
        assert_eq!(specs(2, "  "), s(&["none"]));
        // what is no port spec is left out
        assert_eq!(specs(2, "80 bogus auto"), s(&["80"]));
        assert_eq!(specs(2, "bogus"), s(&["none"]));
        let mode = |args: &str| {
            let l = Launch::parse(&format!("sandpad -n {args} app")).unwrap();
            listen_mode(&l.opts)
        };
        assert_eq!(mode(""), (0, vec![]));
        assert_eq!(mode("-l 80 -l auto"), (0, vec![]));
        assert_eq!(mode("-l 80 -l none"), (1, vec![]));
        assert_eq!(mode("-l none -l 80 -l 81/udp"), (2, s(&["80", "81/udp"])));
    }

    #[test]
    fn sandbox_settings_round_trip() {
        let launch = Launch::parse("sandpad --tz US/Eastern -n=tun0 -n=eth0 -6 --ip-route 10.1.0.1 --ip6-route fe80::1 --dns 10.1.0.53,fd00::53 --no-map-gw app %U").unwrap();
        let saved = Launch::parse(&launch.to_exec()).unwrap();
        assert_eq!(saved.opts, launch.opts);
        assert_eq!(saved.args, launch.args);
    }

    #[test]
    fn profile_launchers_keep_overrides_without_opening_the_profile() {
        let launch = Launch::parse(
            "sandpad --profile missing --dns inherit -l auto -a=usb,camera,docker,dndwhost,screencast,mediactl app -p %U",
        )
        .unwrap();
        let saved = launch.to_exec();
        assert_eq!(
            saved,
            "sandpad -p missing --dns inherit -l auto -a=camera,usb,docker,dndwhost,mediactl,screencast app -p %U"
        );
        assert_eq!(Launch::parse(&saved).unwrap().to_exec(), saved);
        let (mode, _) = listen_mode(&launch.opts);
        assert_eq!(listen_specs(mode, ""), [ListenSpec::Auto]);
        assert!(Launch::parse("sandpad --save-profile work app").is_none());
    }

    #[test]
    fn chrome_launcher() {
        let exec = "env CHROME_DESKTOP=google-chrome-runet.desktop sandpad -b runet -n=enp39s0 -x -a=camera /opt/google/chrome/google-chrome --no-sandbox --class=google-chrome-runet %U";
        let l = Launch::parse(exec).expect("parses");
        assert_eq!(
            l.env,
            vec![(
                "CHROME_DESKTOP".into(),
                "google-chrome-runet.desktop".into()
            )]
        );
        assert_eq!(l.opts.box_.as_deref(), Some("runet"));
        assert!(l.opts.net() && l.opts.x11() && l.opts.camera());
        assert_eq!(l.opts.out_if(), Some("enp39s0"));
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
        let exec = "/home/me/bin/sandpad -b runet -n=enp39s0 -w /home/me/Видео -w /home/me/Soft -c /home/me /bin/qbittorrent %U";
        let l = Launch::parse(exec).expect("parses");
        assert_eq!(l.sandpad, "/home/me/bin/sandpad");
        assert_eq!(l.opts.bind_args.len(), 2);
        assert_eq!(l.opts.bind_args[0].kind, BindKind::Rw);
        assert_eq!(l.opts.chdir.as_deref(), Some("/home/me"));
        assert_eq!(l.to_exec(), exec);
        let exec = "sandpad -n -a camera,usb -b wault -r /opt/x /opt/x/AppRun --no-sandbox";
        let l = Launch::parse(exec).expect("parses");
        assert!(l.opts.usb() && l.opts.out_if().is_none());
        assert_eq!(l.opts.bind_args[0].kind, BindKind::Ro);
        assert_eq!(
            l.to_exec(),
            "sandpad -b wault -n -a=camera,usb -r /opt/x /opt/x/AppRun --no-sandbox"
        );
    }

    #[test]
    fn not_sandpad() {
        assert!(Launch::parse("firefox %u").is_none());
        assert!(Launch::parse("env A=1 firefox").is_none());
        assert!(Launch::parse("sandpad --bogus app").is_none());
        assert!(Launch::parse("sandpad -b x").is_none()); // no program
        assert!(Launch::parse("sandpad --reset-system").is_none());
        assert!(Launch::parse("sandpad --reset-system app").is_none());
        assert!(Launch::parse("sandpad --help").is_none());
        // a bind dir that is gone is no reason not to read the launcher
        let l = Launch::parse("sandpad -w /no/such/dir -c /nor/this app").unwrap();
        assert_eq!(l.to_exec(), "sandpad -w /no/such/dir -c /nor/this app");
        assert!(is_sandpad_exec("sandbox -b runet max %U"));
    }
}
