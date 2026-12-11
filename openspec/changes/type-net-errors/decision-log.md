# Decision log

Append-only and chronological. One entry per decision, numbered within the
change; an accepted entry is never edited — a change of mind is a new entry
that names the one it supersedes. `design.md` cites entries by id.

## D1 (2026-12-11) — The scope and shape are those the design change captured

- **Status:** accepted
- **Decided by:** user
- **Question:** design-typed-errors captured this change with its proposal and design; after type-join-errors and build-helpers-for-tests the user was asked what comes next.
- **Decision:** "archive build-helpers-for-tests and start in parallel using opus. After all retire-die using fabel"
- **Alternatives:** None raised.
- **Consequences:** This change runs beside type-askroot-errors and type-ui-errors, each in its own worktree. The proposal and design stand as captured, but for D2 to D7.

## D2 (2026-12-11) — The guard holds the sandbox until bwrap has been waited for, and the relay to the end

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The design has `Started` disarmed at the line that releases the app. Two errors follow that line: an `nsenter` that cannot be run for the uid map (`unroot`) and a `wait` on bwrap that fails. Where does the guard let go?
- **Decision:** `Started` holds the pids of bwrap and of the sandbox's init until `child.wait()` has returned bwrap's status (`sandbox_ended`), and the pid of the udev relay until it drops. On every way out of `net::run` it kills what it still holds and reaps our own children among them (bwrap, the relay); on the normal path that is the relay alone, which the hand-written `kill_all` + `waitpid` did before. `unroot::map_or_warn` returns `Result<(), NetError>` and keeps its name: the map not written is still a warning.
- **Alternatives:** Disarming at the release — an error after it would leave the sandbox to bwrap's `--die-with-parent` when `main` exits, which stops it too, but not by the guard the design gives the job; and the relay would need its own kill again.
- **Consequences:** A run whose `nsenter` cannot be run after the release kills the app it released, as the `die` did through `--die-with-parent`. A sandbox that ends normally is never killed: the guard drops its pids once bwrap has been reaped, so no pid is signalled after it may have been reused.

## D3 (2026-12-11) — The two pasta failures are two variants

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The design has one `Pasta { iface: Option<String> }`, whose message must read "pasta failed (is the passt package installed?)" for the first interface and "pasta failed for IFACE" for a further one. How?
- **Decision:** `Pasta` (the first interface's pasta, which every `-n` runs) and `PastaVia { iface }` (a further `-n=IFACE`), each with its own `#[error]` text.
- **Alternatives:** One variant with an `Option`, whose `#[error]` attribute would have to hold a `match` building either text.
- **Consequences:** The texts are those of the two `die` calls.

## D4 (2026-12-11) — The guard's `kill` and `waitpid` are checked

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** `net::run` called `libc::kill` (`kill_all`) and `libc::waitpid` (the relay) without reading the result. The function is being converted; do they stay unchecked?
- **Decision:** No. The guard's `stop` reads `kill`'s result: `ESRCH` is a process that has stopped already, anything else a warning naming the pid. Its `reap` warns when `waitpid` fails. Neither turns into an error: they run in a `Drop`, on the way out of a run that already has its status or its error.
- **Alternatives:** Leaving them for an audit of unchecked libc calls — design-typed-errors has each child check those in the functions it converts (as type-join-errors D3, D4).
- **Consequences:** Two warnings that need the kernel to refuse a signal or a wait on the launcher's own children.

## D5 (2026-12-11) — `uevent` and `tty` return no `NetError`

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** design-typed-errors names `NetError` the error of `net`, `unroot`, `uevent` and `tty`. `uevent::forward` warns and returns `Option`, the relay is a forked child, and `tty`'s functions return `io::Result` to callers that warn or, in the root helper, to a forked child. Does either get a `NetError`?
- **Decision:** No. Neither has a failure that stops the run; their functions keep their signatures (as the proposal says), and only their error bindings are renamed `error`. `ARCHITECTURE.md` lists `NetError` for `net` and `unroot`.
- **Alternatives:** Wrapping their `io::Error`s in `NetError` variants that no caller propagates.
- **Consequences:** `tty::Terminal::capture`, `tty::foreground` and `net::exit_code`, which `askroot.rs` calls, are unchanged.

## D6 (2026-12-11) — The DNS route of a further interface stays unchecked

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** For the first further `-n=IFACE`, `net::run` adds a route to the DNS forwarder through `nsenter … ip route add` and does not read the result. The design leaves the route deletions out of scope, being read as "until none is left"; does the addition get a warning?
- **Decision:** It stays as it is, beside the deletions. With an old pasta the forwarder is an upstream server, to which pasta may have copied a route already, so the addition can fail on a sandbox whose DNS works; a warning there would be wrong as often as right.
- **Alternatives:** A warning when the command fails; `ip route replace`, which changes what the command does.
- **Consequences:** A separate change may check it once it can tell an existing route from a failure.

## D7 (2026-12-11) — A pasta that fails is the test through the binary

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** Which `NetError` can be provoked deterministically through the binary?
- **Decision:** A stub `pasta` that exits 1, found first on `PATH`: the run prints the one line `sandpad: pasta failed (is the passt package installed?)`, exits 1, the app never starts and no process naming the box is left. It needs bwrap, not a working pasta or a default route. `NoInterface` gets a unit test of `net::configure`.
- **Alternatives:** An `-n=IFACE` that does not exist through the binary — it fails before anything is started, so it says nothing of the guard.
- **Consequences:** The test also covers what `--die-with-parent` would; it shows the guarantee, not which of the two mechanisms gave it.
