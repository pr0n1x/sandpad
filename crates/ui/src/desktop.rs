//! `.desktop` files: a line-preserving parser and writer (comments, blank
//! lines, localized keys and group order survive a round trip), plus the
//! scans the UI runs: the user's sandboxed launchers and the system's apps.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// One line of a group: kept verbatim so a file edited here still looks like
/// the file the user wrote.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Blank,
    Comment(String),
    /// `Key[locale]=Value`; `locale` is `None` for the plain key
    Entry {
        key: String,
        locale: Option<String>,
        value: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Group {
    pub name: String,
    pub lines: Vec<Line>,
}

impl Group {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.lines.iter().find_map(|l| match l {
            Line::Entry {
                key: k,
                locale: None,
                value,
            } if k == key => Some(value.as_str()),
            _ => None,
        })
    }

    /// Set the plain (unlocalized) value of `key`, appending the key if the
    /// group doesn't have it.
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        for l in &mut self.lines {
            if let Line::Entry {
                key: k,
                locale: None,
                value: v,
            } = l
            {
                if k == key {
                    *v = value;
                    return;
                }
            }
        }
        self.lines.push(Line::Entry {
            key: key.into(),
            locale: None,
            value,
        });
    }

    pub fn remove(&mut self, key: &str) {
        self.lines
            .retain(|l| !matches!(l, Line::Entry { key: k, .. } if k == key));
    }

    /// `true` as the spec spells it
    pub fn flag(&self, key: &str) -> bool {
        self.get(key) == Some("true")
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DesktopFile {
    /// lines before the first group header (comments, usually none)
    pub preamble: Vec<Line>,
    pub groups: Vec<Group>,
}

pub const MAIN: &str = "Desktop Entry";

impl DesktopFile {
    pub fn parse(text: &str) -> DesktopFile {
        let mut file = DesktopFile::default();
        let mut current: Option<Group> = None;
        for raw in text.lines() {
            let line = raw.trim_end_matches('\r');
            let trimmed = line.trim();
            let parsed = if trimmed.is_empty() {
                Line::Blank
            } else if let Some(name) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                if let Some(g) = current.take() {
                    file.groups.push(g);
                }
                current = Some(Group {
                    name: name.to_string(),
                    lines: Vec::new(),
                });
                continue;
            } else if trimmed.starts_with('#') {
                Line::Comment(line.to_string())
            } else if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                let (key, locale) = match k.split_once('[') {
                    Some((key, rest)) => (
                        key.to_string(),
                        Some(rest.trim_end_matches(']').to_string()),
                    ),
                    None => (k.to_string(), None),
                };
                Line::Entry {
                    key,
                    locale,
                    value: v.trim_start().to_string(),
                }
            } else {
                // not valid in the spec; keep it as a comment so nothing is lost
                Line::Comment(line.to_string())
            };
            match current.as_mut() {
                Some(g) => g.lines.push(parsed),
                None => file.preamble.push(parsed),
            }
        }
        if let Some(g) = current {
            file.groups.push(g);
        }
        file
    }

    pub fn load(path: &Path) -> std::io::Result<DesktopFile> {
        Ok(DesktopFile::parse(&fs::read_to_string(path)?))
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let write = |out: &mut String, l: &Line| match l {
            Line::Blank => out.push('\n'),
            Line::Comment(c) => {
                out.push_str(c);
                out.push('\n')
            }
            Line::Entry { key, locale, value } => {
                out.push_str(key);
                if let Some(loc) = locale {
                    out.push('[');
                    out.push_str(loc);
                    out.push(']');
                }
                out.push('=');
                out.push_str(value);
                out.push('\n');
            }
        };
        for l in &self.preamble {
            write(&mut out, l);
        }
        for (i, g) in self.groups.iter().enumerate() {
            if i > 0 && !out.ends_with("\n\n") {
                out.push('\n');
            }
            out.push('[');
            out.push_str(&g.name);
            out.push_str("]\n");
            for l in &g.lines {
                write(&mut out, l);
            }
        }
        out
    }

    pub fn group(&self, name: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.name == name)
    }

    pub fn group_mut(&mut self, name: &str) -> &mut Group {
        if let Some(i) = self.groups.iter().position(|g| g.name == name) {
            return &mut self.groups[i];
        }
        self.groups.push(Group {
            name: name.into(),
            lines: Vec::new(),
        });
        self.groups.last_mut().unwrap()
    }

    pub fn main(&self) -> Option<&Group> {
        self.group(MAIN)
    }

    /// The `[Desktop Action X]` groups, in file order: (action id, group)
    pub fn actions(&self) -> Vec<(&str, &Group)> {
        self.groups
            .iter()
            .filter_map(|g| g.name.strip_prefix("Desktop Action ").map(|id| (id, g)))
            .collect()
    }

    /// Does any Exec line of this file go through sandpad?
    pub fn uses_sandpad(&self) -> bool {
        self.groups
            .iter()
            .filter_map(|g| g.get("Exec"))
            .any(crate::exec::is_sandpad_exec)
    }
}

/// A desktop entry on disk, with the bits the lists show.
#[derive(Debug, Clone)]
pub struct Entry {
    /// the desktop file id: the file name without `.desktop`
    pub id: String,
    pub path: PathBuf,
    pub file: DesktopFile,
}

impl Entry {
    pub fn load(path: PathBuf) -> Option<Entry> {
        let id = path.file_stem()?.to_str()?.to_string();
        let file = DesktopFile::load(&path).ok()?;
        Some(Entry { id, path, file })
    }

    pub fn name(&self) -> String {
        self.main_value("Name").unwrap_or_else(|| self.id.clone())
    }

    pub fn main_value(&self, key: &str) -> Option<String> {
        self.file
            .main()
            .and_then(|g| g.get(key))
            .map(str::to_string)
    }

    pub fn exec(&self) -> Option<String> {
        self.main_value("Exec")
    }

    pub fn icon(&self) -> Option<String> {
        self.main_value("Icon")
    }

    pub fn hidden(&self) -> bool {
        self.file
            .main()
            .map(|g| g.flag("NoDisplay") || g.flag("Hidden"))
            .unwrap_or(true)
    }
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// Where the launchers this app writes live.
pub fn user_applications_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/share"))
        .join("applications")
}

/// All `applications/` dirs of the desktop: the user's first, then
/// $XDG_DATA_DIRS (snap and flatpak exports included when they're listed).
pub fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![user_applications_dir()];
    let data_dirs = std::env::var("XDG_DATA_DIRS")
        .unwrap_or_else(|_| "/usr/local/share:/usr/share:/var/lib/snapd/desktop".into());
    for d in data_dirs.split(':').filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(d).join("applications"));
    }
    for extra in [
        PathBuf::from("/var/lib/snapd/desktop/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        home().join(".local/share/flatpak/exports/share/applications"),
    ] {
        if !dirs.contains(&extra) {
            dirs.push(extra);
        }
    }
    dirs.into_iter().filter(|d| d.is_dir()).collect()
}

/// A desktop file id this app writes: a plain file name, nothing a path
/// or a shell would read into.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with(['.', '-'])
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c))
}

/// Why a launcher was not written.
#[derive(Debug, thiserror::Error)]
pub enum DesktopError {
    #[error("'{id}' can't be a file name: use letters, digits, '.', '-', '_' and '+'")]
    BadId { id: String },
    /// a launcher of that name that is not the one being edited
    #[error("{path} already exists; pick another file name")]
    Exists { path: PathBuf },
    #[error("creating {path}")]
    CreateDir { path: PathBuf, source: io::Error },
    #[error("writing {path}")]
    Write { path: PathBuf, source: io::Error },
    /// the write failed and the temporary file could not be removed either
    #[error("writing {path} ({temporary} is left: {left})")]
    WriteLeft {
        path: PathBuf,
        temporary: PathBuf,
        left: io::Error,
        source: io::Error,
    },
    #[error("saved, but the old {path} is still there")]
    Remove { path: PathBuf, source: io::Error },
}

/// Where launcher `id` goes in `dir`, unless another file is there: only
/// the launcher being edited (`replacing`) may be written over.
pub fn target_for(dir: &Path, id: &str, replacing: Option<&Path>) -> Result<PathBuf, DesktopError> {
    if !valid_id(id) {
        return Err(DesktopError::BadId { id: id.to_string() });
    }
    let target = dir.join(format!("{id}.desktop"));
    if target.exists() && replacing != Some(target.as_path()) {
        return Err(DesktopError::Exists { path: target });
    }
    Ok(target)
}

/// Write launcher `id` into `dir`, whole or not at all (a temporary file
/// renamed into place). A launcher saved under a new id moves: its old file
/// (`replacing`) is removed once the new one is there.
pub fn write_entry(
    dir: &Path,
    id: &str,
    file: &DesktopFile,
    replacing: Option<&Path>,
) -> Result<PathBuf, DesktopError> {
    let target = target_for(dir, id, replacing)?;
    fs::create_dir_all(dir).map_err(|source| DesktopError::CreateDir {
        path: dir.to_path_buf(),
        source,
    })?;
    let temporary = dir.join(format!(".{id}.desktop.tmp"));
    if let Err(source) =
        fs::write(&temporary, file.to_text()).and_then(|()| fs::rename(&temporary, &target))
    {
        return Err(match fs::remove_file(&temporary) {
            Err(left) if left.kind() != io::ErrorKind::NotFound => DesktopError::WriteLeft {
                path: target,
                temporary,
                left,
                source,
            },
            _ => DesktopError::Write {
                path: target,
                source,
            },
        });
    }
    if let Some(old) = replacing.filter(|old| *old != target) {
        fs::remove_file(old).map_err(|source| DesktopError::Remove {
            path: old.to_path_buf(),
            source,
        })?;
    }
    Ok(target)
}

fn desktop_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "desktop"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// The user's launchers that run through sandpad.
pub fn sandboxed_entries() -> Vec<Entry> {
    let mut entries: Vec<Entry> = desktop_files(&user_applications_dir())
        .into_iter()
        .filter_map(Entry::load)
        .filter(|e| e.file.uses_sandpad())
        .collect();
    entries.sort_by_key(|e| e.name().to_lowercase());
    entries
}

/// Programs a launcher can be made from: every visible application entry
/// on the desktop that doesn't already run through sandpad, the first dir
/// that defines an id winning as the desktop itself resolves them.
pub fn system_entries() -> Vec<Entry> {
    let mut seen = std::collections::HashSet::new();
    let mut entries = Vec::new();
    for dir in application_dirs() {
        for path in desktop_files(&dir) {
            let Some(entry) = Entry::load(path) else {
                continue;
            };
            if !seen.insert(entry.id.clone()) {
                continue;
            }
            let is_app = entry.main_value("Type").as_deref() == Some("Application");
            if is_app && !entry.hidden() && !entry.file.uses_sandpad() && entry.exec().is_some() {
                entries.push(entry);
            }
        }
    }
    entries.sort_by_key(|e| e.name().to_lowercase());
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "[Desktop Entry]\nVersion=1.0\n# a comment\nName=RuNet Firefox\nName[ru]=Файрфокс\nExec=sandpad -b runet firefox %u\n\n[Desktop Action new-window]\nName=Open a New Window\nExec=sandpad -b runet firefox --new-window %u\n";

    #[test]
    fn round_trip_is_verbatim() {
        let f = DesktopFile::parse(SAMPLE);
        assert_eq!(f.to_text(), SAMPLE);
        assert_eq!(f.main().unwrap().get("Name"), Some("RuNet Firefox"));
        assert_eq!(f.actions().len(), 1);
        assert_eq!(f.actions()[0].0, "new-window");
        assert!(f.uses_sandpad());
    }

    #[test]
    fn ids_are_plain_file_names() {
        for ok in ["firefox-runet", "org.kde.kate_box", "a+b", "X1"] {
            assert!(valid_id(ok), "{ok}");
        }
        for bad in ["", ".hidden", "-opt", "a/b", "a b", "a;b", "ярлык", "../x"] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn entries_are_written_moved_and_never_written_over() {
        let dir = home()
            .join("tmp/sandpad-tests")
            .join(format!("ui-write-{}", std::process::id()));
        if let Err(error) = fs::remove_dir_all(&dir) {
            assert_eq!(
                error.kind(),
                io::ErrorKind::NotFound,
                "{}: {error}",
                dir.display()
            );
        }
        let apps = dir.join("applications"); // created on the first save
        let file = DesktopFile::parse(SAMPLE);
        // a new launcher
        let a = write_entry(&apps, "a", &file, None).unwrap();
        assert_eq!(a, apps.join("a.desktop"));
        assert_eq!(fs::read_to_string(&a).unwrap(), SAMPLE);
        // another new one may not take its name; saving itself again may
        let error = write_entry(&apps, "a", &file, None).unwrap_err();
        assert_eq!(
            crate::one_line(&error),
            format!("{} already exists; pick another file name", a.display())
        );
        let mut edited = file.clone();
        edited.group_mut(MAIN).set("Name", "Edited");
        write_entry(&apps, "a", &edited, Some(&a)).unwrap();
        assert!(fs::read_to_string(&a).unwrap().contains("Name=Edited\n"));
        // saved under a new id it moves, but not onto another launcher
        let b = write_entry(&apps, "b", &edited, Some(&a)).unwrap();
        assert!(b.is_file() && !a.exists());
        write_entry(&apps, "c", &file, None).unwrap();
        assert!(write_entry(&apps, "c", &edited, Some(&b)).is_err());
        assert!(b.is_file());
        let error = write_entry(&apps, "no/slash", &file, None).unwrap_err();
        assert_eq!(
            crate::one_line(&error),
            "'no/slash' can't be a file name: use letters, digits, '.', '-', '_' and '+'"
        );
        // nothing but the launchers is left behind
        let mut left: Vec<String> = fs::read_dir(&apps)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["b.desktop", "c.desktop"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_write_that_fails_names_the_file_and_its_cause() {
        let dir = home()
            .join("tmp/sandpad-tests")
            .join(format!("ui-unwritable-{}", std::process::id()));
        // a file where the applications directory should be
        fs::create_dir_all(&dir).unwrap();
        let apps = dir.join("applications");
        fs::write(&apps, "").unwrap();
        let error = write_entry(&apps, "a", &DesktopFile::parse(SAMPLE), None).unwrap_err();
        let cause = fs::create_dir_all(&apps).unwrap_err();
        assert_eq!(
            crate::one_line(&error),
            format!("creating {}: {cause}", apps.display())
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn set_keeps_localized_siblings() {
        let mut f = DesktopFile::parse(SAMPLE);
        f.group_mut(MAIN).set("Name", "Other");
        f.group_mut(MAIN).set("Icon", "firefox-runet");
        let g = f.main().unwrap();
        assert_eq!(g.get("Name"), Some("Other"));
        assert_eq!(g.get("Icon"), Some("firefox-runet"));
        assert!(f.to_text().contains("Name[ru]=Файрфокс\n"));
    }
}
