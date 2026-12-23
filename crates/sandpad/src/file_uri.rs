//! Local file URIs used by the desktop portal and native Wayland drops.

use percent_encoding::{percent_decode_str, percent_encode, AsciiSet, NON_ALPHANUMERIC};
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};

/// URI paths retain separators and unreserved bytes.
const ESCAPE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'.')
    .remove(b'-')
    .remove(b'_')
    .remove(b'~');

pub(crate) fn local_path(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file://")?;
    let path = path
        .strip_prefix("localhost")
        .filter(|rest| rest.starts_with('/'))
        .unwrap_or(path);
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains(['?', '#'])
        || path
            .as_bytes()
            .split(|byte| *byte == b'%')
            .skip(1)
            .any(|chunk| chunk.len() < 2 || !chunk[..2].iter().all(u8::is_ascii_hexdigit))
    {
        return None;
    }
    let bytes = percent_decode_str(path).collect::<Vec<_>>();
    if bytes.contains(&0) || bytes.ends_with(b"/") {
        return None;
    }
    let path = PathBuf::from(OsString::from_vec(bytes));
    if path.components().any(|part| part == Component::ParentDir) {
        return None;
    }
    Some(path)
}

pub(crate) fn file_uri(path: &Path) -> String {
    format!(
        "file://{}",
        percent_encode(path.as_os_str().as_bytes(), ESCAPE)
    )
}
