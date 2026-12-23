//! Running a launcher from the editor, the way the desktop would: the Exec
//! line with field codes expanded, detached from the UI. What the command
//! says on stderr is kept, so a launch that fails can tell why.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

/// How much of the command's stderr a failure report shows.
const TAIL: u64 = 1500;

/// Why a test launch did not start, or how it ended.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("there is no command to run")]
    NoCommand,
    #[error("cannot keep the command's messages")]
    Log { source: io::Error },
    #[error("{program} is not in PATH")]
    NotInPath { program: String },
    #[error("cannot run {program}")]
    Spawn { program: String, source: io::Error },
    #[error("lost track of the command")]
    Lost { source: io::Error },
    /// the command ended unsuccessfully; `said` is the end of its stderr
    #[error("{}", failure(*.status, .said))]
    Failed { status: ExitStatus, said: String },
}

/// How a command ended, and below it what it said last.
fn failure(status: ExitStatus, said: &str) -> String {
    let how = ended(status);
    if said.is_empty() {
        how
    } else {
        format!("{how}\n{said}")
    }
}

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
pub fn start(words: &[String]) -> Result<Started, RunError> {
    let Some((program, args)) = words.split_first() else {
        return Err(RunError::NoCommand);
    };
    let log = nameless_file().map_err(|source| RunError::Log { source })?;
    let stderr = log.try_clone().map_err(|source| RunError::Log { source })?;
    let child = Command::new(program)
        .args(args)
        .current_dir(crate::desktop::home())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr)
        // its own process group: a ^C in the UI's terminal is not for it
        .process_group(0)
        .spawn()
        .map_err(|source| match source.kind() {
            io::ErrorKind::NotFound => RunError::NotInPath {
                program: program.clone(),
            },
            _ => RunError::Spawn {
                program: program.clone(),
                source,
            },
        })?;
    Ok(Started { child, log })
}

impl Started {
    /// `None` while the command runs. Once it has ended: `Ok` when it
    /// succeeded, else what went wrong, with the end of its stderr.
    pub fn poll(&mut self) -> Option<Result<(), RunError>> {
        let status = match self.child.try_wait() {
            Ok(None) => return None,
            Ok(Some(status)) => status,
            Err(source) => return Some(Err(RunError::Lost { source })),
        };
        if status.success() {
            return Some(Ok(()));
        }
        Some(Err(RunError::Failed {
            status,
            said: self.tail(),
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
            if let Err(error) = self.log.read_to_end(&mut bytes) {
                return format!("(its output could not be read: {error})");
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
    use crate::exec;
    use std::time::{Duration, Instant};

    /// How the command of `exec_line` ended, as a notification says it.
    fn outcome(exec_line: &str) -> Result<(), String> {
        let mut started = start(&exec::command(exec_line, "test.desktop")).unwrap();
        let limit = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(end) = started.poll() {
                return end.map_err(|error| crate::one_line(&error));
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
        let refusal = |exec_line| {
            start(&exec::command(exec_line, "test.desktop"))
                .err()
                .map(|error| crate::one_line(&error))
        };
        assert_eq!(
            refusal("sandpad-no-such-command -x").as_deref(),
            Some("sandpad-no-such-command is not in PATH")
        );
        assert_eq!(refusal("%u").as_deref(), Some("there is no command to run"));
    }
}
