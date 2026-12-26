#!/bin/sh
# Generate once and save the result with the box's profile.
set -eu
if [ "$#" -ne 0 ]; then
    echo "Usage: $0" >&2
    exit 2
fi
exec tr -d '-' < /proc/sys/kernel/random/uuid
