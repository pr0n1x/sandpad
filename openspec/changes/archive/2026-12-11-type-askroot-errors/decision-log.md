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
- **Consequences:** The proposal and design stand as captured, but for D2 to D10. The change runs beside type-net-errors and type-ui-errors, so it touches no module of theirs and, in `lib.rs`, only its own `RunError` variant and the askroot call sites.

## D2 (2026-12-11) — The launcher's module has an error of its own, `RootError`

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The design has `askroot::bwrap_args` and `Host::bind` return `AskError` and `RunError` take it with `#[from]`. Today both failures read `sandpad: -p root: …`, and the module's runner fails in its own ways (`fork`, `waitpid`). What does the module return?
- **Decision:** `askroot::RootError`: `Setup(#[from] AskError)` with the message `-p root`, `Fork { source }` and `Wait { source }`. `bwrap_args`, `Host::bind` and `run_as_root` return it; `RunError::AskRoot` takes it transparently, like `BoxDir` and `Join`. The two setup lines read as before: `sandpad: -p root: sandpad-askroot-shim not found next to sandpad, in … or on PATH` and `sandpad: -p root: cannot listen on <path>: <error>`.
- **Alternatives:** `RunError` taking `AskError` directly with a `-p root` message — the launcher's runner errors would then have no type, or need one more enum. `RunError` transparent over `AskError` — the `-p root` the user reads today is lost.
- **Consequences:** `Fork` and `Wait` never reach `RunError`: the server sends them to the shim. `Host`'s name and `Host::start`, which `net.rs` calls, are unchanged.

## D3 (2026-12-11) — A runner returns a boxed error; the server writes its chain

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** `Runner` returned `Result<i32, String>`: the library's callback for running an approved command, whose failure is the caller's. What is its error type?
- **Decision:** `RunnerError = Box<dyn std::error::Error + Send + Sync>`. The server turns it — and an `AskError` from the dialog or a bad request — into the reply's text with a private `one_line`, which joins the error and its sources with `: ` as a binary's `main` prints a report. The texts the shim prints are unchanged (`sudo: fork: <error>`, `sudo: cannot run <path>: <error>`).
- **Alternatives:** A generic `Server<E>` — the server is stored and started from `net.rs`, which would name the type. An `AskError::Run { reason: String }` variant — the caller's error flattened to a string before the server sees it.
- **Consequences:** `Runner`'s signature is a breaking change of the published crate (D9). eyre is not used in the library: `one_line` is the only chain formatting outside a `main`, because the wire format carries a string (Non-goals).

## D4 (2026-12-11) — `AskError` has a variant per failure, with no reason strings and no `Io`

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The design lists `Decode { reason }`, `Dialog { reason }` and `Io(#[from] io::Error)` for `send_with_fds` and `short_path`. Are those the variants?
- **Decision:** No. `Decode` is `NoAnswer` and `UnknownReply { kind }`; `Dialog` is `RunDialog { path, source }`, `WritePrompt { path, source }`, `WaitDialog { path, source }` and `Answer { path, status, answer }`, with the texts `ask` returned before. `short_path`, `send_with_fds` and the descriptor reads stay private `io::Result` functions, and their callers say what was being done: `Connect { path, source }` and `Send { source }` in `request`, `Bind { path, source }` for every step of `Server::bind`, `ReadRequest { source }` in `receive`. The server's checks of a request are `Descriptors`, `NoLength` and `TooLarge`, read as `bad request: …` as before.
- **Alternatives:** The captured variants — a `reason: String` is what the change removes, and a transparent `Io` hides which call failed (the risk the design names).
- **Consequences:** No `#[from]` in `AskError`; every variant is built with `map_err`, `ok_or` or `Err`.

## D5 (2026-12-11) — The shim's "cannot reach" line names the step that failed

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The shim printed `sudo: cannot reach the sandbox's root service: <error>` with a bare system error. `request` now returns `AskError`, whose message says what it was doing. Keep the bare text?
- **Decision:** The line is the chain: `sudo: cannot reach the sandbox's root service: cannot connect to <socket>: <error>` (or `cannot send the request`, `cannot read the reply`, `the server hung up without an answer`). design-typed-errors D3 lets a text change where today's names nothing. The missing socket keeps its own line, `no root service in this sandbox (it needs \`sandpad -p root\`)`, now matched as a `Connect` error of kind `NotFound`.
- **Alternatives:** Messages on `Connect`, `Send` and `Receive` empty enough to reproduce the old line — variants that carry a path and do not name it.
- **Consequences:** Every other shim text and every exit status is unchanged.

## D6 (2026-12-11) — The shim's `main` adds the program's name; the usage line has none

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The parsers returned their texts with the program's name in front (`sudo: -V is not supported in the sandbox`); the usage line has none (`usage: sudo [options] command [args...]`). Where does the name go now that `main` prints?
- **Decision:** `ParseError`'s texts are without the name, and the shim's `main` prints every failure as `<name>: <chain>` with the name it was called by — the same name the parser was chosen by, so the lines read as before. `ShimError::Usage` is printed as it is, as `sandpad`'s `main` prints clap's usage error.
- **Alternatives:** Keeping the name in `ParseError` and printing it without a prefix — a second special case in `main`, and a library type that speaks for its caller.
- **Consequences:** A caller of the library's parsers gets the text without the program's name.

## D7 (2026-12-11) — A dialog window that cannot open still denies with status 0

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The dialog printed its error and `deny` and exited 1 when it could not read the prompt, but exited 0 after `deny` when iced could not run. Its `main` now chooses the status from the error. Unify?
- **Decision:** No: the statuses stay. `DialogError::Read` exits 1; `DialogError::Window` exits 0, since a window that cannot be shown denies as closing it does. Both print `sandpad-askroot-dialog: <chain>` and then `deny`.
- **Alternatives:** Status 1 for both — the server reads only the answer, so nothing would see it, but the change keeps exit statuses.
- **Consequences:** None outside the dialog.

## D8 (2026-12-11) — The runner child checks `dup2` and `prctl`

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** `run_as_root`'s forked child called `dup2` (the shim's stderr as its own) and `prctl(PR_SET_PDEATHSIG)` without reading the results. The function is being converted; do the calls stay unchecked?
- **Decision:** No, as type-join-errors D3 and D4 did: each failure prints `sandpad: cannot hand the command the shim's stderr: <error>` or `sandpad: cannot tie the command to the sandbox's owner: <error>` and the child calls `_exit(125)`, the status it already used for a failed entry into the sandbox. 125 and 127 become named constants.
- **Alternatives:** Leaving them — a command whose errors go to the launcher's stderr, or one that outlives the launcher, without a word.
- **Consequences:** The shim sees status 125, as for a failed `setns`.

## D9 (2026-12-11) — The published crate's API changes; the version does not

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** `sandpad-askroot` 0.3.0 is on crates.io. Its public functions change their error types. Bump the version here?
- **Decision:** No: versions and publishing are the user's. The design lists the changed signatures, so the next release can bump the minor version (0.x semver) and say why.
- **Alternatives:** Bumping in this change — a release decision made by an implementing agent.
- **Consequences:** `parse_sudo`, `parse_pkexec`, `parse_su`, `request`, `Server::bind`, `ask` and `Runner` change; `AskError`, `ParseError` and `RunnerError` are new.

## D10 (2026-12-11) — A missing dialog is the integration test of a failed request

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** Which askroot failure can be provoked through the binary deterministically, to show it reaching the user as one line and a status?
- **Decision:** `SANDPAD_ASKROOT_DIALOG` naming a file that does not exist: `sudo id -u` exits 1, the shim prints `sudo: cannot run <path>: No such file or directory (os error 2)` and the server `sandpad: askroot: …` with the same text. The same run checks the shim's usage line and a parser error (`su: unknown option -x`), each with status 1.
- **Alternatives:** A setup failure (`-p root: cannot listen on …`) — the socket's name holds the launcher's pid, unknown before the run, and the registry uses the same directory first; a missing shim — the tests build it beside `sandpad`.
- **Consequences:** The setup failures are covered by their texts in the code only.
