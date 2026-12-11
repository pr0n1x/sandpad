# Design

## Context

Library: `parse_sudo`, `parse_pkexec`, `parse_su`, `Reply::decode` and
`ask` returned `Result<_, String>`, and so did a `Runner`; `request`,
`Server::bind`, `receive`, `short_path`, `send_with_fds` returned
`io::Result`. `handle` prints `sandpad: askroot: …` for a
`Reply::Error`. The shim (`bin/shim.rs`) exited with
`std::process::exit` and had eight `eprintln` lines; the dialog exited 1
after printing `deny` when it could not read its prompt. The launcher's
`askroot.rs` called `die` when the shim binary was not found and when it
could not listen on the socket, and `_exit`s in its forked runner child.

The convention is `.agents/skills/rust-errors`; the decisions behind it
are in the log of design-typed-errors (D3 for what a user sees, D4 for
warnings, D5 for forked children, D15 for thiserror and `#[from]`).

## Goals / Non-Goals

**Goals:**
- One error type for the protocol and the dialog, one for the parsers.
- The texts the shim prints to an app, and its exit statuses, as today:
  apps parse `sudo`'s. One line names its step where it named nothing (D5).

**Non-Goals:**
- The wire format between shim and server, `Reply::Error(String)`
  included: the text crosses a socket.
- The dialog's iced code.
- The version of the published crate (D9).

## Approach

`ParseError` carries the text a real `sudo`, `pkexec` or `su` would
print for the same mistake, without the program's name (D6):
`Unsupported { option }`, `UnknownOption { option }`.

`AskError` has a variant per failure, each built with `map_err`, `ok_or`
or `Err`, and no `#[from]` (D4):

- the shim's side of the socket: `Connect { path, source }`,
  `Send { source }`, `Receive { source }`, `NoAnswer`,
  `UnknownReply { kind }`;
- the server's: `Bind { path, source }`, and for a request it cannot
  read `ReadRequest { source }`, `Descriptors`, `NoLength`, `TooLarge`;
- the dialog: `NoHelper { name }` (a helper binary — the shim or the
  dialog — was not found), `RunDialog`, `WritePrompt`, `WaitDialog`
  (each `{ path, source }`) and `Answer { path, status, answer }`.

`short_path`, `send_with_fds` and `recv_with_fds` stay private
`io::Result` functions; their callers name the step.

A `Runner` returns `Result<i32, RunnerError>`, where `RunnerError` is a
boxed `std::error::Error`: the runner is the caller's code. The server
writes an error into the reply as its chain on one line (`one_line`),
the shape a binary's `main` prints, so the shim shows the same text as
before (D3).

The shim's `main` calls `run(name, args) -> Result<ExitCode, ShimError>`
and prints `<name>: {report:#}` with the name it was called by, the
usage line as it is (D6); a missing socket is matched as a `Connect`
error of kind `NotFound`. `ShimError`: `Parse(#[from] ParseError)`,
`NotRoot { user }`, `Usage { name }`, `NoRuntimeDir`, `Denied`,
`Server { message }`, `NoService`, `Unreachable { source: AskError }`.

The dialog's `main` calls `run() -> Result<bool, DialogError>`;
`DialogError` is `Read { source }` (status 1) or
`Window(#[from] iced::Error)` (status 0, D7). It prints the chain and
then `deny`.

The launcher's module returns `askroot::RootError` (D2):
`Setup(#[from] AskError)` with the message `-p root`, `Fork { source }`,
`Wait { source }`. `bwrap_args` and `Host::bind` return it and
`RunError::AskRoot` takes it transparently; `run()` propagates it with
`?`. `run_as_root` returns it to the server. Its forked child checks
`dup2` and `prctl` (D8) and keeps its `_exit`s, 125 when it cannot reach
the command and 127 when the command cannot start.

The changed public signatures of `sandpad-askroot` (D9), a breaking
change for the next release: `parse_sudo`, `parse_pkexec`, `parse_su`
(`Result<Invocation, ParseError>`), `request` (`Result<Reply,
AskError>`), `Server::bind` (`Result<Server, AskError>`), `ask`
(`Result<bool, AskError>`), `Runner` (`Result<i32, RunnerError>`); new:
`AskError`, `ParseError`, `RunnerError`.

## Risks / Trade-offs

- [An app that parses `sudo: …` lines sees a different text] → the
  integration test asserts on the shim's lines through the binary; the
  one text that changes is the unreachable-service line (D5).
- [`one_line` is chain formatting outside a `main`] → it exists because
  the reply carries a string; the binaries use eyre.
