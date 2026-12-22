//! Translate Docker create requests using the box's backing directories.

use crate::cli::Bind;
use serde_json::Value;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub(super) enum MappingError {
    #[error("expected a Docker create request with valid mounts")]
    Invalid,
    #[error("bind source must be an absolute path under the box home or an explicit bind, with no symlinks or '..': {0}")]
    Unmapped(String),
    #[error("ambiguous Docker field {0}")]
    Ambiguous(&'static str),
    #[error("volume driver options cannot be mapped")]
    DriverOptions,
}

struct Root {
    inside: PathBuf,
    host: PathBuf,
    ro: bool,
}

pub(super) struct Mapping {
    roots: Vec<Root>,
    aliases: Vec<(PathBuf, PathBuf)>,
}

impl Mapping {
    pub fn new(home: &Path, backing: &Path, binds: &[Bind]) -> Self {
        let mut roots = vec![Root {
            inside: home.into(),
            host: backing.into(),
            ro: false,
        }];
        let mut aliases = Vec::new();
        for bind in binds {
            roots.push(Root {
                inside: bind.real.clone(),
                host: bind.real.clone(),
                ro: bind.ro,
            });
            if let Some(alias) = &bind.symlink_from {
                aliases.push((alias.clone(), bind.real.clone()));
            }
        }
        Self { roots, aliases }
    }

    fn source(&self, source: &str) -> Result<(String, bool), MappingError> {
        let reject = || MappingError::Unmapped(source.to_owned());
        let path = Path::new(source);
        if !path.is_absolute()
            || source.len() >= libc::PATH_MAX as usize
            || path.components().any(|part| part == Component::ParentDir)
        {
            return Err(reject());
        }
        // Resolve the bind's alias first so a nested read-only mount
        // also applies when reached through its parent's alias.
        let resolved = self.aliases.iter().rev().find_map(|(alias, real)| {
            path.strip_prefix(alias)
                .ok()
                .map(|suffix| real.join(suffix))
        });
        let path = resolved.as_deref().unwrap_or(path);
        // A later parent mount hides earlier children.
        for root in self.roots.iter().rev() {
            if let Ok(relative) = path.strip_prefix(&root.inside) {
                let mut host = root.host.clone();
                // Docker follows symlinks in the host namespace. Even an
                // absolute link back into $HOME could select the real home.
                for part in relative.components() {
                    host.push(part);
                    match fs::symlink_metadata(&host) {
                        Ok(meta) if meta.is_symlink() => return Err(reject()),
                        Ok(_) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(_) => return Err(reject()),
                    }
                }
                return Ok((
                    host.into_os_string().into_string().map_err(|_| reject())?,
                    root.ro,
                ));
            }
        }
        Err(reject())
    }

    fn bind(&self, spec: &str) -> Result<String, MappingError> {
        let Some((source, rest)) = spec.split_once(':') else {
            // A single path is an anonymous volume's container target.
            return Ok(spec.to_owned());
        };
        if !source.contains('/') && !source.starts_with('.') && !source.is_empty() {
            return Ok(spec.to_owned());
        }
        let (host, ro) = self.source(source)?;
        if host.contains(':') {
            return Err(MappingError::Invalid);
        }
        if !ro {
            return Ok(format!("{host}:{rest}"));
        }
        let (target, options) = rest.split_once(':').unwrap_or((rest, ""));
        let mut mapped = format!("{host}:{target}:ro");
        for option in options
            .split(',')
            .filter(|s| !matches!(*s, "" | "rw" | "ro"))
        {
            mapped.push(',');
            mapped.push_str(option);
        }
        Ok(mapped)
    }

    pub fn container(&self, body: &mut Value) -> Result<(), MappingError> {
        normalize(body, &["HostConfig"])?;
        if body["HostConfig"].is_null() {
            return Ok(());
        }
        let config = &mut body["HostConfig"];
        normalize(config, &["Binds", "Mounts"])?;
        for bind in entries(config, "Binds")? {
            *bind = self
                .bind(bind.as_str().ok_or(MappingError::Invalid)?)?
                .into();
        }
        for mount in entries(config, "Mounts")? {
            normalize(mount, &["Type", "Source", "ReadOnly", "VolumeOptions"])?;
            if mount["Type"] == "bind" {
                let (host, ro) =
                    self.source(mount["Source"].as_str().ok_or(MappingError::Invalid)?)?;
                mount["Source"] = host.into();
                if ro {
                    mount["ReadOnly"] = true.into();
                }
            } else if !mount["VolumeOptions"].is_null() {
                let options = &mut mount["VolumeOptions"];
                normalize(options, &["DriverConfig"])?;
                if !options["DriverConfig"].is_null() {
                    reject_options(&mut options["DriverConfig"], "Options")?;
                }
            }
        }
        Ok(())
    }
}

pub(super) fn volume(body: &mut Value) -> Result<(), MappingError> {
    reject_options(body, "DriverOpts")
}

fn reject_options(body: &mut Value, key: &'static str) -> Result<(), MappingError> {
    normalize(body, &[key])?;
    if body[key].is_null()
        || body[key]
            .as_object()
            .is_some_and(|options| options.is_empty())
    {
        Ok(())
    } else {
        Err(MappingError::DriverOptions)
    }
}

fn entries<'a>(object: &'a mut Value, key: &str) -> Result<&'a mut [Value], MappingError> {
    if object[key].is_null() {
        return Ok(&mut []);
    }
    object[key]
        .as_array_mut()
        .map(Vec::as_mut_slice)
        .ok_or(MappingError::Invalid)
}

/// Docker's Go decoder matches JSON field names case-insensitively.
fn normalize(object: &mut Value, keys: &[&'static str]) -> Result<(), MappingError> {
    let map = object.as_object_mut().ok_or(MappingError::Invalid)?;
    // Go folds a few non-ASCII letters into ASCII too. Only schema
    // keys are checked here, never names in user dictionaries.
    if map.keys().any(|name| !name.is_ascii()) {
        return Err(MappingError::Invalid);
    }
    for &key in keys {
        let mut matches = map.keys().filter(|name| name.eq_ignore_ascii_case(key));
        if let Some(name) = matches.next() {
            if matches.next().is_some() {
                return Err(MappingError::Ambiguous(key));
            }
            if name != key {
                let name = name.clone();
                if let Some(value) = map.remove(&name) {
                    map.insert(key.to_owned(), value);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn directory() -> tempfile::TempDir {
        let root = crate::util::home()
            .unwrap()
            .join("tmp/sandpad-tests/docker");
        fs::create_dir_all(&root).unwrap();
        tempfile::tempdir_in(root).unwrap()
    }

    #[test]
    fn both_syntaxes_preserve_targets_names_and_read_only_binds() {
        let home = directory();
        let shared = directory();
        let map = Mapping::new(
            Path::new("/home/u"),
            home.path(),
            &[Bind {
                real: shared.path().into(),
                symlink_from: Some("/home/u/shared".into()),
                ro: true,
            }],
        );
        let mut request = json!({"hostconfig": {
            "binds": ["/home/u/data:/work:rw", "/home/u/shared/a:/a:rw,z", "cache:/cache", "/tmp"],
            "Mounts": [
                {"type":"bind","source":"/home/u/shared","Target":"/docs","ReadOnly":false},
                {"Type":"volume","Source":"cache","Target":"/c"},
                {"Type":"bind","Source":"/home/u","Target":"/dest","ReadOnly":true}
            ]
        }});
        map.container(&mut request).unwrap();
        assert_eq!(
            request["HostConfig"]["Binds"],
            json!([
                format!("{}/data:/work:rw", home.path().display()),
                format!("{}/a:/a:ro,z", shared.path().display()),
                "cache:/cache",
                "/tmp"
            ])
        );
        assert_eq!(
            request["HostConfig"]["Mounts"],
            json!([
                {"Type":"bind","Source":shared.path(),"Target":"/docs","ReadOnly":true},
                {"Type":"volume","Source":"cache","Target":"/c"},
                {"Type":"bind","Source":home.path(),"Target":"/dest","ReadOnly":true}
            ])
        );
    }

    #[test]
    fn a_nested_read_only_grant_applies_through_a_parent_alias() {
        let home = directory();
        let shared = directory();
        let nested = shared.path().join("docs");
        let map = Mapping::new(
            Path::new("/home/u"),
            home.path(),
            &[
                Bind {
                    real: shared.path().into(),
                    ro: false,
                    symlink_from: Some("/home/u/alias".into()),
                },
                Bind {
                    real: nested.clone(),
                    ro: true,
                    symlink_from: None,
                },
            ],
        );
        assert_eq!(
            map.bind("/home/u/alias/docs:/app:rw").unwrap(),
            format!("{}:/app:ro", nested.display())
        );
        assert_eq!(
            map.bind("/home/u/alias/data:/app").unwrap(),
            format!("{}/data:/app", shared.path().display())
        );
    }

    #[test]
    fn reject_unmapped_and_ambiguous_sources() {
        let home = directory();
        std::os::unix::fs::symlink("/other", home.path().join("link")).unwrap();
        let map = Mapping::new(Path::new("/home/u"), home.path(), &[]);
        for path in [
            "/home/uv",
            "/home/u/../v",
            "/home/u/link/file",
            "/tmp",
            "relative/path",
        ] {
            assert!(map.bind(&format!("{path}:/data")).is_err(), "{path}");
        }
        assert!(map
            .container(&mut json!({"HostConfig":{"Binds":[],"binds":[]}}))
            .is_err());
        assert!(map
            .container(&mut json!({"HostConfig":{"Mounts":[{"Type":"bind"}]}}))
            .is_err());
        assert!(volume(&mut json!({"DriverOpts":{"device":"/other"}})).is_err());
    }
}
