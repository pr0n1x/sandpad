alias h := help
alias c := check
alias f := fmt
alias l := lint
alias t := test
alias p := prepare
alias b := build
alias r := release

help:
    @just --list

import 'just/git.just'
import 'just/spec.just'

lint: lint-fmt lint-clippy machete

lint-clippy:
    @echo "Running clippy..."
    cargo clippy --no-deps --all-targets --workspace -- -D warnings

lint-fmt:
    @echo "Checking code format..."
    cargo fmt --all -- --check

machete:
    @echo "Running machete..."
    cargo machete

fmt:
    @echo "Formatting code..."
    cargo fmt --all

check:
    @echo "Running cargo check..."
    cargo check --all-targets --workspace

test:
    @echo "Running cargo test"
    CARGO_WORKSPACE_PATH="{{justfile_directory()}}" cargo t

# The chain every commit must pass (aliased to `just p`).
prepare: check lint test spec-check

build:
    @echo "Building debug"
    cargo b

release:
    @echo "Building release"
    cargo b -r

# A release is made from main only (agents/task-workflow.md, "Commits"):
# the checkout is on main, its tip is signed and nothing is uncommitted.
# sandpad-ui is not on crates.io, so the crates are named; cargo orders
# them. Extra arguments go to cargo: `just publish --dry-run`.
# Publish sandpad-askroot and sandpad to crates.io from a signed main.
publish *args:
    #!/usr/bin/env bash
    set -euo pipefail
    cd '{{justfile_directory()}}'
    branch=$(git branch --show-current)
    if [ "$branch" != main ]; then
        echo "publish: a release is made from main, and this checkout is on ${branch:-a detached commit}." >&2
        exit 1
    fi
    if [ -n "$(git status --porcelain)" ]; then
        echo "publish: the working tree has uncommitted changes." >&2
        exit 1
    fi
    if ! git verify-commit HEAD 2>/dev/null; then
        echo "publish: main's tip $(git rev-parse --short HEAD) is not signed." >&2
        exit 1
    fi
    cargo publish -p sandpad-askroot -p sandpad {{args}}

clean:
    @echo "Running cargo clean"
    cargo clean

# Build the unsigned Launchpad source upload for the release in debian/changelog.
deb-source:
    ./scripts/build-debian.sh source

# Build the source upload and .debs from its unpacked contents.
deb:
    ./scripts/build-debian.sh binary
