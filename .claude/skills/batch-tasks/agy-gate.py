#!/usr/bin/env python3
"""PreToolUse gate for unattended `agy` sessions (skill batch-tasks).

agy runs outside the batch sandbox: it keeps its login in the system
keyring, reached only over the session D-Bus, and a D-Bus inside the
sandbox would undo it (ADR-T81-1). So this hook (wired in
.agents/hooks.json, BATCH_TASK_ID set by the runner) brings the sandbox to
each tool call instead:

- run_command: denied if the command, any part of it (split on
  && || ; |) or a command quoted in it (`bash -c '…'`) matches a deny rule
  `Bash(<glob>)` of .batch/settings.json (deny_rules.py, the same check
  approve.py makes for Claude Code sessions). Otherwise allowed, rewritten
  to run inside sandbox.sh (the same bwrap as the Claude Code sessions)
  and outside agy's own terminal sandbox (`BypassSandbox`, which mounts
  .git read-only so `git commit` would fail).
- tools that write (name contains write, edit, replace, create, delete,
  move or rename): every path argument must be inside the repository and
  outside .git/config, .git/hooks and .batch/ (except .batch/out/).
- tools that reach the network: allowed unless a `WebFetch(domain:<d>)`
  deny rule matches, as for Claude Code sessions.
- tools that ask the user: denied, nobody answers.
- any other tool: allowed (reads, listings).

Every call is logged to .batch/logs/<ID>-tools.jsonl, and the
conversation id to .batch/logs/<ID>.conversation. Outside a batch
(BATCH_TASK_ID unset) the hook answers "ask", which leaves interactive use
as it was.
"""

import json
import os
import re
import shlex
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))
from deny_rules import denied, deny_rules, load_settings  # noqa: E402

WRITE = re.compile(r"write|edit|replace|create|delete|remove|move|rename", re.I)
NETWORK = re.compile(r"url|web|browser|fetch|search|http", re.I)
ASK = re.compile(r"ask_user|ask_question|request_user|user_input|notify_user", re.I)
URL = re.compile(r"https?://([^/\s:\"']+)", re.I)
POLL_SLEEP = re.compile(
    r"^\s*(?:"
    r"sleep\s+[0-9.]+(?:\s*[smhd])?"
    r"|node\s+-e\s+['\"][^'\"]*setTimeout\s*\([^'\"]*['\"]"
    r"|python3?\s+-c\s+['\"][^'\"]*time\.sleep\s*\([^'\"]*['\"]"
    r")\s*$",
    re.I,
)
SANDBOX = os.path.join(os.path.dirname(os.path.realpath(__file__)), "sandbox.sh")


def poll_pace_seconds():
    """Delay applied to `manage_task(status)` calls to prevent tight polling loops."""
    raw = os.environ.get("BATCH_POLL_PACE_SECONDS", "25")
    try:
        return max(0.0, min(50.0, float(raw)))
    except ValueError:
        return 25.0


def answer(decision, reason="", overwrite=None):
    out = {"decision": decision}
    if reason:
        out["reason"] = reason
    if overwrite:
        out["overwrite"] = overwrite
    print(json.dumps(out))
    sys.exit(0)


def protected(rel):
    """Paths in the repository a session may not write (ADR-T81-1)."""
    if rel == ".batch" or rel.startswith(".batch" + os.sep):
        return not (rel == os.path.join(".batch", "out") or rel.startswith(os.path.join(".batch", "out") + os.sep))
    return rel in (".git/config", ".git/hooks", ".agents") or rel.startswith((".git/hooks/", ".agents/"))


def paths(args):
    """Arguments that name a file: keys ending in Path, File or Dir(ectory),
    never the text arguments (TargetContent, Replacement, Content…)."""
    for key, value in args.items():
        if (
            isinstance(value, str)
            and re.search(r"(path|file|dir|directory)$", key, re.I)
            and "content" not in key.lower()
            and "\n" not in value
        ):
            yield value


def gate_write(args, root):
    for p in paths(args):
        full = os.path.realpath(os.path.join(root, p))
        if not (full == root or full.startswith(root + os.sep)):
            return f"{p} is outside the repository"
        rel = os.path.relpath(full, root)
        if protected(rel):
            return f"{rel} belongs to the batch runner or to git's configuration"
    return None


def gate_network(args, settings):
    deny = deny_rules(settings, "domains")
    for host in URL.findall(json.dumps(args)):
        host = host.lower()
        if any(host == d or host.endswith("." + d) for d in deny):
            return f"{host} is a denied domain for this batch"
    return None


def sandboxed(command, root):
    """The command line that runs COMMAND inside sandbox.sh."""
    return f"BATCH_ROOT={shlex.quote(root)} {shlex.quote(SANDBOX)} -- bash -c {shlex.quote(command)}"


def main():
    task = os.environ.get("BATCH_TASK_ID")
    try:
        event = json.load(sys.stdin)
    except ValueError:
        event = {}
    if not task:
        answer("ask")
    root = os.path.realpath(os.environ.get("BATCH_ROOT", os.getcwd()))
    batch = os.path.join(root, ".batch")
    logs = os.path.join(batch, "logs")
    os.makedirs(logs, exist_ok=True)
    if event.get("conversationId"):
        with open(os.path.join(logs, f"{task}.conversation"), "w") as f:
            f.write(event["conversationId"] + "\n")
    call = event.get("toolCall") or {}
    name, args = call.get("name", ""), call.get("args") or {}
    settings = load_settings(root)

    command = str(args.get("CommandLine", ""))
    if name == "run_command":
        why = denied(command, settings)
        if not why and POLL_SLEEP.match(command):
            why = "do not poll with sleep/setTimeout; call manage_task(status) instead — the gate paces checks automatically"
    elif ASK.search(name):
        why = "nobody is at the keyboard: follow .batch/plan.md, decide-and-record, or block"
    elif NETWORK.search(name):
        why = gate_network(args, settings)
    elif WRITE.search(name):
        why = gate_write(args, root)
    else:
        why = None

    with open(os.path.join(logs, f"{task}-tools.jsonl"), "a") as f:
        f.write(json.dumps({"tool": name, "args": json.dumps(args)[:300], "denied": why}) + "\n")
    if why:
        answer("deny", why)
    if name == "run_command":
        answer("allow", overwrite={"CommandLine": sandboxed(command, root), "BypassSandbox": True})
    if name == "manage_task" and str(args.get("Action", "")).lower() == "status":
        pace = poll_pace_seconds()
        if pace > 0:
            time.sleep(pace)
    answer("allow")


if __name__ == "__main__":
    main()
