#!/usr/bin/env python3
"""Audit what agent sessions read, search and run, and what it costs in context.

Reads Claude Code transcripts (~/.claude/projects/<repo>/*.jsonl, subagents
included) and agy stream logs (.batch/logs and .batch/archive-*/logs), and
writes to the output folder (default .batch/audit/, git-ignored):

  events.csv    one row per tool call: session, task, tool, file, what was
                searched (pattern, line range, command), result size, the
                context the result added, and the reason the agent gave
  sessions.csv  one row per session: task, model, calls, context at start,
                peak context, tokens re-sent, output, cost
  report.md     the summary: fixed overhead, the files and searches that cost
                the most, re-reads, the largest results, per-task totals

Token figures come from the API usage of each call. "added" is the growth
of the context from one call to the next, minus the previous output, shared
among that call's tool results by their size; a result's own size in
characters / 4 is shown beside it. Nothing here estimates prices: cost is
the total the batch runner logged for the session, when there is one.

Usage: scripts/agent-audit.py [--since YYYY-MM-DD] [--task T216] [--batch-only]
                              [--top N] [--out DIR] [--project DIR] [--repo DIR]

--repo is the repository root (for .batch/ and relative paths) and --project
the transcript folder; both default to this repository. Inputs are only read.
"""

from __future__ import annotations

import argparse
import csv
import glob
import json
import os
import re
import shlex
import sys
from collections import Counter, defaultdict
from dataclasses import dataclass, field

# The repository root; main() replaces it with --repo.
REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TASK_RE = re.compile(r"\bT\d{2,3}\b")
COMMIT_RE = re.compile(r"git commit[^\n]*?-m\s+(?:\"([^\"]+)\"|'([^']+)')")
SEARCH_CMDS = {"grep", "rg", "egrep", "fgrep", "git-grep"}
VIEW_CMDS = {"cat", "head", "tail", "sed", "awk", "less", "bat", "wc", "nl", "jq"}


@dataclass
class Event:
    session: str
    agent: str
    task: str
    run: str
    seq: int
    ts: str
    tool: str
    kind: str  # read | search | edit | write | shell | list | skill | other
    files: list[str] = field(default_factory=list)
    detail: str = ""
    result_chars: int = 0
    added: int = 0  # tokens the result added to the context (measured)
    context: int = 0  # context size of the call that made the tool call
    reason: str = ""
    error: bool = False


@dataclass
class Session:
    id: str
    agent: str
    path: str
    task: str = ""
    run: str = ""
    model: str = ""
    entrypoint: str = ""
    start: str = ""
    end: str = ""
    prompt: str = ""
    calls: int = 0
    first_context: int = 0
    peak_context: int = 0
    resent: int = 0  # sum of the context of every call (input + cache read + cache write)
    cache_write: int = 0
    output: int = 0
    cost: float | None = None
    commits: list[str] = field(default_factory=list)
    instructions: list[str] = field(default_factory=list)
    events: list[Event] = field(default_factory=list)


def rel(path: str) -> str:
    path = os.path.normpath(path)
    if path == REPO:
        return "."
    if path.startswith(REPO + os.sep):
        return path[len(REPO) + 1 :]
    home = os.path.expanduser("~")
    return "~" + path[len(home) :] if path.startswith(home) else path


def short(text: str, n: int = 160) -> str:
    text = " ".join(str(text).split())
    return text if len(text) <= n else text[: n - 1] + "…"


def content_len(content) -> int:
    if content is None:
        return 0
    if isinstance(content, str):
        return len(content)
    if isinstance(content, list):
        total = 0
        for part in content:
            if isinstance(part, dict):
                if part.get("type") == "text":
                    total += len(part.get("text", ""))
                elif part.get("type") == "image":
                    total += 4 * 1600  # an image is billed by its pixels, not its base64 size
                else:
                    total += len(json.dumps(part))
            else:
                total += len(str(part))
        return total
    return len(json.dumps(content))


def first_text(content) -> str:
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        for part in content:
            if isinstance(part, dict) and part.get("type") == "text":
                return part.get("text", "")
    return ""


# --- shell commands --------------------------------------------------------


def split_shell(command: str) -> list[list[str]]:
    """Simple commands of a shell line: split on | ; && || and newlines."""
    pieces = re.split(r"\|\||&&|[|;\n]", command)
    out = []
    for piece in pieces:
        try:
            words = shlex.split(piece, comments=True)
        except ValueError:
            words = piece.split()
        while words and re.match(r"^\w+=", words[0]):  # VAR=value prefix
            words = words[1:]
        if words and words[0] in ("cd",):
            continue
        if words:
            out.append(words)
    return out


def path_words(words: list[str], cwd: str) -> list[str]:
    found = []
    for word in words[1:]:
        if word.startswith("-") or len(word) > 300:
            continue
        candidate = word if os.path.isabs(word) else os.path.join(cwd or REPO, word)
        candidate = os.path.expanduser(candidate)
        if ("/" in word or "." in word) and os.path.isfile(candidate):
            found.append(rel(candidate))
        elif os.path.isdir(candidate) and word not in (".", ".."):
            found.append(rel(candidate) + "/")
    return found


VALUE_OPTS = {"-A", "-B", "-C", "-m", "-e", "-f", "--include", "--exclude", "-g", "--glob", "-t", "--type", "--max-count"}


def grep_pattern(words: list[str]) -> str:
    rest = words[1:]
    if words[0] == "git" and rest[:1] == ["grep"]:
        rest = rest[1:]
    i = 0
    while i < len(rest):
        w = rest[i]
        if w in ("-e", "--regexp") and i + 1 < len(rest):
            return rest[i + 1]
        if w in VALUE_OPTS:
            i += 2
            continue
        if w.startswith("-"):
            i += 1
            continue
        return w
    return ""


def classify_shell(command: str, cwd: str) -> tuple[str, list[str], str]:
    """Kind of a shell line from its first command; files and details from all."""
    kind, files, details = "", [], []
    for words in split_shell(command):
        name = os.path.basename(words[0])
        if name == "git" and len(words) > 1 and words[1] == "grep":
            name = "git-grep"
        args = [w for w in words[1:] if not w.startswith("-")]
        if name in SEARCH_CMDS:
            kind = kind or "search"
            details.append(f"{name} {grep_pattern(words)!r}")
            files += path_words(words, cwd)
        elif name in VIEW_CMDS:
            kind = kind or "read"
            rng = ""
            if name == "sed":
                m = next((w for w in words if re.fullmatch(r"\d+(,\d+)?p", w)), "")
                rng = m and f" {m}"
            elif name in ("head", "tail"):
                m = next((w for w in words if re.fullmatch(r"-n?\d+|\d+", w)), "")
                rng = m and f" {m}"
            details.append(name + rng)
            files += path_words(words, cwd)
        elif name in ("ls", "find", "tree", "fd"):
            kind = kind or "list"
            details.append(name)
        else:
            kind = kind or "shell"
            details.append(" ".join(words[:3]))
    return kind or "shell", sorted(set(files)), short(" | ".join(details), 120)


# --- Claude Code transcripts -----------------------------------------------


def parse_claude(path: str, session_id: str) -> Session:
    s = Session(id=session_id, agent="claude", path=path)
    pending: dict[str, Event] = {}
    calls: list[dict] = []  # one per API message: context, output, tool events
    seen_msg: dict[str, dict] = {}
    last_text = ""
    seq = 0
    cwd = REPO

    with open(path, encoding="utf-8", errors="replace") as fh:
        for line in fh:
            try:
                rec = json.loads(line)
            except json.JSONDecodeError:
                continue
            typ = rec.get("type")
            ts = rec.get("timestamp", "")
            if ts:
                s.start = s.start or ts
                s.end = ts
            cwd = rec.get("cwd") or cwd
            if typ == "attachment":
                att = rec.get("attachment") or {}
                if att.get("type") == "instructions":
                    for f in att.get("files") or []:
                        s.instructions.append(f"{rel(f.get('path', '?'))} ({len(f.get('content', ''))} chars)")
                continue
            if typ == "user":
                s.entrypoint = s.entrypoint or rec.get("entrypoint", "")
                msg = rec.get("message") or {}
                content = msg.get("content")
                if not s.prompt:
                    text = first_text(content)
                    if text and not text.startswith("<local-command"):
                        s.prompt = text
                if isinstance(content, list):
                    for part in content:
                        if not isinstance(part, dict) or part.get("type") != "tool_result":
                            continue
                        ev = pending.pop(part.get("tool_use_id", ""), None)
                        if ev is None:
                            continue
                        ev.result_chars = content_len(part.get("content"))
                        ev.error = bool(part.get("is_error"))
                        tur = rec.get("toolUseResult")
                        if isinstance(tur, dict) and isinstance(tur.get("file"), dict):
                            f = tur["file"]
                            if f.get("totalLines"):
                                ev.detail += f" of {f['totalLines']}"
                continue
            if typ != "assistant":
                continue
            msg = rec.get("message") or {}
            mid = msg.get("id") or rec.get("uuid")
            usage = msg.get("usage") or {}
            if mid not in seen_msg:
                ctx = (usage.get("input_tokens") or 0) + (usage.get("cache_read_input_tokens") or 0) + (
                    usage.get("cache_creation_input_tokens") or 0
                )
                call = {"context": ctx, "output": usage.get("output_tokens") or 0, "events": []}
                seen_msg[mid] = call
                calls.append(call)
                s.model = s.model or msg.get("model", "")
                s.cache_write += usage.get("cache_creation_input_tokens") or 0
            call = seen_msg[mid]
            for part in msg.get("content") or []:
                if not isinstance(part, dict):
                    continue
                if part.get("type") == "text" and part.get("text", "").strip():
                    last_text = part["text"]
                if part.get("type") != "tool_use":
                    continue
                seq += 1
                ev = claude_event(s, part, seq, ts, cwd, last_text, call["context"])
                pending[part.get("id", "")] = ev
                call["events"].append(ev)
                s.events.append(ev)

    # The context of call k+1 holds call k's output and its tool results.
    for k, call in enumerate(calls):
        s.calls += 1
        s.resent += call["context"]
        s.output += call["output"]
        s.peak_context = max(s.peak_context, call["context"])
        if k + 1 < len(calls) and call["events"]:
            grown = calls[k + 1]["context"] - call["context"] - call["output"]
            if grown > 0:
                total = sum(e.result_chars for e in call["events"]) or len(call["events"])
                for e in call["events"]:
                    e.added = round(grown * ((e.result_chars or 1) / total))
    if calls:
        s.first_context = calls[0]["context"]
    return s


def claude_event(s: Session, part: dict, seq: int, ts: str, cwd: str, last_text: str, context: int) -> Event:
    name = part.get("name", "?")
    inp = part.get("input") or {}
    ev = Event(s.id, "claude", "", "", seq, ts, name, "other", context=context)
    reason = inp.get("description") or ""
    if name == "Read":
        ev.kind = "read"
        ev.files = [rel(inp.get("file_path", "?"))]
        if inp.get("offset") or inp.get("limit"):
            start = inp.get("offset") or 1
            ev.detail = f"lines {start}-{start + (inp.get('limit') or 0) - 1}" if inp.get("limit") else f"from {start}"
        else:
            ev.detail = "whole file"
    elif name in ("Grep", "Glob"):
        ev.kind = "search"
        target = inp.get("path") or ""
        ev.files = [rel(target)] if target else []
        extra = " ".join(f"{k}={inp[k]}" for k in ("glob", "type", "output_mode") if inp.get(k))
        ev.detail = short(f"{name} {inp.get('pattern', '')!r} {extra}", 120)
    elif name in ("Edit", "MultiEdit"):
        ev.kind = "edit"
        ev.files = [rel(inp.get("file_path", "?"))]
    elif name == "Write":
        ev.kind = "write"
        ev.files = [rel(inp.get("file_path", "?"))]
        ev.detail = f"{len(inp.get('content', ''))} chars"
    elif name == "Bash":
        cmd = inp.get("command", "")
        ev.kind, ev.files, ev.detail = classify_shell(cmd, cwd)
        m = COMMIT_RE.search(cmd)
        if m:
            s.commits.append(m.group(1) or m.group(2))
        if not ev.detail:
            ev.detail = short(cmd, 120)
    elif name == "Skill":
        ev.kind = "skill"
        ev.detail = inp.get("skill", "")
    elif name in ("Agent", "Task"):
        ev.kind = "agent"
        ev.detail = short(inp.get("description", ""), 120)
    else:
        ev.detail = short(json.dumps(inp, ensure_ascii=False), 120)
    ev.reason = short(reason or last_text, 200)
    return ev


# --- agy stream logs -------------------------------------------------------

AGY_KIND = {
    "view_file": "read",
    "read_file": "read",
    "grep_search": "search",
    "find_by_name": "list",
    "list_dir": "list",
    "run_command": "shell",
    "replace_file_content": "edit",
    "multi_replace_file_content": "edit",
    "sed_file": "edit",
    "write_to_file": "write",
}


def parse_agy(path: str) -> Session | None:
    base = os.path.basename(path)[: -len(".jsonl")]
    task, _, run = base.partition("-")
    s = Session(id="", agent="agy", path=path, task=task, run=run)
    seq = 0
    with open(path, encoding="utf-8", errors="replace") as fh:
        for line in fh:
            try:
                rec = json.loads(line)
            except json.JSONDecodeError:
                continue
            if rec.get("event") == "init":
                s.id = rec.get("conversation_id", "")
                s.model = (rec.get("init") or {}).get("model", "")
            step = rec.get("step_update") or {}
            if step.get("step_type") != "tool" or step.get("state") != "DONE":
                continue
            info = step.get("tool_info") or {}
            params = info.get("parameters") or {}
            name = step.get("tool_name") or info.get("name", "?")
            seq += 1
            ev = Event(s.id or base, "agy", task, run, seq, "", name, AGY_KIND.get(name, "other"))
            p = params.get("Path") or params.get("AbsolutePath") or params.get("TargetFile") or params.get("SearchPath")
            if p:
                ev.files = [rel(p)]
            if ev.kind == "read":
                ev.detail = f"lines {params.get('StartLine', 1)}-{params.get('EndLine', '?')}"
            elif ev.kind == "search":
                ev.detail = short(f"grep {params.get('Query', params.get('Pattern', ''))!r}", 120)
            elif name == "run_command":
                cmd = params.get("CommandLine") or params.get("Command") or ""
                ev.kind, ev.files, ev.detail = classify_shell(cmd, REPO)
                m = COMMIT_RE.search(cmd)
                if m:
                    s.commits.append(m.group(1) or m.group(2))
            out = str(info.get("output", ""))
            m = re.search(r"(\d+) lines, (\d+) bytes", out)
            if m and ev.kind == "read":
                # agy reports the whole file; count the share of lines read.
                total_lines, size = int(m.group(1)) or 1, int(m.group(2))
                start, end = int(params.get("StartLine") or 1), int(params.get("EndLine") or total_lines)
                share = max(0, min(end, total_lines) - start + 1) / total_lines
                ev.result_chars = round(size * share)
                ev.detail += f" of {total_lines}"
            else:
                m = re.search(r"(\d+) bytes", out)
                ev.result_chars = int(m.group(1)) if m else len(out)
            s.events.append(ev)
    if not s.events and not s.id:
        return None
    s.calls = len(s.events)
    return s


# --- batch runner logs -----------------------------------------------------


def batch_index() -> dict[str, dict]:
    """session id -> task, run and cost from the runner's result files."""
    index = {}
    for path in glob.glob(os.path.join(REPO, ".batch", "logs", "*.json")) + glob.glob(
        os.path.join(REPO, ".batch", "archive-*", "logs", "*.json")
    ):
        base = os.path.basename(path)[: -len(".json")]
        task, _, run = base.partition("-")
        try:
            with open(path, encoding="utf-8") as fh:
                data = json.load(fh)
        except (OSError, json.JSONDecodeError):
            continue
        if isinstance(data, dict) and data.get("session_id"):
            index[data["session_id"]] = {
                "task": task,
                "run": run,
                "cost": data.get("total_cost_usd"),
                "batch": os.path.basename(os.path.dirname(os.path.dirname(path))) if "archive-" in path else "current",
            }
    return index


def project_dir(repo: str) -> str:
    """Claude Code's transcript folder for a repository path."""
    return os.path.expanduser("~/.claude/projects/" + re.sub(r"[^A-Za-z0-9]", "-", repo))


# --- report ----------------------------------------------------------------


def fmt(n: float) -> str:
    n = float(n)
    if abs(n) >= 1e6:
        return f"{n / 1e6:.2f}M"
    if abs(n) >= 1e3:
        return f"{n / 1e3:.1f}k"
    return f"{n:.0f}"


def table(rows: list[list], header: list[str]) -> str:
    out = ["| " + " | ".join(header) + " |", "|" + "---|" * len(header)]
    for row in rows:
        out.append("| " + " | ".join(str(c).replace("|", "\\|").replace("\n", " ") for c in row) + " |")
    return "\n".join(out)


def report(sessions: list[Session], top: int) -> str:
    events = [e for s in sessions for e in s.events]
    lines = ["# Agent context audit", ""]
    claude = [s for s in sessions if s.agent == "claude"]
    lines += [
        f"{len(sessions)} sessions ({len(claude)} Claude, {len(sessions) - len(claude)} agy), "
        f"{len(events)} tool calls, {sessions[0].start[:10] if sessions else ''} to "
        f"{max((s.end for s in sessions), default='')[:10]}.",
        "",
        "Tokens: *context* is what one API call sends (system prompt, tools, CLAUDE.md, skill, "
        "conversation so far). *Re-sent* is the sum over every call of a session: what drives "
        "usage, since each call sends the whole context again (mostly as cache reads). "
        "*Added* is how much a tool result made the context grow.",
        "",
        "## Totals",
        "",
    ]
    cost = sum(s.cost for s in sessions if s.cost)
    lines.append(
        table(
            [
                [
                    sum(s.calls for s in claude),
                    fmt(sum(s.resent for s in claude)),
                    fmt(sum(s.cache_write for s in claude)),
                    fmt(sum(s.output for s in claude)),
                    fmt(sum(e.added for e in events)),
                    f"${cost:.2f}" if cost else "—",
                ]
            ],
            ["API calls", "re-sent", "cache writes", "output", "added by tools", "logged cost"],
        )
    )

    # Fixed overhead: the context of the first call.
    firsts = sorted(s.first_context for s in claude if s.first_context)
    if firsts:
        lines += [
            "",
            "## Fixed overhead (context of the first call)",
            "",
            f"Median {fmt(firsts[len(firsts) // 2])}, min {fmt(firsts[0])}, max {fmt(firsts[-1])} tokens. "
            "Every call of a session re-sends at least this much.",
        ]
        inst = Counter(i for s in claude for i in s.instructions)
        if inst:
            lines += ["", "Instruction files loaded: " + ", ".join(f"`{k}` ×{v}" for k, v in inst.most_common())]
        skills = Counter(e.detail for e in events if e.kind == "skill")
        skills.update(
            m.group(1) for s in claude for m in [re.search(r"<command-name>/([\w:-]+)", s.prompt or "")] if m
        )
        if skills:
            lines += ["", "Skills invoked: " + ", ".join(f"`{k}` ×{v}" for k, v in skills.most_common())]

    # Tool mix.
    by_kind: dict[str, list[Event]] = defaultdict(list)
    for e in events:
        by_kind[e.kind].append(e)
    lines += ["", "## Tool calls by kind", ""]
    lines.append(
        table(
            [
                [k, len(v), fmt(sum(e.added for e in v)), fmt(sum(e.result_chars for e in v) / 4), sum(e.error for e in v)]
                for k, v in sorted(by_kind.items(), key=lambda kv: -sum(e.added for e in kv[1]))
            ],
            ["kind", "calls", "added", "chars/4", "errors"],
        )
    )

    # Files.
    per_file: dict[str, list[Event]] = defaultdict(list)
    for e in events:
        if e.kind in ("read", "search"):
            for f in e.files or []:
                per_file[f].append(e)
    rows = []
    for f, evs in sorted(per_file.items(), key=lambda kv: -sum(e.added for e in kv[1]))[:top]:
        sess = {e.session for e in evs}
        rereads = sum(c - 1 for c in Counter(e.session for e in evs if e.kind == "read").values() if c > 1)
        whole = sum(1 for e in evs if e.detail.startswith("whole") or e.detail in ("cat",))
        rows.append(
            [f"`{f}`", len(evs), len(sess), rereads, whole, fmt(sum(e.added for e in evs)), fmt(sum(e.added for e in evs) / len(sess))]
        )
    lines += [
        "",
        f"## Files read or searched (top {top} by tokens added)",
        "",
        "*re-reads*: extra reads of the file in the same session. *whole*: reads without a line range.",
        "",
        table(rows, ["file", "calls", "sessions", "re-reads", "whole", "added", "per session"]),
    ]

    # What was looked for in the top files.
    lines += ["", "## What was looked for in the most costly files", ""]
    for f, evs in sorted(per_file.items(), key=lambda kv: -sum(e.added for e in kv[1]))[: min(top, 12)]:
        lines += [f"### `{f}`", ""]
        for e in evs[:15]:
            lines.append(f"- {e.task or '?'} · {e.tool} {e.detail} · +{fmt(e.added)} · {e.reason or '—'}")
        if len(evs) > 15:
            lines.append(f"- … {len(evs) - 15} more in events.csv")
        lines.append("")

    # Searches.
    searches = Counter(e.detail for e in events if e.kind == "search")
    lines += [f"## Most repeated searches (top {top})", ""]
    lines.append(table([[f"`{k}`", v] for k, v in searches.most_common(top)], ["search", "times"]))

    # Shell commands that were not reads or searches.
    shell = Counter(e.detail.split(" | ")[0] for e in events if e.kind == "shell")
    lines += ["", f"## Other shell commands (top {top})", ""]
    lines.append(
        table(
            [[f"`{k}`", v, fmt(sum(e.added for e in events if e.kind == 'shell' and e.detail.split(' | ')[0] == k))] for k, v in shell.most_common(top)],
            ["command", "times", "added"],
        )
    )

    # Largest single results.
    lines += ["", f"## Largest single tool results (top {top})", ""]
    big = sorted(events, key=lambda e: -max(e.added, e.result_chars // 4))[:top]
    lines.append(
        table(
            [[e.task or "?", e.tool, short(", ".join(e.files) or e.detail, 70), e.detail if e.files else "", fmt(e.added), fmt(e.result_chars / 4), short(e.reason, 90)] for e in big],
            ["task", "tool", "target", "detail", "added", "chars/4", "reason"],
        )
    )

    # Per task.
    per_task: dict[str, list[Session]] = defaultdict(list)
    for s in sessions:
        per_task[s.task or "(none)"].append(s)
    lines += ["", "## Per task", ""]
    lines.append(
        table(
            [
                [
                    t,
                    len(ss),
                    sum(s.calls for s in ss),
                    fmt(sum(s.resent for s in ss)),
                    fmt(max((s.peak_context for s in ss), default=0)),
                    fmt(sum(s.output for s in ss)),
                    f"${sum(s.cost for s in ss if s.cost):.2f}" if any(s.cost for s in ss) else "—",
                ]
                for t, ss in sorted(per_task.items(), key=lambda kv: -sum(s.resent for s in kv[1]))
            ],
            ["task", "sessions", "calls", "re-sent", "peak context", "output", "cost"],
        )
    )

    # Per session.
    lines += ["", "## Per session", ""]
    lines.append(
        table(
            [
                [
                    s.task or "?",
                    s.run,
                    s.agent,
                    s.model,
                    s.start[:16].replace("T", " "),
                    s.calls,
                    fmt(s.first_context),
                    fmt(s.peak_context),
                    fmt(s.resent),
                    f"${s.cost:.2f}" if s.cost else "—",
                    short("; ".join(s.commits), 80) or "—",
                ]
                for s in sorted(sessions, key=lambda s: s.start or "")
            ],
            ["task", "run", "agent", "model", "start", "calls", "first ctx", "peak ctx", "re-sent", "cost", "commits"],
        )
    )
    return "\n".join(lines) + "\n"


def main() -> int:
    global REPO
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--since", help="only sessions that started on or after this date (YYYY-MM-DD)")
    ap.add_argument("--task", action="append", help="only these tasks (repeatable)")
    ap.add_argument("--batch-only", action="store_true", help="only sessions started by the batch runner or agy")
    ap.add_argument("--top", type=int, default=25, help="rows in each ranking")
    ap.add_argument("--out", help="output folder (default <repo>/.batch/audit)")
    ap.add_argument("--project", help="Claude Code transcript folder (default: the repo's)")
    ap.add_argument("--repo", default=REPO, help="repository root (default: this one)")
    args = ap.parse_args()

    REPO = os.path.abspath(args.repo)
    args.project = args.project or project_dir(REPO)
    args.out = os.path.abspath(args.out or os.path.join(REPO, ".batch", "audit"))

    index = batch_index()
    sessions: list[Session] = []
    for path in sorted(glob.glob(os.path.join(args.project, "*.jsonl"))):
        sid = os.path.basename(path)[: -len(".jsonl")]
        s = parse_claude(path, sid)
        for sub in sorted(glob.glob(os.path.join(args.project, sid, "subagents", "*.jsonl"))):
            child = parse_claude(sub, sid)
            for e in child.events:
                e.reason = "[subagent] " + e.reason
            s.events += child.events
            s.calls += child.calls
            s.resent += child.resent
            s.output += child.output
            s.cache_write += child.cache_write
        info = index.get(sid)
        if info:
            s.task, s.run, s.cost = info["task"], info["run"], info["cost"]
        else:
            m = TASK_RE.search(s.prompt or "")
            s.task = m.group(0) if m else ""
        sessions.append(s)
    for path in sorted(glob.glob(os.path.join(REPO, ".batch", "logs", "*.jsonl")) + glob.glob(os.path.join(REPO, ".batch", "archive-*", "logs", "*.jsonl"))):
        s = parse_agy(path)
        if s:
            s.entrypoint = "agy"
            sessions.append(s)

    def keep(s: Session) -> bool:
        if not s.events and not s.calls:
            return False
        if args.since and s.start and s.start[:10] < args.since:
            return False
        if args.task and s.task not in args.task:
            return False
        if args.batch_only and not (s.id in index or s.agent == "agy" or s.entrypoint == "sdk-cli"):
            return False
        return True

    sessions = [s for s in sessions if keep(s)]
    for s in sessions:
        for e in s.events:
            e.task, e.run = s.task, s.run
    if not sessions:
        print("no sessions match", file=sys.stderr)
        return 1

    os.makedirs(args.out, exist_ok=True)
    with open(os.path.join(args.out, "events.csv"), "w", newline="", encoding="utf-8") as fh:
        w = csv.writer(fh)
        w.writerow(["session", "agent", "task", "run", "seq", "time", "tool", "kind", "files", "detail", "result_chars", "added_tokens", "context_tokens", "error", "reason"])
        for s in sessions:
            for e in s.events:
                w.writerow([e.session, e.agent, e.task, e.run, e.seq, e.ts, e.tool, e.kind, " ".join(e.files), e.detail, e.result_chars, e.added, e.context, int(e.error), e.reason])
    with open(os.path.join(args.out, "sessions.csv"), "w", newline="", encoding="utf-8") as fh:
        w = csv.writer(fh)
        w.writerow(["session", "agent", "task", "run", "model", "entrypoint", "start", "end", "calls", "first_context", "peak_context", "resent", "cache_write", "output", "cost_usd", "commits", "prompt"])
        for s in sessions:
            w.writerow([s.id, s.agent, s.task, s.run, s.model, s.entrypoint, s.start, s.end, s.calls, s.first_context, s.peak_context, s.resent, s.cache_write, s.output, s.cost if s.cost is not None else "", " | ".join(s.commits), short(s.prompt, 300)])
    with open(os.path.join(args.out, "report.md"), "w", encoding="utf-8") as fh:
        fh.write(report(sessions, args.top))
    print(f"{len(sessions)} sessions, {sum(len(s.events) for s in sessions)} tool calls -> {rel(args.out)}/report.md, events.csv, sessions.csv")
    return 0


if __name__ == "__main__":
    sys.exit(main())
