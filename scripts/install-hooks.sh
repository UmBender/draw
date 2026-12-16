#!/usr/bin/env bash
# Copies scripts/hooks/ into the hooks folder of this clone. A copy, not
# core.hooksPath: it also works on branches without scripts/hooks.
# Refuses to replace a hook that is not ours.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

target=$(git rev-parse --git-path hooks)
mkdir -p "$target"
for hook in scripts/hooks/*; do
    to="$target/$(basename "$hook")"
    if [[ -e $to ]] && ! grep -q 'scripts/install-hooks.sh' "$to"; then
        echo "install-hooks.sh: $to exists and is not ours, left alone" >&2
        exit 1
    fi
    install -m 755 "$hook" "$to"
    echo "installed $to"
done
