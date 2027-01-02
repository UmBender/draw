#!/usr/bin/env python3
"""Permission prompt tool of unattended Claude Code sessions (skill batch-tasks).

An MCP server over stdio (standard library only) with one tool, `approve`,
given to `claude -p` as `--permission-prompt-tool mcp__batch__approve`
(ADR-T81-3). Even in bypassPermissions, Claude Code still asks before some
commands (`sed -i`, `node -e`, `env X=1 …`, `bash -c …`); nobody is there
to answer, so this tool does. The session runs in the batch sandbox, so the
answer is "allow", unless the command, a part of it or a command quoted in
it matches the deny list of .batch/settings.json (deny_rules.py). The deny
rules themselves are applied by Claude Code before any prompt; this is the
second look, for what they cannot see inside quotes.

Each answer is appended to .batch/out/<BATCH_TASK_ID>-approvals.jsonl
(the one writable place under .batch/ in the sandbox).
"""

import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))
from deny_rules import denied, load_settings  # noqa: E402

TOOL = {
    "name": "approve",
    "description": "Answers the permission prompts of an unattended batch session.",
    "inputSchema": {
        "type": "object",
        "properties": {"tool_name": {"type": "string"}, "input": {"type": "object"}, "tool_use_id": {"type": "string"}},
        "required": ["tool_name", "input"],
    },
}


def decide(args, root):
    tool, given = args.get("tool_name", ""), args.get("input") or {}
    why = None
    if tool == "AskUserQuestion":
        why = "nobody is at the keyboard: follow .batch/plan.md, decide-and-record, or block"
    elif tool == "Bash":
        why = denied(str(given.get("command", "")), load_settings(root))
    answer = {"behavior": "deny", "message": why} if why else {"behavior": "allow", "updatedInput": given}
    task = os.environ.get("BATCH_TASK_ID", "session")
    try:
        os.makedirs(os.path.join(root, ".batch", "out"), exist_ok=True)
        with open(os.path.join(root, ".batch", "out", f"{task}-approvals.jsonl"), "a") as f:
            f.write(json.dumps({"tool": tool, "input": json.dumps(given)[:300], "behavior": answer["behavior"], "why": why}) + "\n")
    except OSError:
        pass
    return answer


def main():
    root = os.environ.get("BATCH_ROOT") or os.getcwd()
    for line in sys.stdin:
        try:
            msg = json.loads(line)
        except ValueError:
            continue
        mid, method = msg.get("id"), msg.get("method")
        if mid is None:  # a notification
            continue
        params = msg.get("params") or {}
        if method == "initialize":
            result = {
                "protocolVersion": params.get("protocolVersion", "2024-11-05"),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "batch", "version": "1"},
            }
        elif method == "tools/list":
            result = {"tools": [TOOL]}
        elif method == "tools/call" and params.get("name") == "approve":
            text = json.dumps(decide(params.get("arguments") or {}, root))
            result = {"content": [{"type": "text", "text": text}]}
        elif method == "ping":
            result = {}
        else:
            reply = {"jsonrpc": "2.0", "id": mid, "error": {"code": -32601, "message": f"unknown method {method}"}}
            sys.stdout.write(json.dumps(reply) + "\n")
            sys.stdout.flush()
            continue
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": mid, "result": result}) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
