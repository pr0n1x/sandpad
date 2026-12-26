//! The host's named option sets. A save is a separate action that ends
//! before box creation, network setup or the sandbox registry.

use crate::cli::{self, BindKind, Cli};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use toml_edit::{value, Array, DocumentMut, InlineTable, Item, Table};

/// One file shared by all boxes in the user's home.
const FILE: &str = "sandpad/profile.toml";

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("cannot read {path}")]
    Read { path: PathBuf, source: io::Error },
    #[error("invalid {path}: {reason}")]
    Format { path: PathBuf, reason: String },
    #[error("profile '{name}' not found in {path}")]
    Unknown { name: String, path: PathBuf },
    #[error("invalid profile '{name}': {reason}")]
    Invalid { name: String, reason: String },
    #[error("cannot confirm profile save")]
    Prompt(#[from] io::Error),
    #[error("profile not saved")]
    Declined,
    #[error("{path} changed during confirmation, please retry")]
    Changed { path: PathBuf },
    #[error("cannot write {path}")]
    Write { path: PathBuf, source: io::Error },
}

pub struct Profiles {
    path: PathBuf,
    original: Option<String>,
    document: DocumentMut,
}

fn read(path: &Path) -> Result<Option<String>, ProfileError> {
    let failed = |source| ProfileError::Read {
        path: path.into(),
        source,
    };
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() => Err(ProfileError::Format {
            path: path.into(),
            reason: "expected a regular file".into(),
        }),
        Ok(_) => fs::read_to_string(path).map(Some).map_err(failed),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(failed(error)),
    }
}

/// A repeated field keeps its place in the table, including when
/// different bind kinds overlap. Commas in a path remain literal.
fn repeated_key(key: &str) -> &str {
    if let Some((base, suffix)) = key.rsplit_once('-') {
        if matches!(
            base,
            "network" | "listen" | "own" | "bind" | "workdir" | "ro-bind"
        ) && suffix.parse::<usize>().is_ok_and(|number| number > 1)
        {
            return base;
        }
    }
    key
}

fn settings(name: &str, table: &Table) -> Result<Cli, ProfileError> {
    let invalid = |reason: String| ProfileError::Invalid {
        name: name.into(),
        reason,
    };
    let mut args = Vec::new();
    for (field, item) in table {
        let key = repeated_key(field);
        let string = || {
            item.as_str()
                .ok_or_else(|| invalid(format!("'{field}' needs a string")))
        };
        match key {
            "env" => {
                let vars = item.as_table_like().ok_or_else(|| {
                    invalid("'env' needs a table of variable names and strings".into())
                })?;
                for (name, setting) in vars.iter() {
                    if name.contains('=') {
                        return Err(invalid("an environment name cannot contain '='".into()));
                    }
                    let text = setting
                        .as_str()
                        .ok_or_else(|| invalid(format!("'env.{name}' needs a string")))?;
                    args.push(format!("--env={name}={text}"));
                }
            }
            "network" if item.is_bool() && field == key => {
                if item.as_bool() == Some(true) {
                    args.push("--net".into());
                }
            }
            "network" => {
                if table.get("network").is_some_and(|item| item.is_bool()) {
                    return Err(invalid(format!(
                        "'{field}' requires a named primary network"
                    )));
                }
                let iface = string()?;
                if iface.trim().is_empty() {
                    return Err(invalid(format!(
                        "'{field}' needs an interface name or a boolean"
                    )));
                }
                args.push(format!("--net={iface}"));
            }
            "interactive" | "separate" | "daemon" | "detach" | "ipv6" | "no-map-gw" | "x11"
            | "root" | "snap" => {
                let enabled = item
                    .as_bool()
                    .ok_or_else(|| invalid(format!("'{field}' needs a boolean")))?;
                if enabled {
                    args.push(format!("--{key}"));
                }
            }
            "allow" if !item.is_str() => {
                let grants = item.as_array().ok_or_else(|| {
                    invalid("'allow' needs a string or an array of permission names".into())
                })?;
                for grant in grants {
                    let name = grant
                        .as_str()
                        .filter(|name| !name.contains(','))
                        .ok_or_else(|| {
                            invalid("'allow' needs one permission name per array element".into())
                        })?;
                    args.push(format!("--allow={name}"));
                }
            }
            "allow" | "dns" => {
                let list = string()?
                    .split(',')
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join(",");
                args.push(format!("--{key}={list}"));
            }
            "box" | "app-id" | "timezone" | "machine-id" | "zygote" | "chdir" | "ip-route"
            | "ip6-route" | "listen" | "bind" | "workdir" | "ro-bind" | "own" => {
                args.push(format!("--{key}={}", string()?));
            }
            _ => return Err(invalid(format!("unknown setting '{field}'"))),
        }
    }
    cli::parse_options(args).map_err(|error| {
        let message = error.to_string();
        invalid(message.lines().next().unwrap_or("invalid settings").into())
    })
}

fn profile_table(opts: &Cli) -> Table {
    let mut table = Table::new();
    let mut counts = std::collections::HashMap::new();
    let mut entry = |key: &'static str, item: Item| {
        let count = counts.entry(key).or_insert(0);
        *count += 1;
        if *count == 1 {
            table[key] = item;
        } else {
            table[&format!("{key}-{count}")] = item;
        }
    };

    for (name, setting) in [
        ("box", &opts.box_),
        ("app-id", &opts.app_id),
        ("timezone", &opts.timezone),
        ("machine-id", &opts.machine_id),
        ("zygote", &opts.zygote),
        ("chdir", &opts.chdir),
    ] {
        if let Some(text) = setting {
            entry(name, value(text.as_str()));
        }
    }
    if !opts.env.is_empty() {
        let variables = opts
            .env
            .iter()
            .map(|(name, text)| (name, text.as_str()))
            .collect::<InlineTable>();
        entry("env", value(variables));
    }
    if opts.net() {
        let interfaces = opts.ifaces();
        if interfaces.is_empty() {
            entry("network", value(true));
        }
        for iface in interfaces {
            entry("network", value(iface));
        }
    }
    for (name, setting) in [
        ("ip-route", &opts.ip_route),
        ("ip6-route", &opts.ip6_route),
        ("dns", &opts.dns),
    ] {
        if let Some(text) = setting {
            entry(name, value(text.as_str()));
        }
    }
    for (name, enabled) in [
        ("ipv6", opts.ipv6),
        ("no-map-gw", opts.no_map_gw),
        ("interactive", opts.interactive),
        ("separate", opts.separate),
        ("daemon", opts.daemon),
        ("detach", opts.detach),
        ("root", opts.root),
        ("snap", opts.snap),
        ("x11", opts.x11_flag),
    ] {
        if enabled {
            entry(name, value(true));
        }
    }
    let mut grants = Array::from_iter(opts.grants());
    if opts.x11() && !opts.x11_flag {
        grants.push("x11");
    }
    if !grants.is_empty() {
        entry("allow", value(grants));
    }
    for spec in &opts.listen_specs {
        entry("listen", value(spec.to_string()));
    }
    for path in &opts.own {
        entry("own", value(path.as_str()));
    }
    for bind in &opts.bind_args {
        let key = match bind.kind {
            BindKind::Rw => "bind",
            BindKind::Ro => "ro-bind",
            BindKind::Workdir => "workdir",
        };
        entry(key, value(bind.dir.as_str()));
    }
    table
}

impl Profiles {
    pub fn open(home: &Path) -> Result<Self, ProfileError> {
        let path = home.join(FILE);
        let original = read(&path)?;
        let document = original
            .as_deref()
            .unwrap_or("")
            .parse::<DocumentMut>()
            .map_err(|error| ProfileError::Format {
                path: path.clone(),
                reason: error.message().into(),
            })?;
        Ok(Self {
            path,
            original,
            document,
        })
    }

    pub fn load(&self, name: &str) -> Result<Cli, ProfileError> {
        let entry = self
            .document
            .get(name)
            .ok_or_else(|| ProfileError::Unknown {
                name: name.into(),
                path: self.path.clone(),
            })?;
        let table = entry.as_table().ok_or_else(|| ProfileError::Invalid {
            name: name.into(),
            reason: "expected a named TOML table".into(),
        })?;
        settings(name, table)
    }

    pub fn save(mut self, name: &str, opts: &Cli) -> Result<(), ProfileError> {
        let mut preview = DocumentMut::new();
        preview[name] = Item::Table(profile_table(opts));
        let action = if self.document.contains_key(name) {
            "replace"
        } else {
            "create"
        };
        let mut stderr = io::stderr().lock();
        writeln!(
            stderr,
            "Warning: this will {action} profile '{name}' in {}.",
            self.path.display()
        )?;
        writeln!(stderr, "{preview}")?;
        if !opts.cmd.is_empty() {
            writeln!(stderr, "The app and its arguments will be skipped.")?;
        }
        write!(stderr, "Save profile? [y/N] ")?;
        stderr.flush()?;
        let mut reply = String::new();
        io::stdin().read_line(&mut reply)?;
        if !matches!(reply.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            return Err(ProfileError::Declined);
        }

        self.document[name] = preview[name].clone();
        let dir = self.path.parent().expect("profile file has a parent");
        let failed = |source| ProfileError::Write {
            path: self.path.clone(),
            source,
        };
        fs::create_dir_all(dir).map_err(failed)?;
        // Serialize cooperating writers only after confirmation, keeping
        // the lock on the directory across the file replacement.
        let lock = fs::File::open(dir).map_err(failed)?;
        lock.lock().map_err(failed)?;
        if read(&self.path)? != self.original {
            return Err(ProfileError::Changed { path: self.path });
        }
        let mut file = NamedTempFile::new_in(dir).map_err(failed)?;
        file.write_all(self.document.to_string().as_bytes())
            .map_err(failed)?;
        file.as_file().sync_all().map_err(failed)?;
        file.persist(&self.path)
            .map_err(|error| failed(error.error))?;
        writeln!(stderr, "Saved profile '{name}'.")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_fields_preserve_grouped_options_and_bind_order() {
        let options = [
            "-i",
            "-s",
            "-z",
            "dev",
            "-Z",
            "-b",
            "work",
            "-n=tun0",
            "-n=eth0",
            "-6",
            "--ip-route",
            "10.9.0.1",
            "--ip6-route",
            "fd00::1",
            "--dns",
            "1.1.1.1,fd00::53",
            "--no-map-gw",
            "-l",
            "80,443",
            "-l",
            "53/udp",
            "-x",
            "-a=usb,camera,root,docker,mediactl,screencast",
            "--root",
            "--snap",
            "--tz",
            "UTC",
            "--machine-id",
            "random",
            "--own",
            "/one",
            "--own",
            "/two",
            "-w",
            "/a, b",
            "-r",
            "/ro",
            "-W",
            "/work",
            "-w",
            "/a/sub",
            "-c",
            "/dir with spaces",
            "app",
        ];
        let original = cli::parse(options.map(String::from).to_vec()).unwrap();
        let table = profile_table(&original);
        assert_eq!(table["allow"].as_array().unwrap().len(), 6);
        assert_eq!(table["bind-2"].as_str(), Some("/a/sub"));
        let saved = settings("work", &table).unwrap();
        saved.validate().unwrap();
        assert!(saved.mediactl() && saved.camera() && saved.screencast());
        assert_eq!(saved.to_args(), original.to_args());
        assert_eq!(saved.bind_args, original.bind_args);
    }

    #[test]
    fn command_environment_overrides_and_saves_by_name() {
        let doc = r#"env = { A = "old", B = "keep" }"#.parse::<DocumentMut>().unwrap();
        let mut opts = cli::parse(
            ["-e", "A=new", "-p", "work", "-e", "C=", "app"]
                .map(String::from)
                .to_vec(),
        )
        .unwrap();
        opts.inherit(settings("work", doc.as_table()).unwrap());
        assert_eq!(opts.env["A"], "new");
        assert_eq!(opts.env["B"], "keep");
        assert_eq!(opts.env["C"], "");
        let saved = profile_table(&opts)
            .to_string()
            .parse::<DocumentMut>()
            .unwrap();
        assert_eq!(settings("copy", saved.as_table()).unwrap().env, opts.env);
    }

    #[test]
    fn profiles_save_the_effective_capture_grant() {
        let doc = r#"allow = ["screenshot", "colorpick", "screenshot:noninteractive"]"#
            .parse::<DocumentMut>()
            .unwrap();
        let opts = settings("work", doc.as_table()).unwrap();
        assert_eq!(
            profile_table(&opts)["allow"].to_string(),
            r#"["screenshot:noninteractive"]"#
        );
    }

    #[test]
    fn profiles_save_both_capture_families_independently() {
        let doc = r#"allow = ["screencast:persistent", "screencast", "screenshot"]"#
            .parse::<DocumentMut>()
            .unwrap();
        let opts = settings("work", doc.as_table()).unwrap();
        assert_eq!(
            profile_table(&opts)["allow"].to_string(),
            r#"["screenshot", "screencast:persistent"]"#
        );
    }

    #[test]
    fn allow_strings_and_arrays_grant_the_same_access() {
        for (string, array) in [
            (r#""desktop""#, r#"["desktop"]"#),
            (r#""desktop,audio""#, r#"["desktop", "audio"]"#),
            (r#""camera""#, r#"["camera"]"#),
            (r#""colorpick""#, r#"["colorpick"]"#),
            (r#""dndwhost""#, r#"["dndwhost"]"#),
            (r#""x11""#, r#"["x11"]"#),
            (r#""camera, usb""#, r#"["camera", "usb"]"#),
        ] {
            let parse = |value: &str| {
                let doc = format!("allow = {value}").parse::<DocumentMut>().unwrap();
                settings("work", doc.as_table()).unwrap()
            };
            let opts = parse(string);
            assert_eq!(opts, parse(array));
            assert_eq!(profile_table(&opts)["allow"].to_string(), array);
        }
        let empty = "allow = []".parse::<DocumentMut>().unwrap();
        assert!(settings("work", empty.as_table())
            .unwrap()
            .permissions
            .is_empty());
    }

    #[test]
    fn plain_network_and_boolean_switches() {
        let document = r#"
[plain]
network = true
allow = "usb, camera"
root = false
detach = true
[offline]
network = false
"#
        .parse::<DocumentMut>()
        .unwrap();
        let plain = settings("plain", document["plain"].as_table().unwrap()).unwrap();
        assert!(plain.net() && plain.out_if().is_none());
        assert!(plain.usb() && plain.camera() && plain.detach && !plain.root);
        assert_eq!(profile_table(&plain)["network"].as_bool(), Some(true));
        let offline = settings("offline", document["offline"].as_table().unwrap()).unwrap();
        assert!(!offline.net());
    }
}
