---
name: rust-code-style
description: This workspace's Rust conventions that rustfmt and clippy do not enforce - item spacing, named constants, doc comments, generic conversions, async traits, names of errors and closure arguments. Use before writing, editing or reviewing any Rust code in this workspace, and when a formatting or clippy check fails.
---

# Rust code style

The rules a formatter and a linter do not catch. `just fmt` and `just
lint` handle the rest; run them, do not imitate them by hand.

## Layout

- **Separate function definitions, enums, structs, `impl` blocks and
  inline modules from the preceding item with one blank line.** The
  separator goes before the item's doc comments and attributes, which stay
  directly attached to it. The first item of a file or block needs none,
  and bodyless trait method declarations may stay together.

```rust
const RETRY_LIMIT: u32 = 3;

/// Doc comment and attribute sit on the item, the blank line above them.
#[derive(Debug)]
struct Session {
    id: SessionId,
}

impl Session {
    fn id(&self) -> SessionId {
        self.id
    }

    fn is_open(&self) -> bool {
        true
    }
}

trait Codec {
    fn encode(&self, record: &Record) -> Bytes;
    fn decode(&self, bytes: &[u8]) -> Result<Record, DecodeError>;
}
```

## Constants

- **No magic values in code you write or change.** A non-trivial literal —
  a timeout, an interval, a retry count, a size limit, a descriptor
  number, a sentinel string — is a `const` with a doc comment that says
  *why this value*, not what the name already says.
- `0`, `1`, an empty string, an exit status named by the README and an
  index into a fixed layout are not magic.

## Comments

- Comments are for the non-obvious *why*. A comment that restates the code
  goes.
- **Never comment about a removed or redesigned implementation.** A
  comment either goes or states the surviving constraint positively. No
  "without X…", "instead of X…", "X would have…". The one exception is
  when a reader of only the current code would obviously expect the absent
  thing and has to be told its absence is deliberate.
- An `unsafe` block outside the tests carries a `// SAFETY:` line saying
  why the call is sound here.
- Doc comments (`///`) say what an item is for and what the caller must
  know; `//!` at the top of a module says what the module owns.
- **Document public functions and methods, and non-trivial test helpers
  (including private helpers).** Add a short `///` description of their purpose
  and caller-facing contract. Describe relevant preconditions, returned values,
  errors, panics, significant side effects and waiting/cleanup guarantees.
  For test helpers, explain the scenario or operation they encapsulate and any
  returned evidence. A short name is not a substitute for this description;
  do not narrate the implementation.

## Signatures

- **Prefer `impl Trait` in argument position over a named generic** when
  the type appears only in the arguments. A named parameter is warranted
  only when something needs the name: the return type mentions it, two
  arguments must share it, or callers turbofish it.
- **A generic function converts at the edge and hands the work to a
  non-generic inner function.** A function generic over its arguments
  (`impl Into<T>`, `impl AsRef<T>`, any other conversion) is compiled once
  per combination of types its callers pass. Keep the generic part to the
  conversions, so only they are duplicated and the body is compiled once:

  ```rust
  pub fn write_report(path: impl AsRef<Path>, title: impl Into<String>) -> Result<(), ReportError> {
      fn inner(path: &Path, title: String) -> Result<(), ReportError> {
          // the whole body
      }

      inner(path.as_ref(), title.into())
  }
  ```

  A body of one or two lines needs no inner function; it is the pattern for
  anything longer, and for every generated function of that shape.
- **Avoid `async_trait` where the language has the instrument**: native
  `async fn` in traits, a method returning `impl Future`, or a plain method
  returning a boxed future or stream where object safety demands it. Reach
  for the macro only when a `dyn`-safe trait needs an `async fn` shape none
  of those express.
- Pass the shutdown observer to interruptible work (`rust-async-lifecycle`).
- A function that can fail returns a typed error (`rust-errors`); it does
  not end the process and does not reach for a global to report.

## Names

- Name things by what they are in the domain, in plain words, and use the
  words README.md and ARCHITECTURE.md already have: a *box*, a *sandbox*,
  a *run*, a *layer*.
- **Bind an error as `error`,** not `e` or `err`, in code you write or
  change; a closure argument gets a real name unless the closure is a
  single trivial expression.

## Before reporting work as done

`just p` — it runs `cargo check`, clippy with `-D warnings`, the format
check, `cargo machete`, the tests and `spec-check`. A dependency added and
then not used fails `machete`; remove it rather than silence it.
