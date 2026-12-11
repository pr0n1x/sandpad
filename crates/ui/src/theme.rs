//! The colours. GPUI Kit's own dark theme is near-black; ours is a softer
//! grey, in the key of Breeze Dark, so the window sits next to the desktop's
//! other windows instead of punching a hole in the screen. The JSON carries
//! the Kit's complete "Default Dark" colour set with ours written over it: a
//! colour a theme file leaves out falls back to the Kit's code defaults, not
//! to that set, and the primary buttons go white on white.

use gpui_kit::component::{Theme, ThemeRegistry};
use gpui_kit::App;

const DARK: &str = include_str!("../themes/sandpad-dark.json");
const DARK_NAME: &str = "Sandpad Dark";

/// Register the palette and make it what dark mode switches to. Call after
/// `gpui_kit::init`, before any window.
pub fn install(cx: &mut App) {
    let registry = ThemeRegistry::global_mut(cx);
    if let Err(error) = registry.load_themes_from_str(DARK) {
        eprintln!("sandpad-ui: the built-in dark theme does not parse: {error}");
        return;
    }
    let Some(config) = registry.themes().get(DARK_NAME).cloned() else {
        eprintln!("sandpad-ui: the built-in dark theme is missing after loading");
        return;
    };
    Theme::global_mut(cx).dark_theme = config;
}
