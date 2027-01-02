#!/usr/bin/env python3
"""Spec gate on a JUnit report (skill batch-tasks, ADR-T81-2).

Usage: junit-check.py REPORT.xml BAD_REGEX [CHANGED_TEST_FILE…]

At the end of a split task's spec phase, new tests must fail only because
the behaviour is missing (an assertion, the `todo` of the models, an
element not on the screen), never because the test can never pass. So:

- a test in a file the spec did not change (not in CHANGED_TEST_FILE) must
  pass: the tests that already existed stay green;
- no failing test may match BAD_REGEX (checked against "<type>: <message>"
  and the failure text): `document is not defined`, a missing module, a
  syntax error, `is not a function`…

Works with vitest (`--reporter=junit`: classname is the file path) and
pytest (`--junitxml`: classname is the dotted module, or the file for a
collection error). Prints one line per violation; exit 1 if any, 2 if the
report cannot be read.
"""

import re
import sys
import xml.etree.ElementTree as ET


def norm(path):
    """`src/a.test.ts` and `tests.test_a` → comparable dotted stems."""
    path = re.sub(r"\.(test|spec|prop\.test)\.[cm]?[jt]sx?$|\.[cm]?[jt]sx?$|\.py$", "", path.strip())
    return re.sub(r"[/\\]+", ".", path).strip(".")


def in_changed(case, changed):
    names = {norm(case.get("classname", "")), norm(case.get("file", "")), norm(case.get("name", ""))}
    for path in changed:
        p = norm(path)
        if p and any(n == p or n.startswith(p + ".") for n in names if n):
            return True
    return False


def main(argv):
    if len(argv) < 3:
        print(__doc__.strip().splitlines()[2])
        return 2
    report, bad = argv[1], re.compile(argv[2]) if argv[2] else None
    changed = [p for p in argv[3:] if p]
    try:
        root = ET.parse(report).getroot()
    except (OSError, ET.ParseError) as e:
        print(f"no readable JUnit report at {report}: {e}")
        return 2
    problems, total = [], 0
    for case in root.iter("testcase"):
        total += 1
        failure = case.find("failure")
        if failure is None:
            failure = case.find("error")
        if failure is None:
            continue
        where = f"{case.get('classname') or case.get('file') or '?'} › {case.get('name', '?')}"
        text = f"{failure.get('type', '')}: {failure.get('message', '')}\n{failure.text or ''}"
        msg = (failure.get("message") or failure.text or "").strip()
        first = msg.splitlines()[0] if msg else ""
        if not in_changed(case, changed):
            problems.append(f"existing test fails (the spec did not change its file): {where}: {first[:200]}")
        elif bad and bad.search(text):
            problems.append(f"test can never pass ({bad.search(text).group(0)}): {where}: {first[:200]}")
    if total == 0:
        problems.append("the report has no test cases")
    for p in problems:
        print(p)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
