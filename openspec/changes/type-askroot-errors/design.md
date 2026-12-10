# Design

## Context

Library: `parse_sudo`, `parse_pkexec`, `parse_su`, `Reply::decode` and
`ask` return `Result<_, String>`; `request`, `Server::bind`, `receive`,
`short_path`, `send_with_fds` return `io::Result`. `handle` prints
`sandpad: askroot: …` for a `Reply::Error`. The shim (`bin/shim.rs`)
exits with `std::process::exit` and has eight `eprintln` lines; the
dialog exits 1 after printing `deny` when it cannot read its prompt. The
launcher's `askroot.rs` calls `die` at `:63` (the shim binary was not
found) and `:100` (cannot listen on the socket), and `_exit` in
forked children at `:145` and `:164`.

The convention is `.agents/skills/rust-errors`; the decisions behind it
are in the log of design-typed-errors (D3 for what a user sees, D4 for
warnings, D5 for forked children, D15 for thiserror and `#[from]`).

## Goals / Non-Goals

**Goals:**
- One error type for the protocol and the dialog, one for the parsers.
- The texts the shim prints to an app, and its exit statuses, as today:
  apps parse `sudo`'s.

**Non-Goals:**
- The wire format between shim and server, `Reply::Error(String)`
  included: the text crosses a socket.
- The dialog's iced code.

## Approach

`ParseError` carries the text a real `sudo`, `pkexec` or `su` would
print for the same mistake, one variant per mistake.

`AskError`: `Connect { path, source }`, `Send { source }`,
`Receive { source }`, `Decode { reason }`, `Bind { path, source }`,
`Dialog { reason }`, `NoHelper { name }` (a helper binary — the shim or
the dialog — was not found),
`Io(#[from] io::Error)` for the descriptor passing in `send_with_fds`
and `short_path`, where the variant adds nothing to its source.

The shim's `main` becomes `fn main()` calling `run() ->
Result<ExitCode, ShimError>` and printing `<name>: {report:#}` with the
name it was called by; the dialog's likewise, still printing `deny` on
stdout before a failure.

The launcher's `askroot::bwrap_args` and `Host::bind` return `AskError`,
which `RunError` takes with `#[from]`.

## Risks / Trade-offs

- [An app that parses `sudo: …` lines sees a different text] → the
  parser tests assert on the texts; `ParseError`'s `Display` is those
  texts.
- [`Io(#[from])` hides which descriptor call failed] → it is split into
  its own variants if a message turns out not to say enough
  (design-typed-errors D15).
