//! Running a launcher from the editor, the way the desktop would: the Exec
//! line without its field codes, detached from the UI. What the command
//! says on stderr is kept, so a launch that fails can tell why.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::exec;

/// How much of the command's stderr a failure report shows.
const TAIL: u64 = 1500;

/// A launched command and what it has written to stderr.
pub struct Started {
    child: Child,
    log: File,
}

/// A file with no name for the command's stderr. Not a pipe: the command
/// outlives the UI, and a pipe would break under it when the UI closes.
fn nameless_file() -> std::io::Result<File> {
    let dir = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| crate::desktop::home().join(".cache"));
    fs::create_dir_all(&dir)?;
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let path = dir.join(format!(
        ".sandpad-ui-launch-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)?;
    fs::remove_file(&path)?;
    Ok(file)
}

/// Start the command of an Exec line.
pub fn start(exec_line: &str) -> Result<Started, String> {
    let words = exec::command(exec_line);
    let Some((program, args)) = words.split_first() else {
        return Err("there is no command to run".into());
    };
    let log = nameless_file().map_err(|e| format!("cannot keep the command's messages: {e}"))?;
    let stderr = log.try_clone().map_err(|e| e.to_string())?;
    let child = Command::new(program)
        .args(args)
        .current_dir(crate::desktop::home())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr)
        // its own process group: a ^C in the UI's terminal is not for it
        .process_group(0)
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("{program} is not in PATH"),
            _ => format!("cannot run {program}: {e}"),
        })?;
    Ok(Started { child, log })
}

impl Started {
    /// `None` while the command runs. Once it has ended: `Ok` when it
    /// succeeded, else what went wrong, with the end of its stderr.
    pub fn poll(&mut self) -> Option<Result<(), String>> {
        let status = match self.child.try_wait() {
            Ok(None) => return None,
            Ok(Some(status)) => status,
            Err(e) => return Some(Err(format!("lost track of the command: {e}"))),
        };
        if status.success() {
            return Some(Ok(()));
        }
        let said = self.tail();
        let how = ended(status);
        Some(Err(if said.is_empty() {
            how
        } else {
            format!("{how}\n{said}")
        }))
    }

    fn tail(&mut self) -> String {
        let len = self.log.metadata().map(|m| m.len()).unwrap_or(0);
        let mut bytes = Vec::new();
        if self
            .log
            .seek(SeekFrom::Start(len.saturating_sub(TAIL)))
            .is_ok()
        {
            if let Err(e) = self.log.read_to_end(&mut bytes) {
                return format!("(its output could not be read: {e})");
            }
        }
        let text = String::from_utf8_lossy(&bytes);
        let text = text.trim();
        // cut in the middle of a line: start from the next whole one
        match (len > TAIL, text.split_once('\n')) {
            (true, Some((_, rest))) => rest.to_string(),
            _ => text.to_string(),
        }
    }
}

fn ended(status: ExitStatus) -> String {
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("ended with status {code}"),
        (None, Some(sig)) => format!("ended by signal {sig}"),
        _ => "ended abnormally".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn outcome(exec_line: &str) -> Result<(), String> {
        let mut started = start(exec_line).unwrap();
        let limit = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(end) = started.poll() {
                return end;
            }
            assert!(Instant::now() < limit, "{exec_line} did not end");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_launch_reports_how_it_ended() {
        assert_eq!(outcome("true %U"), Ok(()));
        assert_eq!(
            outcome("sh -c \"echo no such box >&2; exit 3\""),
            Err("ended with status 3\nno such box".into())
        );
        assert_eq!(
            outcome("sh -c \"kill -9 \\$\\$\""),
            Err("ended by signal 9".into())
        );
        assert_eq!(outcome("false"), Err("ended with status 1".into()));
    }

    #[test]
    fn a_long_stderr_is_cut_to_its_last_whole_lines() {
        let said = outcome("sh -c \"seq 1000 2000 >&2; exit 1\"").unwrap_err();
        assert!(said.ends_with("\n1999\n2000"), "{said}");
        assert!(said.len() < TAIL as usize + 40, "{said}");
        let first = said.lines().nth(1).unwrap();
        assert_eq!(first.len(), 4, "a cut line was kept: {first}");
    }

    #[test]
    fn a_missing_command_is_named() {
        assert_eq!(
            start("sandpad-no-such-command -x").err(),
            Some("sandpad-no-such-command is not in PATH".into())
        );
        assert!(start("%u").is_err());
    }
}
