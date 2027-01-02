#!/usr/bin/env bash
# Run a command in the batch sandbox (skill batch-tasks, ADR-T81-1).
#
# Usage: sandbox.sh [--claude] [--] COMMAND [ARGS…]
#        sandbox.sh --self-test       (exit 0 when the sandbox holds)
#
# A bwrap with:
#   - the repository ($BATCH_ROOT, default: the git top level) writable, the
#     rest of the system read-only, the network open;
#   - /tmp and /run/user/<uid> private: no D-Bus, keyring or SSH agent;
#   - credentials hidden (~/.ssh, ~/.gnupg, ~/.config/gh, git and agy
#     credentials, plus $BATCH_SANDBOX_HIDE), SSH_AUTH_SOCK and the D-Bus
#     address unset, so a push cannot authenticate;
#   - .git/config, .git/hooks and .batch/ read-only, except .batch/out/:
#     a session cannot change the runner's state, queue, plan or copy, nor
#     leave a hook or config the runner would run outside the sandbox;
#   - with --claude, ~/.claude and ~/.claude.json writable (the agent's own
#     state), with the user's settings, CLAUDE.md, skills, agents, commands,
#     hooks and plugins read-only.
# Inside, BATCH_SANDBOX=1.
#
# Environment: BATCH_ROOT, BATCH_SANDBOX_HIDE (space-separated extra paths
# to hide), BWRAP_BIN (default bwrap).
set -uo pipefail

BWRAP_BIN=${BWRAP_BIN:-bwrap}
ROOT=${BATCH_ROOT:-$(git rev-parse --show-toplevel 2>/dev/null)} || true
[[ -n $ROOT && -d $ROOT ]] || { echo "sandbox.sh: no repository (set BATCH_ROOT)" >&2; exit 125; }
ROOT=$(cd "$ROOT" && pwd -P)
command -v "$BWRAP_BIN" >/dev/null 2>&1 || { echo "sandbox.sh: bwrap not found ($BWRAP_BIN)" >&2; exit 125; }

claude=0
case ${1:-} in
    --self-test)
        # Run by `batch.sh check`: the repository is writable, $HOME, the
        # runner state and ~/.ssh are not, and the agent socket is gone.
        out=$("$0" -- bash -c '
            t=.batch/out/.sandbox-self-test; mkdir -p .batch/out
            touch "$t" && rm -f "$t" || { echo "repository not writable"; exit 1; }
            touch "$HOME/.batch-sandbox-self-test" 2>/dev/null && { rm -f "$HOME/.batch-sandbox-self-test"; echo "HOME writable"; exit 1; }
            if [ -e .batch/queue ]; then (: >>.batch/queue) 2>/dev/null && { echo ".batch/queue writable"; exit 1; }; fi
            [ -z "$(ls -A "$HOME/.ssh" 2>/dev/null)" ] || { echo "~/.ssh visible"; exit 1; }
            [ -z "${SSH_AUTH_SOCK:-}" ] || { echo "SSH_AUTH_SOCK set"; exit 1; }
            echo ok' 2>&1)
        [[ $out == ok ]] && exit 0
        echo "sandbox.sh self-test: $out" >&2
        exit 1
        ;;
    --claude) claude=1; shift ;;
esac
[[ ${1:-} == -- ]] && shift
(($#)) || { echo "usage: sandbox.sh [--claude] [--] COMMAND [ARGS…]" >&2; exit 2; }

args=(--ro-bind / / --dev /dev --proc /proc --tmpfs /tmp
    --die-with-parent --new-session --unshare-pid --unshare-ipc)
[[ -d /run/user/$UID ]] && args+=(--tmpfs "/run/user/$UID")
# $HOME again, read-only: a $HOME under /tmp (tests) would vanish otherwise.
args+=(--ro-bind "$HOME" "$HOME")

hide() { # a directory becomes an empty tmpfs, a file /dev/null
    if [[ -d $1 ]]; then args+=(--tmpfs "$1"); elif [[ -e $1 ]]; then args+=(--ro-bind /dev/null "$1"); fi
}
for h in "$HOME/.ssh" "$HOME/.gnupg" "$HOME/.config/gh" "$HOME/.git-credentials" \
    "$HOME/.config/git/credentials" "$HOME/.netrc" "$HOME/.npmrc" "$HOME/.local/share/keyrings" \
    "$HOME/.gemini" "$HOME/.config/antigravity" "$HOME/.antigravity" \
    "$HOME/.aws" "$HOME/.docker" ${BATCH_SANDBOX_HIDE:-}; do
    hide "$h"
done

if ((claude)); then
    mkdir -p "$HOME/.claude"
    [[ -e $HOME/.claude.json ]] || : >"$HOME/.claude.json"
    args+=(--bind "$HOME/.claude" "$HOME/.claude" --bind "$HOME/.claude.json" "$HOME/.claude.json")
    for f in settings.json settings.local.json CLAUDE.md skills agents commands hooks plugins \
        output-styles keybindings.json; do
        [[ -e $HOME/.claude/$f ]] && args+=(--ro-bind "$HOME/.claude/$f" "$HOME/.claude/$f")
    done
fi

# The repository last, so it wins over $HOME and /tmp; then its read-only parts.
args+=(--bind "$ROOT" "$ROOT")
gitdir=$(git -C "$ROOT" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)
if [[ -n $gitdir ]]; then
    [[ -e $gitdir/config ]] && args+=(--ro-bind "$gitdir/config" "$gitdir/config")
    mkdir -p "$gitdir/hooks"
    args+=(--ro-bind "$gitdir/hooks" "$gitdir/hooks")
fi
if [[ -d $ROOT/.batch ]]; then
    mkdir -p "$ROOT/.batch/out"
    args+=(--ro-bind "$ROOT/.batch" "$ROOT/.batch" --bind "$ROOT/.batch/out" "$ROOT/.batch/out")
fi

for v in SSH_AUTH_SOCK SSH_AGENT_PID GPG_AGENT_INFO DBUS_SESSION_BUS_ADDRESS \
    GH_TOKEN GITHUB_TOKEN GH_ENTERPRISE_TOKEN GIT_ASKPASS SSH_ASKPASS NPM_TOKEN; do
    args+=(--unsetenv "$v")
done
args+=(--setenv BATCH_SANDBOX 1 --setenv GIT_TERMINAL_PROMPT 0
    --setenv CARGO_NET_OFFLINE true)
# No GPU inside: the vendor libraries crash Xvfb without their device, so
# GL is Mesa in software, as in CI. X servers need their socket folder.
mesa=/usr/share/glvnd/egl_vendor.d/50_mesa.json
args+=(--perms 1777 --dir /tmp/.X11-unix --setenv LIBGL_ALWAYS_SOFTWARE 1 --setenv __GLX_VENDOR_LIBRARY_NAME mesa)
[[ -e $mesa ]] && args+=(--setenv __EGL_VENDOR_LIBRARY_FILENAMES "$mesa")

cwd=$(pwd -P)
case $cwd in "$ROOT" | "$ROOT"/*) ;; *) cwd=$ROOT ;; esac
exec "$BWRAP_BIN" "${args[@]}" --chdir "$cwd" -- "$@"
