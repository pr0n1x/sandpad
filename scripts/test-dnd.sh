#!/usr/bin/env bash
# Manual Wayland drag-and-drop test with two Dolphin windows.
#
# Path under Files                     | Box A      | Box B
# -------------------------------------+------------+-----------
# Shared (including Inbox A and B)     | RW         | RW
# Shared/Read only inside shared       | RO         | RO
# Read only                            | RO         | RO
# A writes B reads                     | RW         | RO
# Only A                               | RW         | Hidden
# Only B                               | Hidden     | RW
# Alias A                              | RW         | Hidden
# Alias B                              | Hidden     | RW
# Drop A                               | Private RW | Hidden
# Drop B                               | Hidden     | Private RW
# Same name.txt                        | Private RW | Private RW
# Host drop                            | Hidden     | Hidden
#
# Alias A and Alias B point to the same host directory. Each Same name.txt
# is a different file. The receiving box must be able to read the source.
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: scripts/test-dnd.sh [--dndwhost] [NAME]

Open or reuse boxes A and B in ~/tmp/sandpad-dnd. Give a new NAME to
start with fresh files in ~/tmp/sandpad-dnd-NAME. Reruns keep changes.
Pass --dndwhost to translate native Wayland file drags in both boxes.
Omit it to test the direct Wayland socket. Use a fresh name when switching
modes while the other pair is open.
Set SANDPAD to override this checkout's target/debug/sandpad.

Try dragging Shared/from A.txt to Drop B. To return it, move it into
Shared inside B. A cannot read Drop B. For a round trip between windows
use Shared/Inbox A and Shared/Inbox B. Dropping into the same directory
can trigger Dolphin's rename prompt behind its progress dialog.

Also try Read only, A writes B reads, Only A/B, Alias A/B, Same name.txt,
and the nested read-only directory, links and mixed selections in Shared.
EOF
}

if [[ $# == 1 && ( $1 == --help || $1 == -h ) ]]; then
    usage
    exit 0
fi
grant=(-a wayland)
if [[ $# -gt 0 && $1 == --dndwhost ]]; then
    grant=(-a dndwhost)
    shift
fi
if (( $# > 1 )) || [[ $# == 1 && ! $1 =~ ^[[:alnum:]][[:alnum:]_-]*$ ]]; then
    usage >&2
    exit 2
fi

repo=$(cd "$(dirname "$0")/.." && pwd)
sandpad=${SANDPAD:-"$repo/target/debug/sandpad"}
for cmd in "$sandpad" dolphin pgrep gdbus; do
    command -v "$cmd" >/dev/null || { echo "Missing executable: $cmd" >&2; exit 1; }
done
export QT_QPA_PLATFORM=wayland
umask 077
lab="$HOME/tmp/sandpad-dnd${1:+-$1}"
files="$lab/Files"
shared="$files/Shared"

sample() {
    printf '%s\n' "$2" > "$1"
}

seed() {
    mkdir -p "$HOME/tmp"
    mkdir "$lab"
    mkdir -p "$shared/Read only inside shared" "$shared/Folder to copy" \
        "$files/Read only" "$files/A writes B reads" "$files/Host drop" \
        "$lab/Alias target" "$lab/Host only"
    sample "$shared/01 copy me.txt" "Writable and visible in both boxes."
    sample "$shared/02 move me.txt" "Writable move source."
    sample "$shared/03 café #50% + Привет.txt" "URI escaping test."
    sample "$shared/04 read-only file.txt" "Read-only file in a writable parent."
    chmod 0444 "$shared/04 read-only file.txt"
    sample "$shared/Folder to copy/child.txt" "Child of a shared directory."
    sample "$shared/Read only inside shared/inner.txt" "Nested -r overrides -w."
    sample "$lab/Host only/unreachable.txt" "Outside the mounts."
    ln -s "$lab/Host only/unreachable.txt" "$shared/05 link to host only.txt"
    ln -s "01 copy me.txt" "$shared/06 link within shared.txt"
    sample "$lab/Alias target/aliased file.txt" "Same object through both aliases."
    sample "$files/Same name.txt" "Host copy."
    sample "$files/Host only.txt" "Only visible on the host."
    local name side private
    for name in one two; do
        sample "$files/Read only/$name.txt" "Read-only share ($name)."
        sample "$files/A writes B reads/$name.txt" "A has RW. B has RO ($name)."
    done
    for side in A B; do
        # Sandpad stores the private home at BOX/<absolute home path>.
        private="$lab/box-$side$files"
        mkdir -p "$private/Drop $side" "$shared/Inbox $side" "$files/Only $side"
        ln -s "$lab/Alias target" "$files/Alias $side"
        sample "$files/Only $side/from host.txt" "Visible on the host and in $side."
        sample "$shared/from $side.txt" "Shared source for box $side."
        sample "$private/Same name.txt" "Private copy in $side."
        sample "$private/Private $side.txt" "Box $side only."
        sample "$private/Drop $side/Box $side.txt" "Private destination in $side."
    done
}

if [[ ! -e $lab ]]; then
    seed
fi

echo "Host files: $files"
for side in A B; do
    access=-w
    if [[ $side == B ]]; then access=-r; fi
    box=("$sandpad" "${grant[@]}" -Z -z "dnd-test${1:+-$1}-$side" -b "$lab/box-$side"
        -w "$shared" -r "$shared/Read only inside shared" -r "$files/Read only"
        "$access" "$files/A writes B reads" -w "$files/Alias $side" -w "$files/Only $side")

    # Check inside the private PID namespace so a host Dolphin never counts.
    "${box[@]}" -d sh -c 'pgrep -x dolphin >/dev/null || exec dolphin --new-window --split "$@"' \
        sh "$files" "$files/Drop $side"
    "${box[@]}" gdbus wait --session --timeout 10 org.freedesktop.FileManager1
    echo "Box $side ready. Drop $side is private. Shared/Inbox $side is writable in both boxes."
done
