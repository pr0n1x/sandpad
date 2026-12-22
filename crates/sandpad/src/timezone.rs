//! Per-sandbox time zone selection and the private /etc entries it needs.

use crate::util::{memfd_bind_args, UtilError};
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::os::unix::fs::symlink;
use std::path::Path;
use tempfile::TempDir;

/// The system database used by localtime and libc's TZ lookup.
const ZONEINFO: &str = "/usr/share/zoneinfo";

/// A zoneinfo tree also holds tables and explanatory text.
const TZIF: &[u8; 4] = b"TZif";

#[derive(Debug, thiserror::Error)]
pub enum TimezoneError {
    #[error("unknown time zone: {zone}")]
    Unknown { zone: String },
    #[error("cannot prepare the sandbox's time zone")]
    Prepare(#[from] io::Error),
    #[error(transparent)]
    Memory(#[from] UtilError),
}

pub fn validate(zone: &str) -> Result<(), TimezoneError> {
    let invalid = || TimezoneError::Unknown { zone: zone.into() };
    if zone.split('/').any(|part| matches!(part, "" | "." | "..")) {
        return Err(invalid());
    }
    let root = Path::new(ZONEINFO);
    let path = root.join(zone).canonicalize().map_err(|_| invalid())?;
    if !path.starts_with(root) || !path.is_file() {
        return Err(invalid());
    }
    let mut magic = [0; TZIF.len()];
    fs::File::open(path)?
        .read_exact(&mut magic)
        .map_err(|_| invalid())?;
    if &magic != TZIF {
        return Err(invalid());
    }
    Ok(())
}

/// The two top-level entries override the host's even when localtime
/// is a symlink and timezone does not exist on the host.
pub fn prepare(runtime: &Path, zone: &str) -> Result<TempDir, TimezoneError> {
    let dir = tempfile::Builder::new()
        .prefix("sandpad-tz-")
        .tempdir_in(runtime)?;
    symlink(Path::new(ZONEINFO).join(zone), dir.path().join("localtime"))?;
    fs::File::create(dir.path().join("timezone"))?;
    Ok(dir)
}

pub fn install(
    args: &mut Vec<OsString>,
    dir: &TempDir,
    zone: &str,
    layered: bool,
) -> Result<OwnedFd, TimezoneError> {
    if !layered {
        args.extend([
            "--overlay-src".into(),
            "/etc".into(),
            "--overlay-src".into(),
            dir.path().as_os_str().to_owned(),
            "--ro-overlay".into(),
            "/etc".into(),
        ]);
    }
    args.extend(["--setenv".into(), "TZ".into(), zone.into()]);
    let (fd, bind) = memfd_bind_args(
        "sandpad-timezone",
        format!("{zone}\n").as_bytes(),
        "0644",
        Path::new("/etc/timezone"),
    )?;
    args.extend(bind);
    Ok(fd)
}
