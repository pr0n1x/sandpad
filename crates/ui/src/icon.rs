//! Icon lookup for the previews. The sandpad-icon port (badging an app icon
//! and installing it into the user's hicolor theme) lands here after the
//! layout review.

use std::path::{Path, PathBuf};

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

pub const BUILTIN_FLAGS: [(&str, &str); 2] = [("ru", "Russian tricolour"), ("su", "Soviet")];
