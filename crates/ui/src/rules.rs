//! How a sandboxed launcher tells its windows apart from the unsandboxed
//! app's in the task bar: per-program rules that set the WM class and
//! whatever the program needs to agree with it. The browsers also get
//! `--no-sandbox`, since their own sandbox can't start inside bubblewrap;
//! it is only a prefill, the user may drop it.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Firefox,
    Chromium,
    Other,
}

impl Family {
    /// From the program path and the base entry's id (`google-chrome`,
    /// `firefox_firefox` for the snap).
    pub fn detect(program: &str, entry_id: &str) -> Family {
        let base = Path::new(program)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(program)
            .to_lowercase();
        let id = entry_id.to_lowercase();
        let hit = |needles: &[&str]| {
            needles
                .iter()
                .any(|n| base.contains(n) || id.contains(n) || program.to_lowercase().contains(n))
        };
        if hit(&["firefox", "librewolf", "waterfox", "floorp", "zen-browser"]) {
            Family::Firefox
        } else if hit(&[
            "google-chrome",
            "chromium",
            "chrome",
            "brave",
            "microsoft-edge",
            "vivaldi",
            "yandex-browser",
            "opera",
        ]) {
            Family::Chromium
        } else {
            Family::Other
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Family::Firefox => "Firefox",
            Family::Chromium => "Chromium-based",
            Family::Other => "generic",
        }
    }

    pub fn wants_no_sandbox(self) -> bool {
        !matches!(self, Family::Other)
    }
}

/// What the rule adds for a given WM class and launcher id: environment in
/// front of sandpad, and arguments after the program.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    pub env: Vec<(String, String)>,
    pub args: Vec<String>,
}

impl Family {
    pub fn identity(self, class: &str, launcher_id: &str) -> Identity {
        match self {
            Family::Firefox => Identity {
                env: vec![("MOZ_APP_REMOTINGNAME".into(), class.into())],
                args: vec![
                    "--class".into(),
                    class.into(),
                    "--name".into(),
                    class.into(),
                ],
            },
            Family::Chromium => Identity {
                env: vec![("CHROME_DESKTOP".into(), format!("{launcher_id}.desktop"))],
                args: vec![format!("--class={class}")],
            },
            Family::Other => Identity::default(),
        }
    }

    /// Strip the identity arguments and env of this family out, so they can
    /// be regenerated for a new class; returns what was left.
    pub fn strip_identity(self, env: &[(String, String)], args: &[String]) -> Identity {
        let env = env
            .iter()
            .filter(|(k, _)| !matches!(k.as_str(), "MOZ_APP_REMOTINGNAME" | "CHROME_DESKTOP"))
            .cloned()
            .collect();
        let mut out = Vec::new();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            if a == "--class" || a == "--name" {
                it.next();
                continue;
            }
            if a.starts_with("--class=") || a.starts_with("--name=") {
                continue;
            }
            out.push(a.clone());
        }
        Identity { env, args: out }
    }

    /// The class already set on a launcher of this family, if any.
    pub fn class_of(self, env: &[(String, String)], args: &[String]) -> Option<String> {
        let mut it = args.iter();
        while let Some(a) = it.next() {
            if a == "--class" {
                return it.next().cloned();
            }
            if let Some(c) = a.strip_prefix("--class=") {
                return Some(c.to_string());
            }
        }
        env.iter()
            .find(|(k, _)| k == "MOZ_APP_REMOTINGNAME")
            .map(|(_, v)| v.clone())
    }
}

/// `google-chrome` + `runet` -> `google-chrome-runet`: the default class,
/// launcher id and icon name of a new launcher.
pub fn default_slug(entry_id: &str, box_name: &str) -> String {
    let base = entry_id
        .rsplit('/')
        .next()
        .unwrap_or(entry_id)
        .trim_end_matches(".desktop");
    let base = base.rsplit('.').next().unwrap_or(base); // org.qbittorrent.qBittorrent -> qBittorrent
    let base = base.split('_').next().unwrap_or(base); // firefox_firefox (snap) -> firefox
    let base = base.to_lowercase();
    if box_name.is_empty() {
        format!("{base}-sandboxed")
    } else {
        format!("{base}-{box_name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families() {
        assert_eq!(
            Family::detect(
                "/snap/firefox/current/usr/lib/firefox/firefox",
                "firefox_firefox"
            ),
            Family::Firefox
        );
        assert_eq!(
            Family::detect("/opt/google/chrome/google-chrome", "google-chrome"),
            Family::Chromium
        );
        assert_eq!(
            Family::detect("/bin/qbittorrent", "org.qbittorrent.qBittorrent"),
            Family::Other
        );
    }

    #[test]
    fn identity_round_trip() {
        let id = Family::Chromium.identity("google-chrome-runet", "google-chrome-runet");
        assert_eq!(id.args, vec!["--class=google-chrome-runet"]);
        assert_eq!(id.env[0].1, "google-chrome-runet.desktop");
        let args: Vec<String> = ["--no-sandbox", "--class=google-chrome-runet", "--incognito"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            Family::Chromium.class_of(&id.env, &args).as_deref(),
            Some("google-chrome-runet")
        );
        let left = Family::Chromium.strip_identity(&id.env, &args);
        assert_eq!(left.args, vec!["--no-sandbox", "--incognito"]);
        assert!(left.env.is_empty());
    }

    #[test]
    fn slugs() {
        assert_eq!(
            default_slug("google-chrome", "runet"),
            "google-chrome-runet"
        );
        assert_eq!(default_slug("firefox_firefox", "runet"), "firefox-runet");
        assert_eq!(
            default_slug("org.qbittorrent.qBittorrent", "runet"),
            "qbittorrent-runet"
        );
        assert_eq!(default_slug("max", ""), "max-sandboxed");
    }
}
