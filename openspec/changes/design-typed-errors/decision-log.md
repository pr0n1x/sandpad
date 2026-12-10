# Decision log

Append-only and chronological. One entry per decision, numbered within the
change; an accepted entry is never edited — a change of mind is a new entry
that names the one it supersedes. `design.md` cites entries by id.

## D1 (2026-12-10) — Errors are typed with snafu and reported with eyre, as in the Rust template

- **Status:** superseded by D10
- **Decided by:** user
- **Question:** "Should I open that design change with Snafu and eyre as in the template, or keep sandpad dependency-free with hand-written error enums in the same shape?" — asked after comparing sandpad with the template's `rust-errors` skill.
- **Decision:** "commit, then open the design change with snafu and eyre"
- **Alternatives:** Hand-written enums with `Display` and `Error` impls in the same shape — no new dependency, and the boilerplate the template's convention exists to remove.
- **Consequences:** `snafu` and `eyre` become dependencies of crates published on crates.io. The template's `rust-errors` skill is the source of the convention; what it says about services is adapted (D2, D6).

## D2 (2026-12-10) — Messages stay plain stderr lines; no tracing

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The template logs through `tracing` with structured fields. Does sandpad?
- **Decision:** No. A failure is printed as `sandpad: <message>` on stderr, a warning likewise, as today. The template's "log an error once, at the place that handles it" holds with `warn` in place of `tracing::warn!`.
- **Alternatives:** `tracing` with a stderr subscriber — a log format (level, timestamp, fields) in place of the lines a user reads in a terminal and that launchers show; a third dependency for a tool with no log to ship.
- **Consequences:** The adapted `rust-errors` skill drops the "Logging an error" fields and levels and "What a client is told". `util::warn` stays.

## D3 (2026-12-10) — What a user sees does not change

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** A chain of typed errors prints differently from a hand-formatted `die` message. Do messages and exit statuses change?
- **Decision:** They stay. The exit statuses are those of today: 1 for a failed run, clap's status for a usage error, 127 for a detached run that did not start, the app's own status otherwise. A message reads `sandpad: <what this layer was doing>: <source>` on one line, which is the shape `die(1, format!("cannot open {path}: {e}"))` already prints. A text may change where today's repeats its source or names nothing.
- **Alternatives:** eyre's default multi-line report with a "Caused by" list — a different interface for every script and launcher that shows the line. Letting each child reword freely — the integration tests assert on texts, and a user's memory of a message is part of the interface.
- **Consequences:** No requirement changes, so the change sets `skip_specs: true` (D8). `main` formats the chain itself (design, "The edge"). `usage_errors_and_help_through_the_binary` and the other text assertions are the check of each child.

## D4 (2026-12-10) — The place that decides writes the decision out; `or_warn` goes

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** `util::or_warn(what, result)`, added by ban-discarded-results, wraps "this failure does not stop the run". Does it survive?
- **Decision:** No. A step the run goes on without is written `if let Err(error) = step() { warn(…) }` in the function that decides it, and the step itself returns its typed error. `absent_ok` stays: it states an expected case, not a decision about a failure.
- **Alternatives:** Keeping the helper — shorter, and the decision reads as a call like any other, which is how a `?` that should have been there goes unnoticed.
- **Consequences:** Each child replaces the `or_warn` calls of its modules; `retire-die` removes the helper.

## D5 (2026-12-10) — A forked child is an edge of its own

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** `join` and the launcher's `askroot` module fork, and the child ends with `_exit` after writing its failure to a pipe. Is that an exit from library code to remove?
- **Decision:** It stays. Between `fork` and `exec` the child cannot return into the parent's stack; it reports over its pipe and calls `_exit`. The parent turns what it reads into a typed error.
- **Alternatives:** None: returning from a forked copy of the caller runs the caller's code twice.
- **Consequences:** The 14 direct exits are not all removed; the children's designs name which are forked-child exits. The adapted skill states the case.

## D6 (2026-12-10) — eyre is used directly in `main`; the template's `eyre-wrap` crate is not brought

- **Status:** superseded by D10
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The template wraps through its own `eyre-wrap` crate, because `eyre::WrapErr` and `snafu::ResultExt` both define `context`. Does sandpad need it?
- **Decision:** No. The convention builds errors with explicit `map_err` and never imports `snafu::ResultExt`, and eyre appears only in the binaries' `main.rs`, where no snafu trait is in scope. `eyre::WrapErr` is imported there as it is.
- **Alternatives:** Copying the crate — a fourth workspace member, and a third crate to publish on crates.io with every release, for a collision the convention already excludes.
- **Consequences:** The adapted skill forbids importing `snafu::ResultExt` and `snafu::OptionExt` outright, where the template says "prefer".

## D7 (2026-12-10) — The edge is converted first, then one module boundary per change

- **Status:** superseded by D12
- **Decided by:** agent (assumption; confirm at review)
- **Question:** In what order is the code converted, and how is it cut into changes?
- **Decision:** `return-errors-from-run` first: `run()` returns a result and `main` reports it, with the modules still calling `die`. Then one child per module boundary — `type-box-errors`, `type-join-errors`, `type-net-errors` one after another, since they share the crate and `lib.rs`; `type-askroot-errors` and `type-ui-errors` beside them, each in a crate of its own. `retire-die` last.
- **Alternatives:** One change for the whole launcher — 44 `die` sites and their callers in one review. Modules first and the edge last — every converted module would need a temporary `unwrap_or_else(die)` at each of its call sites.
- **Consequences:** PLAN.md gets four waves. Between the first child and the last, typed errors and `die` coexist; `just p` is green after each.

## D8 (2026-12-10) — The change writes no requirement spec

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** A design change writes a relation spec for what several parts share. What do the parts share here?
- **Decision:** Nothing observable. How a module hands a failure to `main` is the shape of the code; what a user or a launcher observes is fixed by D3 as unchanged. The change sets `skip_specs: true`.
- **Alternatives:** A requirement on exit statuses and message shape — it would back-fill a spec for behaviour that is not changing, which the workflow excludes.
- **Consequences:** The convention's home is the skills and AGENTS.md (design, the map).

## D9 (2026-12-10) — Three of the template's four Rust skills come over, adapted

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** Which of the template's Rust skills does sandpad take, and what of the rest of its code style?
- **Decision:** `rust-errors`, `rust-code-style` and `rust-testing`, each rewritten for sandpad: no Tokio, no `tracing` (D2), no client-facing API. `rust-async-lifecycle` is not brought; its one rule that applies — a binary dies promptly on SIGINT/SIGTERM — goes into AGENTS.md. In tests `let _ =` stays banned, which is stricter than the template. Naming an error `error` is the rule for code a child touches.
- **Alternatives:** Copying the skills unchanged — they would instruct an agent to use Tokio timeouts and `tracing` in a crate that has neither.
- **Consequences:** Nightly rustfmt with a `rustfmt.toml`, edition 2024, and constants for every literal are left for a change of their own; the adapted `rust-code-style` does not claim them.

## D10 (2026-12-10) — One error crate, not two

- **Status:** superseded by D13
- **Decided by:** user
- **Question:** The design as first written (D1) had snafu enums in every module and eyre in `main`, with D6 settling how the two coexist. Reading it, the user answered while it was being written.
- **Decision:** "We can keep it simplier. Only eyre or only thiserror"
- **Alternatives:** snafu with eyre, as in the template (D1) — two crates, an enum per module boundary and a rule for keeping their traits apart, for a tool whose only callers are its own `main` and the editor.
- **Consequences:** Supersedes D1 and D6. Which of the two crates is D11. The adapted `rust-errors` skill departs from the template's first rule.

## D11 (2026-12-10) — The one crate is eyre

- **Status:** superseded by D13
- **Decided by:** agent (assumption; confirm at review)
- **Question:** D10 leaves two options: only eyre, or only thiserror. Which?
- **Decision:** eyre. A fallible function returns `eyre::Result<T>`, adds what it was doing with `wrap_err`, and fails with `bail!` or `eyre!`. A typed error is written only where a caller matches on it or a status depends on it: `cli::CliError`, which exists and stays hand-written.
- **Alternatives:** thiserror only — an enum variant for each of the 44 `die` sites and their callers' wrappers, matched by nobody: every failure but a usage error ends the run with status 1 and a message. It would suit a library with outside callers; the launcher library is called by its own `main`, and the editor uses `sandpad::cli` alone.
- **Consequences:** `run()` returns `eyre::Result<ExitCode>`; the status of a failure is 1 unless the report holds a `CliError`, found by `downcast_ref`. The one-line `outer: source` message of D3 is eyre's alternate format, `{:#}`. The children carry no error enums, so each is a mechanical pass over one module boundary (D12). Flipping to thiserror later would redo every child.

## D12 (2026-12-10) — The children propagate, module boundary by module boundary

- **Status:** superseded by D14
- **Decided by:** agent (assumption; confirm at review)
- **Question:** D7 cut the work into children named for the enums they introduced. With no enums (D11), what are the children and their order?
- **Decision:** The order of D7 stands, the names and contents change: `return-errors-from-run` (the edge), then `propagate-box-errors`, `propagate-join-errors`, `propagate-net-errors` one after another in the launcher, with `propagate-askroot-errors` and `propagate-ui-errors` beside them in their own crates, and `retire-die` last.
- **Alternatives:** One change for the launcher now that it is mechanical — still 44 sites and the `Drop`s that start to run on their return paths, which is what each child has to look at (design, Risks).
- **Consequences:** Supersedes D7. PLAN.md gets the same five waves.

## D13 (2026-12-10) — snafu and eyre both, built with `map_err` and never through a `context` method

- **Status:** superseded by D15
- **Decided by:** user
- **Question:** After D10 ("only eyre or only thiserror") the design was rewritten for eyre alone (D11). The user then named what the objection had been.
- **Decision:** "eyre and Snafu are ok, but without context method resolving. I don't like context method and prefer to use map_err"
- **Alternatives:** eyre alone (D11) — no error types, so nothing a caller can match on. snafu with its `context` selectors, as snafu's own documentation writes it — the method the user does not want, and the one that collides with eyre's.
- **Consequences:** Supersedes D10 and D11 and brings back the convention of D1: a snafu enum per module boundary, eyre in `main`. An error is built with an explicit `Err(…)`, `map_err(|source| …)` or `ok_or(…)`. `snafu::ResultExt` and `snafu::OptionExt` are never imported and `.context(…)` is never called, on a snafu selector or on an eyre result; with no `context` in scope nothing has to be resolved, so the template's `eyre-wrap` crate is not brought. At the edge eyre adds text with `wrap_err`.

## D14 (2026-12-10) — The children are those of D7 again

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** D12 renamed the children for a design with no enums. With the enums back (D13), what are they?
- **Decision:** As D7 had them: `return-errors-from-run`, then `type-box-errors`, `type-join-errors`, `type-net-errors` one after another in the launcher, `type-askroot-errors` and `type-ui-errors` beside them in their own crates, `retire-die` last.
- **Alternatives:** None considered beyond those of D7 and D12.
- **Consequences:** Supersedes D12. PLAN.md gets five waves.

## D15 (2026-12-10) — thiserror for the typed side, with `#[from]`; eyre at the edge

- **Status:** accepted
- **Decided by:** user
- **Question:** "What would you prefer: snafu or thiserror for this codebase?" The agent's answer was thiserror: with `map_err` only and no `context` (D13), snafu's context selectors — what it adds over thiserror — are generated and never used; it also proposed to forbid `#[from]`, which converts an error on `?` without showing how it is built.
- **Decision:** "switch to thiserror, keep #[from], then commit. We can remove #[from] in the cases where we need explicit context using map_err"
- **Alternatives:** snafu (D13) — the template's crate, and one unused selector type per variant under the no-`context` rule. thiserror without `#[from]` — every conversion written out, also where the variant adds nothing to its source.
- **Consequences:** Supersedes D13; what D13 says of `context` and of the `eyre-wrap` crate holds unchanged: no `context` method is called, eyre adds text with `wrap_err`, and nothing has to be resolved. A variant that only passes a lower error on takes it with `#[from]` and `?`; a variant that carries a fact of its own — a path, a name — is built with `map_err(|source| …)`, and a `#[from]` is removed when its variant comes to need one. The adapted `rust-errors` skill departs from the template in the crate and its attributes. The enums and the children of D14 stand.
