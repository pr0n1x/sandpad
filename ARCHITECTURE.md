# Architecture

How `sandpad` works inside: which processes exist, who starts whom, what
each one is for, and where in the source it lives. The README says what
the options do; this file says how.

- [The model in one page](#the-model-in-one-page)
- [Source layout](#source-layout)
- [Profiles](#profiles)
- [Life of a run](#life-of-a-run)
- [How a run fails](#how-a-run-fails)
- [Process trees](#process-trees)
- [Namespaces and uids](#namespaces-and-uids)
- [Joining a running sandbox](#joining-a-running-sandbox)
- [The daemon (`-Z`)](#the-daemon--z)
- [Detached runs (`-d`)](#detached-runs--d)
- [Signals and the terminal](#signals-and-the-terminal)
- [Machine ID](#machine-id)
- [Network (`-n`)](#network--n)
- [The box and its system layers](#the-box-and-its-system-layers)
- [Root on request (`-a root`)](#root-on-request--a-root)
- [Wayland file drops](#wayland-file-drops)
- [Docker socket (`-a docker`)](#docker-socket--a-docker)
- [Devices (`-a usb`, `-a camera`)](#devices--a-usb--a-camera)
- [Embedded helpers](#embedded-helpers)
- [Files and locks](#files-and-locks)
- [Looking at a running sandbox](#looking-at-a-running-sandbox)
- [sandpad-ui](#sandpad-ui)
- [Things that are not symmetric](#things-that-are-not-symmetric)

## The model in one page

Three words are used throughout:

- A **box** is a directory, `~/sandpad/NAME`, holding what an app keeps: its
  home, and optionally its own changes to the system. A box is data. It
  exists whether or not anything runs.
- A **sandbox** is a set of Linux namespaces with a filesystem view built
  over a box. It is created by [bubblewrap](https://github.com/containers/bubblewrap)
  (`bwrap`) and exists only while processes are in it.
- A **run** is one invocation of `sandpad`. A run either *starts* a sandbox
  or *joins* one that is already running.

`sandpad` itself is a launcher. It does three things:

1. turns its options into a `bwrap` command line and whatever has to exist
   around it (mounted layers, a network, helper processes);
2. decides whether a sandbox like the one asked for is already running, and
   if so enters it instead of building a second one;
3. stays around for as long as its job lasts, then cleans up.

Everything sandboxing-related is done by the kernel and by `bwrap`.
`sandpad` holds no privileges; neither does anything it starts, apart from
the setuid `fusermount3` it uses to mount layers.

There are two ways a program gets into a sandbox, and most of the design
follows from the difference:

| | bwrap starts it | sandpad joins it in |
|---|---|---|
| when | the run that starts a plain sandbox | every other run; every run of a `-Z` sandbox |
| how | `bwrap ... app` | `setns()` into the namespaces, `fork()`, `exec` |
| parent of the program | bwrap's init (pid 1 inside) | the joining `sandpad` (reads as 0 inside) |
| AppArmor (Ubuntu) | bwrap's profile | unconfined |
| code | `lib.rs`, `net.rs` | `join.rs` |

## Source layout

A Cargo workspace of three crates.

```
crates/sandpad/          the launcher (binary `sandpad`, and a library of the same name)
  src/main.rs            the binary: calls the library's `run()`
  src/lib.rs             the whole run: options → bwrap arguments → join or start
  src/cli.rs             the options (clap): `Cli`, parsed and written back; public, sandpad-ui uses it
  src/profile.rs         named options, confirmation and atomic file replacement
  src/portal/            managed private bus, capture portal, launch attribution and media controls
  src/boxdir.rs          the box: paths, system layers (fuse-overlayfs), LayerLock
  src/join.rs            registry of running sandboxes, entering one, the daemon's locks
  src/net.rs             starting bwrap with helpers: pasta, sysctls, signal forwarding
  src/unroot.rs          the nested user namespace that gives the app its real uid back
  src/owned.rs           root's files a reader wants owned by root or you (ssh, --own), as your copies
  src/askroot.rs         -a root, host side: socket, bwrap arguments, the root runner
  src/dnd/               -a dndwhost, Wayland relay, drag negotiation and path mapping
  src/file_uri.rs        local file URIs for file drags and screenshots
  src/docker/            -a docker, Unix socket lifecycle, HTTP proxy and bind mapping
  src/uevent.rs          -a usb: relaying udev events into the sandbox
  src/timezone.rs        zoneinfo validation and private time zone files
  src/tty.rs             -i: handing the terminal's foreground group to the command
  src/util.rs            paths, mounts, xattrs, running tools, memfd binds, process names
  keeper.c               embedded: what a -Z sandbox runs in the app's place
  detach.c               embedded: the minder of a -d run
  ttyexec.c              embedded: -i's launcher in front of an app bwrap starts
  rootshim.c             embedded: LD_PRELOAD library for --root installers
  build.rs               compiles the four C files; they are include_bytes!'d
  tests/sandpad.rs       integration tests that run real sandboxes in scratch boxes

crates/askroot/          -a root, both sides of the socket (lib + two binaries)
  src/lib.rs             protocol, sudo/pkexec/su command-line parsers, the server
  src/bin/shim.rs        `sandpad-askroot-shim`: stands in for sudo, pkexec, su inside
  src/bin/dialog.rs      `sandpad-askroot-dialog`: the Approve/Deny window on the host

crates/ui/               `sandpad-ui`: editor for sandboxed desktop launchers
```

`sandpad` is deliberately one binary that needs nothing installed next to
it: the C helpers are compiled at build time and carried inside it. The two
askroot binaries are the exception, found by lookup next to the executable
under a libexec directory, or on `PATH`.

## Profiles

The editor and launcher both parse options without reading files.
`profile.rs` opens `$HOME/sandpad/profile.toml` on the host for explicit
profile operations. Each top-level TOML table names a profile. The launcher
reads settings in file order and passes recognized options through
the CLI parser. Each permission in an `allow` array becomes a separate
grant. A string uses the CLI's comma-separated syntax. The preview
and file writer both serialize `allow` as an array.
A profile cannot name a command or request
another profile, a save or a reset. The launcher overlays CLI settings, then checks
the combined options before resolving resources. Only the resulting
settings contribute to sandbox identity.

The `env` table and `-e` assignments form a per-command map. The last CLI
value wins for each name. The map stays out of sandbox identity. For a
fresh command, `/usr/bin/env` applies it after the startup wrappers. A
path containing `=` goes through a shell exec with the path and arguments
passed separately. Joined commands, including daemon and detached launches,
apply the map after the launcher's other environment edits. The editor keeps
these settings separate from an `env` prefix on the host's Exec line.

Saving previews the resulting TOML table on stderr and reads confirmation
from stdin. After consent, Sandpad locks the containing directory, checks
that the file still matches the version it read, and replaces it atomically
with a private file in the same directory. It preserves unrelated entries.
Saving returns before box setup, registry lookup and app launch.

## Life of a run

`run()` in `lib.rs` is one long function, in this order. It returns the
status the run ends with, or a `RunError`; `main` turns either into the
process's exit ([How a run fails](#how-a-run-fails)).

1. **Parse** the options (`cli::parse`). The first non-option is the app;
   everything after it is the app's own. Apply the selected profile and
   check overrides here. `Cli::app_id` validates the effective
   `--app-id` value on the host. A plain ID is used verbatim. For a desktop
   entry it decodes the final segment of a local
   file URI or takes the literal filename of a path, then removes the
   final `.desktop` suffix. The ID stays outside the sandbox shape.
   `Permission::grants` follows the same transitive implications for the
   launcher and editor. Profile overrides replace the explicit permission
   list before expansion. A save retains explicit desktop grants and the
   strongest grant in each capture family, then exits.
2. **Resolve the app** to an absolute path before changing directories.
   For a relative executable, `app_path` keeps the invocation path when
   both it and its target are shared by explicit binds and the normalized
   path still selects that target. Otherwise it uses the real path.
   An app under `/snap` turns on `--snap` and a direct system Docker launch enables
   `-a docker`. An app outside every bound directory is bound in by itself.
3. **Resolve the box** and, if it has system layers or root is asked for,
   **mount the layers** on the host (`boxdir::mount_layer`). This takes the
   box's `LayerLock`.
4. **Build the bwrap arguments**: namespaces, uid mapping, system dirs,
   `/proc`, `/dev`, `/tmp`, the box home as `$HOME`, the binds, environment
   edits and the in-memory helpers. `desktop` implies `wayland`, `gpu`,
   `audio` and `appearance`. These gate the Wayland socket, `/dev/dri`,
   available PipeWire and PulseAudio endpoints, and host toolkit files
   respectively. `dndwhost` provides Wayland through the relay. USB binds
   the whole device tree independently. The same environment edits remove
   unused display and sound connection hints on initial and joined launches.
5. **Compute the shape**: the options that decide what a program would see
   inside, as a list of strings (`-b /path`, `-n`, `--snap`, `-w /dir`, …).
   The shape always records desktop access, including an empty selection.
   It uses effective grants and the Wayland endpoint when enabled.
6. **Look for a running sandbox** of that shape or name
   (`join::Registry::find`). If there is one: **join** it and return the
   command's status. The bwrap arguments built in step 4 are not thrown
   away: the environment edits and capabilities in them are applied to the
   joined command by hand.
7. Otherwise **start** a sandbox:
   - with `-Z`: fork the daemon, which carries on from here; the original
     process registers the daemon and goes back to step 6 to join it;
   - without: register this process and run bwrap, either by becoming it
     (`exec`, when there is nothing to clean up afterwards) or by spawning
     it and waiting (`net::run` when helpers are needed).
8. **Clean up** (`Cleanup` and `LayerLock` drop): unmount layers if this was
   the last sandbox on the box, remove helper sockets and stray
   mountpoints.

## How a run fails

A failure travels up as a value. Each module boundary has one error enum
— `CliError`, `BoxError` (`boxdir`, `owned`), `JoinError`,
`NetError` (`net`, `unroot`), `DockerError` (`docker`), `RootError` (`askroot`, around
`sandpad-askroot`'s `AskError`), `UtilError` (`util`, and `tty`, which
has no failure of its own) — and
a function that can fail returns its module's. `owned` returns `BoxError`
too: what `--own` names is part of preparing the box. `run()` returns
`Result<ExitCode, RunError>`, where `RunError` holds the failures of
`run()` itself and each module's error.

`main` is the one place that prints a failure and ends the process: the
chain on one line, `sandpad: <what was being done>: <cause>`, then the
exit status — clap's for a usage error, 1 for any other failure. The
app's own status, and 127 for a detached run that did not start, are
values `run()` returns, not errors. No other function ends the process:
`std::process::exit` is refused by clippy across the workspace, and a
forked child that cannot go on ends itself with `libc::_exit` after
saying why.

Because nothing below `main` exits, the guards of a run — `Cleanup`, the
`LayerLock` inside it, `tty::Terminal`, the processes `net::run` started
— drop on every way out of `run()`: a run that fails halfway releases the
box's layers, removes its own files, stops what it started and hands the
terminal back.

Two things are not errors that travel:

- **A step the run goes on without** — recording the sandbox for later
  runs, the sandbox's `resolv.conf`, the box's dpkg status. The function
  that decides so prints one `sandpad: …` line (`util::warn`) and
  continues.
- **A forked child before its `exec`.** It cannot return into its
  parent's stack: it writes its failure to the pipe it was given and
  calls `_exit`; the parent reads the pipe and makes an error of it.

What each of these promises a user is `openspec/specs/failure-reporting`;
which modules are converted to this shape is [PLAN.md](./PLAN.md).

## Process trees

Names are as `ps` shows them. `bwrap` always appears twice: the outer
process on the host side, and its child, which is pid 1 inside the sandbox
and reaps whatever is orphaned there.

**A plain run, nothing to clean up.** `sandpad` has become bwrap:

```
bwrap
└─ bwrap                 pid 1 inside
   ├─ dbus-daemon        the sandbox's own session bus
   └─ app
```

**A plain run with helpers** (`-n`, `-a usb`, `-a root`, `-a docker`, `-a dndwhost`, layers, `-i`):

```
sandpad                  waits for bwrap, forwards signals, cleans up
├─ bwrap
│  └─ bwrap              pid 1 inside
│     ├─ dbus-daemon
│     └─ app
└─ sandpad-uevent        -a usb only
pasta                    -n only; detaches itself, attached to the sandbox's netns
```

**A second run joining that sandbox:**

```
sandpad                  the joining run
└─ app2                  inside the sandbox; its parent reads as 0 there
```

**A `-Z` sandbox with one attached and one detached run:**

```
sandpad-daemon -z NAME -b BOX
├─ bwrap
│  └─ bwrap              pid 1 inside
│     ├─ sandpad-keeper          in the app's place; does nothing
│     ├─ dbus-daemon
│     └─ sandpad-detach app3     -d: holds the run's share for app3
│        └─ app3
└─ sandpad-uevent

sandpad                  an attached run
└─ app
```

The daemon starts as a child of the first run and is re-parented to the
session manager when that run exits.

## Namespaces and uids

bwrap is given `--unshare-all`: new user, mount, PID, network, IPC, UTS and
cgroup namespaces. Without `-n` the network namespace has only loopback.

Your uid inside depends on the options:

| Options | bwrap maps you to | The app runs as |
|---|---|---|
| none | your own uid | your uid |
| `-n` or `-a root` | 0 | your uid, via a nested namespace |
| `--root` | 0 | 0 (fake root) |

**Why 0 under `-n`.** pasta configures the sandbox's network from outside
and can only do so if its uid is root in the sandbox's user namespace.

**How the app gets its uid back** (`unroot.rs`). The app is started through
a wrapper, `unshare -U sh -c …`, that creates a second user namespace and
waits. `sandpad` then writes that namespace's uid map from the outside:
`1000 0 1`, "inside 1000 is the parent's 0". Two halves, because on Ubuntu
a process in the sandbox has no capabilities to write its own map, while
the creator of the sandbox may write it from the parent namespace.

```
host        uid 1000
sandbox     uid 0      (bwrap --uid 0: map "0 1000 1")
nested      uid 1000   (wrapper's unshare -U: map "1000 0 1")
```

**The host's root is nobody inside**, in every row: an unprivileged
namespace maps your uid and nothing else. ssh won't read an included system
config that neither root nor the caller owns, so the files of
`/etc/ssh/ssh_config.d` are bound over with their own contents
(`owned.rs`, `--ro-bind-data`): bwrap creates the copies as the sandbox's
uid, which is yours. The `--root` view of a system layer reports every file
as yours already and gets no copies. `--own PATH` adds files to the
built-in ones.

Fake root is still your uid on the host: it grants nothing there, and files
it creates are yours.

**`--snap`.** Snap builds must not be able to create user namespaces (the
Firefox snap crashes its tab processes where they can). Without a uid-0
mapping this is bwrap's `--disable-userns`. With `-n` or `-a root` it is the
sysctl `user.max_user_namespaces`, written into the sandbox's namespace
before the app is released (`net.rs`, `userns_limit`): 1 where the app is
un-rooted, the nested namespace taking the one slot, and 0 under `--root`.
The limit is charged up the namespace tree, so it holds inside the nested
namespace too.

## Joining a running sandbox

All of this is `join.rs`.

**The registry.** A starting sandbox writes a file under
`$XDG_RUNTIME_DIR/sandpad/`:

```
<key>-<provides>         pid and start time of the owning process,
                         what the sandbox has, its shape (NUL-separated)
<key>.lock               flock'd while entries of the key are read or written
```

- `<key>` is a hash of the shape, or with `-z ID` of the name alone.
- `<provides>` is a hash of what the sandbox has *because of its app*:
  today only the path of an app that had to be bound in by itself.

Entries are never deleted on exit. A reader checks that the recorded pid
still has the recorded start time (and is not a zombie); if not, the entry
is stale and removed.

**Matching.** A run joins an entry of its key whose sandbox has at least
what its own app needs. With `-z ID` the name finds the sandbox and the
shapes must then be equal, or the run stops and prints the difference.

**Finding the process to enter.** From the recorded pid: the `bwrap` below
it, bwrap's init below that, and the first child of the init. That last
process (the app, or the keeper) is the target, because under `-n` it sits
in the nested user namespace and that is the one to enter. A sandbox that
is still starting is waited for, 5 seconds at most.

**Entering** (`join::enter`). `pidfd_open(target)`, then one
`setns(pidfd, USER|MNT|NET|IPC|UTS|PID[|CGROUP])`. One call rather than
one per namespace: the kernel then checks each against the caller's host
credentials, which own the sandbox's user namespace. Entering the user
namespace first and the rest afterwards is refused on Ubuntu.

A process cannot change its own PID namespace; `setns` only sets the one
its children will be born in. So the next step is a `fork()`, and the
child is the one inside.

**Becoming the command** (`join::run`). The child does by hand what bwrap
would have done: a session of its own (or the terminal's foreground group
with `-i`), the working directory, the `--setenv`/`--unsetenv` edits,
capabilities dropped to the binary's file capabilities with
`no_new_privs` set (`drop_caps`), then `exec`. The parent waits and
returns the command's exit status.

What keeps a run from joining is a `JoinError`: a registry file that
cannot be opened or locked, a `-z` sandbox shaped by other options (the
listing of the difference is the message), a `setns` or `fork` that
fails. The child has no error to return once it exists: it prints on the
stderr it inherited and ends with 125 or 127, which the parent returns
as the command's status.

### Managed private session bus

With `-a mediactl` or a desktop capture grant, the sandbox owner starts
a private `dbus-daemon` while bwrap is blocked. Its socket directory is
bound read-only at `$XDG_RUNTIME_DIR/sandpad-portal`. The conventional
`bus` path points there. For `--root` the daemon enters the sandbox's
user namespace so EXTERNAL authentication sees UID 0. The daemon has no
service activation directories. Its policy restricts monitoring,
eavesdropping and portal signals. A worker checks the daemon credentials
for each enabled service and reports readiness before the app starts.
The owner stops the worker and reaps the bus on exit. Losing the local
endpoint stops the sandbox.

### Launch attribution

The worker shares a per-zygote launch table between media controls and
capture. It listens for joins even when the initial command has no desktop
ID. An explicit ID or desktop entry supplies the application ID. For capture without an
entry the key is the absolute invocation path with symlinks intact.
A client is identified using the private bus's `ProcessFD` and the unified
cgroup of that process. The host checks the descriptor on both sides of
the procfs lookup to detect exit and PID reuse. Missing credentials and
unregistered scopes fail the lookup.

For capture or for `mediactl` with `--app-id`, the launcher re-execs
in a fresh `systemd-run --user --scope` before taking locks. It checks
the unit in procfs. The owner records the initial identified launch.
Each identified join, including the first command with `-Z`, registers
over an abstract Unix socket in the host network namespace before
entering the sandbox. The joining process checks the owner's UID and
PID. The owner checks the UID and looks up the
scope through the kernel's peer process descriptor. Later registrations
prune vanished scopes. The scope and application ID stay out of the
zygote key. The grant is part of the key.

### Media controls (`-a mediactl`)

`portal/media.rs` watches private MPRIS ownership and property changes
before listing players. Each registration pins a unique private owner.
Up to 16 per sandbox run concurrently. Further registrations wait for
a slot. Loss of a name cancels its task and drops its host connection.
A replacement starts with a fresh connection and a distinct MPRIS name
derived from the host bus's unique connection name.

`portal/media/player.rs` serves the MPRIS root and Player interfaces
on the host. Each registration looks up its private owner once and keeps
the verified desktop ID across host reconnects. The ID supplies both
`Identity` and `DesktopEntry`. A missing ID or failed lookup omits
`DesktopEntry` and uses the sandbox owner's label for `Identity`.
The worker takes the last component of the effective zygote name or
explicit box argument, in that order. It uses `Sandpad` alone if neither
supplies a usable name. The bridge always supplies empty metadata.
Only validated playback status and the control, play and pause flags
come from the private player. A notification triggers a fresh property read.
The worker publishes changes and serializes argument-free Play, Pause
and PlayPause calls to that owner. Calls have a five-second deadline.
After a host disconnect the worker retries with backoff and refreshes
state before publishing again. Playback commands are never replayed.

### Private desktop portal

For capture, the worker reserves `org.freedesktop.portal.Desktop`
exclusively on the managed bus and verifies the owner and process
descriptor before reporting readiness.

The bridge handles screenshot properties locally. It checks grants and
arguments before opening a host connection for the caller's identity. It pins the portal's
unique name and calls Registry.Register for explicit IDs. A failed
registration discards that connection. A later request checks the live
owner and reconnects as needed. Each dialog has a fresh host token and a
private path scoped to its caller. The bridge listens before sending the
call, checks the response sender, destination, path and result type, and
unicasts the result. Close or caller disconnect cancels the host request.
Losing the host portal fails pending dialogs. Each sandbox allows up to
32 pending requests, 32 screencast sessions and 32 concurrent ScreenCast
property reads. Incoming calls and dialog responses must be descriptor-free.

### Screencast sessions

The bridge exposes the host's supported source and cursor modes and caps
the ScreenCast version at 6. A worker per session serializes CreateSession,
SelectSources, Start and OpenPipeWireRemote. The private sender and session
path identify the worker. A fresh token on the host keeps the two paths
distinct. Only OpenPipeWireRemote returns a descriptor. The bridge checks
that the pinned portal owner sent exactly one connected Unix stream socket.
It passes the socket to the caller, which reads the stream through PipeWire.

Caller disconnect or Session.Close stops the worker and closes its host
session. A host Closed signal or loss of the service ends the private
session and notifies only its owner. The host peer watches for changes
of service ownership even between calls.

Each host peer keeps its transient restoration tokens in memory across
client restarts. SelectSources caps mode 2 at 1 and removes a known token
from the set before forwarding it. Unknown tokens stay private. A successful
Start can return a replacement. For `screencast:persistent` the bridge
passes the requested mode and token to the host unchanged. Missing and
zero modes stay unchanged for both grants.

### Screenshot files

A successful Screenshot response supplies one local file URI. A blocking
worker opens the regular source by descriptor. The bridge pins the
sandbox init's procfs directory before releasing bwrap and uses its root
to check the effective mounts. It compares the readable file's device
and inode, including for explicit bind aliases and paths under the box
home. PickColor only returns an RGB triple.

For a private copy, the worker verifies the backing home or private tmpfs
and descends one directory descriptor at a time with `openat2`. Symlinks
and mount crossings are refused. For paths outside the host home and
`/tmp`, it reads the pictures directory from bounded data files, first
in the box and then on the host. An unnamed `O_TMPFILE` inode holds the
copy until `linkat` publishes a free filename. Cancellation drops the
staging file. The worker checks that the published file is visible in the
sandbox before returning its escaped URI.

## The daemon (`-Z`)

A plain sandbox belongs to its first app: bwrap's init exits when that app
does, and the kernel kills everything else in the PID namespace, joined
commands included. `-Z` makes the sandbox belong to nobody.

**Start.** The first run, having found nothing to join:

1. creates `<entry>.users` and takes a shared `flock` on it;
2. opens `<entry>.log`;
3. forks. The child is the **daemon**: `setsid()`, stdin from `/dev/null`,
   stdout and stderr to the log, renamed `sandpad-daemon`. It carries on as
   a sandbox owner, with the **keeper** (`keeper.c`, a program that only
   calls `pause()`) as bwrap's app;
4. the parent registers the daemon's pid, waits until the sandbox is up
   (60 seconds at most, or until the daemon dies, in which case it prints
   the log), and joins it like any later run.

So in a `-Z` sandbox no program is started by bwrap. Every run, the first
too, is a joined one, and returns when its own command does.

**Counting runs.** There is no counter. The count is the set of shared
locks currently held on `<entry>.users`:

- every run takes one before joining (`join::share`, from
  `Registry::find`) and holds it until its process is gone. The kernel
  releases it however the process ends;
- the daemon runs a watcher thread (`join::Watcher`) blocked in
  `flock(LOCK_EX)` on the same file. An exclusive lock is granted only when
  no shared one is left, so the call returns exactly when the last run has
  gone.

**Stop.** The watcher sends SIGTERM to the outer bwrap. bwrap dies;
`--die-with-parent` kills its init; with pid 1 gone the kernel kills the
rest of the namespace, the keeper included. The daemon's main thread, which
was waiting for bwrap, then cleans up and exits.

The daemon keeps the exclusive lock until it has exited. A run that arrives
during teardown fails to get its shared lock without blocking, treats the
sandbox as going down, waits for the daemon to leave, and starts a new one.

**Roles, in short:**

| Process | Job |
|---|---|
| `sandpad-daemon` | owns bwrap and the helpers; decides when the sandbox ends |
| `sandpad-keeper` | exists, so bwrap's init has something to wait for |
| each run's `sandpad` | holds one shared lock while its command runs |

With `-s` nobody can join, so `-Z` changes nothing there.

## Detached runs (`-d`)

`-d` starts the command and returns at once. The run's `sandpad` exits, so
something else has to hold its shared lock for as long as the command
lives. That is the **minder**, `detach.c`, shown as `sandpad-detach`.

`join::run_detached`:

1. writes the minder into a memfd (no sandbox needs to have the file);
2. enters the sandbox and forks **twice**; the process in between exits.
   An orphan goes to the init of its *parent's* PID namespace, and
   `sandpad` is outside the sandbox's, so only a grandchild is adopted by
   bwrap's init;
3. the grandchild sets up what the command needs (own session, `/dev/null`
   on 0–2, directory, environment, capabilities), puts a report pipe on
   descriptor 3 and the shared lock on descriptor 4, and execs the minder
   from the memfd;
4. the minder forks; the child marks every descriptor above 2
   close-on-exec and execs the command; the minder closes descriptor 3
   once the exec has happened, or writes the error there;
5. `sandpad` reads the pipe: empty means started, exit 0; otherwise it
   prints the reason and exits 127.

The minder then waits for the command and exits with it, which releases
the lock. The command itself never holds the lock: its children would
inherit it and keep the sandbox up after it.

`-d` needs a sandbox to be left in: a running one, or with `-Z` one started
for it. A run that would have to be the sandbox itself is refused. It
excludes `-i`; the two and neither are `cli::Joining`.

## Signals and the terminal

**Forwarding** (`net.rs`). `sandpad` catches SIGINT, SIGTERM and SIGHUP and
passes them on, since the thing it runs is in a session of its own and a
terminal's Ctrl-C reaches only `sandpad`:

- a sandbox owner forwards to the outer bwrap, which ends the sandbox;
- a joined run forwards to the command's whole **process group**, as a
  terminal would. To the one process alone it would not work: a shell
  waiting for a command ends on SIGINT only if the command died of it, and
  on SIGTERM it would die and leave the command behind.

A joined command also has `PR_SET_PDEATHSIG` SIGKILL on its `sandpad`.

**`-i`** (`tty.rs`). An interactive command must be the terminal's
foreground process group, and that group must be one it can see. The
group of `sandpad` is outside the PID namespace and reads as 0 inside,
which makes a shell lose the terminal and its exit status at exit. So the
command gets a group of its own *inside*, made the foreground one just
before the exec: in Rust where `sandpad` forks the command itself (joined
and approved-root commands), and by the embedded `ttyexec` where bwrap does
the exec. `tty::Terminal` on the host remembers the previous foreground
group and restores it afterwards.

## Machine ID

The CLI normalizes a fixed ID to lowercase. The sandbox shape and saved
profiles contain that value or the literal `random`. After the join
decision, the starting owner resolves `random` using the Linux random
UUID source and strips the hyphens. The standalone generator in
`scripts/generate-machine-id.sh` uses the same format.

`Layer::install_machine_id` checks the effective system files and adds
read-only memory binds after explicit shares and ownership copies. The
plain view gets both `/etc/machine-id` and `/var/lib/dbus/machine-id`.
In a layered box, a separate D-Bus file gets its own bind. A conventional
link to the system ID follows the first bind. An absent D-Bus file stays
absent. Joined commands inherit the owner's mounts.

## Time zone

With `--tz`, sandpad validates the named zoneinfo file and keeps the
supplied identifier in the shape and the `TZ` environment edit. A
private directory under `XDG_RUNTIME_DIR` contributes an absolute
`localtime` symlink and a `timezone` mountpoint to a read-only overlay
of the host's `/etc`. A layered box uses a private fuse-overlayfs mount
with the same extra directory above the host and below the box's writable
upper. If the effective link or mountpoint is masked, setup stops.
The zone name comes from a memfd. Cleanup owns
the directory through startup and teardown, including a daemon run.

## Network (`-n`)

`net::run` starts bwrap held on a pipe (`--block-fd`) and reads its first
status message (`--json-status-fd`) for the pid of the init. Then, while
the app has not started yet:

1. [pasta](https://passt.top/) is run against `/proc/<init>/ns/{user,net}`
   and configures an interface, routes, DNS forwarding and port forwards
   in the sandbox's network namespace. It only *attaches* to namespaces
   bwrap created, which Ubuntu's restriction on unprivileged user
   namespaces does not gate. Further `-n=IFACE` run pasta again for their
   routes;
2. sysctls are written through `nsenter`: `ping_group_range`, and the
   `--snap` namespace limit;
3. the udev relay, Docker proxy and `-a root` server start when requested;
4. the block pipe is released and the app starts;
5. the app's uid map is written (`unroot.rs`).

Each named interface has its own pasta, with `--outbound-if4` and,
when available under `-6`, `--outbound-if6`. The first owns port forwards.
All instances receive `--no-map-gw` when requested. Otherwise a custom
gateway is the corresponding `--map-host-loopback` address.

Before releasing the block pipe, sandpad runs `ip` via `nsenter` in the
sandbox user and network namespaces. It removes secondary defaults and
replaces requested primary defaults with `via GATEWAY dev IFACE onlink`.
The interface address and prefix are unchanged. A tunnel with a global
IPv6 address alone needs a temporary link-local router for pasta. Its
temporary default is removed before the app starts. Router advertisements
are disabled where they could reintroduce a removed default. An error
installing routes aborts startup.

The resolver pipe supplies a read-only `resolv.conf` at the target of
the host's resolver symlink or at the effective regular file in a layered
box. A different symlink in the box aborts startup. Plain `-n` with inherited DNS uses pasta's
host forwarder. For a named link, inheritance reads the first link's
`resolvectl dns` addresses, then `nmcli` if there were none. A missing
usable server or `--dns none` gives an empty file. Explicit and discovered
servers appear in order. When a server is also a mapped gateway, the
file names a separate pasta DNS alias targeting that server, keeping
port 53 away from the loopback mapping. With secondary links, host routes
to the resolver addresses inside the sandbox keep DNS on the primary.
These options participate in the sandbox shape before joining.

What keeps the sandbox from starting is a `NetError`: a pipe that cannot
be made, an `-n=IFACE` that does not exist, a bwrap that cannot be run or
reports no init, a pasta that fails, a `--snap` limit that cannot be
written, an `nsenter` that cannot be run for the uid map. The processes
`net::run` started — bwrap, the init, the udev relay — are held by one
guard (`Started`) until bwrap has been waited for; an error that leaves
the function before then kills them and reaps bwrap and the relay. The
sysctl `ping_group_range`, the release of the app and a uid map that was
not written are steps the run goes on without, each with a warning.

## The box and its system layers

`boxdir.rs`. A box is laid out like `/`:

```
<box>/home/USER          bound as $HOME
<box>/usr etc opt var    upper layers of the system, once a --root run made them
<box>/.work              overlay scratch space
<box>/.mnt/user          the plain view, mounted while in use
<box>/.mnt/root          the --root view, mounted while in use
<box>/.mnt.lock          LayerLock
```

Without layers the host's `/usr`, `/etc` and `/opt` are bound read-only.

With layers each system dir is a **fuse-overlayfs** mount: host dir as the
read-only lower layer, the box's dir as the writable upper. The mounts are
made on the host, by you, through setuid `fusermount3`, and then bound into
the sandbox, so nothing inside needs a capability.

There are two views of the same layers:

- the **plain view** records the owner of what the app creates in an xattr
  and reports from it, so what an installer put there reads as root's and
  is read-only to the app;
- the **`--root` view** reports every file as yours (root, inside), so an
  installer can change whatever it can read. `-a root` mounts this view
  for the whole sandbox.

`rootshim.so` is preloaded into `--root` commands: it keeps the owner's
permission bits in modes an installer sets (the overlay daemon is an
unprivileged process and must be able to open what was just created) and
makes `chown` to ids the sandbox doesn't have succeed.

**LayerLock** decides who unmounts. It is a byte-range lock on
`<box>/.mnt.lock`: byte 1 is read-locked by every sandbox on the box, byte
0 write-locked during setup and teardown. Whoever can write-lock byte 1 at
exit is the last one out and unmounts everything under `.mnt`.

A setup that fails — a directory that cannot be created, a
`fuse-overlayfs` that does not mount — returns a `BoxError` and drops the
lock it took, so the layers it had mounted by then go with it unless
another sandbox is on the box.

## Root on request (`-a root`)

A program inside runs `sudo`, `pkexec` or `su`; you are asked on the host;
if you approve, the command runs as uid 0 *of the sandbox*.

```
inside                               host
sudo cmd
 = sandpad-askroot-shim ──socket──▶  Server thread in the sandbox owner
   (sends argv, cwd, env                 │ runs sandpad-askroot-dialog
    and its stdin/out/err)               ▼ approved?
                                     runner: fork, setns, fork, exec cmd
   exits with cmd's status ◀──────── reply: status
```

- the **shim** is bound over the real `sudo`, `pkexec` and `su`; it parses
  the command line as the real program would;
- the **server** (`sandpad_askroot::Server`) is a thread of the process
  that owns the sandbox, listening on a unix socket bound into it;
- the **dialog** is a separate process because a window wants a main
  thread of its own;
- the **runner** (`askroot.rs`) enters the sandbox the way a joined command
  does, but stays in the sandbox's first user namespace, where your uid is
  0, and runs the command on the shim's descriptors.

How it fails. Setting `-a root` up — finding the shim, listening on the
socket — is part of the run: `askroot::RootError` reaches `main` like any
module's error, `sandpad: -a root: <cause>`, status 1. Once the sandbox
runs, a request that fails does not end it. The server thread turns the
error — the dialog that cannot run or answers neither `approve` nor
`deny`, a request it cannot read, a runner that cannot fork — into the
reply's text, the chain on one line, and prints it as
`sandpad: askroot: <text>`; the shim prints `sudo: <text>` (or `pkexec:`,
`su:`) and exits 1, as it does for a denial, a command line the real
program would refuse, or a socket it cannot reach. The shim and the dialog
are binaries of their own: their `main` prints one line, the dialog then
`deny`, and picks the status. The runner's forked child reports for itself
on the shim's stderr and exits 125 when it cannot get into the sandbox,
127 when the command cannot start.

## Wayland file drops

With `-a dndwhost`, the shape includes the grant, the Wayland socket path
and the binds in command-line order. The owner creates a private listener
in the host runtime directory, binds it at the display path and clears
`WAYLAND_SOCKET` for the first and joined commands. While bwrap waits on
the startup pipe, `dnd::Relay` pins the init process in procfs and connects
to the compositor. The first client takes that connection. Each subsequent
client gets a fresh connection. The compositor sees the relay as the peer.
The owner's drop guard stops the event loop, closes sockets and pending
pipes, joins the thread and removes the listener directory.

The current-thread Tokio runtime handles up to 256 client connections.
`wire` receives framed bytes and SCM_RIGHTS in separate ordered queues.
`protocol` tracks registry bindings, constructor versions, object lifetimes,
drag sources and offers per connection. `extensions` records descriptor
counts and the constructors needed to identify them, including shared
memory, keymaps, DMA-BUF, synchronization and primary selection.
Other messages pass through unchanged. The wire format has no descriptor
count field. A new FD-bearing protocol needs matching entries in the table.

Only a URI list requested on an active drag gets a substitute pipe.
Clipboard selections use their original descriptors. A separate task
buffers each transfer, with 32 slots per sandbox, a 10-second deadline
and a 1 MiB limit on each side. The worker validates up to 1,024 lines
before writing anything. Filesystem walks run on blocking workers.
The mapper translates between the private home and its backing tree,
and uses canonical bind destinations for aliases. It checks both the
directory entry and the followed target by device and inode. `openat2`
with `IN_ROOT | NO_MAGICLINKS` walks the live init root and the host root
separately. Access checks on pinned descriptors include the actual mount's
read-only flag. Moves also need matching writable, searchable parents.
Each participating box translates its own side through host paths.

The relay tracks drop and action events separately from data requests.
For read-only files it needs a copy-only source or a dropped copy action.
Cancellation closes pending transfers. A failed transfer suppresses
`wl_data_offer.finish` and turns a source's `dnd_finished` into `cancelled`.
The relay never deletes files. It cannot revoke bytes already delivered,
see a destination picked inside a client, or guarantee that a later path
lookup names the same object.

## Docker socket (`-a docker`)

After executable lookup, `docker::is_client` checks the direct app path
against the system Docker locations. An automatic grant and an explicit
grant use the same endpoint selection and helper startup. Neither the app's
arguments nor the contents of a shell script affect this check.

The grant and the canonical path of the host Unix socket are part of the
sandbox shape. The environment edits apply to new and joined commands.
After the daemon fork the sandbox owner creates a listener in a private
directory under `XDG_RUNTIME_DIR`. Bubblewrap mounts that listener at
`/run/docker.sock`. The plain view links `/var/run` to `/run`. A layered
view uses the system's link.

`net::run` starts the server after the udev fork and before releasing the
app. One Tokio thread handles concurrent Hyper HTTP/1 connections. Each
request uses a fresh upstream connection. Dropping the server cancels
active streams, removes the listener directory and joins the thread.

For container creation the proxy reads up to 4 MiB of JSON and maps
`HostConfig.Binds` and bind entries in `HostConfig.Mounts`. It resolves
explicit aliases, then searches the mounts in reverse order. The home
points to `BoxDir.home`, explicit shares to their real paths. Read-only
shares force `ro` or `ReadOnly`. Volume driver options can represent extra
host paths, so the proxy rejects nonempty options on volume and container
creation. Mapping errors return Docker JSON before opening the upstream
connection. Other requests and responses stream through, including
bidirectional streams after an HTTP 101 upgrade.

The grant assumes trusted clients. The daemon opens paths independently
after validation. Other API operations can affect host resources and
containers outside this sandbox.

## Devices (`-a usb`, `-a camera`)

`-a camera` binds the V4L2 and media nodes into the otherwise minimal
`/dev`. `-a usb` binds the host's whole `/dev`.

Hot-plug events are netlink multicasts in the host's network namespace,
which a sandbox never sees. `uevent.rs` forks a relay, shown as
`sandpad-uevent`: it subscribes to udev's group on the host, enters the
sandbox's user and network namespaces, and re-sends every message there.

## Embedded helpers

| Source | Runs as | Where | How it gets there | Purpose |
|---|---|---|---|---|
| `keeper.c` | `sandpad-keeper` | inside | bound from a memfd | the app's place in a `-Z` sandbox |
| `detach.c` | `sandpad-detach` | inside | exec'd from a memfd | holds a `-d` run's lock |
| `ttyexec.c` | (becomes the app) | inside | bound from a memfd | `-i` foreground group before bwrap's exec |
| `rootshim.c` | library | inside | bound from a memfd | `--root` installers on an unprivileged overlay |

"Bound from a memfd" is `util::memfd_bind_args`: the bytes go into an
anonymous in-memory file whose descriptor bwrap reads and materialises
under the sandbox's runtime dir (`--ro-bind-data`). Nothing is written to
disk or into the box.

Two host-side helpers are forks of `sandpad` that rename themselves
(`util::name_process`): `sandpad-daemon` and `sandpad-uevent`.

## Files and locks

Under `$XDG_RUNTIME_DIR/sandpad/`:

| File | Written by | Meaning |
|---|---|---|
| `<key>.lock` | every run | `flock` while looking up or registering |
| `<key>-<provides>` | the sandbox owner | registry entry |
| `<entry>.users` | first run of a `-Z` sandbox | empty; the locks on it are the run count |
| `<entry>.log` | the daemon | output of the daemon, bwrap and pasta |

The locks, and what holding each one means:

| Lock | Kind | Held by | Means |
|---|---|---|---|
| `<key>.lock` | `flock` exclusive | a run, briefly | "I am reading or writing entries of this key" |
| `<entry>.users` | `flock` shared | each run, or its minder | "a command of mine is in this sandbox" |
| `<entry>.users` | `flock` exclusive | the daemon | "nobody is left; the sandbox is going down" |
| `<box>/.mnt.lock` byte 1 | OFD read | every sandbox on the box | "I use the box's layers" |
| `<box>/.mnt.lock` byte 0 | OFD write | one, briefly | "I am mounting or unmounting" |

All of them are released by the kernel when the holder dies, which is why
no run has to sign out and a crash leaves nothing to repair.

## Looking at a running sandbox

The sandbox's own tree, for a `-Z` sandbox named `NAME`:

```sh
pstree -ap "$(pgrep -f '^sandpad-daemon -z NAME ')"
```

Everything inside, with the pids the sandbox itself sees:

```sh
d=$(pgrep -f '^sandpad-daemon -z NAME ')
k=$(pgrep -P "$(pgrep -P "$(pgrep -P "$d" -x bwrap)")" -x sandpad-keeper)
nsenter --preserve-credentials -U -m -p -t "$k" ps -eo pid,ppid,etime,args --forest
```

Host pid next to inside pid is the `NSpid:` line of `/proc/PID/status`.
Programs of attached runs show parent 0 inside: their parent `sandpad` is
outside the namespace.

To stop one program, signal it or its `sandpad`. To stop a whole `-Z`
sandbox, `kill` its `sandpad-daemon`; everything inside is killed with the
namespace, without a clean shutdown.

## sandpad-ui

`crates/ui` is a separate desktop program (gpui-kit). Of the launcher it
uses the option definition only, `sandpad::cli`. A sandboxed launcher is a `.desktop` file in
`~/.local/share/applications` whose `Exec` line goes through `sandpad`.
The UI reads everything from that line and writes it back, so it has no
configuration of its own:

- `exec.rs` parses and prints the `Exec` line. The sandpad options in it
  are read by `cli::parse` and written by `Cli::to_args`, which resolve
  nothing against the filesystem: a launcher whose directory is gone
  still loads. The editor keeps profile references and explicit overrides
  such as `--dns inherit` and `-l auto` until launch. A test launch
  expands standalone `%k` to the draft's target path as one argument.
  Saving keeps the field code in the Exec line.
- `desktop.rs` is a line-preserving `.desktop` reader and writer;
- `editor.rs` is the form; `rules.rs` holds per-program prefills (window
  class, browser flags); `icon.rs` badges icons; `run.rs` launches.

A failure is a value here too: `desktop` returns `DesktopError`, `icon`
`IconError`, `run` its own `RunError` (of a test launch, not the
launcher library's), and saving a draft `SaveError`, which holds the
draft's own checks and takes `CliError` from network and desktop entry validation,
`DesktopError` and `IconError` with
`#[from]`. The window
shows each in a notification as one line, the error and its causes
joined with `: `. A command line the editor cannot start with is a
`UsageError`, which `main` prints as `sandpad-ui: …` before exiting
with status 2; nothing else ends the process.

## Things that are not symmetric

Worth knowing before changing anything:

- **Only a program bwrap starts is under bwrap's AppArmor profile.** Joined
  commands, so every program in a `-Z` sandbox, are not. Namespaces, binds,
  dropped capabilities and `no_new_privs` are the same either way.
- **A sandbox's contents are fixed by the run that starts it.** A later run
  with other options is a different shape, hence a different sandbox, or
  under `-z` a refusal. The one thing matched by need instead is an app
  bound in by itself.
- **A `-Z` sandbox goes down a moment after its last run returns**, not
  before. A script that removes or resets a box right after the last
  command can still find its layers mounted.
- **What a command leaves running does not keep a `-Z` sandbox up.** Only
  runs and minders hold the lock; leftovers die with the sandbox.
- **The registry trusts pid plus start time.** Entries of dead sandboxes
  stay on disk until a later run of the same key finds them stale.
- **A new option needs `Cli::to_args` too**, or sandpad-ui drops it when
  it saves a launcher; and a field in the editor (`editor.rs`) to be set
  there.
