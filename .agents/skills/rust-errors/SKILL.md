---
name: rust-errors
description: "Error handling conventions of this workspace - thiserror enums in library code, eyre in each binary's main, when a variant takes #[from] and when map_err, no context method, no exit outside main, and never discarding a Result. Use before defining an error type, adding a fallible function, wrapping, mapping, printing or ignoring an error, calling die or exit, or importing thiserror or eyre."
---

# Errors

**`thiserror` in libraries, `eyre` in `main`, plain `sandpad: …` lines on
stderr.** A library function returns a typed error its caller can match
on; `main` is the only function that prints a failure and ends the
process.

## The typed side (libraries)

```rust
#[derive(Debug, thiserror::Error)]
pub enum BoxError {
    #[error("cannot open {path}")]
    Open { path: PathBuf, source: io::Error },
    #[error("the box has no home directory")]
    NoHome,
    #[error("cannot set up the box's layers")]
    Layers(#[from] LayerError),
}
```

- One error enum per module boundary, named for it (`BoxError`,
  `JoinError`, `NetError`), with a variant per way the operation fails —
  not one variant per underlying library.
- A variant that wraps another error carries it as `source` (or through
  `#[from]`), and its message says what *this* layer was doing. It does
  not repeat the source's text: the chain prints both.
- **A variant that carries a fact of its own — a path, a name, an
  interface — is built in the open** with `Err`, `map_err` or `ok_or`.

  ```rust
  let file = fs::File::open(&path).map_err(|source| BoxError::Open { path, source })?;
  let home = home_dir().ok_or(BoxError::NoHome)?;
  return Err(JoinError::Mismatch { asked, running });
  ```

  `ok_or` constructs the error even for `Some`. Use `ok_or_else` when
  building it involves allocation or other significant work.
- **A variant that only passes a lower error on takes it with `#[from]`**
  and a bare `?`. When such a variant comes to need a fact the conversion
  cannot supply — two call sites that must read differently, a path —
  remove the `#[from]` and write the `map_err`.
- **No `context` method, anywhere.** Not eyre's `context`/`with_context`,
  not an extension trait that adds one.

## The edge (binaries)

- `main` receives the library's error, turns it into an `eyre::Report`,
  prints `sandpad: {report:#}` — the chain on one line, joined with `: ` —
  and exits with the status the error names. Each binary uses its own
  name in the prefix.
- **Never `use eyre::Result`.** The plain `Result` in any scope is
  `std::result::Result`; an eyre result is spelled `eyre::Result<T>`.
- Where `main` adds text of its own it uses `wrap_err` or
  `wrap_err_with` to preserve the source chain.
- **Nothing outside `main` ends the process**, and `main` does it by
  returning an `ExitCode`. `std::process::exit` is refused by clippy
  (`clippy.toml`) everywhere.
  The exit statuses are part of what a user sees: 1 for a failed run,
  clap's status for a usage error, 127 for a detached run that did not
  start, the app's own status otherwise.
- **A forked child is an edge of its own.** Between `fork` and `exec` it
  cannot return into the parent's stack: it writes its failure to the pipe
  it was given and calls `libc::_exit`. The parent turns what it reads
  into a variant of its error.

## Never discard a result

**No `let _ = …`, in tests either** — clippy denies it. Handle the
result:

- `?` when the caller should know;
- `if let Err(error) = …` with a `warn` when this is the place that
  decides the failure does not stop the run;
- a match on the error's kind when the failure is the expected case — a
  file to remove that is not there (`util::absent_ok`), a directory to
  create that exists, a peer that has gone.

```rust
if let Err(error) = registry.register(pid, &has, &shape) {
    warn(format!("cannot record the sandbox, so later runs will not join it: {error}"));
}
```

Handle channel sends, task joins and flushes during shutdown too. When
a closed channel signals shutdown, make that control flow explicit.

A result dropped by another spelling — `.ok();`, an `is_ok()` nobody
reads, `unwrap_or_default()` on a read that may fail — is the same
defect. If a value is truly irrelevant, that is worth a second look, not
a `_`.

## Printing an error

- Print an error **once**, at the place that handles it. A function that
  returns the error does not also print it.
- A message a user reads is one line: `sandpad: <what was being done>:
  <source>`. `util::warn` prints the prefix; `main` prints a failure.
- A message's text is part of the interface: the integration tests assert
  on it, and launchers show it. Change one deliberately.

## Panics

`unwrap`/`expect` are for invariants the code itself guarantees, and
`expect`'s message states the invariant ("path without NUL"). Input from
the command line, a file, the environment or another process never
reaches one. In tests they are the normal way to fail.
