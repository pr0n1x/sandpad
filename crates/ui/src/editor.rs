//! The launcher editor: a draft of one sandboxed launcher, held in input
//! states and toggles, and the form that edits it. Every field maps to a
//! piece of the `Exec` line or the `.desktop` file; the preview at the
//! bottom is recomputed from the fields on every render, so what is shown
//! is what would be written.

use std::collections::BTreeMap;
use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::group_box::GroupBox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, IconName, IndexPath};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::desktop::{DesktopFile, Entry, MAIN};
use crate::exec::{self, listen_mode, listen_specs, Launch, FIELD_CODES};
use crate::icon;
use crate::rules::{self, Family};
use crate::SandpadUi;
use sandpad::cli::{BindArg, BindKind, Cli, Joining, Permission};

type Choice = Entity<SelectState<Vec<SharedString>>>;

/// Why a draft was not saved: a field it cannot be saved with, or the
/// failure of the step that draws its icon or writes its file.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("the launcher needs a name")]
    NoName,
    #[error("the launcher needs a command to run")]
    NoCommand,
    #[error("the icon to badge isn't found: '{base}'")]
    NoBaseIcon { base: String },
    #[error("'{name}' can't be the badged icon's name")]
    BadIconName { name: String },
    #[error("a flag of your own can't be picked here yet; use a built-in flag or a mark")]
    OwnFlag,
    #[error(transparent)]
    Desktop(#[from] crate::desktop::DesktopError),
    #[error(transparent)]
    Options(#[from] sandpad::cli::CliError),
    #[error(transparent)]
    Icon(#[from] icon::IconError),
}

/// Make a text input the window re-renders on.
fn input(
    window: &mut Window,
    cx: &mut Context<SandpadUi>,
    placeholder: &str,
    value: &str,
) -> Entity<InputState> {
    let placeholder = placeholder.to_string();
    let value = value.to_string();
    let state = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(placeholder)
            .default_value(value)
    });
    cx.observe(&state, |_, _, cx| cx.notify()).detach();
    state
}

fn choice(
    window: &mut Window,
    cx: &mut Context<SandpadUi>,
    items: Vec<SharedString>,
    selected: usize,
) -> Choice {
    let state = cx.new(|cx| SelectState::new(items, Some(IndexPath::new(selected)), window, cx));
    cx.observe(&state, |_, _, cx| cx.notify()).detach();
    state
}

fn value(state: &Entity<InputState>, cx: &App) -> String {
    state.read(cx).value().trim().to_string()
}

fn chosen(state: &Choice, cx: &App) -> Option<SharedString> {
    state.read(cx).selected_value().cloned()
}

/// The host's network interfaces, and `saved` — a launcher's own, which
/// may be down right now (a VPN's) and must not get lost for that.
fn interface_names(saved: &[&str]) -> Vec<SharedString> {
    let mut names: Vec<String> = std::fs::read_dir("/sys/class/net")
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n != "lo")
                .collect()
        })
        .unwrap_or_default();
    names.extend(saved.iter().map(|s| s.to_string()));
    names.sort();
    names.dedup();
    names.into_iter().map(SharedString::from).collect()
}

/// What `-n` can be pinned to: nothing, or one of the interfaces.
fn interfaces(saved: &[&str]) -> Vec<SharedString> {
    std::iter::once("any (default route)".into())
        .chain(interface_names(saved))
        .collect()
}

pub struct BindRow {
    pub kind: Choice,
    pub dir: Entity<InputState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconMode {
    /// `Icon=` names an icon that already exists
    Existing,
    /// badge a base icon and install the result (the sandpad-icon port)
    Badge,
}

pub struct Draft {
    /// the file being edited; `None` for a new launcher
    pub existing: Option<PathBuf>,
    /// the desktop file the launcher is built on: the existing one, or the
    /// program's own entry for a new launcher
    pub template: DesktopFile,
    pub base_id: String,
    pub family: Family,

    // launcher
    pub name: Entity<InputState>,
    pub comment: Entity<InputState>,
    pub id: Entity<InputState>,
    pub categories: Entity<InputState>,
    pub inherit_mime: bool,
    pub wrap_actions: bool,
    pub class: Entity<InputState>,
    pub identity: bool,

    // icon
    pub icon_mode: IconMode,
    pub icon_name: Entity<InputState>,
    pub badge_base: Entity<InputState>,
    pub badge_kind: usize,
    pub badge_mark: Entity<InputState>,
    pub badge_flag: Choice,
    pub badge_out: Entity<InputState>,

    // program
    pub program: Entity<InputState>,

    // sandbox
    pub desktop: Entity<InputState>,
    pub profile: Entity<InputState>,
    pub box_mode: usize,
    pub box_name: Entity<InputState>,
    pub net: bool,
    pub iface: Choice,
    /// further -n=IFACE: interfaces whose own routes are reachable as well
    pub via: Vec<Choice>,
    pub ipv6: bool,
    pub timezone: Entity<InputState>,
    pub machine_id: Entity<InputState>,
    pub ip_route: Entity<InputState>,
    pub ip6_route: Entity<InputState>,
    pub dns: Entity<InputState>,
    pub no_map_gw: bool,
    pub daemon: bool,
    /// -l: 0 default, 1 none, 2 listed ports, 3 explicit auto over a profile
    pub listen_mode: usize,
    /// -l port specs, separated by spaces
    pub listen_ports: Entity<InputState>,
    pub x11: bool,
    pub camera: bool,
    pub mediactl: bool,
    pub usb: bool,
    pub askroot: bool,
    pub docker: bool,
    pub dndwhost: bool,
    pub colorpick: bool,
    pub screenshot: bool,
    pub noninteractive: bool,
    pub screencast: bool,
    pub persistent_screencast: bool,
    pub root: bool,
    pub snap: bool,
    /// --own paths: no field of their own yet, kept as the launcher has them
    pub own: Vec<String>,
    /// -e overrides inside the box are separate from the launcher's env prefix.
    command_env: BTreeMap<String, String>,
    pub joining: Joining,
    pub separate: bool,
    pub zygote: Entity<InputState>,
    pub binds: Vec<BindRow>,
    pub chdir: Entity<InputState>,

    // program arguments and environment
    pub args: Vec<Entity<InputState>>,
    pub field_code: Choice,
    pub env: Vec<(Entity<InputState>, Entity<InputState>)>,

    pub show_file: bool,
}

impl Draft {
    /// Edit an existing sandboxed launcher.
    pub fn from_entry(entry: &Entry, window: &mut Window, cx: &mut Context<SandpadUi>) -> Draft {
        let launch = entry
            .exec()
            .and_then(|e| Launch::parse(&e))
            .unwrap_or_default();
        let main = entry.file.main().cloned().unwrap_or_default();
        let family = Family::detect(&launch.program, &entry.id);
        let class = family
            .class_of(&launch.env, &launch.args)
            .or_else(|| main.get("StartupWMClass").map(str::to_string))
            .unwrap_or_default();
        let rest = family.strip_identity(&launch.env, &launch.args);
        let (args, code) = Launch {
            args: rest.args,
            ..Default::default()
        }
        .plain_args();
        let icon_name = main.get("Icon").unwrap_or_default().to_string();
        let mut d = Draft::blank(window, cx, entry.file.clone(), entry.id.clone(), family);
        d.existing = Some(entry.path.clone());
        d.set_text(
            &d.name.clone(),
            main.get("Name").unwrap_or_default(),
            window,
            cx,
        );
        d.set_text(
            &d.comment.clone(),
            main.get("Comment").unwrap_or_default(),
            window,
            cx,
        );
        d.set_text(&d.id.clone(), &entry.id, window, cx);
        d.set_text(
            &d.categories.clone(),
            main.get("Categories").unwrap_or_default(),
            window,
            cx,
        );
        d.inherit_mime = main.get("MimeType").is_some();
        d.wrap_actions = !entry.file.actions().is_empty();
        d.identity = family != Family::Other && !class.is_empty();
        d.set_text(&d.class.clone(), &class, window, cx);
        d.set_text(&d.icon_name.clone(), &icon_name, window, cx);
        d.set_text(&d.badge_out.clone(), &icon_name, window, cx);
        d.set_text(&d.program.clone(), &launch.program, window, cx);
        d.apply_opts(&launch.opts, window, cx);
        d.args = args
            .iter()
            .map(|a| input(window, cx, "argument", a))
            .collect();
        d.env = rest
            .env
            .iter()
            .map(|(k, v)| (input(window, cx, "NAME", k), input(window, cx, "value", v)))
            .collect();
        let code_ix = FIELD_CODES
            .iter()
            .position(|(c, _)| Some(*c) == code.as_deref())
            .unwrap_or(0);
        d.field_code = choice(
            window,
            cx,
            FIELD_CODES
                .iter()
                .map(|(_, l)| SharedString::from(*l))
                .collect(),
            code_ix,
        );
        d
    }

    /// A new launcher for `base`, a program's own desktop entry, in box
    /// `box_name` (empty: the shared default box).
    pub fn from_program(
        base: &Entry,
        box_name: &str,
        window: &mut Window,
        cx: &mut Context<SandpadUi>,
    ) -> Draft {
        let main = base.file.main().cloned().unwrap_or_default();
        let words = exec::split(main.get("Exec").unwrap_or_default());
        let program = words.first().cloned().unwrap_or_default();
        let (args, code) = Launch {
            args: words.iter().skip(1).cloned().collect(),
            ..Default::default()
        }
        .plain_args();
        let family = Family::detect(&program, &base.id);
        let slug = rules::default_slug(&base.id, box_name);
        let base_icon = main.get("Icon").unwrap_or_default().to_string();
        let mut d = Draft::blank(window, cx, base.file.clone(), base.id.clone(), family);
        let name = main.get("Name").unwrap_or(&base.id);
        let name = if box_name.is_empty() {
            format!("{name} (sandboxed)")
        } else {
            format!("{name} ({box_name})")
        };
        d.set_text(&d.name.clone(), &name, window, cx);
        d.set_text(
            &d.comment.clone(),
            main.get("Comment").unwrap_or_default(),
            window,
            cx,
        );
        d.set_text(&d.id.clone(), &slug, window, cx);
        d.set_text(
            &d.categories.clone(),
            main.get("Categories").unwrap_or_default(),
            window,
            cx,
        );
        d.inherit_mime = main.get("MimeType").is_some();
        d.wrap_actions = !base.file.actions().is_empty();
        d.identity = family != Family::Other;
        d.set_text(&d.class.clone(), &slug, window, cx);
        d.icon_mode = IconMode::Badge;
        d.set_text(&d.icon_name.clone(), &base_icon, window, cx);
        d.set_text(&d.badge_base.clone(), &base_icon, window, cx);
        d.set_text(&d.badge_out.clone(), &slug, window, cx);
        d.set_text(&d.program.clone(), &program, window, cx);
        if !box_name.is_empty() {
            d.box_mode = 1;
            d.set_text(&d.box_name.clone(), box_name, window, cx);
        }
        d.net = true;
        let mut args = args;
        if family.wants_no_sandbox() && !args.iter().any(|a| a == "--no-sandbox") {
            args.insert(0, "--no-sandbox".into());
        }
        d.args = args
            .iter()
            .map(|a| input(window, cx, "argument", a))
            .collect();
        let code_ix = FIELD_CODES
            .iter()
            .position(|(c, _)| Some(*c) == code.as_deref())
            .unwrap_or(0);
        d.field_code = choice(
            window,
            cx,
            FIELD_CODES
                .iter()
                .map(|(_, l)| SharedString::from(*l))
                .collect(),
            code_ix,
        );
        d
    }

    fn blank(
        window: &mut Window,
        cx: &mut Context<SandpadUi>,
        template: DesktopFile,
        base_id: String,
        family: Family,
    ) -> Draft {
        let flags: Vec<SharedString> = icon::BUILTIN_FLAGS
            .iter()
            .map(|(id, label)| SharedString::from(format!("{id}  {label}")))
            .chain(std::iter::once("a PNG/SVG of your own…".into()))
            .collect();
        Draft {
            existing: None,
            template,
            base_id,
            family,
            name: input(window, cx, "Name shown in menus", ""),
            comment: input(window, cx, "Comment (tooltip)", ""),
            id: input(window, cx, "file name, without .desktop", ""),
            categories: input(window, cx, "Network;WebBrowser;", ""),
            inherit_mime: true,
            wrap_actions: true,
            class: input(window, cx, "WM class", ""),
            identity: family != Family::Other,
            icon_mode: IconMode::Existing,
            icon_name: input(window, cx, "icon name or path", ""),
            badge_base: input(window, cx, "icon to badge: name or path", ""),
            badge_kind: 0,
            badge_mark: input(window, cx, "#", "#"),
            badge_flag: choice(window, cx, flags, 0),
            badge_out: input(window, cx, "installed as", ""),
            program: input(window, cx, "/usr/bin/program", ""),
            desktop: input(window, cx, "%k for this launcher, or a .desktop path", ""),
            profile: input(window, cx, "optional name from ~/sandpad/profile.toml", ""),
            box_mode: 0,
            box_name: input(window, cx, "box name, or a directory", ""),
            net: false,
            iface: choice(window, cx, interfaces(&[]), 0),
            via: Vec::new(),
            ipv6: false,
            timezone: input(window, cx, "host time zone, or e.g. Asia/Tokyo", ""),
            machine_id: input(window, cx, "32 hex digits or random", ""),
            ip_route: input(window, cx, "inherited, or an IPv4 gateway", ""),
            ip6_route: input(window, cx, "inherited, or an IPv6 gateway", ""),
            dns: input(
                window,
                cx,
                "inherit, none or comma-separated IP addresses",
                "",
            ),
            no_map_gw: false,
            listen_mode: 0,
            listen_ports: input(window, cx, "8080 8000-8010 8443:443 5353/udp", ""),
            daemon: false,
            x11: false,
            camera: false,
            mediactl: false,
            usb: false,
            askroot: false,
            docker: false,
            dndwhost: false,
            colorpick: false,
            screenshot: false,
            noninteractive: false,
            screencast: false,
            persistent_screencast: false,
            root: false,
            snap: false,
            own: Vec::new(),
            command_env: BTreeMap::new(),
            joining: Joining::Attached,
            separate: false,
            zygote: input(window, cx, "sandbox id", ""),
            binds: Vec::new(),
            chdir: input(window, cx, "directory the app starts in", ""),
            args: Vec::new(),
            field_code: choice(
                window,
                cx,
                FIELD_CODES
                    .iter()
                    .map(|(_, l)| SharedString::from(*l))
                    .collect(),
                0,
            ),
            env: Vec::new(),
            show_file: false,
        }
    }

    fn set_text(
        &self,
        state: &Entity<InputState>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<SandpadUi>,
    ) {
        let text = text.to_string();
        state.update(cx, |s, cx| s.set_value(text, window, cx));
    }

    fn apply_opts(&mut self, o: &Cli, window: &mut Window, cx: &mut Context<SandpadUi>) {
        self.joining = o.joining();
        self.separate = o.separate;
        self.set_text(
            &self.zygote.clone(),
            o.zygote.as_deref().unwrap_or(""),
            window,
            cx,
        );
        match &o.box_ {
            None => self.box_mode = 0,
            Some(n) => {
                self.box_mode = 1;
                self.set_text(&self.box_name.clone(), n, window, cx);
            }
        }
        self.net = o.net();
        let saved: Vec<&str> = o.out_if().into_iter().collect();
        let ifaces = interfaces(&saved);
        let ix = o
            .out_if()
            .and_then(|i| ifaces.iter().position(|n| n.as_ref() == i))
            .unwrap_or(0);
        self.iface = choice(window, cx, ifaces, ix);
        self.via = o
            .via_ifs()
            .iter()
            .map(|i| via_choice(Some(i), &[], window, cx))
            .collect();
        self.ipv6 = o.ipv6;
        self.no_map_gw = o.no_map_gw;
        for (field, text) in [
            (self.desktop.clone(), &o.desktop),
            (self.profile.clone(), &o.profile),
            (self.timezone.clone(), &o.timezone),
            (self.machine_id.clone(), &o.machine_id),
            (self.ip_route.clone(), &o.ip_route),
            (self.ip6_route.clone(), &o.ip6_route),
            (self.dns.clone(), &o.dns),
        ] {
            self.set_text(&field, text.as_deref().unwrap_or(""), window, cx);
        }
        let (mode, ports) = listen_mode(o);
        self.listen_mode = mode;
        self.set_text(&self.listen_ports.clone(), &ports.join(" "), window, cx);
        self.daemon = o.daemon;
        self.x11 = o.x11();
        self.camera = o.camera();
        self.mediactl = o.mediactl();
        self.usb = o.usb();
        self.askroot = o.askroot();
        self.docker = o.docker();
        self.dndwhost = o.dndwhost();
        self.colorpick = o.colorpick();
        self.screenshot = o.screenshot();
        self.noninteractive = o.noninteractive();
        self.screencast = o.screencast();
        self.persistent_screencast = o.persistent_screencast();
        self.root = o.root;
        self.snap = o.snap;
        self.own = o.own.clone();
        self.command_env = o.env.clone();
        self.binds = o
            .bind_args
            .iter()
            .map(|b| self.bind_row(b.kind, &b.dir, window, cx))
            .collect();
        self.set_text(
            &self.chdir.clone(),
            o.chdir.as_deref().unwrap_or(""),
            window,
            cx,
        );
    }

    fn bind_row(
        &self,
        kind: BindKind,
        dir: &str,
        window: &mut Window,
        cx: &mut Context<SandpadUi>,
    ) -> BindRow {
        let ix = BindKind::ALL.iter().position(|k| *k == kind).unwrap_or(0);
        BindRow {
            kind: choice(
                window,
                cx,
                BindKind::ALL
                    .iter()
                    .map(|k| SharedString::from(bind_label(*k)))
                    .collect(),
                ix,
            ),
            dir: input(window, cx, "/path/to/dir", dir),
        }
    }

    pub fn add_bind(&mut self, window: &mut Window, cx: &mut Context<SandpadUi>) {
        let row = self.bind_row(BindKind::Rw, "", window, cx);
        self.binds.push(row);
    }

    /// One more interface, the first that isn't chosen yet.
    pub fn add_via(&mut self, window: &mut Window, cx: &mut Context<SandpadUi>) {
        let mut taken: Vec<SharedString> = self.via.iter().filter_map(|v| chosen(v, cx)).collect();
        taken.extend(chosen(&self.iface, cx));
        if interface_names(&[]).iter().any(|n| !taken.contains(n)) {
            self.via.push(via_choice(None, &taken, window, cx));
        }
    }

    /// Whether `-n` is pinned to an interface: only then can more be added.
    fn pinned(&self, cx: &App) -> bool {
        self.iface
            .read(cx)
            .selected_index(cx)
            .is_some_and(|ix| ix.row > 0)
    }

    pub fn add_arg(&mut self, window: &mut Window, cx: &mut Context<SandpadUi>) {
        self.args.push(input(window, cx, "argument", ""));
    }

    pub fn add_env(&mut self, window: &mut Window, cx: &mut Context<SandpadUi>) {
        self.env.push((
            input(window, cx, "NAME", ""),
            input(window, cx, "value", ""),
        ));
    }

    // ---- what the fields amount to ----

    pub fn opts(&self, cx: &App) -> Cli {
        let zygote = value(&self.zygote, cx);
        let box_name = value(&self.box_name, cx);
        let iface = self
            .iface
            .read(cx)
            .selected_index(cx)
            .filter(|ix| ix.row > 0)
            .and_then(|_| chosen(&self.iface, cx))
            .map(|s| s.to_string());
        let mut o = Cli::default();
        o.interactive = self.joining == Joining::Interactive;
        o.detach = self.joining == Joining::Detached;
        o.separate = self.separate;
        o.zygote = (!zygote.is_empty()).then_some(zygote);
        o.daemon = self.daemon;
        o.box_ = (self.box_mode == 1 && !box_name.is_empty()).then_some(box_name);
        o.bind_args = self
            .binds
            .iter()
            .filter_map(|b| {
                let dir = value(&b.dir, cx);
                let kind = b
                    .kind
                    .read(cx)
                    .selected_index(cx)
                    .map(|ix| BindKind::ALL[ix.row.min(2)])
                    .unwrap_or(BindKind::Rw);
                (!dir.is_empty()).then_some(BindArg { kind, dir })
            })
            .collect();
        let optional = |field| Some(value(field, cx)).filter(|s| !s.is_empty());
        o.desktop = optional(&self.desktop);
        o.profile = optional(&self.profile);
        o.chdir = optional(&self.chdir);
        o.timezone = optional(&self.timezone);
        o.machine_id = optional(&self.machine_id);
        if self.net {
            // the interfaces as sandpad reads them: the first is the one
            // traffic leaves through, a bare -n is the empty one; without a
            // first interface a further one would become it
            o.net_ifs = match iface {
                Some(iface) => std::iter::once(iface)
                    .chain(
                        self.via
                            .iter()
                            .filter_map(|v| chosen(v, cx))
                            .map(|v| v.to_string()),
                    )
                    .collect(),
                None => vec![String::new()],
            };
        }
        let profile = o.profile.is_some();
        if self.net || profile {
            o.ipv6 = self.ipv6;
            o.dns = optional(&self.dns);
            o.no_map_gw = self.no_map_gw;
            if o.out_if().is_some() || (profile && !self.net) {
                o.ip_route = optional(&self.ip_route);
                if self.ipv6 || profile {
                    o.ip6_route = optional(&self.ip6_route);
                }
            }
            o.listen_specs = listen_specs(self.listen_mode, &value(&self.listen_ports, cx));
        }
        o.x11_flag = self.x11;
        o.permissions = [
            (self.camera, Permission::Camera),
            (self.mediactl, Permission::Mediactl),
            (self.usb, Permission::Usb),
            (self.askroot, Permission::Root),
            (self.docker, Permission::Docker),
            (self.dndwhost, Permission::Dndwhost),
            (self.colorpick && !self.screenshot, Permission::Colorpick),
            (
                self.screenshot && !self.noninteractive,
                Permission::Screenshot,
            ),
            (self.noninteractive, Permission::ScreenshotNoninteractive),
            (
                self.screencast && !self.persistent_screencast,
                Permission::Screencast,
            ),
            (self.persistent_screencast, Permission::ScreencastPersistent),
        ]
        .iter()
        .filter_map(|(on, permission)| on.then_some(*permission))
        .collect();
        o.root = self.root;
        o.snap = self.snap;
        o.own = self.own.clone();
        o.env = self.command_env.clone();
        o
    }

    /// The box as named for icons and slugs: `runet`, or `` for the default.
    pub fn box_label(&self, cx: &App) -> String {
        match self.box_mode {
            1 => value(&self.box_name, cx),
            _ => String::new(),
        }
    }

    /// The Exec line for the main entry (`extra` empty) or an action.
    pub fn launch(&self, extra: &[String], cx: &App) -> Launch {
        let class = value(&self.class, cx);
        let id = value(&self.id, cx);
        let identity = if self.identity && !class.is_empty() {
            self.family.identity(&class, &id)
        } else {
            Default::default()
        };
        let mut env: Vec<(String, String)> = self
            .env
            .iter()
            .filter_map(|(k, v)| {
                let k = value(k, cx);
                (!k.is_empty()).then(|| (k, value(v, cx)))
            })
            .collect();
        env.extend(identity.env);
        let mut args: Vec<String> = self
            .args
            .iter()
            .map(|a| value(a, cx))
            .filter(|a| !a.is_empty())
            .collect();
        args.extend(extra.iter().cloned());
        args.extend(identity.args);
        let code_ix = self
            .field_code
            .read(cx)
            .selected_index(cx)
            .map(|ix| ix.row)
            .unwrap_or(0);
        if extra.is_empty() {
            let code = FIELD_CODES[code_ix.min(FIELD_CODES.len() - 1)].0;
            if !code.is_empty() {
                args.push(code.into());
            }
        }
        Launch {
            env,
            sandpad: "sandpad".into(),
            opts: self.opts(cx),
            program: value(&self.program, cx),
            args,
        }
    }

    /// The `Icon=` value the launcher gets.
    pub fn icon_value(&self, cx: &App) -> String {
        match self.icon_mode {
            IconMode::Existing => value(&self.icon_name, cx),
            IconMode::Badge => value(&self.badge_out, cx),
        }
    }

    /// The icon to draw before the launcher is written: base icon, badge,
    /// the name it is installed under. `None` when an existing icon is used.
    pub fn badge_request(
        &self,
        cx: &App,
    ) -> Result<Option<(String, icon::Badge, String)>, SaveError> {
        if self.icon_mode != IconMode::Badge {
            return Ok(None);
        }
        let base = value(&self.badge_base, cx);
        let out = value(&self.badge_out, cx);
        if icon::find(&base).is_none() {
            return Err(SaveError::NoBaseIcon { base });
        }
        if !crate::desktop::valid_id(&out) {
            return Err(SaveError::BadIconName { name: out });
        }
        let badge = if self.badge_kind == 0 {
            let mark = value(&self.badge_mark, cx);
            icon::Badge::Mark(if mark.is_empty() { "#".into() } else { mark })
        } else {
            let row = self
                .badge_flag
                .read(cx)
                .selected_index(cx)
                .map(|ix| ix.row)
                .unwrap_or(0);
            match icon::BUILTIN_FLAGS.get(row) {
                Some((id, _)) => icon::Badge::Flag(id.to_string()),
                None => return Err(SaveError::OwnFlag),
            }
        };
        Ok(Some((base, badge, out)))
    }

    /// The whole desktop file, as it would be written.
    pub fn desktop_file(&self, cx: &App) -> DesktopFile {
        let mut file = self.template.clone();
        let exec = self.launch(&[], cx).to_exec();
        let class = value(&self.class, cx);
        let icon = self.icon_value(cx);
        let categories = value(&self.categories, cx);
        let comment = value(&self.comment, cx);
        // actions: the template's, each wrapped the same way, or none
        let actions: Vec<(String, Vec<String>)> = if self.wrap_actions {
            self.template
                .actions()
                .iter()
                .filter_map(|(id, g)| {
                    let words = exec::split(g.get("Exec")?);
                    let launch = Launch::parse(g.get("Exec")?);
                    // the action's own arguments beyond the main command's
                    let own: Vec<String> = match launch {
                        Some(l) => {
                            let (args, _) = l.plain_args();
                            let main_args: Vec<String> =
                                self.args.iter().map(|a| value(a, cx)).collect();
                            args.into_iter()
                                .filter(|a| !main_args.contains(a))
                                .filter(|a| {
                                    !a.starts_with("--class")
                                        && !a.starts_with("--name")
                                        && a != &class
                                })
                                .collect()
                        }
                        None => words
                            .iter()
                            .skip(1)
                            .filter(|a| !exec::is_field_code(a))
                            .filter(|a| !self.args.iter().any(|m| value(m, cx) == **a))
                            .cloned()
                            .collect(),
                    };
                    Some((id.to_string(), own))
                })
                .collect()
        } else {
            Vec::new()
        };
        {
            let main = file.group_mut(MAIN);
            main.set("Type", "Application");
            // a new launcher starts from the program's own entry, whose
            // translated names would show instead of the one given here
            if self.existing.is_none() {
                main.lines.retain(|l| {
                    !matches!(l, crate::desktop::Line::Entry { key, locale: Some(_), .. } if key == "Name")
                });
            }
            main.set("Name", value(&self.name, cx));
            if comment.is_empty() {
                main.remove("Comment");
            } else {
                main.set("Comment", comment);
            }
            main.set("Exec", exec);
            if !icon.is_empty() {
                main.set("Icon", icon);
            }
            main.set("Terminal", "false");
            if class.is_empty() {
                main.remove("StartupWMClass");
            } else {
                main.set("StartupWMClass", class);
            }
            if categories.is_empty() {
                main.remove("Categories");
            } else {
                main.set("Categories", categories);
            }
            if !self.inherit_mime {
                main.remove("MimeType");
            }
            // the sandboxed copy is never the D-Bus activated one, and the
            // host binary check would point at the unsandboxed program
            main.remove("DBusActivatable");
            main.set("DBusActivatable", "false");
            main.remove("TryExec");
            if actions.is_empty() {
                main.remove("Actions");
            } else {
                main.set(
                    "Actions",
                    actions
                        .iter()
                        .map(|(id, _)| format!("{id};"))
                        .collect::<String>(),
                );
            }
        }
        if actions.is_empty() {
            file.groups
                .retain(|g| !g.name.starts_with("Desktop Action "));
        } else {
            for (id, own) in &actions {
                let exec = self.launch(own, cx).to_exec();
                file.group_mut(&format!("Desktop Action {id}"))
                    .set("Exec", exec);
            }
        }
        file
    }

    pub fn target_path(&self, cx: &App) -> PathBuf {
        let id = value(&self.id, cx);
        crate::desktop::user_applications_dir().join(format!("{id}.desktop"))
    }
}

// ---------------------------------------------------------------- the form

const LABEL_W: f32 = 150.;

fn row(label: &'static str, control: impl IntoElement) -> Div {
    h_flex()
        .items_center()
        .gap_3()
        .child(div().w(px(LABEL_W)).flex_shrink_0().text_sm().child(label))
        .child(div().flex_1().min_w_0().child(control))
}

fn hint(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

fn section(title: &'static str) -> GroupBox {
    GroupBox::new().title(title)
}

/// A toggle wired to one bool of the draft.
fn check(
    id: &'static str,
    label: &'static str,
    on: bool,
    cx: &mut Context<SandpadUi>,
    set: impl Fn(&mut Draft, bool) + 'static,
) -> Checkbox {
    Checkbox::new(id)
        .label(label)
        .checked(on)
        .on_click(cx.listener(move |this, v: &bool, _, cx| {
            if let Some(d) = this.draft.as_mut() {
                set(d, *v);
            }
            cx.notify();
        }))
}

/// A select of a further interface: `iface` chosen, or the first one not in
/// `taken`.
fn via_choice(
    iface: Option<&String>,
    taken: &[SharedString],
    window: &mut Window,
    cx: &mut Context<SandpadUi>,
) -> Choice {
    let saved: Vec<&str> = iface.iter().map(|s| s.as_str()).collect();
    let names = interface_names(&saved);
    let ix = match iface {
        Some(i) => names.iter().position(|n| n.as_ref() == i.as_str()),
        None => names.iter().position(|n| !taken.contains(n)),
    };
    choice(window, cx, names, ix.unwrap_or(0))
}

fn remove_button(
    id: impl Into<ElementId>,
    cx: &mut Context<SandpadUi>,
    remove: impl Fn(&mut Draft) + 'static,
) -> Button {
    Button::new(id)
        .ghost()
        .icon(IconName::Close)
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(d) = this.draft.as_mut() {
                remove(d);
            }
            cx.notify();
        }))
}

fn add_button(
    id: &'static str,
    label: &'static str,
    cx: &mut Context<SandpadUi>,
    add: impl Fn(&mut Draft, &mut Window, &mut Context<SandpadUi>) + 'static,
) -> Button {
    Button::new(id)
        .outline()
        .icon(IconName::Plus)
        .label(label)
        .on_click(cx.listener(move |this, _, window, cx| {
            if let Some(mut d) = this.draft.take() {
                add(&mut d, window, cx);
                this.draft = Some(d);
            }
            cx.notify();
        }))
}

fn icon_preview(name: &str, cx: &App) -> Div {
    let frame = div()
        .size(px(48.))
        .flex_shrink_0()
        .rounded_md()
        .border_1()
        .border_color(cx.theme().border)
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden();
    match icon::preview(name) {
        Some(path) => frame.child(img(path).size(px(40.))),
        None => frame.child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("?"),
        ),
    }
}

impl Draft {
    pub fn render(&self, _window: &mut Window, cx: &mut Context<SandpadUi>) -> impl IntoElement {
        let launch = self.launch(&[], cx);
        let exec = launch.to_exec();
        let file_text = self.desktop_file(cx).to_text();
        let target = self.target_path(cx);
        let is_new = self.existing.is_none();
        let box_label = self.box_label(cx);

        let header = h_flex()
            .items_center()
            .justify_between()
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if is_new {
                                "New sandboxed launcher".to_string()
                            } else {
                                value(&self.name, cx)
                            }),
                    )
                    .child(hint(target.display().to_string(), cx)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(Tag::secondary().child(self.family.label()))
                    .when(!box_label.is_empty(), |el| {
                        el.child(Tag::info().child(format!("box {box_label}")))
                    }),
            );

        let launcher = section("Launcher")
            .child(
                v_flex()
                    .gap_3()
                    .child(row("Name", Input::new(&self.name)))
                    .child(row("Comment", Input::new(&self.comment)))
                    .child(row(
                        "File",
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().child(Input::new(&self.id)))
                            .child(hint(".desktop", cx)),
                    ))
                    .child(row("Categories", Input::new(&self.categories)))
                    .child(row(
                        "Inherited",
                        h_flex()
                            .gap_6()
                            .child(check(
                                "inherit-mime",
                                "MIME types of the program",
                                self.inherit_mime,
                                cx,
                                |d, v| d.inherit_mime = v,
                            ))
                            .child(check(
                                "wrap-actions",
                                "Desktop actions (New Window, Private Window…)",
                                self.wrap_actions,
                                cx,
                                |d, v| d.wrap_actions = v,
                            )),
                    ))
                    .child(row(
                        "Window class",
                        v_flex()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_3()
                                    .child(div().flex_1().child(Input::new(&self.class)))
                                    .child(check(
                                        "identity",
                                        "pass it to the program",
                                        self.identity,
                                        cx,
                                        |d, v| d.identity = v,
                                    )),
                            )
                            .child(hint(
                                match self.family {
                                    Family::Firefox => "StartupWMClass, plus --class/--name and MOZ_APP_REMOTINGNAME, so the task bar groups these windows apart from the unsandboxed Firefox",
                                    Family::Chromium => "StartupWMClass, plus --class=… and CHROME_DESKTOP=<file>.desktop, so the task bar groups these windows apart from the unsandboxed browser",
                                    Family::Other => "StartupWMClass only: no known way to make this program change its class",
                                },
                                cx,
                            )),
                    )),
            );

        let icon_mode_ix = match self.icon_mode {
            IconMode::Existing => 0,
            IconMode::Badge => 1,
        };
        let icon_section = section("Icon").child(
            v_flex()
                .gap_3()
                .child(row(
                    "Icon",
                    RadioGroup::horizontal("icon-mode")
                        .selected_index(Some(icon_mode_ix))
                        .on_click(cx.listener(|this, ix: &usize, _, cx| {
                            if let Some(d) = this.draft.as_mut() {
                                d.icon_mode = if *ix == 0 {
                                    IconMode::Existing
                                } else {
                                    IconMode::Badge
                                };
                            }
                            cx.notify();
                        }))
                        .child(Radio::new("icon-existing").label("an existing icon"))
                        .child(Radio::new("icon-badge").label("badge an icon with sandpad-icon")),
                ))
                .when(self.icon_mode == IconMode::Existing, |el| {
                    el.child(row(
                        "Name or path",
                        h_flex()
                            .items_center()
                            .gap_3()
                            .child(div().flex_1().child(Input::new(&self.icon_name)))
                            .child(icon_preview(&value(&self.icon_name, cx), cx)),
                    ))
                })
                .when(self.icon_mode == IconMode::Badge, |el| {
                    el.child(row(
                        "Base icon",
                        h_flex()
                            .items_center()
                            .gap_3()
                            .child(div().flex_1().child(Input::new(&self.badge_base)))
                            .child(icon_preview(&value(&self.badge_base, cx), cx)),
                    ))
                    .child(row(
                        "Badge",
                        h_flex()
                            .items_center()
                            .gap_3()
                            .child(
                                RadioGroup::horizontal("badge-kind")
                                    .selected_index(Some(self.badge_kind))
                                    .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                        if let Some(d) = this.draft.as_mut() {
                                            d.badge_kind = *ix;
                                        }
                                        cx.notify();
                                    }))
                                    .child(Radio::new("badge-mark").label("mark"))
                                    .child(Radio::new("badge-flag").label("flag")),
                            )
                            .when(self.badge_kind == 0, |el| {
                                el.child(div().w(px(80.)).child(Input::new(&self.badge_mark)))
                                    .child(hint("a character or two: #, W, $, ₿", cx))
                            })
                            .when(self.badge_kind == 1, |el| {
                                el.child(div().w(px(260.)).child(Select::new(&self.badge_flag)))
                            }),
                    ))
                    .child(row(
                        "Install as",
                        h_flex()
                            .items_center()
                            .gap_3()
                            .child(div().flex_1().child(Input::new(&self.badge_out)))
                            .child(icon_preview(&value(&self.badge_out, cx), cx))
                            .child(hint("~/.local/share/icons/hicolor/<size>/apps/", cx)),
                    ))
                }),
        );

        let program = section("Program").child(
            v_flex()
                .gap_3()
                .child(row("Command", Input::new(&self.program)))
                .child(hint(
                    format!("from the desktop entry \"{}\"", self.base_id),
                    cx,
                )),
        );

        let profile = !value(&self.profile, cx).is_empty();
        let sandbox = section("Sandbox").child(
            v_flex()
                .gap_3()
                .child(row("Entry  --desktop", Input::new(&self.desktop)))
                .child(row("Profile  -p", Input::new(&self.profile)))
                .when(profile, |el| {
                    el.child(hint(
                        "Fields show overrides. Unset options come from the profile at launch.",
                        cx,
                    ))
                })
                .child(row(
                    "Box",
                    h_flex()
                        .items_center()
                        .gap_3()
                        .child(
                            RadioGroup::horizontal("box-mode")
                                .selected_index(Some(self.box_mode))
                                .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                    if let Some(d) = this.draft.as_mut() {
                                        d.box_mode = *ix;
                                    }
                                    cx.notify();
                                }))
                                .child(Radio::new("box-default").label(if profile {
                                    "from profile"
                                } else {
                                    "shared default"
                                }))
                                .child(Radio::new("box-named").label("named  -b")),
                        )
                        .when(self.box_mode == 1, |el| {
                            el.child(div().flex_1().child(Input::new(&self.box_name)))
                        }),
                ))
                .child(row("Time zone", Input::new(&self.timezone)))
                .child(row("Machine ID", Input::new(&self.machine_id)))
                .child(row(
                    "Network",
                    h_flex()
                        .items_center()
                        .gap_4()
                        .child(check(
                            "net",
                            if profile {
                                "override  -n"
                            } else {
                                "outbound  -n"
                            },
                            self.net,
                            cx,
                            |d, v| d.net = v,
                        ))
                        .when(self.net, |el| {
                            el.child(hint("via", cx))
                                .child(div().w(px(220.)).child(Select::new(&self.iface)))
                        })
                        .when(self.net || profile, |el| {
                            el.child(check("ipv6", "IPv6  -6", self.ipv6, cx, |d, v| d.ipv6 = v))
                        }),
                ))
                .when(
                    (self.net && self.pinned(cx)) || (profile && !self.net),
                    |el| {
                        el.child(row("IPv4 gateway", Input::new(&self.ip_route)))
                            .when(self.ipv6 || profile, |el| {
                                el.child(row("IPv6 gateway", Input::new(&self.ip6_route)))
                            })
                    },
                )
                .when(self.net && self.pinned(cx), |el| {
                    el.child(row(
                        "Also via",
                        v_flex()
                            .gap_2()
                            .children(self.via.iter().enumerate().map(|(ix, v)| {
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(div().w(px(220.)).child(Select::new(v)))
                                    .child(remove_button(("via-rm", ix), cx, move |d| {
                                        if ix < d.via.len() {
                                            d.via.remove(ix);
                                        }
                                    }))
                            }))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_3()
                                    .child(add_button(
                                        "via-add",
                                        "Add interface",
                                        cx,
                                        |d, w, cx| d.add_via(w, cx),
                                    ))
                                    .child(hint(
                                        "its own routes only, e.g. a VPN's subnets  -n=IFACE",
                                        cx,
                                    )),
                            ),
                    ))
                })
                .when(self.net || profile, |el| {
                    el.child(row("DNS", Input::new(&self.dns)))
                        .child(row(
                            "Gateway",
                            check(
                                "no-map-gw",
                                "disable mapping to host loopback  --no-map-gw",
                                self.no_map_gw,
                                cx,
                                |d, v| d.no_map_gw = v,
                            ),
                        ))
                        .child(row(
                            "Listen",
                            h_flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    RadioGroup::horizontal("listen-mode")
                                        .selected_index(Some(
                                            if !profile && self.listen_mode == exec::EXPLICIT_AUTO {
                                                0
                                            } else {
                                                self.listen_mode
                                            },
                                        ))
                                        .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                            if let Some(d) = this.draft.as_mut() {
                                                d.listen_mode = *ix;
                                            }
                                            cx.notify();
                                        }))
                                        .child(Radio::new("listen-auto").label(if profile {
                                            "from profile"
                                        } else {
                                            "any port, from the LAN too"
                                        }))
                                        .child(Radio::new("listen-none").label("none  -l none"))
                                        .child(
                                            Radio::new("listen-ports")
                                                .label("listed ports, on localhost  -l"),
                                        )
                                        .when(profile, |group| {
                                            group.child(
                                                Radio::new("listen-explicit-auto")
                                                    .label("any port  -l auto"),
                                            )
                                        }),
                                )
                                .when(self.listen_mode == 2, |el| {
                                    el.child(div().flex_1().child(Input::new(&self.listen_ports)))
                                }),
                        ))
                })
                .child(row(
                    "Allow  -a",
                    h_flex()
                        .items_center()
                        .gap_4()
                        .child(check("camera", "camera", self.camera, cx, |d, v| {
                            d.camera = v
                        }))
                        .child(check("usb", "USB / HID", self.usb, cx, |d, v| d.usb = v))
                        .child(check("x11", "X11  -x", self.x11, cx, |d, v| d.x11 = v))
                        .child(check(
                            "askroot",
                            "sudo asks on the host  -a root",
                            self.askroot,
                            cx,
                            |d, v| d.askroot = v,
                        )),
                ))
                .child(row(
                    "Desktop",
                    h_flex()
                        .items_center()
                        .gap_4()
                        .child(check(
                            "colorpick",
                            "Pick a color",
                            self.colorpick,
                            cx,
                            |d, v| {
                                d.colorpick = v;
                                if !v {
                                    d.screenshot = false;
                                    d.noninteractive = false;
                                }
                            },
                        ))
                        .child(check(
                            "screenshot",
                            "Screenshots",
                            self.screenshot,
                            cx,
                            |d, v| {
                                d.screenshot = v;
                                if v {
                                    d.colorpick = true;
                                } else {
                                    d.noninteractive = false;
                                }
                            },
                        ))
                        .child(check(
                            "noninteractive",
                            "Allow non-interactive",
                            self.noninteractive,
                            cx,
                            |d, v| {
                                d.noninteractive = v;
                                if v {
                                    d.screenshot = true;
                                    d.colorpick = true;
                                }
                            },
                        )),
                ))
                .child(row(
                    "Screen sharing",
                    h_flex()
                        .items_center()
                        .gap_4()
                        .child(check(
                            "screencast",
                            "Share a screen or window",
                            self.screencast,
                            cx,
                            |d, v| {
                                d.screencast = v;
                                if !v {
                                    d.persistent_screencast = false;
                                }
                            },
                        ))
                        .child(check(
                            "persistent-screencast",
                            "Allow restoration across restarts",
                            self.persistent_screencast,
                            cx,
                            |d, v| {
                                d.persistent_screencast = v;
                                if v {
                                    d.screencast = true;
                                }
                            },
                        )),
                ))
                .child(row(
                    "Media controls",
                    check(
                        "mediactl",
                        "Let the desktop play and pause media  -a mediactl",
                        self.mediactl,
                        cx,
                        |d, v| d.mediactl = v,
                    ),
                ))
                .child(row(
                    "File drag and drop",
                    check(
                        "dndwhost",
                        "Translate shared file paths on Wayland  -a dndwhost",
                        self.dndwhost,
                        cx,
                        |d, v| d.dndwhost = v,
                    ),
                ))
                .child(row(
                    "Docker",
                    check(
                        "docker",
                        "Host Docker API  -a docker  (trusted apps only)",
                        self.docker,
                        cx,
                        |d, v| d.docker = v,
                    ),
                ))
                .child(row(
                    "Run as",
                    h_flex().items_center().gap_4().child(check(
                        "root",
                        "root inside, with a writable system layer  --root",
                        self.root,
                        cx,
                        |d, v| d.root = v,
                    )),
                ))
                .child(row(
                    "Snap",
                    h_flex().items_center().gap_4().child(check(
                        "snap",
                        "a sandbox for snap programs  --snap",
                        self.snap,
                        cx,
                        |d, v| d.snap = v,
                    )),
                ))
                .child(row(
                    "Session",
                    h_flex()
                        .items_center()
                        .gap_4()
                        .child(check(
                            "separate",
                            "never join  -s",
                            self.separate,
                            cx,
                            |d, v| d.separate = v,
                        ))
                        .child(check(
                            "interactive",
                            "interactive  -i",
                            self.joining == Joining::Interactive,
                            cx,
                            |d, v| {
                                d.joining = if v {
                                    Joining::Interactive
                                } else {
                                    Joining::Attached
                                }
                            },
                        ))
                        .child(hint("zygote  -z", cx))
                        .child(div().w(px(160.)).child(Input::new(&self.zygote)))
                        .child(check(
                            "daemon",
                            "keep until the last command  -Z",
                            self.daemon,
                            cx,
                            |d, v| d.daemon = v,
                        ))
                        .child(check(
                            "detach",
                            "start and return  -d",
                            self.joining == Joining::Detached,
                            cx,
                            |d, v| {
                                d.joining = if v {
                                    Joining::Detached
                                } else {
                                    Joining::Attached
                                }
                            },
                        )),
                ))
                .child(row(
                    "Bind dirs",
                    v_flex()
                        .gap_2()
                        .children(self.binds.iter().enumerate().map(|(ix, b)| {
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(div().w(px(130.)).child(Select::new(&b.kind)))
                                .child(div().flex_1().child(Input::new(&b.dir)))
                                .child(remove_button(("bind-rm", ix), cx, move |d| {
                                    if ix < d.binds.len() {
                                        d.binds.remove(ix);
                                    }
                                }))
                        }))
                        .child(h_flex().child(add_button(
                            "bind-add",
                            "Add directory",
                            cx,
                            |d, w, cx| d.add_bind(w, cx),
                        ))),
                ))
                .child(row("Start in", Input::new(&self.chdir))),
        );

        let arguments = section("Program arguments").child(
            v_flex()
                .gap_3()
                .child(row(
                    "Arguments",
                    v_flex()
                        .gap_2()
                        .children(self.args.iter().enumerate().map(|(ix, a)| {
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(div().flex_1().child(Input::new(a)))
                                .child(remove_button(("arg-rm", ix), cx, move |d| {
                                    if ix < d.args.len() {
                                        d.args.remove(ix);
                                    }
                                }))
                        }))
                        .child(h_flex().gap_2().child(add_button("arg-add", "Add argument", cx, |d, w, cx| {
                            d.add_arg(w, cx)
                        })))
                        .when(
                            self.family.wants_no_sandbox()
                                && self.args.iter().any(|a| value(a, cx) == "--no-sandbox"),
                            |el| {
                            el.child(hint(
                                "--no-sandbox is prefilled: the browser's own sandbox cannot start inside bubblewrap; remove it if yours can",
                                cx,
                            ))
                        },
                        ),
                ))
                .child(row(
                    "Opens",
                    h_flex()
                        .items_center()
                        .gap_3()
                        .child(div().w(px(220.)).child(Select::new(&self.field_code)))
                        .child(hint("the field code appended to the main Exec", cx)),
                ))
                .child(row(
                    "Environment",
                    v_flex()
                        .gap_2()
                        .children(self.env.iter().enumerate().map(|(ix, (k, v))| {
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(div().w(px(220.)).child(Input::new(k)))
                                .child(div().child("="))
                                .child(div().flex_1().child(Input::new(v)))
                                .child(remove_button(("env-rm", ix), cx, move |d| {
                                    if ix < d.env.len() {
                                        d.env.remove(ix);
                                    }
                                }))
                        }))
                        .child(h_flex().child(add_button("env-add", "Add variable", cx, |d, w, cx| {
                            d.add_env(w, cx)
                        }))),
                )),
        );

        let preview = section("Result").child(
            v_flex()
                .gap_3()
                .children(match exec::desktop_id(launch.opts, &target) {
                    Ok(Some(id)) => Some(hint(format!("Application ID  {id}"), cx)),
                    Ok(None) => None,
                    Err(error) => Some(hint(error.to_string(), cx)),
                })
                .child(
                    div()
                        .p_3()
                        .rounded_md()
                        .bg(cx.theme().muted)
                        .text_sm()
                        .font_family("monospace")
                        .child(format!("Exec={exec}")),
                )
                .child(
                    h_flex().child(
                        Button::new("toggle-file")
                            .ghost()
                            .label(if self.show_file {
                                "Hide the whole file"
                            } else {
                                "Show the whole file"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(d) = this.draft.as_mut() {
                                    d.show_file = !d.show_file;
                                }
                                cx.notify();
                            })),
                    ),
                )
                .when(self.show_file, |el| {
                    el.child(
                        div()
                            .p_3()
                            .rounded_md()
                            .bg(cx.theme().muted)
                            .text_xs()
                            .font_family("monospace")
                            .child(file_text),
                    )
                }),
        );

        let footer = h_flex()
            .items_center()
            .justify_between()
            .child(h_flex().gap_2().when(!is_new, |el| {
                el.child(
                    Button::new("delete")
                        .danger()
                        .outline()
                        .icon(IconName::Delete)
                        .label("Delete launcher")
                        .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
                )
            }))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("launch")
                            .outline()
                            .icon(IconName::Play)
                            .label("Launch")
                            .on_click(cx.listener(|this, _, window, cx| this.launch(window, cx))),
                    )
                    .child(
                        Button::new("revert")
                            .ghost()
                            .label("Revert")
                            .on_click(cx.listener(|this, _, window, cx| this.revert(window, cx))),
                    )
                    .child(
                        Button::new("save")
                            .primary()
                            .icon(IconName::Check)
                            .label(if is_new { "Create" } else { "Save" })
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            );

        v_flex()
            .size_full()
            .child(
                v_flex()
                    .id("editor-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_5()
                    .gap_5()
                    .child(header)
                    .child(launcher)
                    .child(icon_section)
                    .child(program)
                    .child(sandbox)
                    .child(arguments)
                    .child(preview),
            )
            .child(
                div()
                    .px_5()
                    .py_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(footer),
            )
    }
}

fn bind_label(kind: BindKind) -> &'static str {
    match kind {
        BindKind::Rw => "read-write",
        BindKind::Ro => "read-only",
        BindKind::Workdir => "workdir",
    }
}
