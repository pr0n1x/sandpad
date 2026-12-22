#!/usr/bin/env bash
# Build packages from a release tag and the packaging in this checkout.
set -euo pipefail

case ${1:-} in
    source|binary) mode=$1 ;;
    *) echo "usage: $0 source|binary" >&2; exit 2 ;;
esac

cd "$(dirname "$0")/.."
repo=$PWD
version=$(dpkg-parsechangelog -SVersion)
upstream=${version%-*}
tag=refs/tags/v$upstream
git rev-parse --verify "$tag^{commit}" >/dev/null
epoch=$(git log -1 --format=%ct "$tag")
base="$repo/workdir/debian"
mkdir -p "$base"
out=$(mktemp -d "$base/$version.XXXXXXXX")
echo "Building in $out"
export TMPDIR="$out/tmp"
mkdir "$TMPDIR"

src=sandpad-$upstream
orig=sandpad_$upstream.orig.tar.xz
# Reuse the exact upstream archive for subsequent revisions of a PPA upload.
if [[ -n ${SANDPAD_ORIG:-} ]]; then
    cp -- "$SANDPAD_ORIG" "$out/$orig"
    tar -xf "$out/$orig" -C "$out"
else
    git archive --prefix="$src/" "$tag" Cargo.lock Cargo.toml LICENSE README.md \
        ARCHITECTURE.md crates sandpad-icon.sh | tar -xf - -C "$out"
    (
        cd "$out/$src"
        cargo fetch --locked
        cargo vendor-filterer --offline --versioned-dirs \
            --platform x86_64-unknown-linux-gnu vendor
        git -C "$repo" show "$tag:Cargo.lock" | cmp - Cargo.lock
    )
    tar -C "$out" --sort=name --mtime="@$epoch" --owner=0 --group=0 \
        --numeric-owner -cf - "$src" | xz -T4 -2 >"$out/$orig"
fi

cd "$out"
cp -R "$repo/debian" "$src/"
# Source preparation needs no target compiler. Launchpad installs Build-Depends.
(cd "$src" && dpkg-buildpackage --build=source --no-sign -sa -d)
if [[ $mode == binary ]]; then
    dpkg-source --no-check -x "sandpad_$version.dsc" build
    (cd build && dpkg-buildpackage --build=binary --no-sign)
fi
echo "Packages in $out"
