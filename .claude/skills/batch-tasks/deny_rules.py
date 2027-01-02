"""The batch's deny list, read the way Claude Code reads it (skill batch-tasks).

Shared by approve.py (the permission prompt tool of Claude Code sessions)
and agy-gate.py (the PreToolUse hook of agy sessions), so both agents
refuse the same commands (ADR-T81-1, ADR-T81-3).
"""

import fnmatch
import json
import os
import re
import shlex


def load_settings(root):
    try:
        with open(os.path.join(root, ".batch", "settings.json")) as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def deny_rules(settings, kind):
    """Bash globs (kind "bash") or WebFetch domains (kind "domains") of the deny list."""
    out = []
    for rule in settings.get("permissions", {}).get("deny", []):
        if kind == "bash":
            m = re.fullmatch(r"Bash\((.*)\)", rule, re.S)
            if m:
                out.append(m.group(1))
        else:
            m = re.fullmatch(r"WebFetch\(domain:(.*)\)", rule)
            if m:
                out.append(m.group(1).lower())
    return out


def split_command(command):
    """Parts of a compound command, split on && || ; | and newlines outside quotes."""
    parts, buf, quote, i = [], "", None, 0
    while i < len(command):
        c = command[i]
        if quote:
            buf += c
            if c == quote:
                quote = None
        elif c in "'\"":
            quote = c
            buf += c
        elif command.startswith(("&&", "||"), i):
            parts.append(buf)
            buf = ""
            i += 1
        elif c in ";|\n":
            parts.append(buf)
            buf = ""
        else:
            buf += c
        i += 1
    parts.append(buf)
    return [p.strip() for p in parts if p.strip()]


def pieces(command, depth=0):
    """The command, its parts, and the commands quoted inside them
    (`bash -c 'git push'`), two levels deep."""
    parts = split_command(command)
    out = [command.strip()] + parts
    if depth < 2:
        for part in parts:
            try:
                words = shlex.split(part)
            except ValueError:
                continue
            for word in words:
                if " " in word.strip():
                    out += pieces(word, depth + 1)
    return out


def denied(command, settings):
    """Why COMMAND is denied by the batch's deny list, or None."""
    globs = deny_rules(settings, "bash")
    for piece in pieces(command):
        hit = next((g for g in globs if fnmatch.fnmatchcase(piece, g)), None)
        if hit:
            return f"`{piece}` matches the deny rule Bash({hit}) of this batch"
    return None
