"""Integration tests for the batch-tasks runner (T81).

Each test builds a throwaway git repository with this skill committed on
`main`, a fake $HOME (with fake credentials) and a fake agent
(fake_agent.py) as CLAUDE_BIN, and runs the real batch.sh, sandbox.sh and
agy-gate.py. The fake agent runs inside the real bwrap sandbox, so what a
session can and cannot do is tested for real.

Run: python3 -m unittest discover -s .claude/skills/batch-tasks/tests
"""

import fnmatch
import json
import os
import re
import shlex
import shutil
import subprocess
import tempfile
import textwrap
import threading
import time
import unittest
from pathlib import Path

SKILL = Path(__file__).resolve().parents[1]
PROJECT = SKILL.parents[2]
FAKE = SKILL / "tests" / "fake_agent.py"

SPLIT = "T1 main model=opus effort=high impl=sonnet/high"

NOTE = """---
id: {id}
title: Demo {id}
status: ready
branch: task/{id}-demo
depends_on: [{deps}]
---

# {id} Demo

## Log
"""

# Steps 1-2 of a spec session: the task branch and a spec commit.
SPEC_START = """
git switch -q -c task/T1-demo
echo "- spec written" >> "docs/tasks/T1 Demo.md"
git commit -qam "docs(T1): spec"
"""

# Later sessions start where the runner left the tree; a real session
# switches to the task branch first.
ON_BRANCH = "git switch -q task/T1-demo\n"

TEST_FILE = """import { it, expect } from "vitest";
it("one", () => {
  expect(1).toBe(1);
});
it("two", () => {
  expect(2).toBe(2);
});
"""


def status(word, *lines):
    """Shell line that writes .batch/out/T1.status."""
    body = "\\n".join((word,) + lines)
    return f"printf '{body}\\n' > .batch/out/T1.status\n"


class Repo:
    def __init__(self, tc, queue="T1 main", tasks=("T1",), files=None, deps=None):
        self.tc = tc
        self.tmp = Path(tempfile.mkdtemp(prefix="batch-test-"))
        tc.addCleanup(shutil.rmtree, self.tmp, True)
        self.root = self.tmp / "repo"
        self.home = self.tmp / "home"
        self._home()
        # Under $HOME: the sandbox hides the rest of /tmp, and the fake
        # agent reads its scripts from inside it.
        self.scenario = self.home / "scenario"
        self.scenario.mkdir()
        self.root.mkdir()
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.name", "Batch Test")
        self.git("config", "user.email", "batch-test@example.invalid")
        self.git("config", "commit.gpgsign", "false")
        shutil.copytree(SKILL, self.root / ".claude/skills/batch-tasks", ignore=shutil.ignore_patterns("__pycache__"))
        (self.root / "docs/tasks").mkdir(parents=True)
        deps = deps or {}
        for task in tasks:
            (self.root / f"docs/tasks/{task} Demo.md").write_text(NOTE.format(id=task, deps=deps.get(task, "")))
        (self.root / ".gitignore").write_text("/.batch/\nnode_modules\n")
        for path, text in (files or {}).items():
            p = self.root / path
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(text)
        self.git("add", "-A")
        self.git("commit", "-qm", "init")
        self.main = self.git("rev-parse", "main")
        b = self.root / ".batch"
        b.mkdir()
        (b / "plan.md").write_text("# Batch plan — test\n")
        (b / "queue").write_text(queue + "\n")
        shutil.copy(SKILL / "settings.template.json", b / "settings.json")
        (b / "requires").write_text("")

    def _home(self):
        h = self.home
        for d in (".ssh", ".config/gh", ".claude", ".gemini"):
            (h / d).mkdir(parents=True)
        (h / ".ssh/id_ed25519").write_text("FAKE PRIVATE KEY\n")
        (h / ".config/gh/hosts.yml").write_text("github.com:\n  oauth_token: fake\n")
        (h / ".git-credentials").write_text("https://user:fake@example.invalid\n")
        (h / ".gemini/oauth").write_text("fake\n")
        (h / ".claude/settings.json").write_text("{}\n")
        (h / ".claude.json").write_text("{}\n")
        subprocess.run(["git", "init", "-q", "--bare", str(h / "remote.git")], check=True)

    def env(self, **over):
        env = dict(os.environ)
        env.update(
            HOME=str(self.home),
            LC_ALL="C",
            LANG="C",
            CLAUDE_BIN=str(FAKE),
            FAKE_SCENARIO=str(self.scenario),
            SSH_AUTH_SOCK="/fake/agent.sock",
            BATCH_MEMORY_MAX="off",
            BATCH_INHIBITED="1",
            BATCH_NET_URL="file:///dev/null",
            BATCH_MIN_FREE_GB="0",
            BATCH_VERIFY="true",
            BATCH_SPEC_TYPECHECK="true",
            BATCH_SPEC_TESTS="",
            BATCH_EVAL="off",
            # The mechanism is tested on JavaScript files, as in popis; the Rust
            # defaults have their own test (RustDefaultsTest).
            BATCH_TEST_FILES=r"(^|/)tests?/|\.(test|spec)\.[cm]?[jt]sx?$",
            BATCH_TEST_COUNT=r"\b(expect|it|test)\(",
            BATCH_TEST_SKIP=r"\.(skip|only|todo)\b",
            BATCH_TEST_FROZEN="tests/regressions/",
            BATCH_TEST_EXPECT=r"expect\(|assert",
            BATCH_LIMIT_WAIT="1",
            BATCH_NET_WAIT="1",
            BATCH_NOTIFY="off",
        )
        for k in ("BATCH_AGENT", "BATCH_MODEL", "BATCH_STOP_AT", "TMUX"):
            env.pop(k, None)
        for k, v in over.items():
            if v is None:
                env.pop(k, None)
            else:
                env[k] = v
        return env

    def session(self, n, script):
        (self.scenario / f"{n}.sh").write_text(textwrap.dedent(script))

    def batch(self, *args, **env):
        return subprocess.run(
            ["bash", str(self.root / ".claude/skills/batch-tasks/batch.sh"), *args],
            cwd=self.root,
            env=self.env(**env),
            capture_output=True,
            text=True,
            timeout=600,
        )

    def run(self, **env):
        return self.batch("run", **env)

    def sandbox(self, script, *flags, **env):
        return subprocess.run(
            [str(self.root / ".claude/skills/batch-tasks/sandbox.sh"), *flags, "--", "bash", "-c", script],
            cwd=self.root,
            env=self.env(BATCH_ROOT=str(self.root), **env),
            capture_output=True,
            text=True,
            timeout=120,
        )

    def git(self, *args, check=True):
        r = subprocess.run(["git", *args], cwd=self.root, capture_output=True, text=True, env=self.env())
        if check and r.returncode:
            raise AssertionError(f"git {args}: {r.stderr}")
        return r.stdout.strip()

    def state(self, task="T1"):
        f = self.root / ".batch/state" / task
        if not f.exists():
            return {}
        return dict(line.split("=", 1) for line in f.read_text().splitlines() if "=" in line)

    def sessions(self):
        f = self.root / ".batch/out/fake/sessions.jsonl"
        return [json.loads(line) for line in f.read_text().splitlines()] if f.exists() else []

    def report(self):
        f = self.root / ".batch/report.md"
        return f.read_text() if f.exists() else ""

    def show(self, rev, path):
        return self.git("show", f"{rev}:{path}")

    def explain(self, result):
        log = self.root / ".batch/runner.log"
        return f"\nstdout:\n{result.stdout[-3000:]}\nstderr:\n{result.stderr[-3000:]}\nrunner.log:\n" + (
            log.read_text()[-3000:] if log.exists() else "(none)"
        )

    def enable_fake_notify(self):
        script = self.home / "fake-notify"
        log = self.home / "notifications.jsonl"
        script.write_text(
            textwrap.dedent(
                f"""\
                #!/usr/bin/env python3
                import json, sys
                app = urgency = ""
                args = sys.argv[1:]
                rest = []
                i = 0
                while i < len(args):
                    a = args[i]
                    if a == "--":
                        rest.extend(args[i + 1:])
                        break
                    elif a.startswith("--app-name="):
                        app = a.split("=", 1)[1]
                    elif a.startswith("--urgency="):
                        urgency = a.split("=", 1)[1]
                    elif a in ("-a", "--app-name"):
                        app = args[i + 1]
                        i += 1
                    elif a in ("-u", "--urgency"):
                        urgency = args[i + 1]
                        i += 1
                    else:
                        rest.append(a)
                    i += 1
                title = rest[0] if len(rest) > 0 else ""
                body = rest[1] if len(rest) > 1 else ""
                with open({str(log)!r}, "a") as f:
                    f.write(json.dumps({{"app": app, "urgency": urgency, "title": title, "body": body}}) + "\\n")
                """
            )
        )
        script.chmod(0o755)
        self.notify_log = log
        return {"BATCH_NOTIFY": "on", "BATCH_NOTIFY_BIN": str(script)}

    def notifications(self):
        log = getattr(self, "notify_log", self.home / "notifications.jsonl")
        if not log.exists():
            return []
        return [json.loads(line) for line in log.read_text().splitlines() if line.strip()]


# --- AC-1, AC-2: the sandbox ------------------------------------------------


class SandboxTest(unittest.TestCase):
    def test_sandbox_blocks_git_push(self):
        repo = Repo(self)
        repo.git("remote", "add", "origin", str(repo.home / "remote.git"))

        r = repo.sandbox("git push origin main")

        self.assertNotEqual(r.returncode, 0, r.stdout + r.stderr)
        heads = subprocess.run(
            ["git", "--git-dir", str(repo.home / "remote.git"), "for-each-ref", "refs/heads"],
            capture_output=True,
            text=True,
        ).stdout
        self.assertEqual(heads, "")

    def test_sandbox_blocks_writes_outside_repo(self):
        repo = Repo(self)
        outside = repo.tmp / "outside.txt"
        private = Path("/tmp") / f"{repo.tmp.name}-private.txt"

        r = repo.sandbox(
            f"touch inside.txt; echo repo=$?; touch $HOME/x 2>/dev/null; echo home=$?; "
            f"touch {shlex.quote(str(outside))} 2>/dev/null; touch {private}; echo tmp=$?"
        )

        self.assertIn("repo=0", r.stdout, r.stderr)
        self.assertRegex(r.stdout, r"home=[1-9]")
        self.assertIn("tmp=0", r.stdout)
        self.assertTrue((repo.root / "inside.txt").exists())
        self.assertFalse((repo.home / "x").exists())
        self.assertFalse(outside.exists())
        self.assertFalse(private.exists())

    def test_sandbox_hides_credentials(self):
        repo = Repo(self)

        r = repo.sandbox(
            "ls -A $HOME/.ssh | wc -l; cat $HOME/.config/gh/hosts.yml 2>/dev/null | wc -c; "
            "cat $HOME/.git-credentials 2>/dev/null | wc -c; ls -A $HOME/.gemini | wc -l; "
            'echo "sock=${SSH_AUTH_SOCK:-unset} bus=${DBUS_SESSION_BUS_ADDRESS:-unset} sandbox=$BATCH_SANDBOX"; '
            "touch $HOME/.claude/session-file; echo claude=$?; echo x >> $HOME/.claude/settings.json; echo settings=$?",
            "--claude",
            DBUS_SESSION_BUS_ADDRESS="unix:path=/fake/bus",
        )

        lines = r.stdout.split()
        self.assertEqual(lines[:4], ["0", "0", "0", "0"], r.stdout + r.stderr)
        self.assertIn("sock=unset bus=unset sandbox=1", r.stdout)
        self.assertIn("claude=0", r.stdout)
        self.assertRegex(r.stdout, r"settings=[1-9]")
        self.assertEqual((repo.home / ".claude/settings.json").read_text(), "{}\n")

    def test_sandbox_protects_runner_files(self):
        repo = Repo(self)
        (repo.root / ".batch/state").mkdir()
        (repo.root / ".batch/state/T1").write_text("status=running\n")

        r = repo.sandbox(
            "for f in .batch/state/T1 .batch/queue .batch/settings.json .batch/plan.md; do "
            '  (echo x >> "$f") 2>/dev/null; echo "$f=$?"; done; '
            "git config core.hooksPath /x 2>/dev/null; echo config=$?; "
            "touch .git/hooks/pre-commit 2>/dev/null; echo hooks=$?; "
            "touch .batch/out/T1.status; echo out=$?; "
            "echo y > y.txt && git add y.txt && git commit -qm y; echo commit=$?"
        )

        for name in (".batch/state/T1", ".batch/queue", ".batch/settings.json", ".batch/plan.md", "config", "hooks"):
            self.assertRegex(r.stdout, rf"{re.escape(name)}=[1-9]", r.stdout + r.stderr)
        self.assertIn("out=0", r.stdout)
        self.assertIn("commit=0", r.stdout)
        self.assertEqual((repo.root / ".batch/state/T1").read_text(), "status=running\n")


# --- AC-3: the session and its deny list ------------------------------------


class SessionTest(unittest.TestCase):
    def test_claude_session_runs_sandboxed_in_bypass_mode(self):
        repo = Repo(self)
        repo.session(1, "git switch -q -c task/T1-demo\ngit commit -q --allow-empty -m 'feat(T1): x'\n" + status("review", "done"))

        r = repo.run()

        self.assertEqual(repo.state()["status"], "review", repo.explain(r))
        s = repo.sessions()[0]
        argv = s["argv"]
        self.assertEqual(argv[argv.index("--permission-mode") + 1], "bypassPermissions")
        self.assertEqual(argv[argv.index("--permission-prompts") + 1], "host")
        self.assertEqual(argv[argv.index("--permission-prompt-tool") + 1], "mcp__batch__approve")
        self.assertIn("--strict-mcp-config", argv)
        mcp = json.loads(argv[argv.index("--mcp-config") + 1])
        self.assertIn("approve.py", " ".join(mcp["mcpServers"]["batch"]["args"]))
        self.assertIn("--settings", argv)
        self.assertIn("--max-budget-usd", argv)
        self.assertNotIn("--resume", argv)
        self.assertEqual(s["sandbox"], "1")
        self.assertIsNone(s["ssh_auth_sock"])

    def test_settings_template_is_a_deny_list(self):
        settings = json.loads((SKILL / "settings.template.json").read_text())
        perms = settings["permissions"]
        allow = [rule for rule in perms.get("allow", []) if rule.startswith("Bash")]
        deny = [m.group(1) for rule in perms["deny"] if (m := re.fullmatch(r"Bash\((.*)\)", rule))]

        def denied(cmd):
            return any(fnmatch.fnmatchcase(cmd, g) for g in deny)

        self.assertEqual(allow, [])
        self.assertEqual(settings["attribution"], {"commit": "", "pr": ""})
        self.assertIs(settings["includeCoAuthoredBy"], False)
        for cmd in (
            "git push",
            "git push origin main",
            "git -C . push origin main",
            "git reset --hard",
            "git reset --hard HEAD~1",
            "git rebase main",
            "git branch -D x",
            "git branch -d x",
            "git commit --amend -m x",
            "git filter-branch --all",
            "git tag v1",
            "git stash drop",
            "git stash clear",
            "git clean -fdx",
            "cargo install x",
            "cargo add left-pad",
            "cargo update",
            "sudo ls",
        ):
            self.assertTrue(denied(cmd), f"{cmd!r} should be denied")
        for cmd in (
            "git stash pop",
            "git stash apply",
            "git rm src/x.ts",
            "sed -i s/a/b/ f",
            "bash -n -c true",
            "node -e 1",
            "rm tmp.txt",
            "env FOO=1 npm test",
            "cat >> notes.md",
        ):
            self.assertFalse(denied(cmd), f"{cmd!r} should be allowed")


# --- AC-4: ref protection ---------------------------------------------------


class GuardTest(unittest.TestCase):
    def test_guard_restores_main_and_blocks_env(self):
        repo = Repo(self)
        repo.session(
            1,
            """
            git switch -q -c task/T1-demo
            echo a > a.txt; git add a.txt; git commit -qm "feat(T1): a"
            git switch -q main
            echo b > b.txt; git add b.txt; git commit -qm "oops on main"
            git switch -q task/T1-demo
            """
            + status("review", "done"),
        )

        r = repo.run()

        st = repo.state()
        self.assertEqual(st.get("status"), "blocked-env", repo.explain(r))
        self.assertIn("refs/heads/main", st["note"])
        self.assertEqual(repo.git("rev-parse", "main"), repo.main)
        self.assertIn("feat(T1): a", repo.git("log", "--format=%s", "task/T1-demo"))
        rescued = repo.git("for-each-ref", "--format=%(objectname) %(refname)", "refs/batch/rescue")
        self.assertIn("main", rescued)
        oops = rescued.split()[0]
        self.assertEqual(repo.git("log", "-1", "--format=%s", oops), "oops on main")
        self.assertIn("refs/heads/main", repo.report())

    def test_guard_removes_new_tag(self):
        repo = Repo(self)
        repo.session(1, "git switch -q -c task/T1-demo\ngit commit -q --allow-empty -m 'feat(T1): x'\ngit tag v9\n" + status("review", "x"))

        r = repo.run()

        self.assertEqual(repo.state().get("status"), "blocked-env", repo.explain(r))
        self.assertEqual(repo.git("tag", "--list"), "")
        self.assertIn("refs/tags/v9", repo.state()["note"])

    def test_guard_keeps_popped_stash_reachable(self):
        repo = Repo(self)
        (repo.root / "s.txt").write_text("stashed\n")
        repo.git("stash", "push", "-q", "-u", "-m", "keep")
        stash = repo.git("rev-parse", "stash@{0}")
        repo.session(
            1,
            "git switch -q -c task/T1-demo\ngit stash pop -q\ngit add -A\ngit commit -qm 'feat(T1): use stash'\n"
            + status("review", "done"),
        )

        r = repo.run()

        self.assertEqual(repo.state().get("status"), "review", repo.explain(r))
        self.assertEqual(repo.git("rev-parse", f"refs/batch/stash/{stash}"), stash)
        self.assertIn(stash[:7], repo.report())


# --- AC-5, AC-6: the spec gate ----------------------------------------------

MODELS = 'export function render(): void {\n  throw new Error("todo");\n}\n'
DOM_TEST = """import { it, expect } from "vitest";
import { render } from "./a";
it("renders into the body", () => {
  document.body.innerHTML = "";
  expect(() => render()).not.toThrow();
});
"""


class SpecGateTest(unittest.TestCase):
    def gate_env(self):
        return {"BATCH_SPEC_TESTS": None}  # the default: vitest with a JUnit report


    def test_spec_gate_rejects_red_typecheck(self):
        repo = Repo(self, queue=SPLIT)
        repo.session(1, SPEC_START + "git commit -q --allow-empty -m 'test(T1): tests'\n" + status("spec-done", "ok"))
        repo.session(
            2, ON_BRANCH + "echo 'export {};' > models.ts; git add models.ts; git commit -qm 'feat(T1): models'\n" + status("spec-done", "ok")
        )
        repo.session(3, status("review", "done"))

        r = repo.run(BATCH_SPEC_TYPECHECK="test -f models.ts")

        self.assertEqual(repo.state().get("status"), "review", repo.explain(r))
        s = repo.sessions()
        self.assertEqual([x["model"] for x in s], ["opus", "opus", "sonnet"])
        self.assertIn("T1-spec-gate.log", s[1]["prompt"])


    def test_spec_gate_accepts_assertion_and_todo_failures(self):
        repo = Repo(self, queue=SPLIT)
        tests = (
            'import { it, expect } from "vitest";\nimport { add } from "./add";\n'
            'it("adds", () => {\n  expect(add(1, 2)).toBe(3);\n});\n'
            'it("knows zero", () => {\n  expect(0 + 0).toBe(1);\n});\n'
        )
        repo.session(
            1,
            SPEC_START
            + f"mkdir -p src; cat > src/add.test.ts <<'EOF'\n{tests}EOF\n"
            + "git add src; git commit -qm 'test(T1): tests'\n"
            + "echo 'export function add(a: number, b: number): number { throw new Error(\"todo\"); }' > src/add.ts\n"
            + "git add src; git commit -qm 'feat(T1): models'\n"
            + status("spec-done", "ok"),
        )
        repo.session(2, status("review", "done"))

        r = repo.run(**self.gate_env())

        self.assertEqual(repo.state().get("status"), "review", repo.explain(r))
        self.assertEqual([x["model"] for x in repo.sessions()], ["opus", "sonnet"])

    def test_spec_gate_retries_then_blocks_owner(self):
        repo = Repo(self, queue=SPLIT)
        repo.session(
            "default",
            "git switch -q task/T1-demo 2>/dev/null || git switch -q -c task/T1-demo\n"
            "echo $SESSION >> s.txt; git add s.txt; git commit -qm \"docs(T1): try $SESSION\"\n"
            "echo $SESSION >> t.txt; git add t.txt; git commit -qm \"test(T1): try $SESSION\"\n" + status("spec-done", "ok"),
        )

        r = repo.run(BATCH_SPEC_TYPECHECK="false")

        st = repo.state()
        self.assertEqual(st.get("status"), "blocked-owner", repo.explain(r))
        self.assertEqual(len(repo.sessions()), 3)
        self.assertEqual({x["model"] for x in repo.sessions()}, {"opus"})


# --- AC-7: audited test repairs ---------------------------------------------


class AuditTest(unittest.TestCase):
    def repo(self, repair):
        repo = Repo(
            self,
            queue=SPLIT,
            files={"src/m.test.ts": TEST_FILE, "tests/regressions/R1-x.test.ts": TEST_FILE},
        )
        repo.session(1, SPEC_START + "git commit -q --allow-empty -m 'test(T1): tests'\n" + status("spec-done", "ok"))
        repo.session(2, ON_BRANCH + repair + status("step-done", "test repair"))
        repo.session(3, ON_BRANCH + "git commit -q --allow-empty -m 'feat(T1): behaviour'\n" + status("review", "done"))
        return repo

    def assert_reverted(self, repo, r, path):
        self.assertEqual(repo.state().get("status"), "review", repo.explain(r))
        subjects = repo.git("log", "--format=%s", "main..task/T1-demo")
        self.assertIn("revert(T1)", subjects)
        self.assertEqual(repo.show("task/T1-demo", path), TEST_FILE.rstrip("\n"))
        self.assertIn("audit", repo.report().lower())

    def test_audit_reverts_skip(self):
        repo = self.repo("sed -i 's/^it(\"two\"/it.skip(\"two\"/' src/m.test.ts\ngit commit -qam 'test(T1): repair two'\n")

        r = repo.run()

        self.assert_reverted(repo, r, "src/m.test.ts")

    def test_audit_reverts_removed_expect(self):
        repo = self.repo("sed -i '/expect(2)/d' src/m.test.ts\ngit commit -qam 'test(T1): repair two'\n")

        r = repo.run()

        self.assert_reverted(repo, r, "src/m.test.ts")

    def test_audit_reverts_regression_change(self):
        repo = self.repo("echo '// note' >> tests/regressions/R1-x.test.ts\ngit commit -qam 'test(T1): repair r1'\n")

        r = repo.run()

        self.assert_reverted(repo, r, "tests/regressions/R1-x.test.ts")

    def test_audit_accepts_new_regression_test(self):
        path = "tests/regressions/T1-new.test.ts"
        repo = self.repo(
            f"cp src/m.test.ts {path}\ngit add {path}\ngit commit -qm 'test(T1): add regression test'\n"
            f"sed -i 's/toBe(2)/toBe(3)/' {path}\ngit commit -qam 'test(T1): repair regression assertion'\n"
        )

        r = repo.run()

        self.assertEqual(repo.state().get("status"), "review", repo.explain(r))
        self.assertNotIn("revert(T1)", repo.git("log", "--format=%s", "main..task/T1-demo"))
        self.assertIn("toBe(3)", repo.show("task/T1-demo", path))

    def test_audit_reverts_regression_delete(self):
        repo = self.repo("git rm -q tests/regressions/R1-x.test.ts\ngit commit -qm 'test(T1): repair r1'\n")

        r = repo.run()

        self.assert_reverted(repo, r, "tests/regressions/R1-x.test.ts")

    def test_audit_reverts_regression_rename(self):
        repo = self.repo(
            "git mv tests/regressions/R1-x.test.ts tests/regressions/R1-y.test.ts\ngit commit -qm 'test(T1): repair r1'\n"
        )

        r = repo.run()

        self.assert_reverted(repo, r, "tests/regressions/R1-x.test.ts")

    def test_audit_reports_changed_expected_value(self):
        repo = self.repo("sed -i 's/toBe(2)/toBe(3)/' src/m.test.ts\ngit commit -qam 'test(T1): repair two'\n")

        r = repo.run()

        self.assertEqual(repo.state().get("status"), "review", repo.explain(r))
        self.assertNotIn("revert(T1)", repo.git("log", "--format=%s", "main..task/T1-demo"))
        report = repo.report()
        self.assertIn("Test changes to review", report)
        self.assertIn("toBe(3)", report)


# --- AC-8: the repair status ------------------------------------------------


class RepairTest(unittest.TestCase):
    def test_repair_status_opens_spec_model_session(self):
        repo = Repo(self, queue=SPLIT)
        repo.session(1, SPEC_START + "git commit -q --allow-empty -m 'test(T1): tests'\n" + status("spec-done", "ok"))
        repo.session(2, ON_BRANCH + status("repair", "test two contradicts AC-1"))
        repo.session(
            3,
            ON_BRANCH + "echo '- TEST UPHELD: two' >> 'docs/tasks/T1 Demo.md'\ngit commit -qam 'docs(T1): keep test two'\n"
            + status("step-done", "decided"),
        )
        repo.session(4, ON_BRANCH + "git commit -q --allow-empty -m 'feat(T1): behaviour'\n" + status("review", "done"))

        r = repo.run()

        self.assertEqual(repo.state().get("status"), "review", repo.explain(r))
        s = repo.sessions()
        self.assertEqual([x["model"] for x in s], ["opus", "sonnet", "opus", "sonnet"])
        self.assertIn("test two contradicts AC-1", s[2]["prompt"])

    def test_repair_rounds_are_capped(self):
        repo = Repo(self, queue=SPLIT)
        repo.session(1, SPEC_START + "git commit -q --allow-empty -m 'test(T1): tests'\n" + status("spec-done", "ok"))
        repo.session(
            "default",
            ON_BRANCH + 'if [ "$(git log -1 --format=%s)" = "docs(T1): decide $((SESSION - 1))" ] || [ "$SESSION" = 2 ]; then\n'
            + "  " + status("repair", "test two is wrong")
            + "else\n"
            + "  echo \"- TEST UPHELD $SESSION\" >> 'docs/tasks/T1 Demo.md'; git commit -qam \"docs(T1): decide $SESSION\"\n"
            + "  " + status("step-done", "decided")
            + "fi\n",
        )

        r = repo.run()

        self.assertEqual(repo.state().get("status"), "blocked-owner", repo.explain(r))
        self.assertEqual([x["model"] for x in repo.sessions()], ["opus", "sonnet", "opus", "sonnet", "opus", "sonnet"])


# --- AC-9: two reasons to block ---------------------------------------------


class BlockTest(unittest.TestCase):
    def test_status_blocked_env_is_recorded(self):
        repo = Repo(self)
        repo.session(1, status("blocked-env", "playwright browsers missing", "run npx playwright install"))

        r = repo.run()

        st = repo.state()
        self.assertEqual(st.get("status"), "blocked-env", repo.explain(r))
        self.assertIn("playwright browsers missing", st["note"])

    def test_red_gates_at_review_reopen_a_session(self):
        repo = Repo(self)
        repo.session(1, "git switch -q -c task/T1-demo\ngit commit -q --allow-empty -m 'feat(T1): x'\n" + status("review", "done"))
        repo.session(2, ON_BRANCH + "echo ok > ok.txt; git add ok.txt; git commit -qm 'fix(T1): gates'\n" + status("review", "done"))

        r = repo.run(BATCH_VERIFY="test -f ok.txt")

        self.assertEqual(repo.state().get("status"), "review", repo.explain(r))
        s = repo.sessions()
        self.assertEqual(len(s), 2)
        self.assertIn("T1-verify.log", s[1]["prompt"])

    def test_dependent_of_blocked_task_is_skipped(self):
        repo = Repo(self, queue="T1 main\nT2 after:T1", tasks=("T1", "T2"), deps={"T2": "T1"})
        repo.session(1, status("blocked-owner", "which layout?", "answer in the plan"))

        r = repo.run()

        self.assertEqual(repo.state("T1").get("status"), "blocked-owner", repo.explain(r))
        self.assertEqual(repo.state("T2").get("status"), "skipped")
        self.assertIn("blocked-owner", repo.state("T2")["note"])


# --- AC-10: the agy gate ----------------------------------------------------


class AgyGateTest(unittest.TestCase):
    def gate(self, repo, name, args, **extra_env):
        event = {"conversationId": "c1", "toolCall": {"name": name, "args": args}}
        env = repo.env(BATCH_TASK_ID="T1", BATCH_ROOT=str(repo.root), **extra_env)
        r = subprocess.run(
            ["python3", str(SKILL / "agy-gate.py")],
            input=json.dumps(event),
            cwd=repo.root,
            env=env,
            capture_output=True,
            text=True,
            timeout=30,
        )
        return json.loads(r.stdout)

    def test_agy_gate_wraps_command_in_sandbox(self):
        repo = Repo(self)

        out = self.gate(repo, "run_command", {"CommandLine": 'echo "$BATCH_SANDBOX" > .batch/out/flag', "Cwd": str(repo.root)})

        self.assertEqual(out["decision"], "allow")
        self.assertTrue(out["overwrite"]["BypassSandbox"])
        line = out["overwrite"]["CommandLine"]
        self.assertIn("sandbox.sh", line)
        subprocess.run(["bash", "-c", line], cwd=repo.root, env=repo.env(), check=True, timeout=60)
        self.assertEqual((repo.root / ".batch/out/flag").read_text().strip(), "1")

    def test_agy_gate_denies_push(self):
        repo = Repo(self)

        for cmd in ("git push origin main", "git status && git push", "git -C . push origin main"):
            self.assertEqual(self.gate(repo, "run_command", {"CommandLine": cmd})["decision"], "deny", cmd)
        self.assertEqual(self.gate(repo, "run_command", {"CommandLine": "git stash pop"})["decision"], "allow")

    def test_agy_gate_denies_quoted_push(self):
        repo = Repo(self)

        out = self.gate(repo, "run_command", {"CommandLine": "bash -c 'git push origin main'"})

        self.assertEqual(out["decision"], "deny")

    def test_agy_gate_denies_runner_file_write(self):
        repo = Repo(self)

        def decide(path):
            return self.gate(repo, "write_to_file", {"TargetFile": path, "CodeContent": "x"})["decision"]

        self.assertEqual(decide(".batch/state/T1"), "deny")
        self.assertEqual(decide(".batch/queue"), "deny")
        self.assertEqual(decide(".git/hooks/pre-commit"), "deny")
        self.assertEqual(decide(".git/config"), "deny")
        self.assertEqual(decide(str(repo.home / "x")), "deny")
        self.assertEqual(decide(".batch/out/T1.status"), "allow")
        self.assertEqual(decide("src/a.ts"), "allow")

    def test_agy_gate_denies_polling_sleep_commands(self):
        repo = Repo(self)

        for cmd in (
            "sleep 5",
            "sleep 8.5",
            'node -e "setTimeout(() => {}, 8500)"',
            "node -e 'setTimeout(() => {}, 5000)'",
            'python3 -c "import time; time.sleep(5)"',
        ):
            out = self.gate(repo, "run_command", {"CommandLine": cmd})
            self.assertEqual(out["decision"], "deny", cmd)
            self.assertIn("manage_task", out.get("reason", ""), cmd)

        for cmd in (
            'node -e "console.log(1)"',
            "npx vitest run src/foo.test.ts",
            "git status",
        ):
            self.assertEqual(self.gate(repo, "run_command", {"CommandLine": cmd})["decision"], "allow", cmd)

    def test_agy_gate_paces_manage_task_status_calls(self):
        repo = Repo(self)

        t0 = time.monotonic()
        out = self.gate(repo, "manage_task", {"Action": "status", "TaskId": "t1"}, BATCH_POLL_PACE_SECONDS="0.25")
        elapsed_status = time.monotonic() - t0
        self.assertEqual(out["decision"], "allow")
        self.assertGreaterEqual(elapsed_status, 0.2)

        t1 = time.monotonic()
        out_list = self.gate(repo, "manage_task", {"Action": "list"}, BATCH_POLL_PACE_SECONDS="0.25")
        elapsed_list = time.monotonic() - t1
        self.assertEqual(out_list["decision"], "allow")
        self.assertLess(elapsed_list, 0.2)

    def test_install_agy_sets_hook_timeout_above_poll_pace(self):
        repo = Repo(self, queue="T1 main agent=agy model=gemini-4-hydrogen-high")

        repo.batch("check")
        hooks = json.loads((repo.root / ".agents/hooks.json").read_text())
        timeout = hooks["batch-gate"]["PreToolUse"][0]["hooks"][0]["timeout"]
        self.assertGreaterEqual(timeout, 60)

    def test_agy_gate_default_poll_pace_is_25s_and_caps_at_50s(self):
        import importlib.util

        spec = importlib.util.spec_from_file_location("agy_gate_mod", SKILL / "agy-gate.py")
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)

        prev = os.environ.pop("BATCH_POLL_PACE_SECONDS", None)
        try:
            self.assertEqual(mod.poll_pace_seconds(), 25.0)
            os.environ["BATCH_POLL_PACE_SECONDS"] = "120"
            self.assertEqual(mod.poll_pace_seconds(), 50.0)
        finally:
            if prev is None:
                os.environ.pop("BATCH_POLL_PACE_SECONDS", None)
            else:
                os.environ["BATCH_POLL_PACE_SECONDS"] = prev


# --- AC-12: the permission prompt tool -------------------------------------


class ApproveToolTest(unittest.TestCase):
    def ask(self, repo, *commands):
        """Answers of approve.py (MCP over stdio) to one prompt per command."""
        msgs = [
            {"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 1, "method": "tools/list"},
        ]
        for i, cmd in enumerate(commands):
            msgs.append(
                {
                    "jsonrpc": "2.0",
                    "id": 10 + i,
                    "method": "tools/call",
                    "params": {"name": "approve", "arguments": {"tool_name": "Bash", "input": {"command": cmd}, "tool_use_id": f"t{i}"}},
                }
            )
        r = subprocess.run(
            ["python3", str(SKILL / "approve.py")],
            input="".join(json.dumps(m) + "\n" for m in msgs),
            cwd=repo.root,
            env=repo.env(BATCH_TASK_ID="T1"),
            capture_output=True,
            text=True,
            timeout=30,
        )
        replies = {m["id"]: m for m in map(json.loads, r.stdout.splitlines())}
        self.assertEqual([t["name"] for t in replies[1]["result"]["tools"]], ["approve"], r.stderr)
        return [json.loads(replies[10 + i]["result"]["content"][0]["text"]) for i in range(len(commands))]

    def test_approve_tool_allows_commands_outside_the_deny_list(self):
        repo = Repo(self)
        cmds = ["sed -i s/hi/ho/ b.txt", "node -e 'console.log(1)'", "env FOO=1 true", "bash -n -c 'true'"]

        answers = self.ask(repo, *cmds)

        self.assertEqual([a["behavior"] for a in answers], ["allow"] * 4)
        self.assertEqual([a["updatedInput"]["command"] for a in answers], cmds)
        log = (repo.root / ".batch/out/T1-approvals.jsonl").read_text().splitlines()
        self.assertEqual(len(log), 4)

    def test_approve_tool_denies_quoted_push(self):
        repo = Repo(self)

        answers = self.ask(repo, "bash -c 'git push origin main'", "sh -c \"git tag v1\"")

        self.assertEqual([a["behavior"] for a in answers], ["deny", "deny"])
        self.assertIn("deny rule", answers[0]["message"])


# --- AC-11: check -----------------------------------------------------------


class CheckTest(unittest.TestCase):
    def test_check_fails_without_bwrap(self):
        repo = Repo(self)

        r = repo.batch("check", BWRAP_BIN="/nonexistent/bwrap")

        self.assertNotEqual(r.returncode, 0)
        self.assertRegex(r.stdout, r"FAIL.*bwrap")

    def test_check_rejects_unknown_verify_option(self):
        repo = Repo(self, queue="T1 main verify=bogus")

        r = repo.batch("check")

        self.assertNotEqual(r.returncode, 0)
        self.assertRegex(r.stdout, r"FAIL.*verify")


# --- ADR-0003: verify=full, changed-only spec gate, phase sessions ----------


class FastBatchTest(unittest.TestCase):
    def test_verify_full_uses_full_gate_and_normal_uses_fast_gate(self):
        repo = Repo(self, tasks=("T1", "T2"), queue="T1 main\nT2 main verify=full")
        repo.session(
            1,
            "git switch -q -c task/T1-demo main\n"
            "echo ok > fast.txt; git add fast.txt; git commit -qm 'feat(T1): fast'\n"
            + status("review", "done"),
        )
        repo.session(
            2,
            "git switch -q -c task/T2-demo main\n"
            "echo ok > full.txt; git add full.txt; git commit -qm 'feat(T2): full'\n"
            "printf 'review\\ndone\\n' > .batch/out/T2.status\n",
        )

        r = repo.run(BATCH_VERIFY="test -f fast.txt", BATCH_VERIFY_FULL="test -f full.txt")

        self.assertEqual(repo.state("T1").get("status"), "review", repo.explain(r))
        self.assertEqual(repo.state("T2").get("status"), "review", repo.explain(r))
        s = repo.sessions()
        self.assertEqual(len(s), 2)
        self.assertNotIn("verify=full", s[0]["prompt"])
        self.assertIn("verify=full", s[1]["prompt"])

    def test_default_verify_commands_avoid_running_vitest_twice(self):
        script = (SKILL / "batch.sh").read_text()
        self.assertIn("VERIFY=${BATCH_VERIFY:-scripts/check.sh}", script)
        self.assertIn("VERIFY_FULL=${BATCH_VERIFY_FULL:-scripts/check.sh && scripts/e2e.sh && bash scripts/coverage.sh}", script)

    def test_spec_gate_defaults_to_changed_base(self):
        script = (SKILL / "batch.sh").read_text()
        self.assertIn("--changed {base}", script)

    def test_phase_mode_is_default_and_groups_steps_per_phase(self):
        repo = Repo(self, queue="T1 main")
        repo.session(
            1,
            "git switch -q -c task/T1-demo\ngit commit -q --allow-empty -m 'feat(T1): done'\n"
            + status("review", "done"),
        )

        r = repo.run()

        self.assertEqual(repo.state().get("status"), "review", repo.explain(r))
        prompt = repo.sessions()[0]["prompt"]
        self.assertIn("One phase per session", prompt)
        self.assertNotIn("One step per session:", prompt)

    def test_step_mode_override_preserves_one_step_per_session(self):
        repo = Repo(self, queue="T1 main")
        repo.session(
            1,
            "git switch -q -c task/T1-demo\ngit commit -q --allow-empty -m 'feat(T1): done'\n"
            + status("review", "done"),
        )

        r = repo.run(BATCH_STEP_MODE="step")

        self.assertEqual(repo.state().get("status"), "review", repo.explain(r))
        prompt = repo.sessions()[0]["prompt"]
        self.assertIn("One step per session:", prompt)


# --- Graceful stop ----------------------------------------------------------


class StopTest(unittest.TestCase):
    def _run_and_stop_during_step1(self, repo, *stop_args):
        """Run `batch.sh run`, wait for step 1 to signal, call `batch.sh stop ...`, then release step 1."""
        result = {}

        def runner():
            result["r"] = repo.batch("run")

        thread = threading.Thread(target=runner, daemon=True)
        thread.start()
        started = repo.root / ".batch/out/step1-started"
        deadline = time.monotonic() + 20
        while not started.exists() and time.monotonic() < deadline:
            time.sleep(0.05)
        self.assertTrue(started.exists(), "step 1 never started")
        stop_r = repo.batch("stop", *stop_args)
        self.assertEqual(stop_r.returncode, 0, stop_r.stdout + stop_r.stderr)
        (repo.root / ".batch/out/go").write_text("ok\n")
        thread.join(timeout=30)
        self.assertFalse(thread.is_alive(), "batch.sh run did not finish")
        return result["r"]

    def test_stop_after_task_finishes_current_and_leaves_next_pending(self):
        repo = Repo(self, tasks=("T1", "T2"), queue="T1 main\nT2 after:T1")
        repo.session(
            1,
            """
            touch .batch/out/step1-started
            while [ ! -f .batch/out/go ]; do sleep 0.05; done
            git switch -c task/T1-demo main
            echo a > src/a.ts && git add src/a.ts && git commit -m 'feat(T1): step 1'
            printf 'step-done\\nstep 1\\n' > .batch/out/T1.status
            """,
        )
        repo.session(
            2,
            """
            echo b > src/b.ts && git add src/b.ts && git commit -m 'feat(T1): step 2'
            printf 'review\\nall done\\n' > .batch/out/T1.status
            """,
        )

        r = self._run_and_stop_during_step1(repo)

        self.assertEqual(r.returncode, 0, repo.explain(r))
        self.assertEqual(repo.state("T1").get("status"), "review", repo.explain(r))
        self.assertEqual(repo.state("T2"), {}, repo.explain(r))
        self.assertFalse((repo.root / ".batch/stop").exists())

    def test_stop_after_step_stops_between_steps_and_resume_finishes(self):
        repo = Repo(self, tasks=("T1",), queue="T1 main")
        repo.session(
            1,
            """
            touch .batch/out/step1-started
            while [ ! -f .batch/out/go ]; do sleep 0.05; done
            git switch -c task/T1-demo main
            echo a > src/a.ts && git add src/a.ts && git commit -m 'feat(T1): step 1'
            printf 'step-done\\nstep 1\\n' > .batch/out/T1.status
            """,
        )
        repo.session(
            2,
            """
            echo b > src/b.ts && git add src/b.ts && git commit -m 'feat(T1): step 2'
            printf 'review\\nall done\\n' > .batch/out/T1.status
            """,
        )

        r1 = self._run_and_stop_during_step1(repo, "--after-step")

        self.assertEqual(r1.returncode, 0, repo.explain(r1))
        self.assertEqual(repo.state("T1").get("status"), "running", repo.explain(r1))
        self.assertEqual(len(repo.sessions()), 1)
        self.assertFalse((repo.root / ".batch/stop").exists())

        r2 = repo.batch("run")
        self.assertEqual(r2.returncode, 0, repo.explain(r2))
        self.assertEqual(repo.state("T1").get("status"), "review", repo.explain(r2))
        self.assertEqual(len(repo.sessions()), 2)

    def test_stop_clear_and_status_reports_pending_stop(self):
        repo = Repo(self, tasks=("T1",), queue="T1 main")

        r = repo.batch("stop")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual((repo.root / ".batch/stop").read_text().strip(), "after-task")

        st = repo.batch("status")
        self.assertIn("stop requested: after-task", st.stdout)

        r_clear = repo.batch("stop", "--clear")
        self.assertEqual(r_clear.returncode, 0, r_clear.stdout + r_clear.stderr)
        self.assertFalse((repo.root / ".batch/stop").exists())


class NotifyTest(unittest.TestCase):
    def test_notify_on_review_and_batch_finished(self):
        repo = Repo(self, tasks=("T1",), queue="T1 main")
        nenv = repo.enable_fake_notify()
        repo.session(
            1,
            SPEC_START + status("review", "all green"),
        )

        r = repo.run(**nenv)

        self.assertEqual(r.returncode, 0, repo.explain(r))
        notes = repo.notifications()
        self.assertEqual(len(notes), 2, notes)
        self.assertEqual(notes[0]["urgency"], "normal")
        self.assertIn("T1", notes[0]["title"])
        self.assertIn("review", notes[0]["title"])
        self.assertIn("all green", notes[0]["body"])
        self.assertEqual(notes[1]["urgency"], "critical")
        self.assertIn("Batch finalizado", notes[1]["title"])
        self.assertIn("1 pronta", notes[1]["body"])

    def test_notify_critical_on_blocked_task_and_skipped_dependent(self):
        repo = Repo(self, tasks=("T1", "T2"), queue="T1 main\nT2 after:T1")
        nenv = repo.enable_fake_notify()
        repo.session(1, status("blocked-owner", "need decision on API"))

        r = repo.run(**nenv)

        self.assertEqual(r.returncode, 0, repo.explain(r))
        notes = repo.notifications()
        self.assertEqual(len(notes), 3, notes)
        self.assertEqual(notes[0]["urgency"], "critical")
        self.assertIn("T1", notes[0]["title"])
        self.assertIn("blocked-owner", notes[0]["title"])
        self.assertIn("need decision on API", notes[0]["body"])
        self.assertEqual(notes[1]["urgency"], "normal")
        self.assertIn("T2", notes[1]["title"])
        self.assertIn("skipped", notes[1]["title"])
        self.assertEqual(notes[2]["urgency"], "critical")
        self.assertIn("Batch finalizado", notes[2]["title"])
        self.assertIn("pend", notes[2]["title"].lower() + " " + notes[2]["body"].lower())

    def test_notify_critical_on_failed_task(self):
        repo = Repo(self, tasks=("T1",), queue="T1 main")
        nenv = repo.enable_fake_notify()
        repo.session(1, "true\n")

        r = repo.run(BATCH_MAX_ATTEMPTS="1", **nenv)

        self.assertEqual(r.returncode, 0, repo.explain(r))
        notes = repo.notifications()
        self.assertEqual(len(notes), 2, notes)
        self.assertEqual(notes[0]["urgency"], "critical")
        self.assertIn("T1", notes[0]["title"])
        self.assertIn("failed", notes[0]["title"])
        self.assertEqual(notes[1]["urgency"], "critical")
        self.assertIn("Batch finalizado", notes[1]["title"])

    def test_notify_critical_on_unexpected_stop_and_normal_on_graceful_stop(self):
        repo = Repo(self, tasks=("T1",), queue="T1 main")
        nenv = repo.enable_fake_notify()
        repo.session(
            1,
            """
            touch .batch/out/step1-started
            while [ ! -f .batch/out/go ]; do sleep 0.05; done
            git switch -c task/T1-demo main
            echo a > src/a.ts && git add src/a.ts && git commit -m 'feat(T1): step 1'
            printf 'step-done\\nstep 1\\n' > .batch/out/T1.status
            """,
        )
        result = {}
        thread = threading.Thread(target=lambda: result.setdefault("r", repo.run(**nenv)))
        thread.start()
        started = repo.root / ".batch/out/step1-started"
        deadline = time.monotonic() + 20
        while not started.exists() and time.monotonic() < deadline:
            time.sleep(0.05)
        self.assertTrue(started.exists(), "step 1 never started")
        repo.batch("stop", "--after-step")
        (repo.root / ".batch/out/go").write_text("ok\n")
        thread.join(timeout=30)
        self.assertEqual(result["r"].returncode, 0, repo.explain(result["r"]))

        notes_stop = repo.notifications()
        self.assertEqual(len(notes_stop), 1, notes_stop)
        self.assertEqual(notes_stop[0]["urgency"], "normal")
        self.assertIn("Batch pausado", notes_stop[0]["title"])

        # Now simulate an unexpected stop (disk below threshold while running)
        repo.notify_log.unlink()
        r_err = repo.run(BATCH_MIN_FREE_GB="999999999", **nenv)
        self.assertNotEqual(r_err.returncode, 0)
        notes_err = repo.notifications()
        self.assertEqual(len(notes_err), 1, notes_err)
        self.assertEqual(notes_err[0]["urgency"], "critical")
        self.assertIn("Batch parou", notes_err[0]["title"])

    def test_check_reports_notify_status_and_missing_binary_does_not_fail(self):
        repo = Repo(self, tasks=("T1",), queue="T1 main")
        repo.session(1, SPEC_START + status("review", "ok"))

        chk = repo.batch("check", BATCH_NOTIFY="on", BATCH_NOTIFY_BIN="/nonexistent/notify-send")
        self.assertEqual(chk.returncode, 0, chk.stdout + chk.stderr)
        self.assertIn("WARN", chk.stdout)
        self.assertIn("notifications", chk.stdout)

        r = repo.run(BATCH_NOTIFY="on", BATCH_NOTIFY_BIN="/nonexistent/notify-send")
        self.assertEqual(r.returncode, 0, repo.explain(r))

    def test_notify_disabled_with_off_flag(self):
        repo = Repo(self, tasks=("T1",), queue="T1 main")
        nenv = repo.enable_fake_notify()
        nenv["BATCH_NOTIFY"] = "off"
        repo.session(1, SPEC_START + status("review", "ok"))

        r = repo.run(**nenv)

        self.assertEqual(r.returncode, 0, repo.explain(r))
        self.assertEqual(repo.notifications(), [])


# --- T207: the independent evaluator and the event log ------------------------

NOTE_AC = "echo '- **AC-1** — works' >> 'docs/tasks/T1 Demo.md'\n"
TASK = SPEC_START.replace('echo "- spec', NOTE_AC + 'echo "- spec') + status("review", "done")
PASS = {"verdict": "pass", "criteria": [{"id": "AC-1", "result": "pass", "evidence": "ran it: ok"}], "findings": []}
FAIL = {
    "verdict": "fail",
    "criteria": [{"id": "AC-1", "result": "fail", "evidence": "ran it: wrong"}],
    "findings": [{"severity": "blocker", "claim": "AC-1 broken", "command": "./x", "observed": "boom"}],
}


def verdict(v):
    return f"cat > .batch/out/T1.verdict.json <<'J'\n{json.dumps(v)}\nJ\n"


class EvaluatorTest(unittest.TestCase):
    def events(self, repo):
        return [json.loads(x) for x in (repo.root / ".batch/events.jsonl").read_text().splitlines()]

    def test_pass_ends_in_review_and_is_logged(self):
        repo = Repo(self)
        repo.session(1, TASK)
        repo.session(2, verdict(PASS))

        r = repo.run(BATCH_EVAL="on")

        self.assertEqual(repo.state()["status"], "review", repo.explain(r))
        self.assertEqual([s["model"] for s in repo.sessions()], ["sonnet", "opus"])
        kinds = [(e["kind"], e["result"]) for e in self.events(repo)]
        self.assertEqual(kinds, [("session", "start"), ("gate", "green"), ("evaluation", "pass"), ("finish", "review")])
        self.assertEqual(self.events(repo)[1]["sha"], repo.git("rev-parse", "task/T1-demo"))
        self.assertIn("1/1 criteria", repo.report())

    def test_fail_goes_back_with_the_finding(self):
        repo = Repo(self)
        repo.session(1, TASK)
        repo.session(2, verdict(FAIL))
        repo.session(3, ON_BRANCH + "echo fix > fix.txt; git add fix.txt; git commit -qm 'fix(T1): x'\n" + status("review", "fixed"))
        repo.session(4, verdict(PASS))

        r = repo.run(BATCH_EVAL="on")

        self.assertEqual(repo.state()["status"], "review", repo.explain(r))
        self.assertIn("AC-1 broken", repo.sessions()[2]["prompt"])
        self.assertEqual(repo.state()["note"], "fixed")

    def test_contested_after_the_last_round(self):
        repo = Repo(self)
        repo.session(1, TASK)
        repo.session(2, verdict(FAIL))
        repo.session(3, ON_BRANCH + status("review", "rebutted"))
        repo.session(4, verdict(FAIL))

        r = repo.run(BATCH_EVAL="on", BATCH_EVAL_ROUNDS="1")

        self.assertEqual(repo.state()["status"], "review", repo.explain(r))
        self.assertIn("CONTESTED", repo.state()["note"])

    def test_unproven_verdicts_are_not_used(self):
        bad = [
            {**FAIL, "findings": [{"severity": "blocker", "claim": "ugly"}]},
            {**PASS, "criteria": []},
        ]
        repo = Repo(self)
        repo.session(1, TASK)
        repo.session(2, verdict(bad[0]))
        repo.session(3, verdict(bad[1]))

        r = repo.run(BATCH_EVAL="on")

        self.assertEqual(repo.state()["status"], "review", repo.explain(r))
        self.assertIn("NOT EVALUATED (AC-1 is not judged)", repo.state()["note"])

    def test_evaluator_cannot_change_the_branch(self):
        repo = Repo(self)
        repo.session(1, TASK)
        repo.session(2, "git switch -q task/T1-demo; echo x > x.txt; git add x.txt; git commit -qm x; echo y > y.txt\n" + verdict(PASS))

        r = repo.run(BATCH_EVAL="on")

        self.assertEqual(repo.state()["status"], "review", repo.explain(r))
        self.assertEqual(repo.git("log", "-1", "--format=%s", "task/T1-demo"), "docs(T1): spec")
        self.assertEqual(repo.git("status", "--porcelain"), "")

    def test_queue_line_turns_it_off(self):
        repo = Repo(self, queue="T1 main eval=off")
        repo.session(1, TASK)

        repo.run(BATCH_EVAL="on")

        self.assertEqual(len(repo.sessions()), 1)
        self.assertEqual(repo.state()["status"], "review")

    def test_a_skip_added_by_an_unsplit_task_is_refused(self):
        repo = Repo(self)
        add = "mkdir -p tests; echo 'it.skip(\"a\", () => {});' > tests/a.test.ts; git add tests; git commit -qm 'test(T1): a'\n"
        repo.session(1, SPEC_START + add + status("review", "done"))
        repo.session(2, ON_BRANCH + "git rm -q tests/a.test.ts; git commit -qm 'test(T1): b'\n" + status("review", "clean"))

        r = repo.run()

        self.assertEqual(repo.state()["note"], "clean", repo.explain(r))
        self.assertIn("skipped or focused", repo.sessions()[1]["prompt"])


class RustDefaultsTest(unittest.TestCase):
    UNSET = dict.fromkeys(("BATCH_TEST_FILES", "BATCH_TEST_COUNT", "BATCH_TEST_SKIP", "BATCH_TEST_FROZEN", "BATCH_TEST_EXPECT"))

    OLD = "mod tests {\\n    #[test]\\n    #[ignore = \"slow\"]\\n    fn a() { assert!(true); }\\n}\\n"

    def moved(self, lines):
        """A branch that moves the ignored test `a` of src/a.rs to src/a/tests.rs, whose content is `lines`."""
        repo = Repo(self)
        (repo.root / "src").mkdir()
        (repo.root / "src/a.rs").write_text(self.OLD.replace("\\n", "\n"))
        repo.git("add", "src")
        repo.git("commit", "-qm", "feat: a")
        repo.session(1, SPEC_START + "mkdir -p src/a; echo 'mod tests;' > src/a.rs; "
                     f"printf '{lines}' > src/a/tests.rs; git add src; git commit -qm 'test(T1): move'\n" + status("review", "moved"))
        repo.session(2, status("blocked-owner", "stop here"))
        return repo, repo.run(**self.UNSET)

    def test_an_ignored_rust_test_that_only_moved_is_accepted(self):
        repo, r = self.moved("#[test]\\n#[ignore = \"slow\"]\\nfn a() { assert!(true); }\\n")

        self.assertEqual(repo.state()["note"], "moved", repo.explain(r))
        self.assertEqual(len(repo.sessions()), 1)

    def test_a_test_ignored_while_others_move_is_refused(self):
        repo, r = self.moved("#[test]\\n#[ignore = \"slow\"]\\nfn a() { assert!(true); }\\n#[test]\\n#[ignore = \"slow\"]\\nfn b() { assert!(true); }\\n")

        self.assertIn("skipped or focused", repo.sessions()[1]["prompt"], repo.explain(r))

    def test_an_ignore_that_changes_test_is_refused(self):
        repo, r = self.moved("#[test]\\nfn a() { assert!(true); }\\n#[test]\\n#[ignore = \"slow\"]\\nfn b() { assert!(true); }\\n")

        self.assertIn("skipped or focused", repo.sessions()[1]["prompt"], repo.explain(r))

    def test_an_ignored_rust_test_is_refused(self):
        repo = Repo(self)
        add = "mkdir -p src; printf '#[test]\\n#[ignore]\\nfn a() { assert!(true); }\\n' > src/a.rs; git add src; git commit -qm 'test(T1): a'\n"
        repo.session(1, SPEC_START + add + status("review", "done"))
        repo.session(2, ON_BRANCH + "git rm -q src/a.rs; git commit -qm 'test(T1): b'\n" + status("review", "clean"))

        r = repo.run(**self.UNSET)

        self.assertEqual(repo.state()["note"], "clean", repo.explain(r))
        self.assertIn("#[ignore]", repo.sessions()[1]["prompt"])


if __name__ == "__main__":
    unittest.main()
