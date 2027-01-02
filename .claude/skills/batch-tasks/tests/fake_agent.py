#!/usr/bin/env python3
"""A stand-in for `claude` in the batch-tasks tests.

The runner starts it exactly as it starts Claude Code (inside sandbox.sh,
from the repository root). Each call is one session: it records its
arguments and a few environment facts, then runs the script for that
session from $FAKE_SCENARIO (`<n>.sh`, else `default.sh`) with bash, and
prints a result in the shape of `claude -p --output-format json`.

It can only write inside the repository, so its log and counter live in
.batch/out/fake/ (the one writable place under .batch/ in the sandbox).
The usage-limit probe ("Reply with the single word OK.") is answered
without counting as a session.
"""

import json
import os
import subprocess
import sys


def main():
    argv = sys.argv[1:]
    if argv[:1] == ["--version"]:
        print("0.0.0 (fake agent)")
        return 0
    prompt = argv[-1] if argv else ""
    if "Reply with the single word OK." in prompt:
        print(json.dumps({"type": "result", "is_error": False, "result": "OK"}))
        return 0
    state = os.path.join(".batch", "out", "fake")
    os.makedirs(state, exist_ok=True)
    counter = os.path.join(state, "count")
    n = int(open(counter).read()) + 1 if os.path.exists(counter) else 1
    with open(counter, "w") as f:
        f.write(str(n))

    def opt(name):
        return argv[argv.index(name) + 1] if name in argv else None

    record = {
        "n": n,
        "argv": argv[:-1],
        "prompt": prompt,
        "model": opt("--model"),
        "sandbox": os.environ.get("BATCH_SANDBOX"),
        "ssh_auth_sock": os.environ.get("SSH_AUTH_SOCK"),
    }
    with open(os.path.join(state, "sessions.jsonl"), "a") as f:
        f.write(json.dumps(record) + "\n")

    scenario = os.environ.get("FAKE_SCENARIO", "")
    for name in (f"{n}.sh", "default.sh"):
        script = os.path.join(scenario, name)
        if scenario and os.path.exists(script):
            env = dict(os.environ, SESSION=str(n))
            subprocess.run(["bash", "-e", script], env=env, check=False)
            break
    print(json.dumps({"type": "result", "is_error": False, "total_cost_usd": 0.01, "result": "done"}))
    return 0


if __name__ == "__main__":
    sys.exit(main())
