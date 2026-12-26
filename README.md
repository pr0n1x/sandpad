# sandpad

Run a GUI (or any) application inside strict boundaries using
[bubblewrap](https://github.com/containers/bubblewrap): separate namespaces,
no network, and a private home directory — without giving the app access to
the real `$HOME`. Useful for apps installed system-wide (e.g. from a `.deb`)
that you don't fully trust.

Use `sandpad -n -a desktop firefox` for a browser with network access and
desktop integration. For a command-line tool, `sandpad -i sh` starts a shell
with neither network nor desktop grants.

The project lives at <https://github.com/pr0n1x/sandpad>.

How it works inside — the processes, namespaces, locks and source layout —
is in [ARCHITECTURE.md](ARCHITECTURE.md).

## Building and installing

```sh
git clone https://github.com/pr0n1x/sandpad.git && cd sandpad
cargo build --release          # needs cargo and a C compiler
ln -s "$PWD/target/release/sandpad" ~/bin/sandpad
```

Or from [crates.io](https://crates.io/crates/sandpad), into `~/.cargo/bin`:

```sh
cargo install sandpad sandpad-askroot   # the second only for -a root
```

The workspace builds three binaries, all into `target/release/`: `sandpad`
(`crates/sandpad/`), and for `-a root` (`crates/askroot/`) the
`sandpad-askroot-shim` that stands in for `sudo`/`pkexec`/`su` inside a
sandbox and the `sandpad-askroot-dialog` that asks you on the host. (Two
small C programs, `rootshim.c` and `ttyexec.c`, are compiled by `build.rs`
and embedded in `sandpad`.) `sandpad` looks for
the two helpers, in this order: next to its own file (which the symlink
above resolves to, so a build tree, a flat bin dir or `cargo install`
all work), then in `/usr/libexec/sandpad/` (or the dir given as
`SANDPAD_LIBEXEC=/some/libexec/sandpad` at build time — for a package that
puts `sandpad` alone in a bin dir) and `/usr/local/libexec/sandpad/`, then
on `PATH`. Nothing else needs them.

The desktop launcher editor (`sandpad-ui`) keeps the profile name and
explicit overrides in the launcher. Settings left unset come from the
profile at launch. The Sandbox section lets you set the time zone, DNS
and gateways. The profile can supply the named interface and enable IPv6
for these overrides.

### Debian packages for Ubuntu

On Ubuntu 26.04 (Resolute) amd64, `just deb` builds packages from the
release tag selected by `debian/changelog`. From the output directory,
install the launcher with `sudo apt install ./sandpad_*_amd64.deb`.
To install all three packages, run the following command.

```sh
sudo apt install ./sandpad_*_amd64.deb ./sandpad-askroot_*_amd64.deb ./sandpad-ui_*_amd64.deb
```

`sandpad-askroot` supplies both helpers for `-a root`. `sandpad-ui` adds
the editor to the desktop menu and installs the badge tool as
`sandpad-icon`. See [debian/README.source](debian/README.source) for
build dependencies, source-only builds and Launchpad PPA uploads.

## What it does

`sandpad` launches the app with:

- **Own user / PID / IPC / UTS / network namespaces** (`--unshare-all`) —
  the network namespace contains only loopback, so by default the app has no
  network access and can't see host interfaces. `-n` grants outbound internet
  through [pasta](https://passt.top/) while keeping the separate netns.
- **A box per sandbox**: everything the app keeps lives in one directory,
  `~/sandpad/<name>/` — by default the shared box `~/sandpad/default`,
  or a named box via `-b`. The box is laid out like the
  root filesystem:
  - `home/<user>` (the real home path under the box, e.g.
    `~/sandpad/default/home/user`) is bind-mounted as the app's `$HOME`;
    the real home directory is invisible.
  - `usr/`, `etc/`, `opt/`, `var/` hold the app's changes to the system,
    once a `--root` run created them (see below). (`.work/` is the overlay's scratch
    space, `.mnt/` where the layered views are mounted while a sandbox runs:
    `.mnt/user/` the plain view, `.mnt/root/` the `--root` one; `.mnt.lock`
    is how the sandboxes on a box count each other.)
- **Read-only system**: `/usr`, `/etc`, `/opt`, `/sys` are bound read-only;
  `/tmp` is a fresh tmpfs. A box that has a system layer (created by a
  `--root` run, see below) gets fuse-overlayfs layers over the first three
  and `/var` instead: installed software appears as part of the system,
  changes land in the box and the host stays untouched.
- **Root's files read as nobody's**: the sandbox's user namespace has one
  uid, yours, and an unprivileged namespace can't map the host's root, so
  `ls -l /usr` shows `nobody:nogroup`. That is cosmetic except to programs
  that check who owns what they trust: ssh refuses the files its system
  config includes unless root or the caller owns them ("Bad owner or
  permissions on /etc/ssh/ssh_config.d/…"). The files in
  `/etc/ssh/ssh_config.d` are therefore shown as copies owned by you, same
  contents and mode, made in memory when the sandbox starts; `--own PATH`
  does the same for other files.
- **Desktop access is opt-in.** Use `-a desktop` for Wayland, GPU, sound and
  host appearance settings together, or select only the permissions you need.
  Sandpad leaves out these mounts by default and clears the corresponding
  display and audio connection variables. Explicit `-e` values still apply.
  Explicit binds can expose these resources. `-a usb` exposes the host
  device tree, including graphics and sound devices.
- **Private session bus.** The host's D-Bus session
  bus stays private to the host. Each sandbox has its own session bus
  at `$XDG_RUNTIME_DIR/bus`. Apps in the same sandbox can find each other
  there. For example, Firefox uses the bus to ask its running instance
  for a new window. With a capture grant Sandpad also serves a filtered
  desktop portal on this bus. With `-a mediactl`, the desktop can play
  and pause sandbox players.
- **System appearance.** With `-a appearance` or `-a desktop`, the host's
  theme configs (`~/.config/kdeglobals`,
  GTK `settings.ini`, `qt5ct`/`qt6ct`, `~/.themes`, `~/.icons`, and the
  dconf database `~/.config/dconf/user`) are bound read-only into the box
  home, so Qt/GTK apps follow the host dark/light theme. The dconf db
  matters on Wayland: GTK takes the theme and the titlebar-button layout
  (KDE syncs both into GSettings) from there, overriding `settings.ini` —
  without it Firefox draws GNOME's `menu:close` buttons in Adwaita. Apps that only listen to the desktop portal (libadwaita, Electron)
  won't pick it up because the sandbox has no Settings portal.
- **No terminal control** by default (`--new-session`).
- **Snap binaries** (app path under `/snap`, e.g.
  `` sandpad -a desktop "$(realpath /snap/firefox/current/usr/lib/firefox/firefox)" ``):
  the binary runs without snapd, with `/snap` bound read-only. For these
  `sandpad` passes bwrap `--disable-userns`, which forbids the app to create
  user namespaces, for this reason: Ubuntu strips every capability from a
  user namespace an unprivileged program creates, so such a namespace is
  useless; Firefox's snap build creates one anyway for each tab process,
  then fails inside it and every tab crashes. `--disable-userns` makes the
  creation fail instead, and Firefox handles that case: it prints
  `CanCreateUserNamespace() clone() failure` once at startup and runs its
  tabs without that layer, as it does under Flatpak. Under `-n` and
  `-a root` the bwrap option would get in the way of pasta and of the
  app's un-rooting (see `-n`), so there the same ban is the sysctl
  `user.max_user_namespaces`, set from outside before the app starts: to
  1, the one namespace that un-roots the app, or to 0 under `--root`.
  A run whose limit cannot be set ends there, before the app starts.
  All of this is what `--snap` stands for, and an app under `/snap` turns
  it on by itself. It shapes the sandbox, so it counts when runs join (see
  below): to run another program next to a snap, a shell say, give that
  run `--snap` too — `sandpad -z ff -n -a desktop --snap sh` joins
  `sandpad -z ff -n -a desktop /snap/firefox/current/usr/lib/firefox/firefox`, and
  either of them may be the one that starts the sandbox. Without the
  option the shell's sandbox is a different one, and under the same `-z`
  name the run is refused, with `--snap` listed as the difference.

## Usage

```sh
sandpad [--app-id ID|FILE] [-p|--profile NAME] [-e|--env NAME=VALUE]... [--machine-id ID|random] [-i|--interactive] [-s|--separate] [-z|--zygote ID] [-Z|--daemon] [-d|--detach] [-w|--bind DIR]... [-W|--workdir DIR]... [-r|--ro-bind DIR]... [-c|--chdir DIR] [-b|--box NAME|DIR] [-n|--net[=IFACE]]... [-6|--ipv6] [--timezone|--tz ZONE] [--ip-route GATEWAY] [--ip6-route GATEWAY] [--dns inherit|none|ADDR,...] [--no-map-gw] [-l|--listen SPEC]... [-x|--x11] [-a|--allow LIST]... [--root] [--snap] /usr/bin/someapp [args...]
sandpad [OPTIONS] --save-profile NAME
sandpad [-b NAME|DIR] --reset-system
```

Use `sandpad --help` for full option descriptions, `sandpad -h` for a
short reference, and `sandpad --version` for the installed version.
Options stop at the app: everything after it is passed through verbatim.
Use `--` before the app if its name starts with `-`. See [Profiles](#profiles)
for `-p NAME` and `--save-profile NAME`.

- `-e NAME=VALUE`, `--env NAME=VALUE` — set a variable for this command
  and its children. Repeat for more variables. The last value for each
  name wins. Other inherited variables remain subject to Sandpad's
  usual environment edits. Names start with an ASCII letter or underscore
  and continue with ASCII letters, digits or underscores. Sandpad takes
  everything after the first `=` literally, including an empty value.
  Quote values to protect them from your shell.

  ```sh
  sandpad -e MODE=review --env 'LABEL=one two=three' -e EMPTY= printenv MODE LABEL EMPTY
  ```

  The launcher looks up the app using the host's PATH. To find a command
  on the box's PATH, use `sandpad -e PATH="$HOME/.local/bin:/usr/bin:/bin" env myapp`.
  An explicit `TZ` must agree with `--timezone` when both are given.
  Keep secrets out of these options. Values can appear in process arguments,
  shell history, desktop entries, profile previews and saved profiles.

- `--app-id ID|FILE` — use an application ID directly, as in
  `--app-id org.mozilla.firefox`, or derive it from a local desktop entry.
  In a desktop entry, use `%k` as a separate argument.

  ```ini
  Exec=sandpad --app-id %k -p browser firefox %U
  ```

  The desktop expands `%k` to the entry's path or URI. In a shell or a
  profile, supply an ID, filename, path or local `file:` URI. Sandpad
  removes one final `.desktop` suffix from the filename. For example,
  `org.mozilla.firefox.sandpad.browser.desktop` gives the application ID
  `org.mozilla.firefox.sandpad.browser`. The ID accepts ASCII letters, digits,
  `_`, `+`, `-` and `.` and cannot begin with `-` or `.`.
  The editor previews the ID and uses the draft's target path when testing `%k`.
  Sandpad uses the ID with `screencast`, `screenshot`, `colorpick` and
  `mediactl`. The option grants no access to the file or the host session
  bus and has no effect on which sandbox the command joins.

  With a capture grant, Sandpad registers the ID on the host portal
  connection before the first capture request. The desktop entry must be
  installed where the host portal can find it. A failed registration
  rejects that request.

- `-i`, `--interactive` — drop `--new-session` so an interactive shell inside
  the sandbox gets job control (like `docker run -i`). Only safe when the
  kernel has `dev.tty.legacy_tiocsti = 0` (default on modern kernels), which
  blocks the TIOCSTI terminal-injection attack `--new-session` guards against.
  The app is started through a tiny launcher (`ttyexec.c`, embedded in
  `sandpad` and handed to bwrap from memory at
  `$XDG_RUNTIME_DIR/sandpad-tty-exec`), which makes it the terminal's
  foreground process group inside the sandbox's own pid namespace before
  becoming it (a group from outside is invisible in there, and a shell
  would fail to hand the terminal back at exit and lose its exit status);
  `sandpad` returns the terminal to its previous group when the app exits.
  Joined commands and approved `sudo`/`su` commands get the same handoff
  without the launcher, since `sandpad` forks those itself.
- `-s`, `--separate` — a sandbox of its own. By default a run joins a
  sandbox that is already running with the same box and the same options
  that shape it (see below); a `-s` run neither joins one nor is joined by
  later runs.
- `-z ID`, `--zygote ID` — the sandbox named ID: joined if it is running,
  started under that name otherwise: `sandpad -z ff -b work -n -a desktop firefox`,
  then `sandpad -z ff -b work -n -a desktop sh` for a shell next to it. The name stands
  for one set of options: a run with the same ID but other options that
  shape the sandbox (the box, binds, `-n`, `-6`, `-l`, `-x`, `-a`, `--own`,
  `--root`, `--snap`, `--timezone`, `--dns`, `--ip-route`, `--ip6-route`,
  `--no-map-gw`, `--machine-id`)
  doesn't join and doesn't start — it exits with status 1, listing the
  options only the running sandbox has and the ones only the new run has.
- `-Z`, `--daemon` — keep the sandbox until its *last* command exits. A sandbox
  normally is its first app's: bwrap's init, pid 1 of the pid namespace,
  exits when that app does, and the kernel kills everything else in the
  namespace — the commands of runs that joined included. With `-Z` the
  sandbox is nobody's: the first run starts it as a daemon of its own
  session, detached from the terminal, and then joins it like every run
  after it. Each run so ends with its own command and returns its status,
  whatever else is still running there — a script's result doesn't wait
  for a long-running program started next to it — and the programs can be
  closed in any order. The daemon stops the sandbox when the last run has
  exited; what the commands left running in the background doesn't keep it
  up. What the sandbox's own helpers print (bwrap, pasta) goes to
  `$XDG_RUNTIME_DIR/sandpad/<entry>.log`, and is shown by the first run
  if the sandbox fails to start. Counts among the options that have to
  match for a join, so give it to every run of the group:
  `sandpad -Z -z web -n -a desktop firefox` and `sandpad -Z -z web -n -a desktop chromium`.
  With `-s` nobody can join, and the option changes nothing.
- `-d`, `--detach` — start the app in the sandbox and return at once, with
  status 0 once it is running (127 if it couldn't be started). The app is
  left there on its own: in a session of its own, off the terminal, its
  input and output `/dev/null`, a child of the sandbox's init rather than
  of the `sandpad` that started it — closing the terminal or the shell it
  was started from doesn't end it. It needs a sandbox to be left in: one
  that is running (the run joins it), or with `-Z` one started for it; a
  run that would have to be the sandbox itself is refused. In a `-Z`
  sandbox the app counts as a run for as long as it lives, so it keeps the
  sandbox up by itself: `sandpad -Z -z web -n -a desktop -d firefox` starts a
  browser and returns. What it leaves running when it exits doesn't. In a
  sandbox without `-Z` it ends with the sandbox's first app like any
  joined command. Not with `-i`.
- `-w DIR`, `--bind DIR` — bind DIR read-write at its real path inside the
  sandbox; repeatable. This is the way to hand the app a specific
  project/data directory while the rest of `$HOME` stays hidden.
  A symlink DIR is dereferenced: its target is bound at the target's path and
  the symlink itself is recreated inside the sandbox, so the path as given
  keeps working (same for `-W`/`-r`).
- `-W DIR`, `--workdir DIR` — like `-w`, and also start the app there (like
  `docker run -w`); if repeated, the app starts in the last one.
- `-r DIR`, `--ro-bind DIR` — like `-w`, but read-only; repeatable.
- `-c DIR`, `--chdir DIR` — start the app in DIR, overriding `-W`'s chdir.
- `--timezone ZONE`, `--tz ZONE` — set the time zone for this run, for
  example `sandpad --tz Europe/Berlin date`. Use an installed zoneinfo
  name or alias. An unknown zone stops startup. The exact spelling
  appears in `TZ`, `/etc/timezone` and the `/etc/localtime` symlink and
  counts when matching sandboxes. Omitting the option inherits the host
  setting. An override needs bubblewrap with read-only overlay support.
  If a saved box file hides the selected link or its mountpoint, sandpad
  reports the conflict and leaves the saved files intact.
- `--machine-id ID` — present a private, read-only `/etc/machine-id`.
  Supply 32 hexadecimal digits (not all zero) or `random`. Sandpad writes
  lowercase digits with a trailing newline. The D-Bus machine ID at
  `/var/lib/dbus/machine-id` matches in a plain sandbox and in a layered
  box where that file exists. A conflicting directory bind, a missing or
  nonregular system ID file or an unexpected D-Bus link stops startup.
  Omitting this option leaves the system files as they are.

  `random` generates one ID per new sandbox. Joined commands see the
  same ID. A fixed ID survives separate launches when saved in a
  [profile](#profiles). This option covers these two file paths only.
  The kernel boot ID, hardware information and replies from host services
  remain outside its scope.
- `-b NAME|DIR`, `--box NAME|DIR` — the box to use (created if missing): a
  bare NAME means `~/sandpad/NAME`, anything containing a slash is taken
  as a directory. Without it the app uses the shared box
  `~/sandpad/default` that all apps see together.
- `-n[=IFACE]`, `--net[=IFACE]` — outbound internet access, still in a separate network
  namespace: bwrap creates the namespaces as usual, then `pasta` (rootless
  user-mode NAT, as used by Podman) *attaches* to the sandbox netns and relays
  TCP/UDP through unprivileged host sockets; the app is held on bwrap's
  `--block-fd` until the network is configured. Because pasta only joins an
  existing namespace instead of creating one, it needs no AppArmor userns
  profile of its own.
  With `-n` the sandbox userns maps the real uid to root — pasta's
  self-hardening only lets it gain the needed capabilities there when its uid
  maps to root. The app itself still runs under the real uid: it is nested
  into a second userns mapping root back, so files keep their normal
  ownership (without this everything the user owns shows as `root:root`).
  Ubuntu's userns restriction strips the sandboxed app of the capabilities
  needed to write its own uid map, so sandpad writes the map from outside,
  from the parent (sandpad) userns — joining one isn't gated, only creating.
  Requires `passt` and `iproute2`. Custom gateway mapping needs pasta's
  `--map-host-loopback` and DNS on a mapped gateway needs `--dns-host`.
  TCP and UDP work out of the box. `ping` also needs unprivileged ping sockets
  enabled on the host — see the ICMP note in Notes below.

  The optional IFACE must be attached to the option (`-n=enp39s0` or
  `--net=enp39s0`). Sandpad mirrors the interface and binds pasta's
  outbound sockets to it. Repeat `-n=IFACE` to reach other subnets.
  For example, `-n=enp39s0 -n=tun0` uses the physical uplink for the
  default route and keeps the tunnel's more specific routes. Each link
  has its own pinned pasta. Only the first gets default routes, system
  DNS and port forwarding. A bare `-n` alongside named links adds nothing.
  Missing interfaces stop startup. Restart the sandbox after changing
  routes or DNS on the host.

- `--ip-route GATEWAY` sets the IPv4 default route on the first named
  interface. `--ip6-route GATEWAY` does the same for IPv6 and requires
  `-6`. Give just the gateway address. It can be outside the interface's
  subnet, even with a /32 or /128 tunnel address. Omit either option to
  keep the inherited routes for that family, including a missing default.
  If a requested route fails, the app never starts. Host routes and
  policy rules stay unchanged.

  For example, with an active tunnel configured with `Table = off`:

  ```sh
  sandpad -n=tun0 --ip-route 192.0.2.1 --dns 10.0.0.53 --no-map-gw -l none sh
  ```

  Substitute your gateway and DNS server. If traffic stalls, check that
  the tunnel peer's `AllowedIPs` covers the destinations, including DNS.
- `--dns inherit` (the default) uses the host resolver with plain `-n`.
  With `-n=IFACE` it uses the first interface's servers from
  `resolvectl dns IFACE`, consulting `nmcli` for that interface if the
  first lookup returns no addresses. With no usable server sandpad warns
  and starts with system DNS disabled.
- `--dns ADDR[,ADDR...]` supplies only the listed servers in order.
  IPv6 servers require `-6`. With a named link both inherited and explicit
  servers use that link alone. A more specific route on a secondary link
  cannot divert those queries. The route to each server also applies to
  other traffic to that address. There is no host resolver fallback or
  inherited search list. If the box has its own regular `/etc/resolv.conf`,
  sandpad covers it for the run. A symlink pointing somewhere other than
  the host's resolver path stops startup.
- `--dns none` disables system DNS quietly. Apps can still use their own
  resolvers. All DNS options require networking.
- `--no-map-gw` with networking disables pasta's translation of the gateway
  address to host loopback. The gateway still routes traffic. This works
  with inherited and custom routes. Even with translation enabled, binding
  sockets to a named link can prevent reaching loopback. Other ways to reach host services,
  including pasta's port forwards, are independent.
- `-6`, `--ipv6` — with `-n`, also enable IPv6 in the sandbox network; the
  default is IPv4-only (pasta `-4`). On hosts with IPv6 disabled, pasta then
  prints `No routable interface for IPv6` and falls back to IPv4.
- `-l SPEC`, `--listen SPEC` — with `-n`, which ports the app can listen on
  as seen from the host (pasta's `-t`/`-u`); repeatable:
    - `auto` (the default) — every port the app binds is forwarded from the
      same port on the host, on *all* of the host's addresses, so it is
      reachable from the LAN too. pasta rescans the sandbox's listening
      sockets every second.
    - `none` — no ports: the app can listen, but nothing outside reaches it.
    - `PORTS` — only these, and only on the host's `127.0.0.1`:
      `-l 8080`, a range `-l 8000-8010`, a list `-l 80,443`, a different
      port inside `-l 8080:80` (host 8080 → the app's 80; ranges map onto
      ranges of the same length, `8000-8010:9000-9010`), an exclusion
      `-l 8000-8100,~8050`. TCP unless suffixed: `-l 5353/udp`. Specs add
      up; a later `auto` or `none` drops the ones before it. The host side
      is bound when the sandbox starts, so a port that is busy, or below
      `net.ipv4.ip_unprivileged_port_start`, fails the launch.

  The app sees forwarded connections as local ones, not the real peer's
  address. `-l` covers the inbound direction only: whatever listens on the
  host's own `127.0.0.1` stays reachable from inside under the same port
  (pasta's `-T`/`-U auto`).
- `-x`, `--x11` — pass the X11 socket for `$DISPLAY` (and the `$XAUTHORITY`
  cookie) through, for X11-only apps such as Qt builds without the Wayland
  plugin. Weakens isolation: X11 clients can snoop each other's windows and
  input.
- `-a LIST`, `--allow LIST` — grant the app extra access to host
  resources. You can list grants together (`-a=usb,camera`) or repeat the
  option (`-a=usb -a=camera` or `--allow usb --allow camera`). Sandpad
  rejects unknown names.
  - `desktop` — grant `wayland,gpu,audio,appearance` together. X11, camera,
    media controls, file drag translation and capture each need their own
    permission. The editor shows which grant supplies implied access.
    Sandbox matching uses effective access, so the bundle and its four
    members are equivalent. Apply the same grants to every desktop action.
  - `wayland` — pass through the host Wayland socket selected by
    `WAYLAND_DISPLAY` (default `wayland-0`). With `dndwhost` the relay
    provides the display. The selected display must match for joins.
  - `gpu` — bind `/dev/dri` for graphics or compute.
  - `audio` — mount the available `pipewire-0` and `pulse` endpoints from
    the host runtime directory. This exposes the host services, including
    recording where permitted by host policy.
  - `appearance` — mount the host theme and toolkit settings listed above
    read-only, including the user dconf database.
  - `camera` — the webcam(s): every `/dev/video*` (V4L2) and `/dev/media*`
    node is bound into the sandbox's otherwise minimal `/dev`. Without the
    D-Bus session bus there is no camera portal, so apps must use V4L2
    directly (Firefox and Chromium do).
  - `usb` — USB and HID devices (security keys, microcontroller boards,
    phones, anything an app talks to directly). Two things in the sandbox's
    design get in the way of such devices, and this permission undoes both:
    - The sandbox's `/dev` is a fresh minimal one, with nodes bound into it
      one by one. A bind mount attaches to the node that exists at that
      moment, not to its name, so a node the kernel creates later is simply
      not there inside — and a device re-enumerates whenever it reboots: a
      firmware update takes it through its bootloader, a mode switch gives it
      a new identity, each time with new `/dev/bus/usb/...` and
      `/dev/hidraw*` nodes. The app would lose the device halfway. So the
      host's whole `/dev` is bound in its place, live (`/dev/shm` stays
      private; `/run/udev` is bound read-only for libudev's property
      database). The cost: the app sees every device node your user can
      open on the host — sound cards, cameras, host ptys — so grant this only
      to apps that need a device. Access is still governed by the host's
      udev rules.
    - The sandbox has its own network namespace, and hot-plug events are
      netlink multicasts: udevd sends them in the host's namespace, and a
      netlink socket only receives from its own. libudev users (Chromium's
      WebHID and WebUSB, hidapi) enumerate once at start and learn of every
      later change from those events, so a device that appears or comes back
      after start would stay invisible to the app even though its node is
      now there. So `sandpad` keeps a helper that subscribes to udevd's
      events on the host, joins the sandbox's user and network namespaces
      (as their owner it holds every capability there, the way pasta does)
      and re-sends each event inside. libudev accepts them because the
      sender's uid is the app's own.
  - `x11` — same as `-x`.
  - `mediactl` — let desktop media keys and widgets play, pause and
    toggle playback in apps that support MPRIS. The desktop chooses
    which player receives a media key. Host clients can see playback
    status and control availability. Track titles, URLs and artwork stay
    private. The bridge does not forward volume, seeking, track changes
    or requests to open a URI.

    The player's MPRIS `Identity` and `DesktopEntry` use the desktop ID
    of the launch that started it. For example, `--app-id %k` in
    `firefox-sandboxed.desktop` sets both to `firefox-sandboxed`. Opening
    another window in a running player keeps its original identity.

    Without a verified desktop ID, Sandpad omits `DesktopEntry` and
    labels the player by sandbox name (`-z`) or, failing that, box name
    (`-b`). For example, `-b browser` shows **Sandpad (browser)**. Only
    the final directory name is visible for a box path. With neither
    option the player appears as **Sandpad**.

    For example, to keep camera access and add media keys for Firefox,
    use the following command.

    ```sh
    sandpad -b browser -n -a desktop,camera,mediactl /snap/firefox/current/usr/lib/firefox/firefox
    ```

    To identify the player in a desktop launcher, include `--app-id %k`
    and the grant in the main entry and each desktop action. For example,

    ```ini
    Exec=sandpad --app-id %k -b browser -n -a desktop,camera,mediactl /snap/firefox/current/usr/lib/firefox/firefox %u
    ```

    Keep the launcher's other options. Close that sandbox's
    Firefox before relaunching it. The grant applies to the whole
    sandbox, including joined apps. Any of them can register a player
    and influence desktop selection. Up to 16 players per sandbox can
    appear at once. If the desktop bus restarts, Sandpad reconnects
    and publishes live players again.
  - `colorpick` — let apps ask the desktop to select a pixel and return
    its RGB color through `org.freedesktop.portal.Screenshot.PickColor`.
    Try the [EyeDropper demo](https://georapbox.github.io/eye-dropper-element/)
    in Chrome on Wayland and pick a color outside the browser window.
    The grant covers every process in that sandbox. It gives
    no access to screenshots, screen sharing or other host services.
    The sandbox can start while the host portal is offline. A failed
    request can be retried after the desktop service returns. If the
    private bus or the local bridge cannot start, the app stays stopped.
  - `screenshot` — allow color picking and screenshot requests that
    explicitly set `interactive=true`. The desktop controls the dialog
    and whether capture succeeds. Missing or false flags return `NotAllowed`.
  - `screenshot:noninteractive` — also allow screenshot requests that omit
    the flag or set it to false. Only use this for apps you trust to request
    captures without interaction. Neither screenshot grant allows screen
    sharing. Profiles and sandbox matching use the strongest requested
    level, so `-a screenshot,colorpick` and `-a screenshot` are equivalent.

    Use a native portal client to test screenshot requests and the
    returned file path.

    If the app can already read the captured file, even over a read-only
    share, it receives the corresponding path in the sandbox. Otherwise
    Sandpad copies it, preserving paths under the home directory or
    `/tmp`. Private `/tmp` files disappear when the sandbox exits.
    For other locations Sandpad uses `Screenshots` under the pictures
    directory from the box's `~/.config/user-dirs.dirs`, then the host's
    setting translated into the box home, then `~/Pictures/Screenshots`.
    The original stays on the host. Existing files are kept and a collision
    produces `shot (1).png`, `shot (2).png` and so on. A copy fails if
    its destination would cross a symlink or another mount.
  - `screencast` — let apps request a screen or window from the desktop
    and receive the approved PipeWire stream. The session ends when its
    D-Bus client disconnects. This grant does not allow screenshots, color
    picking or remote control.

    To try the [WebRTC screen sharing demo](https://webrtc.github.io/samples/src/content/getusermedia/getdisplaymedia/),
    run Chrome on Wayland and choose a window or screen. Sharing a browser
    tab can bypass the desktop picker.

    ```sh
    sandpad -b portal-test -n -a desktop,screencast google-chrome --ozone-platform=wayland \
      https://webrtc.github.io/samples/src/content/getusermedia/getdisplaymedia/
    ```

    If Chrome aborts with a “SUID sandbox helper” error before the page
    opens, see the [Chrome startup note](#notes). This can happen even
    without `-a screencast`.

    An app can reuse an approval only within the same running sandbox
    and host portal connection. Sandpad matches the `--app-id` ID or,
    if omitted, the absolute launch path with symlinks preserved. A
    replacement token supersedes the one used. An unknown token leads
    to a fresh selection request.
  - `screencast:persistent` — allow the app to ask the host to restore a
    selection across sandbox restarts. The app supplies the token and
    the host decides whether to accept it. Sandpad keeps no token file.
    Neither grant enables restoration unless the app requests it.
    Profiles and joins use the strongest requested screencast grant,
    independently of the screenshot grant.
  - `dndwhost` — translate [Wayland file drops](#wayland-file-drops)
    between the host and a box or between two participating boxes.
  - `docker` — give all processes in the sandbox access to the
    [Docker API](#docker-access) through a socket proxy that maps bind
    sources. **Trusted apps only.** A rootful daemon can control the host.
  - `root` — `sudo`, `pkexec` and `su` inside the sandbox ask *you*, on
    the host, whether the command may run as root in the sandbox. Vendor
    tools do their privileged part through `sudo -A ...`, `pkexec ...` or
    `su -l root` (a browser's native-messaging helper may try all three
    in turn, installers the first), and all are dead ends in a sandbox: a
    setuid bit means
    nothing under `no_new_privs` in a user namespace, and pkexec needs
    polkit on a system bus the sandbox doesn't have. With this permission
    `sandpad-askroot-shim` is bound over `/usr/bin/sudo`,
    `/usr/bin/pkexec` and `/usr/bin/su` (at the path each name resolves
    to on the host: `/usr/bin/sudo` may be an alternatives symlink). The
    shim parses the command line as the program it stands in for would
    and sends the command, its working directory, its environment and its
    own stdin/stdout/stderr over a unix socket the `sandpad` process
    bind-mounted into the sandbox's `$XDG_RUNTIME_DIR`. For each request
    the `sandpad` process runs `sandpad-askroot-dialog` — a small window
    naming the app, the box, the command and the directory, with two
    buttons: *Approve sandboxed root access* and *Deny* (closing the
    window denies). *Deny* starts focused; arrow keys or Tab switch the
    highlighted button, Enter or Space activates it, and Escape denies.
    On approval it enters the sandbox the way a joining
    run does (one `setns` on the sandbox's pidfd, see below) and runs the
    command there as uid 0 on the shim's descriptors, with sudo's
    `secure_path` and environment filtering (`-E` keeps it all), the
    `SUDO_*` variables, no capabilities, and `rootshim.so` preloaded as
    `--root` runs have it; the shim exits with the command's status. A
    denial fails like sudo does without a password. `sudo -v` and
    `sudo -l` ask and run nothing; `-A`/`SUDO_ASKPASS`, `-n`, `-S`,
    `-u root` are accepted, any other user refused. `sudo -i` / `--login`
    starts root's configured login shell in its home (or `/` if that home
    is absent); `sudo -s` / `--shell` starts the caller's shell. With a
    command, both shell modes run it through `-c`. For `su` the command
    is the shell (`/bin/sh`, or `-s`): with `-c` running the command,
    without it reading stdin — which is what `su -l root <<EOF` feeds it;
    no password is read, since su takes it from the terminal, not stdin.
    "Root" is the box's own system layer, never the host. Like `-n`, the
    permission maps your uid to root in the sandbox's user namespace and
    un-roots the app in a nested one, so the app runs as you and the
    approved commands as root; and it mounts the box's layer in the
    `--root` view (`squash_to_uid`, see `--root` below) for the whole
    sandbox, since the plain view can't be written even by uid 0. That
    makes the permission sticky in effect: files the approved commands
    create carry no ownership record, so a later run of the box without
    `-a root` shows them as root's, read-only — the same rule as for
    anything a `--root` run installs. The dialog keeps you in the loop; it
    is not a boundary between the app and root, since the FUSE daemon
    sees both as the same host uid.
- `--own PATH` — show the file PATH, or the files in the directory PATH
  (not below it), as copies owned by you; repeatable. For programs that
  refuse a file neither root nor the caller owns: root's files read as
  nobody's in the sandbox (see above), and no unprivileged namespace can
  change that. PATH is a path of the sandbox, real, without symlinked
  directories on the way (`/usr/lib/…`, not `/lib/…`); a symlink as the
  last component is followed to its file. It can lie anywhere the sandbox
  binds from the host: the system dirs, `/snap`, a `-w`/`-r` directory.
  The copies are made from memory when the sandbox starts, same contents
  and mode, read-only: later changes of the original aren't seen, and
  what needs a file root's rather than its own isn't helped. Files that
  are yours already are left alone; one that can't be read stays as it is,
  with a warning; a PATH that isn't there ends the run. Each copy is a
  mount, so this is for a handful of configs (256 at most), not for
  `/etc`. Under `--root` and `-a root` every system file reads as yours
  anyway and the option does nothing. It shapes the sandbox, like a bind.
- **The system layer** (no option: a box has one once `usr/`, `etc/`,
  `opt/` or `var/` exist in it, which a `--root` run creates; every start
  of that box then uses it, and `--reset-system` removes it) —
  `/usr`, `/etc`, `/opt` and `/var` are mounted
  with [fuse-overlayfs](https://github.com/containers/fuse-overlayfs), the
  host dirs as the read-only lower layer and the box's `usr/`, `etc/`,
  `opt/`, `var/` as the writable upper layer. Changes made to the system
  land in the box and never reach the host; the box holds exactly the diff.
  The mounts are made on the host
  side, by you, through the setuid `fusermount3` like any sshfs — under
  `<box>/.mnt/` — and bound into the sandbox, so nothing inside needs a
  capability and Ubuntu's stock bwrap profile stays untouched. A sandbox
  started while another one already has the box's layers mounted in the
  same mode (plain or `--root`) reuses them; the last sandbox to leave the
  box unmounts them, whoever mounted them (every sandbox on a layered box
  holds a lock on `<box>/.mnt.lock` while it runs, and the one that finds
  itself alone on the way out takes the layers down; mounting and taking
  down are serialized through the same lock, so a sandbox starting as
  another one exits sees the box either fully mounted or fully unmounted,
  never half-way). A `--root` sandbox next to a
  running plain one gets its own mounts over the same box: fine for an
  install, but the running app sees the result only after a restart.
  Without `--root` the app sees the system as on the host: root's files —
  the host's and those installed into the box under `--root` — are
  read-only; the app can create files where a normal user could (its home,
  world-writable dirs) and keeps full access to what it created itself.
  Inside the sandbox root and you are the same uid, so this needs
  bookkeeping. Both views are mounted with fuse-overlayfs'
  `xattr_permissions`: the owner and mode an app sets are recorded in an
  xattr and reported from it, while the real file stays readable to the
  daemon (which has no capabilities; a real mode-000 file, as dpkg creates
  its temp files, would otherwise break every lookup in its directory). The
  record is `user.containers.override_stat`. Only the plain view records
  (the `--root` view can't use that mode: it would make the daemon deny
  fake root wherever no record says otherwise), so what `--root` runs
  install, like what is dropped into the box from outside, carries no
  record — and before a plain view is mounted, sandpad labels
  everything unrecorded root's (`0:0`, real mode kept). What the app
  creates gets a record of its own and stays the app's. A `--root` run
  concurrent with a plain one is seen by the running app as the app's own
  files until the app's next start. Needs the `fuse-overlayfs` package.
- `--root` — run the app as root inside the sandbox: uid 0 there is your
  own uid outside, so it grants no host privileges, and files it creates
  are yours on disk. For installers and other `id -u`-checking tools.
  Creates the box's system layer if it has none, mounted with
  `squash_to_uid`: every
  system file reports your uid, which the sandbox shows as root, so an
  installer can edit, replace, hard-link and chown-to-root anything it can
  read — `dpkg -i`, `apt-get install ./pkg.deb`, vendor `install.sh`
  scripts work, maintainer scripts included, and `/var/lib/dpkg` is the
  host's database with the box's changes layered on top — its `status`
  file is rebuilt at every start from the host's current one plus the
  packages the box installed, so host installs and upgrades show up inside
  (a copied-up `status` would otherwise shadow the host's forever). The one hard
  limit: host files only root can read (`/etc/shadow`, other users' data)
  stay unreadable and so can't be copied up, replaced or even deleted
  (fuse-overlayfs copies a file up before whiting it out) — nothing
  unprivileged can change that; purge such leftovers on the host. dpkg's
  and apt's lock files are root-only on the host, so the box gets empty
  shadows of them. Anything a package installs shadows the host's version
  from then on, host upgrades included (e.g. `ld.so.cache` after a postinst
  runs `ldconfig`).
  `--root` runs preload `rootshim.so` (compiled from `rootshim.c` at build
  time and embedded in the binary; handed to bwrap from memory and bound
  inside at `$XDG_RUNTIME_DIR/sandpad-rootshim.so`, so the box holds no
  copy of it), which papers over two consequences of "root" being a bare uid
  without capabilities: a directory created with
  mode 000 — dpkg does that for every directory, chmodding later — can't be
  opened by the FUSE daemon to finish the mkdir, so the shim keeps the
  owner's bits in every mode an installer sets (`rwx` on directories, `rw`
  on files); and `chown` to any uid but your own fails with EINVAL, since
  the sandbox maps a single uid — tar, `dpkg-deb`, `cp -a` and `install`
  all restore ownership when run as root — so the shim reports success
  and the file stays yours, which the plain view shows as root's anyway.
  Statically linked programs and ones AppArmor confines separately (Ubuntu
  ships a profile for `who`, which prints a harmless "cannot be preloaded"
  when a postinst calls it) run without it. No short option on purpose.
  Under `-n` the app is normally un-rooted after pasta's root mapping;
  `--root` keeps the root.
- `--reset-system` — reset the box's system to the host's, keeping its
  home: removes the system layer, i.e. `usr/`, `etc/`, `opt/`, `var/` and
  the overlay's `.work/` and `.mnt/`. The box then sees the host's system
  again, until the next `--root` run. Refused while a sandbox runs on the
  box; layers a sandbox left mounted by dying without cleaning up are taken
  down on the way. Takes no app: `sandpad -b mybox --reset-system`.

## Wayland file drops

Use `-a dndwhost` to translate file paths during drags between native Wayland
apps. This implies `wayland` through the relay. For example, start a file manager with a shared directory in each box.

```sh
sandpad -b a -a dndwhost -w "$HOME/Shared" dolphin "$HOME/Shared" &
sandpad -b b -a dndwhost -w "$HOME/Shared" dolphin "$HOME/Shared" &
```

The same grant works in a profile (`allow = ["dndwhost"]`) and in the
launcher editor. Enable it in both boxes for cross-box translation. With
`-a wayland` alone, the app uses the host Wayland socket directly. Drags
can already work that way when the same path refers to the same file.

- A host app receives the backing path of a file dragged from a private box
  home. Dragging that backing file back into its box gives the app its
  usual home path. An unrelated host file with the same name stays hidden.
- A file under `-w`, `-W` or `-r` must resolve to the same readable entry
  and target on both sides. Aliases of a share use its real path. A private
  directory in box B can receive a file from a share, but returning that
  file to A requires making it reachable from A again.
- One inaccessible item rejects the entire list. A move requires each item
  and its parent to be writable in both views. A read-only share permits
  copies. Sandpad never changes a move into a copy. A rejected transfer
  delivers an empty pipe and withholds successful completion.
- Sandpad checks paths at transfer time. The receiving app chooses and
  checks the final destination and the apps perform the operation.
  Wayland cannot report a file manager's private menu choice or prevent
  a path changing after delivery. A client reading before the drop can
  lose a read-only offer if a move is still possible.
- Translation covers local file lists in `text/uri-list` and
  `application/x-kde4-urilist` over Wayland pipes. Lists are limited to
  1 MiB and 1,024 lines. Mixing file and non-file URLs is rejected.
  Clipboard contents, X11 and XWayland transfers receive no translation.
  Compositor extensions that pass file descriptors need support in the
  [relay](./ARCHITECTURE.md#wayland-file-drops). An unsupported extension
  can stall a client. No host session bus or extra file access is granted.

To try the two-box setup in this checkout after `just build`, run
`scripts/test-dnd.sh --dndwhost translated`. The script's comments show
the access table. Use `scripts/test-dnd.sh direct` for the same layout
with the ordinary Wayland socket.

## Docker access

Running the system Docker CLI directly enables `-a docker` automatically.
For example, `sandpad -b dev docker ps` and
`sandpad -b dev -a docker /usr/bin/docker ps` use the same sandbox settings.
Sandpad checks the executable path after `PATH` lookup (`/usr/bin/docker`,
`/bin/docker` or `/usr/local/bin/docker`). Give `-a docker` explicitly to
other installations, shells, scripts and programs that call Docker.

**Only use Docker access in a box you trust with your Docker daemon.**
Any process in the box can issue Docker API calls, including starting
privileged containers and changing existing containers. A standard rootful
daemon can give those processes [root access to the host](https://docs.docker.com/engine/security/#docker-daemon-attack-surface).
Containers run under the host daemon's networking and can outlive the box.
Sandpad's `-n` and VPN settings apply to the client inside the box.

```sh
sandpad -b dev -a docker sh -c '
  mkdir -p "$HOME/project"
  docker run --rm -v "$HOME/project:/work" alpine ls /work
'
```

For `HOME=/home/user` the daemon gets
`/home/user/sandpad/dev/home/user/project` as the source.
The target stays `/work`. This works for Docker clients, SDKs and direct
HTTP requests to the proxy at `/run/docker.sock` or `/var/run/docker.sock`.

- The upstream defaults to `/run/docker.sock`. Set `DOCKER_HOST` to a local
  `unix:///absolute/path` before launching Sandpad to select another daemon.
  Inside the box Sandpad points `DOCKER_HOST` at the proxy and clears Docker
  context and TLS overrides. An explicit bind exposing the selected daemon
  socket conflicts with the grant.
- For container creation, `-v` and `--mount type=bind` use absolute box
  paths under the private home or a `-w`, `-W` or `-r` bind. Binds supplied
  through a symlink also work by that name. A `-r` source stays read-only.
  Mount nested shares separately. A parent bind shows its backing directory
  without the sandbox's mounts over individual children.
- Unmapped bind sources, `..` and symlinks below a mapped root are rejected.
  Named volumes belong to the daemon and are shared across boxes. Creation
  with nonempty volume driver options is rejected. The proxy accepts
  uncompressed create requests up to 4 MiB.
- Other API calls pass through. Inspect reports the daemon's host paths.
  Path translation provides no protection against a malicious Docker client.

## Profiles

Use `-p NAME` or `--profile NAME` to reuse settings from
`~/sandpad/profile.toml`. A run with no selector ignores this file.

```sh
sandpad --save-profile work -b work --tz UTC
sandpad -p work date
sandpad -p work --tz Asia/Tokyo date
```

For a fixed machine ID per box, generate one ID when creating each
profile. Run this from the source checkout, then confirm the save.

```sh
sandpad -b project-a --machine-id "$(scripts/generate-machine-id.sh)" --save-profile project-a
sandpad -p project-a cat /etc/machine-id
```

For an existing profile, load it first to preserve its other settings.

```sh
sandpad -p work --machine-id "$(scripts/generate-machine-id.sh)" --save-profile work
```

Use `-p work` for subsequent runs. The `machine-id` string belongs to the
profile. Selecting a box with `-b` alone does not load profile settings.

For a tunnel, save its network settings once and override DNS per run.

```sh
sandpad --save-profile vpn -n=vpnina101 --ip-route 10.9.0.1 --dns 1.1.1.1 --no-map-gw -l none
sandpad -p vpn --dns none sh
```

`--save-profile NAME` shows the settings and warns before creating or
replacing the entry. Type `y` or `yes` to confirm. Any other answer,
including an empty line or end of input, cancels the save. Saving exits
without running an app. If supplied, the app and its arguments are
skipped. Use `sandpad -p work --tz Asia/Tokyo --save-profile tokyo`
to save an independent copy. A system reset cannot be saved.

Each top-level TOML table names a profile. Quote interface names, IP
addresses, paths and other strings. Switches use `true` or `false`.

```toml
[vpnina101]
network = "vpnina101"
ip-route = "10.9.0.1"
dns = "1.1.1.1"

[work]
box = "work"
timezone = "UTC"
env = { MODE = "review", LANG = "C.UTF-8" }

[browser]
app-id = "org.mozilla.firefox"
network = true
allow = ["desktop"]

[devices]
allow = ["camera", "usb"]
ro-bind = "/opt/shared files"
```

Use the long option names without the leading dashes, with `network`
for `--net`. Set `network = true` for plain `-n`, or omit the field for
an offline profile. A named interface selects that link. Separate DNS
servers with commas in one string.

For `allow`, use one permission per array element. Sandpad also reads
`allow = "camera"` and `allow = "camera,usb"`. Saving writes an array
even for one permission, such as `allow = ["camera"]`. An empty array
grants nothing through `allow`. X11 has its own switch, `x11 = true`.

The `env` table maps names to strings. For example,
`sandpad -p work -e MODE=test printenv MODE LANG` keeps the profile's
language and prints `test` and `C.UTF-8`. Saving a copy includes both values.

To repeat `network`, `listen`, `bind`, `ro-bind`, `workdir` or `own`,
add a suffix such as `network-2` or `bind-3`. File order determines
interface and bind order. Sandpad rejects unknown settings and values
of the wrong type.

Explicit CLI values win on either side of the selector. Supplying `-n`,
`-l`, `--own`, access grants (`-a` and `-x`) or binds (`-w`, `-W`, `-r`)
replaces that entire group. For example, `sandpad -p devices -a=usb sh`
keeps the read-only bind and grants only USB. An explicit `-i` or `-d`
selects the session mode. Other switches enable features, so omitting a
switch leaves it enabled if the profile sets it. Relative paths resolve
from the directory where you run Sandpad. Only use profiles you trust.
A change to the file can grant additional access to future runs.

## Joining a running sandbox

By default a run whose box and options match a sandbox already running
joins it, like `docker exec`: the command runs in
that sandbox's namespaces — its processes, `/tmp`, IPC, hostname and
network — as the same uid, with the same environment, working directory
(`-c`/`-W`) and session (`-i`) rules a sandbox of its own would give it,
and is killed when the sandbox ends. `-s` starts a separate one as before.

What has to match is every option that decides what the app would see
inside: the box, `--machine-id`, the `-w`/`-W`/`-r` binds, `-n` and its interface, `-6`,
`-l`, `-x`, `-a`, `--root`, `--snap` (given, or turned on by a snap app).
With `-a dndwhost` the display socket and bind order also have to match.
With `-a docker` the selected daemon socket must also match. The command,
`-c`, `-i`, `-d`, `-e` and other environment settings don't count. What a sandbox
has because of its app — an app outside every bind bound in by itself
(see below) — is recorded with it, and a command joins if the sandbox has
what it needs: a shell joins such an app's sandbox, the app doesn't join
a shell's. `-z ID` finds the sandbox
by the name instead, skips that last check, and refuses to join when the
options differ. A starting sandbox records its process under a hash of
the options (or the name) in `$XDG_RUNTIME_DIR/sandpad/`;
a later run follows it down to bwrap's init
and the app, and enters the app's namespaces with one `setns()` on its
pidfd — the way `nsenter` does, and the only way that works on Ubuntu,
whose AppArmor treats a process that has already entered the user
namespace as unprivileged and refuses it the rest. The joined command then
drops every capability the way bwrap does, keeping the binary's file
capabilities as ambient ones, and sets `no_new_privs`. One difference to a
sandbox of its own: bwrap's children run under Ubuntu's `bwrap` AppArmor
profile, a joined command runs under yours. A recorded sandbox that has
exited is recognised by its process start time and ignored; one still
starting is waited for, 5 s at most.

The app name is resolved with `which`, so `sandpad ping` and
`sandpad /usr/bin/ping` run the same binary. When a relative executable
symlink and its target are both shared through `-w`, `-W` or `-r`, Sandpad
runs the link by its absolute path. For example, with
`sandpad -W "$PWD" ./stack/compose --env` the script can use `$0` to find
the project and `readlink -f "$0"` to find its helpers.

An app that lies outside everything the sandbox shows — not under the
system dirs, `/snap` or a `-w`/`-W`/`-r` bind, typically a binary built
under the real home, which the box home hides — is bound into the sandbox
by itself, read-only, at its own path, and leaves no trace in the box. Only
that one file: an app that needs the files next to it gets its directory
with `-r`.

## Requirements

- `bubblewrap` (`apt install bubblewrap`)
- `-a mediactl` needs `dbus-daemon` and a desktop controller that
  supports MPRIS. It works independently of desktop capture grants.
- Using `--app-id` with `-a mediactl` or using a desktop capture grant
  needs a systemd user manager, `systemd-run` with `--expand-environment=no`
  and unified cgroups. Joins with launch registration need `SO_PEERPIDFD`.
  Identifying players and capture clients needs `dbus-daemon` with `ProcessFD` support.
- For capture, the desktop portal must support the requested method. Explicit
  `--app-id` IDs for capture also need the portal Registry interface. Screenshot
  copies need a filesystem supporting `O_TMPFILE` and hard links.
  Screen sharing needs a ScreenCast portal backend and PipeWire.
- `passt` (`apt install passt`) — only for `-n`/`--net`. No AppArmor setup
  needed: pasta only attaches to the netns bwrap already created, and joining
  an existing namespace isn't gated by the Ubuntu userns restriction.
- `fuse-overlayfs` (`apt install fuse-overlayfs`) — only for boxes with a
  system layer, i.e. `--root` and everything after it.
- to build: `cargo` and a C compiler (for `rootshim.c` and `ttyexec.c`).
- On Ubuntu 24.04+ unprivileged user namespaces are restricted by AppArmor.
  The `apparmor` package ships `/etc/apparmor.d/bwrap-userns-restrict`,
  which lets bwrap create them and confines everything it starts to a
  profile with no capabilities at all. The sandbox is designed to live with
  that: nothing inside ever needs a capability (the layer mounts are made
  on the host side). Don't add an unconfined `bwrap` profile of your own —
  a profile of the same name is loaded alphabetically after yours anyway,
  so it would silently lose.

## Notes

- X11-only apps (symptom: `could not connect to display`, `Available
  platform plugins are: xcb`) need `-x`.
- **Chrome startup.** With `-n`, the box can show the host's root-owned
  `chrome-sandbox` helper as owned by UID 65534. Chrome can reject it
  even when the host permissions are correct. For a one-off test in a
  disposable box, adding `--no-sandbox` after `google-chrome` can let it
  start. This [disables Chromium's own process sandbox](https://chromium.googlesource.com/chromium/src/%2B/0e94f26e8/docs/linux_sandboxing.md).
  Bubblewrap still isolates the box from the host. Avoid using this flag
  for regular browsing. The same issue can affect other Chromium and
  Electron apps.
- The app binary's file capabilities (e.g. ping's `cap_net_raw=ep`), which
  `no_new_privs` would otherwise drop at exec, are mirrored into the sandbox
  as ambient capabilities — they apply only inside the sandbox's own
  namespaces. Note that without `-n`'s root mapping, Ubuntu's userns
  hardening still blocks some uses of them (e.g. raw sockets).
- A persistent writable `/usr` (a box with a system layer) means a compromised app can plant
  binaries that run on its next start: the layer is part of the sandbox's
  trust domain, like the home. Files under `<box>/usr` etc. carry
  `user.containers.override_stat` xattrs (recorded owner and mode, see
  the system layer) and possibly fuse-overlayfs whiteout markers; `ls -l` shows them as
  a `+`. Edit the box from outside only while no sandbox has it mounted;
  files you drop in become root's in the plain view at the next start.
- `ping` under `-n` sends packets (via the mirrored `CAP_NET_RAW`), but
  replies only come back if the host allows unprivileged ping sockets, which
  pasta uses to relay ICMP:

  ```sh
  echo 'net.ipv4.ping_group_range = 0 2147483647' | sudo tee /etc/sysctl.d/99-sandboxed-ping.conf
  sudo sysctl --system
  ```

  Without that (or without `-n` at all) `ping` fails — test connectivity with
  `curl` instead.

## Launcher icons

`sandpad-icon.sh` badges an app icon with a mark, `#` by default, or a
flag, so a sandboxed launcher is distinguishable from the real one — and,
with a badge per box, launchers of the same app in different boxes from each
other (there is no way to overlay an icon from a `.desktop` file itself — the
`Icon=` key only takes a name or a path):

```sh
sandpad-icon.sh firefox                        # icon name from the theme
sandpad-icon.sh -o max-sandboxed /usr/share/pixmaps/max.png
sandpad-icon.sh -o google-chrome-work -m W google-chrome   # a "W" badge
sandpad-icon.sh -o google-chrome-rfgov -f ru google-chrome # a flag badge
```

It composites the badge onto the icon (PNG or SVG, name or path), installs
the result at the usual sizes into `~/.local/share/icons/hicolor/` as
`<icon>-sandboxed` (or the `-o` name) and prints that name for the launcher's
`Icon=` line. `-m MARK` sets the badge text: a character or two, longer text
is shrunk to fit. `-f FLAG` fills the badge with a flag instead: `ru` (the
Russian tricolour) and `su` (the Soviet hammer and sickle) are built in,
anything else is a path to a PNG/SVG of your own, scaled to cover the badge
square and cropped to its centre. Needs ImageMagick 7.
