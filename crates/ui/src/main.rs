//! sandpad-ui: the desktop launchers that run through sandpad, listed,
//! created and edited. A launcher is a `.desktop` file in
//! ~/.local/share/applications whose Exec goes through `sandpad`; the UI
//! reads everything from that line, so it has no configuration of its own.

mod desktop;
mod editor;
mod exec;
mod icon;
mod rules;
mod run;
mod theme;

use std::process::ExitCode;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme, IconName, Sizable, Theme, ThemeMode, WindowExt,
};
use gpui_kit::prelude::*;
use gpui_kit::*;

use desktop::Entry;
use editor::{Draft, SaveError};
use exec::Launch;

const USAGE: &str = "usage: sandpad-ui [--new | LAUNCHER_ID] [--size WxH] [--theme MODE]

  LAUNCHER_ID   open that launcher (the .desktop file name without the
                suffix) in the editor at start
  --new         start with the program picker for a new launcher
  --size WxH    the window size in pixels (default 1240x820)
  --theme MODE  system (default: follow the desktop's light/dark setting),
                light or dark; the footer switches it too
";

/// The exit status of a command line the editor cannot start with.
const USAGE_STATUS: u8 = 2;

/// Light or dark: the desktop's choice, or a fixed one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeChoice {
    const ALL: [ThemeChoice; 3] = [ThemeChoice::System, ThemeChoice::Light, ThemeChoice::Dark];

    fn label(self) -> &'static str {
        match self {
            ThemeChoice::System => "System",
            ThemeChoice::Light => "Light",
            ThemeChoice::Dark => "Dark",
        }
    }

    fn parse(s: &str) -> Option<ThemeChoice> {
        match s {
            "system" => Some(ThemeChoice::System),
            "light" => Some(ThemeChoice::Light),
            "dark" => Some(ThemeChoice::Dark),
            _ => None,
        }
    }

    /// Put the theme into effect for this window.
    fn apply(self, window: &mut Window, cx: &mut App) {
        match self {
            ThemeChoice::System => Theme::sync_system_appearance(Some(window), cx),
            ThemeChoice::Light => Theme::change(ThemeMode::Light, Some(window), cx),
            ThemeChoice::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
        }
    }
}

/// What the command line asks the window to start with.
#[derive(Debug, Default, Clone, PartialEq)]
struct Start {
    open: Option<String>,
    new: bool,
    size: Option<(f32, f32)>,
    theme: ThemeChoice,
}

/// A command line the editor cannot start with.
#[derive(Debug, thiserror::Error)]
enum UsageError {
    #[error("--size wants WxH, got '{value}'")]
    Size { value: String },
    #[error("--theme wants system, light or dark, got '{value}'")]
    Theme { value: String },
    #[error("unknown option '{option}'\n{}", USAGE)]
    Unknown { option: String },
}

/// What the arguments ask for: `None` for the usage text, else how the
/// window starts.
fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Option<Start>, UsageError> {
    let mut start = Start::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--new" => start.new = true,
            "--size" => {
                let value = args.next().unwrap_or_default();
                let size = value
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                start.size = Some(size.ok_or(UsageError::Size { value })?);
            }
            "--theme" => {
                let value = args.next().unwrap_or_default();
                start.theme = ThemeChoice::parse(&value).ok_or(UsageError::Theme { value })?;
            }
            _ if arg.starts_with('-') => return Err(UsageError::Unknown { option: arg }),
            _ => start.open = Some(arg.trim_end_matches(".desktop").to_string()),
        }
    }
    Ok(Some(start))
}

/// An error and its causes on one line, joined with `: `, as a
/// notification shows it.
pub fn one_line(error: &(dyn std::error::Error + 'static)) -> String {
    let mut line = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        line.push_str(": ");
        line.push_str(&error.to_string());
        cause = error.source();
    }
    line
}

fn main() -> ExitCode {
    let start = match parse_args(std::env::args().skip(1)) {
        Ok(Some(start)) => start,
        Ok(None) => {
            print!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("sandpad-ui: {error}");
            return ExitCode::from(USAGE_STATUS);
        }
    };
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            theme::install(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let (w, h) = start.size.unwrap_or((1240., 820.));
            let bounds = Bounds::centered(None, size(px(w), px(h)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("sandpad".into()),
                    ..Default::default()
                }),
                // what the task bar matches with sandpad-ui.desktop
                app_id: Some("sandpad-ui".into()),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| {
                    let mut ui = SandpadUi::new(start.theme, window, cx);
                    if start.new {
                        ui.start_new(cx);
                    } else if let Some(id) = &start.open {
                        match ui.entries.iter().position(|e| &e.id == id) {
                            Some(ix) => ui.select(ix, window, cx),
                            None => eprintln!("sandpad-ui: no sandboxed launcher '{id}'"),
                        }
                    }
                    ui
                })
            })
            .expect("failed to open the window");
            cx.activate(true);
        });
    ExitCode::SUCCESS
}

/// What the right pane shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pane {
    Empty,
    /// the editor, for `entries[ix]` or a new draft
    Editor,
    /// choosing a program for a new launcher
    Picker,
}

pub struct SandpadUi {
    entries: Vec<Entry>,
    /// installed applications a launcher can be made from
    programs: Vec<Entry>,
    selected: Option<usize>,
    pane: Pane,
    pub draft: Option<Draft>,
    search: Entity<InputState>,
    picker_search: Entity<InputState>,
    picker_box: Entity<InputState>,
    theme: ThemeChoice,
}

impl SandpadUi {
    fn new(theme: ThemeChoice, window: &mut Window, cx: &mut Context<Self>) -> Self {
        theme.apply(window, cx);
        // the desktop switching between light and dark reaches a window as an
        // appearance change; followed only while the choice is "system"
        let this = cx.weak_entity();
        window
            .observe_window_appearance(move |window, cx| {
                this.update(cx, |ui, cx| {
                    if ui.theme == ThemeChoice::System {
                        ThemeChoice::System.apply(window, cx);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        let mut observed = |cx: &mut Context<Self>, placeholder: &str, value: &str| {
            let placeholder = placeholder.to_string();
            let value = value.to_string();
            let state = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            });
            cx.observe(&state, |_, _, cx| cx.notify()).detach();
            state
        };
        let search = observed(cx, "Filter launchers", "");
        let picker_search = observed(cx, "Search installed applications", "");
        let picker_box = observed(cx, "box name (empty: the shared default box)", "");
        Self {
            entries: desktop::sandboxed_entries(),
            programs: desktop::system_entries(),
            selected: None,
            pane: Pane::Empty,
            draft: None,
            search,
            picker_search,
            picker_box,
            theme,
        }
    }

    fn set_theme(&mut self, theme: ThemeChoice, window: &mut Window, cx: &mut Context<Self>) {
        self.theme = theme;
        theme.apply(window, cx);
        cx.notify();
    }

    fn select(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(entry) = self.entries.get(ix) {
            self.draft = Some(Draft::from_entry(entry, window, cx));
            self.selected = Some(ix);
            self.pane = Pane::Editor;
            cx.notify();
        }
    }

    fn start_new(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        self.draft = None;
        self.pane = Pane::Picker;
        cx.notify();
    }

    fn pick_program(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let box_name = self.picker_box.read(cx).value().trim().to_string();
        if let Some(program) = self.programs.get(ix) {
            self.draft = Some(Draft::from_program(program, &box_name, window, cx));
            self.pane = Pane::Editor;
            cx.notify();
        }
    }

    // The actions behind the footer buttons. Deleting comes later; for now
    // it says what it would do.

    /// Write the draft as a desktop entry: check it, draw its badged icon,
    /// write the file, then show the saved launcher.
    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.draft else { return };
        let creating = d.existing.is_none();
        match Self::write_draft(d, cx) {
            Ok(path) => {
                // menus that cache MIME handlers; the desktop sees the file itself
                match std::process::Command::new("update-desktop-database")
                    .arg(desktop::user_applications_dir())
                    .status()
                {
                    Ok(done) if done.success() => {}
                    Ok(done) => eprintln!("sandpad-ui: update-desktop-database: {done}"),
                    Err(error) => eprintln!("sandpad-ui: update-desktop-database: {error}"),
                }
                self.entries = desktop::sandboxed_entries();
                match self.entries.iter().position(|e| e.path == path) {
                    Some(ix) => self.select(ix, window, cx),
                    None => cx.notify(),
                }
                window.push_notification(
                    Notification::success(path.display().to_string()).title(if creating {
                        "Launcher created"
                    } else {
                        "Launcher saved"
                    }),
                    cx,
                );
            }
            Err(error) => window.push_notification(
                Notification::error(one_line(&error)).title(if creating {
                    "Not created"
                } else {
                    "Not saved"
                }),
                cx,
            ),
        }
    }

    fn write_draft(d: &Draft, cx: &App) -> Result<std::path::PathBuf, SaveError> {
        let text = |state: &Entity<InputState>| state.read(cx).value().trim().to_string();
        if text(&d.name).is_empty() {
            return Err(SaveError::NoName);
        }
        if text(&d.program).is_empty() {
            return Err(SaveError::NoCommand);
        }
        let opts = d.opts(cx);
        opts.validate_network()?;
        opts.validate_machine_id()?;
        let dir = desktop::user_applications_dir();
        let id = text(&d.id);
        // before anything is drawn or written: is the file name free?
        let target = desktop::target_for(&dir, &id, d.existing.as_deref())?;
        exec::desktop_id(opts, &target)?;
        if let Some((base, badge, out)) = d.badge_request(cx)? {
            icon::badge(&base, &badge, &out)?;
        }
        Ok(desktop::write_entry(
            &dir,
            &id,
            &d.desktop_file(cx),
            d.existing.as_deref(),
        )?)
    }

    pub fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.draft.as_ref().and_then(|d| d.existing.clone()) {
            window.push_notification(
                Notification::warning(format!("Would remove {}", path.display()))
                    .title("Not implemented yet"),
                cx,
            );
        }
    }

    /// Run the launcher as the form shows it, saved or not. A command that
    /// fails says so when it ends, with its last words.
    pub fn launch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.draft else { return };
        let name = d.name.read(cx).value().trim().to_string();
        let name = if name.is_empty() {
            "The launcher".to_string()
        } else {
            name
        };
        if d.program.read(cx).value().trim().is_empty() {
            window.push_notification(
                Notification::error("the launcher needs a command to run").title("Not launched"),
                cx,
            );
            return;
        }
        let exec = d.launch(&[], cx).to_exec();
        let command = exec::command(&exec, &d.target_path(cx).to_string_lossy());
        let mut started = match run::start(&command) {
            Ok(started) => started,
            Err(error) => {
                window.push_notification(
                    Notification::error(one_line(&error)).title("Not launched"),
                    cx,
                );
                return;
            }
        };
        window.push_notification(
            Notification::info(exec::join(&command)).title(format!("{name}: started")),
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let end = loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(300))
                    .await;
                if let Some(end) = started.poll() {
                    break end;
                }
            };
            if let Err(error) = end {
                let why = one_line(&error);
                let shown = this.update_in(cx, |_, window, cx| {
                    window.push_notification(
                        Notification::error(why.clone()).title(format!("{name}: failed")),
                        cx,
                    );
                });
                // the window is closed: the terminal is what is left to say it in
                if shown.is_err() {
                    eprintln!("sandpad-ui: {name}: failed: {why}");
                }
            }
        })
        .detach();
    }

    pub fn revert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.selected {
            Some(ix) => self.select(ix, window, cx),
            None => self.start_new(cx),
        }
    }

    // ---- rendering ----

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let filter = self.search.read(cx).value().to_lowercase();
        let rows: Vec<AnyElement> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                filter.is_empty()
                    || e.name().to_lowercase().contains(&filter)
                    || e.id.to_lowercase().contains(&filter)
            })
            .map(|(ix, e)| self.render_entry_row(ix, e, cx))
            .collect();
        v_flex()
            .w(px(320.))
            .flex_shrink_0()
            .h_full()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .pt_4()
                    .pb_2()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Sandboxed launchers"),
                    )
                    .child(
                        Button::new("new")
                            .primary()
                            .icon(IconName::Plus)
                            .label("New")
                            .on_click(cx.listener(|this, _, _, cx| this.start_new(cx))),
                    ),
            )
            .child(div().px_4().pb_2().child(Input::new(&self.search)))
            .child(
                v_flex()
                    .id("entries")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_2()
                    .pb_2()
                    .gap_1()
                    .children(rows)
                    .when(self.entries.is_empty(), |el| {
                        el.child(
                            div()
                                .p_4()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(
                                    "No launcher runs through sandpad yet. Create one with New.",
                                ),
                        )
                    }),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_2()
                    .border_t_1()
                    .border_color(cx.theme().sidebar_border)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(desktop::user_applications_dir().display().to_string()),
                    )
                    .child(self.render_theme_switch(cx)),
            )
    }

    /// System / Light / Dark, the current one filled.
    fn render_theme_switch(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_0p5()
            .children(ThemeChoice::ALL.into_iter().map(|choice| {
                let active = self.theme == choice;
                Button::new(choice.label())
                    .small()
                    .compact()
                    .when(active, |b| b.primary())
                    .when(!active, |b| b.ghost())
                    .label(choice.label())
                    .tooltip(match choice {
                        ThemeChoice::System => "follow the desktop's light/dark setting",
                        ThemeChoice::Light => "light theme",
                        ThemeChoice::Dark => "dark theme",
                    })
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.set_theme(choice, window, cx)),
                    )
            }))
    }

    fn render_entry_row(&self, ix: usize, e: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let active = self.selected == Some(ix) && self.pane == Pane::Editor;
        let launch = e.exec().and_then(|x| Launch::parse(&x));
        let (box_name, program, badges) = match &launch {
            Some(l) => {
                let box_name = l.opts.box_.clone().unwrap_or_else(|| "default".into());
                let program = l
                    .program
                    .rsplit('/')
                    .next()
                    .unwrap_or(&l.program)
                    .to_string();
                let mut badges = Vec::new();
                if l.opts.net() {
                    badges.push("net");
                }
                if l.opts.x11() {
                    badges.push("x11");
                }
                if l.opts.camera() {
                    badges.push("camera");
                }
                if l.opts.usb() {
                    badges.push("usb");
                }
                if l.opts.askroot() || l.opts.root {
                    badges.push("root");
                }
                (box_name, program, badges)
            }
            None => ("?".into(), "unparsable Exec".into(), vec![]),
        };
        let icon = e.icon().unwrap_or_default();
        let icon_el: AnyElement = match icon::preview(&icon) {
            Some(path) => img(path).size(px(36.)).flex_shrink_0().into_any_element(),
            None => div()
                .size(px(36.))
                .flex_shrink_0()
                .rounded_md()
                .bg(cx.theme().muted)
                .into_any_element(),
        };
        h_flex()
            .id(("entry", ix))
            .items_center()
            .gap_3()
            .px_2()
            .py_2()
            .rounded_md()
            .cursor_pointer()
            .when(active, |el| el.bg(cx.theme().list_active))
            .hover(|s| s.bg(cx.theme().list_hover))
            .on_click(cx.listener(move |this, _, window, cx| this.select(ix, window, cx)))
            .child(icon_el)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(div().text_sm().truncate().child(e.name()))
                    .child(
                        div()
                            .text_xs()
                            .truncate()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{box_name} · {program}")),
                    )
                    .child(
                        h_flex().gap_1().children(
                            badges
                                .into_iter()
                                .map(|b| Tag::secondary().child(b).into_any_element()),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn render_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let filter = self.picker_search.read(cx).value().to_lowercase();
        let matches: Vec<(usize, &Entry)> = self
            .programs
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                filter.is_empty()
                    || e.name().to_lowercase().contains(&filter)
                    || e.id.to_lowercase().contains(&filter)
            })
            .take(60)
            .collect();
        v_flex()
            .size_full()
            .p_5()
            .gap_4()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("New sandboxed launcher"),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .child(div().w(px(150.)).text_sm().child("Box"))
                    .child(div().w(px(320.)).child(Input::new(&self.picker_box)))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("names the launcher, its icon and its window class: google-chrome-<box>"),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .child(div().w(px(150.)).text_sm().child("Program"))
                    .child(div().flex_1().child(Input::new(&self.picker_search))),
            )
            .child(
                v_flex()
                    .id("programs")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_1()
                    .children(matches.into_iter().map(|(ix, e)| {
                        let icon = e.icon().unwrap_or_default();
                        let icon_el: AnyElement = match icon::preview(&icon) {
                            Some(path) => img(path).size(px(28.)).flex_shrink_0().into_any_element(),
                            None => div().size(px(28.)).flex_shrink_0().into_any_element(),
                        };
                        h_flex()
                            .id(("program", ix))
                            .items_center()
                            .gap_3()
                            .px_3()
                            .py_1p5()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|s| s.bg(cx.theme().list_hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pick_program(ix, window, cx)
                            }))
                            .child(icon_el)
                            .child(div().text_sm().child(e.name()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(e.id.clone()),
                            )
                    })),
            )
    }
}

impl Render for SandpadUi {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let right: AnyElement = match self.pane {
            Pane::Empty => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(cx.theme().muted_foreground)
                .child("Select a launcher on the left, or create a new one.")
                .into_any_element(),
            Pane::Picker => self.render_picker(cx).into_any_element(),
            Pane::Editor => match self.draft.take() {
                Some(d) => {
                    let el = d.render(window, cx).into_any_element();
                    self.draft = Some(d);
                    el
                }
                None => div().into_any_element(),
            },
        };
        h_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.render_sidebar(cx))
            .child(div().flex_1().min_w_0().h_full().child(right))
    }
}

#[cfg(test)]
mod tests {
    use super::{one_line, parse_args, Start, ThemeChoice, USAGE};

    fn parse(args: &[&str]) -> Result<Option<Start>, String> {
        parse_args(args.iter().map(|arg| arg.to_string())).map_err(|error| one_line(&error))
    }

    #[test]
    fn the_command_line_says_how_the_window_starts() {
        let start = parse(&[
            "--size",
            "800x600",
            "--theme",
            "dark",
            "firefox-runet.desktop",
        ])
        .unwrap()
        .unwrap();
        assert_eq!(start.size, Some((800., 600.)));
        assert_eq!(start.theme, ThemeChoice::Dark);
        assert_eq!(start.open.as_deref(), Some("firefox-runet"));
        assert_eq!(parse(&["--new", "--help"]), Ok(None));
    }

    #[test]
    fn a_command_line_mistake_is_named() {
        assert_eq!(
            parse(&["--size", "800"]),
            Err("--size wants WxH, got '800'".into())
        );
        assert_eq!(
            parse(&["--theme"]),
            Err("--theme wants system, light or dark, got ''".into())
        );
        assert_eq!(
            parse(&["--colour"]),
            Err(format!("unknown option '--colour'\n{USAGE}"))
        );
    }
}
