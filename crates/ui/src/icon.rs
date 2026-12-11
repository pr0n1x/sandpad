//! Icon lookup for the previews, and badging: an app icon with a mark or a
//! flag in its corner, installed into the user's hicolor theme. The drawing
//! is sandpad-icon.sh's, run from here.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::desktop::home;

/// Where badged icons are installed.
pub fn user_hicolor() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/share"))
        .join("icons/hicolor")
}

/// Resolve an icon name (or a path) to the largest file available, the
/// same way sandpad-icon.sh does: user theme, system themes, snap icons,
/// then /usr/share/pixmaps.
pub fn find(icon: &str) -> Option<PathBuf> {
    if icon.is_empty() {
        return None;
    }
    let as_path = Path::new(icon);
    if as_path.is_absolute() {
        return as_path.is_file().then(|| as_path.to_path_buf());
    }
    let roots = [
        user_hicolor().parent().map(Path::to_path_buf),
        Some(PathBuf::from("/usr/share/icons")),
        Some(PathBuf::from("/var/lib/snapd/desktop/icons")),
    ];
    for root in roots.iter().flatten() {
        let svg = root.join(format!("hicolor/scalable/apps/{icon}.svg"));
        if svg.is_file() {
            return Some(svg);
        }
        for s in [1024, 512, 256, 128, 96, 64, 48] {
            let png = root.join(format!("hicolor/{s}x{s}/apps/{icon}.png"));
            if png.is_file() {
                return Some(png);
            }
        }
    }
    for ext in ["png", "svg", "xpm"] {
        let p = PathBuf::from(format!("/usr/share/pixmaps/{icon}.{ext}"));
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// A raster file for the UI to show (gpui draws PNG and SVG; an XPM is
/// skipped): a mid size when the theme has one, else the largest.
pub fn preview(icon: &str) -> Option<PathBuf> {
    let found = find(icon)?;
    if found.extension().is_some_and(|e| e == "xpm") {
        return None;
    }
    if let Some(name) = found.file_stem().and_then(|s| s.to_str()) {
        if let Some(parent) = found.parent().and_then(Path::parent).and_then(Path::parent) {
            for s in [128, 96, 64, 256] {
                let p = parent.join(format!("{s}x{s}/apps/{name}.png"));
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    Some(found)
}

/// What goes into the corner of a badged icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Badge {
    /// a character or two
    Mark(String),
    /// a built-in flag's id, or a PNG/SVG path
    Flag(String),
}

/// sandpad-icon.sh's arguments for badging `base` and installing it as `out`.
fn badge_args(base: &str, badge: &Badge, out: &str) -> Vec<String> {
    let (flag, what) = match badge {
        Badge::Mark(m) => ("-m", m),
        Badge::Flag(f) => ("-f", f),
    };
    ["-o", out, flag, what, "--", base]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// Why a badged icon was not drawn.
#[derive(Debug, thiserror::Error)]
pub enum IconError {
    #[error("sandpad-icon.sh, which draws the badge, can't be run")]
    Run { source: io::Error },
    /// the script ran and failed; `said` is the last line of its stderr
    #[error("badging the icon failed: {said}")]
    Failed { said: String },
}

/// Badge icon `base` (a name or a path) and install the result as `out`.
pub fn badge(base: &str, badge: &Badge, out: &str) -> Result<(), IconError> {
    let run = |tool: &str| {
        Command::new(tool)
            .args(badge_args(base, badge, out))
            .output()
    };
    let output = run("sandpad-icon.sh")
        .or_else(|_| run("sandpad-icon"))
        .map_err(|source| IconError::Run { source })?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(IconError::Failed {
        said: last_line(&said).to_string(),
    })
}

/// The line of a script's stderr that says why it failed: its last.
fn last_line(said: &str) -> &str {
    said.lines().last().unwrap_or("no message").trim()
}

pub const BUILTIN_FLAGS: [(&str, &str); 2] = [("ru", "Russian tricolour"), ("su", "Soviet")];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_arguments() {
        assert_eq!(
            badge_args("firefox", &Badge::Mark("#".into()), "firefox-runet"),
            ["-o", "firefox-runet", "-m", "#", "--", "firefox"]
        );
        assert_eq!(
            badge_args("/a/b.png", &Badge::Flag("ru".into()), "x"),
            ["-o", "x", "-f", "ru", "--", "/a/b.png"]
        );
    }

    #[test]
    fn a_failed_badge_says_the_scripts_last_line() {
        let error = IconError::Failed {
            said: last_line("drawing firefox\n  sandpad-icon: no flag 'xx'\n").to_string(),
        };
        assert_eq!(
            crate::one_line(&error),
            "badging the icon failed: sandpad-icon: no flag 'xx'"
        );
        assert_eq!(last_line(""), "no message");
    }
}
