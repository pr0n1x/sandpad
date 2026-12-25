# OpenSpec: the changes and specs under openspec/ (the workflow is
# agents/task-workflow.md).

# Validates the project schema, the specs and every change that has a
# tasks.md — a change without one is backlog, and has nothing to validate
# yet. A specified change must carry its decision-log.md, which `openspec
# validate` does not check. Warnings fail too (--strict); telemetry stays
# off whatever the machine's own openspec config says.
spec-check:
    #!/usr/bin/env bash
    set -euo pipefail
    cd '{{justfile_directory()}}'
    export OPENSPEC_TELEMETRY=0
    echo "Validating OpenSpec schema, specs and changes..."
    openspec schema validate spec-driven-decisions
    openspec validate --specs --strict
    for tasks in openspec/changes/*/tasks.md; do
        [ -e "$tasks" ] || continue
        change=$(basename "$(dirname "$tasks")")
        if [ ! -e "openspec/changes/$change/decision-log.md" ]; then
            echo "spec-check: change '$change' has tasks.md but no decision-log.md" >&2
            exit 1
        fi
        openspec validate "$change" --type change --strict
    done

# A log of a change, in work or archived (the newest archive of that name):
# prints its path. `file` is `decision-log.md` or `review-log.md`. Both are read
# by entry, never whole (agents/task-workflow.md); `decisions`, `decision`,
# `reviews` and `review` are how. Arguments reach the shell through quote()
# and are checked against the shape of a change name and of an entry id, so
# neither can carry shell syntax or a path.
[private]
_change-log change file:
    #!/usr/bin/env bash
    set -euo pipefail
    cd {{quote(justfile_directory())}}
    change={{quote(change)}}
    if [[ ! "$change" =~ ^[a-z0-9][a-z0-9-]*$ ]]; then
        echo "not a change name: '$change'" >&2
        exit 1
    fi
    dir="openspec/changes/$change"
    if [ ! -d "$dir" ]; then
        dir=$(ls -d openspec/changes/archive/[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]-"$change" 2>/dev/null | tail -1 || true)
    fi
    if [ -z "$dir" ] || [ ! -d "$dir" ]; then
        echo "no change '$change' under openspec/changes or its archive" >&2
        exit 1
    fi
    file={{quote(file)}}
    if [ ! -e "$dir/$file" ]; then
        echo "change '$change' has no $file" >&2
        exit 1
    fi
    echo "$dir/$file"

# The title line the listing recipes print first: `# <change>` for a change in
# work, `# <change> archived <YYYY-MM-DD>` for an archived one, so that a
# reader knows whether the log is still being written.
[private]
_decision-title log:
    #!/usr/bin/env bash
    set -euo pipefail
    dir=$(basename "$(dirname {{quote(log)}})")
    case {{quote(log)}} in
        */archive/*) printf '# %s archived %s\n\n' "${dir:11}" "${dir:0:10}" ;;
        *) printf '# %s\n\n' "$dir" ;;
    esac

# Each entry as its heading and its Status line, exactly as the log has
# them, with a blank line between entries: Markdown a person can scan, and
# the way to survey a log without reading it.
# Lists the decisions of a change's decision log
decisions change:
    #!/usr/bin/env bash
    set -euo pipefail
    log=$({{quote(just_executable())}} --justfile {{quote(justfile())}} _change-log {{quote(change)}} decision-log.md)
    {{quote(just_executable())}} --justfile {{quote(justfile())}} _decision-title "$log"
    awk '
        function flush() { if (open) print "- **Status:** (none)\n"; open = 0 }
        /^## D[0-9]+ / { flush(); print; open = 1; next }
        open && /^- \*\*Status:\*\* / { print $0 "\n"; open = 0 }
        END { flush() }
    ' "$log"

# Whole and in the log's order: `just decision design-data-storages D3 D57 D58`.
# Prints the named entries of a change's decision log
decision change +ids:
    #!/usr/bin/env bash
    set -euo pipefail
    log=$({{quote(just_executable())}} --justfile {{quote(justfile())}} _change-log {{quote(change)}} decision-log.md)
    {{quote(just_executable())}} --justfile {{quote(justfile())}} _decision-title "$log"
    ids={{quote(ids)}}
    if [[ ! "$ids" =~ ^D[0-9]+(\ D[0-9]+)*$ ]]; then
        echo "entry ids are written D<n>: '$ids'" >&2
        exit 1
    fi
    awk -v ids="$ids" -v change={{quote(change)}} '
        BEGIN { n = split(ids, a, " "); for (i = 1; i <= n; i++) want[a[i]] = 1 }
        /^## D[0-9]+ / { on = ($2 in want); if (on) seen[$2] = 1 }
        on
        END {
            for (i = 1; i <= n; i++) if (!(a[i] in seen)) {
                print "no entry " a[i] " in the decision log of " change > "/dev/stderr"
                missing = 1
            }
            exit missing
        }
    ' "$log"

# Each entry of a change's review log (the `xreview-claudex` skill) as its
# heading and its first field — the Status of a finding, the Kind of any
# other entry — with a blank line between entries. The last entry's Next
# line, printed at the end, names whose move it is.
# Lists the entries of a change's review log
reviews change:
    #!/usr/bin/env bash
    set -euo pipefail
    log=$({{quote(just_executable())}} --justfile {{quote(justfile())}} _change-log {{quote(change)}} review-log.md)
    {{quote(just_executable())}} --justfile {{quote(justfile())}} _decision-title "$log"
    awk '
        function flush() { if (open) print "- (no field)\n"; open = 0 }
        /^## R[0-9]+ / { flush(); print; open = 1; next }
        open && /^- \*\*(Status|Kind):\*\* / { print $0 "\n"; open = 0 }
        /^- \*\*Next:\*\* / { next_line = $0 }
        END { flush(); if (next_line != "") print next_line }
    ' "$log"

# Whole and in the log's order: `just review add-engine R3 R7`.
# Prints the named entries of a change's review log
review change +ids:
    #!/usr/bin/env bash
    set -euo pipefail
    log=$({{quote(just_executable())}} --justfile {{quote(justfile())}} _change-log {{quote(change)}} review-log.md)
    {{quote(just_executable())}} --justfile {{quote(justfile())}} _decision-title "$log"
    ids={{quote(ids)}}
    if [[ ! "$ids" =~ ^R[0-9]+(\ R[0-9]+)*$ ]]; then
        echo "entry ids are written R<n>: '$ids'" >&2
        exit 1
    fi
    awk -v ids="$ids" -v change={{quote(change)}} '
        BEGIN { n = split(ids, a, " "); for (i = 1; i <= n; i++) want[a[i]] = 1 }
        /^## R[0-9]+ / { on = ($2 in want); if (on) seen[$2] = 1 }
        on
        END {
            for (i = 1; i <= n; i++) if (!(a[i] in seen)) {
                print "no entry " a[i] " in the review log of " change > "/dev/stderr"
                missing = 1
            }
            exit missing
        }
    ' "$log"
