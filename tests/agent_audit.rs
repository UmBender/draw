//! `scripts/agent-audit.py` (T223): what agent sessions read, search and
//! run, and the context each result added.
//!
//! The fixtures in `tests/files/agent-audit/` are hand-written: a stand-in
//! repository (`repo/`, with the batch runner's logs) and a transcript
//! folder (`project/`). `@REPO@` in them is replaced by the copy's
//! repository path. The token figures below are worked out by hand from
//! the `usage` of each API message.

#![allow(clippy::expect_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const SESSION_A: &str = "aaaaaaaa-0000-4000-8000-000000000001";
const SESSION_B: &str = "bbbbbbbb-0000-4000-8000-000000000002";
const SESSION_C: &str = "cccccccc-0000-4000-8000-000000000003";

/// A copy of the fixtures in a fresh temporary folder.
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "draw-agent-audit-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/agent-audit");
        let repo = root.join("repo");
        // The fixtures are JSON: a Windows path needs its `\` escaped.
        let repo_json = repo.display().to_string().replace('\\', "\\\\");
        copy_tree(&source, &root, &repo_json);
        Self { root }
    }

    fn repo(&self) -> PathBuf {
        self.root.join("repo")
    }

    fn project(&self) -> PathBuf {
        self.root.join("project")
    }

    fn out(&self) -> PathBuf {
        self.root.join("out")
    }

    /// Runs the script on the fixture; `None` when `python3` cannot run
    /// (missing, or a stub that only points to an installer).
    fn audit(&self, args: &[&str]) -> Option<Output> {
        let works = Command::new("python3")
            .args(["-c", "import sys; sys.exit(sys.version_info < (3, 8))"])
            .output()
            .is_ok_and(|o| o.status.success());
        if !works {
            eprintln!("python3 not found: skipping");
            return None;
        }
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/agent-audit.py");
        let result = Command::new("python3")
            .arg(script)
            .arg("--repo")
            .arg(self.repo())
            .arg("--project")
            .arg(self.project())
            .arg("--out")
            .arg(self.out())
            .args(args)
            .output();
        match result {
            Ok(output) => Some(output),
            Err(error) => {
                eprintln!("python3 not found: skipping ({error})");
                None
            }
        }
    }

    /// Runs the script and requires success.
    fn audit_ok(&self, args: &[&str]) -> Option<Output> {
        let output = self.audit(args)?;
        assert!(
            output.status.success(),
            "agent-audit.py failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        Some(output)
    }

    fn events(&self) -> Vec<BTreeMap<String, String>> {
        read_csv(&self.out().join("events.csv"))
    }

    fn sessions(&self) -> Vec<BTreeMap<String, String>> {
        read_csv(&self.out().join("sessions.csv"))
    }

    fn report(&self) -> String {
        fs::read_to_string(self.out().join("report.md")).expect("report.md")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn copy_tree(from: &Path, to: &Path, repo: &str) {
    fs::create_dir_all(to).expect("create fixture folder");
    for entry in fs::read_dir(from).expect("read fixture folder") {
        let entry = entry.expect("fixture entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target, repo);
        } else {
            let text = fs::read_to_string(entry.path()).expect("fixture text");
            fs::write(&target, text.replace("@REPO@", repo)).expect("write fixture");
        }
    }
}

/// Every file under `dir` with its contents, for before/after comparison.
fn snapshot_tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        for entry in fs::read_dir(&next).expect("read folder") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.insert(path.clone(), fs::read(&path).expect("read file"));
            }
        }
    }
    files
}

/// A small CSV reader: comma separated, `"` quoting with `""` escapes.
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            (true, '"') => quoted = false,
            (false, '"') => quoted = true,
            (false, ',') => row.push(std::mem::take(&mut field)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            (_, _) => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn read_csv(path: &Path) -> Vec<BTreeMap<String, String>> {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut rows = parse_csv(&text).into_iter();
    let header = rows.next().expect("CSV header");
    rows.map(|row| header.iter().cloned().zip(row).collect())
        .collect()
}

fn col<'a>(row: &'a BTreeMap<String, String>, name: &str) -> &'a str {
    row.get(name)
        .map_or_else(|| panic!("no column {name} in {row:?}"), String::as_str)
}

fn num(row: &BTreeMap<String, String>, name: &str) -> i64 {
    col(row, name)
        .parse()
        .unwrap_or_else(|_| panic!("{name} is not a number in {row:?}"))
}

fn session_events<'a>(
    events: &'a [BTreeMap<String, String>],
    session: &str,
) -> Vec<&'a BTreeMap<String, String>> {
    events
        .iter()
        .filter(|e| col(e, "session") == session)
        .collect()
}

fn session<'a>(sessions: &'a [BTreeMap<String, String>], id: &str) -> &'a BTreeMap<String, String> {
    sessions
        .iter()
        .find(|s| col(s, "session") == id)
        .unwrap_or_else(|| panic!("no session {id}"))
}

#[test]
fn each_tool_call_is_one_event() {
    // Arrange
    let fx = Fixture::new();
    // Act
    let Some(_) = fx.audit_ok(&[]) else { return };
    let events = fx.events();
    // Assert
    let a = session_events(&events, SESSION_A);
    let tools: Vec<&str> = a.iter().map(|e| col(e, "tool")).collect();
    assert_eq!(tools, ["Read", "Grep", "Bash", "Bash", "Bash", "Read"]);
    assert_eq!(session_events(&events, SESSION_B).len(), 2);
    let read = a[0];
    assert_eq!(col(read, "task"), "T900");
    assert_eq!(col(read, "kind"), "read");
    assert_eq!(col(read, "files"), "notes.md");
    assert_eq!(col(read, "detail"), "lines 1-2 of 3");
    assert_eq!(col(read, "reason"), "Reading the note.");
    let grep = a[1];
    assert_eq!(col(grep, "kind"), "search");
    assert_eq!(col(grep, "files"), "src");
    assert!(col(grep, "detail").contains("'fn main'"), "{grep:?}");
    assert_eq!(col(a[2], "reason"), "Show the note head");
}

#[test]
fn added_tokens_follow_the_context_growth() {
    // Arrange
    let fx = Fixture::new();
    // Act
    let Some(_) = fx.audit_ok(&[]) else { return };
    let events = fx.events();
    let sessions = fx.sessions();
    // Assert: contexts 1010, 1260, 1680, 1800, 1850; outputs 50, 20, 30, 40, 5.
    let a = session_events(&events, SESSION_A);
    let added: Vec<i64> = a.iter().map(|e| num(e, "added_tokens")).collect();
    // t1 = 1260-1010-50; t2/t3 share 1680-1260-20 = 400 as 30:90;
    // t4 = 1800-1680-30; t5 = 1850-1800-40; the subagent's read 600-500-10.
    assert_eq!(added, [200, 100, 300, 90, 10, 90]);
    let contexts: Vec<i64> = a.iter().map(|e| num(e, "context_tokens")).collect();
    assert_eq!(contexts, [1010, 1260, 1260, 1680, 1800, 500]);
    let b = session_events(&events, SESSION_B);
    let added_b: Vec<i64> = b.iter().map(|e| num(e, "added_tokens")).collect();
    assert_eq!(added_b, [31, 9], "750-700-10 = 40 shared as 10:3");
    let s = session(&sessions, SESSION_A);
    assert_eq!(
        num(s, "calls"),
        7,
        "an API message split over two records counts once"
    );
    assert_eq!(num(s, "first_context"), 1010);
    assert_eq!(num(s, "peak_context"), 1850);
    assert_eq!(num(s, "resent"), 8700);
    assert_eq!(num(s, "output"), 160);
}

#[test]
fn sessions_get_task_run_and_cost() {
    // Arrange
    let fx = Fixture::new();
    // Act
    let Some(_) = fx.audit_ok(&[]) else { return };
    let sessions = fx.sessions();
    // Assert
    let a = session(&sessions, SESSION_A);
    assert_eq!(col(a, "task"), "T900");
    assert_eq!(col(a, "run"), "1");
    assert_eq!(col(a, "cost_usd"), "0.5");
    assert_eq!(col(a, "entrypoint"), "sdk-cli");
    assert_eq!(col(a, "model"), "claude-test");
    let b = session(&sessions, SESSION_B);
    assert_eq!(col(b, "task"), "T902", "taken from the first prompt");
    assert_eq!(col(b, "run"), "");
    assert_eq!(col(b, "cost_usd"), "");
}

#[test]
fn shell_lines_are_classified() {
    // Arrange
    let fx = Fixture::new();
    // Act
    let Some(_) = fx.audit_ok(&[]) else { return };
    let events = fx.events();
    let sessions = fx.sessions();
    // Assert
    let a = session_events(&events, SESSION_A);
    let sed = a[2];
    assert_eq!(col(sed, "kind"), "read");
    assert_eq!(col(sed, "files"), "notes.md");
    assert!(col(sed, "detail").contains("1,2p"), "{sed:?}");
    assert_eq!(col(a[3], "kind"), "list", "ls | grep is a listing");
    let grep = session_events(&events, SESSION_B)[1];
    assert_eq!(col(grep, "kind"), "search");
    assert_eq!(col(grep, "files"), "notes.md");
    assert!(
        col(grep, "detail").contains("'x'"),
        "-A3 takes a value: {grep:?}"
    );
    assert_eq!(
        col(session(&sessions, SESSION_A), "commits"),
        "feat(T900): add the thing"
    );
}

#[test]
fn subagents_count_in_their_parent() {
    // Arrange
    let fx = Fixture::new();
    // Act
    let Some(_) = fx.audit_ok(&[]) else { return };
    let events = fx.events();
    // Assert
    let a = session_events(&events, SESSION_A);
    let sub = a.last().expect("events");
    assert_eq!(col(sub, "tool"), "Read");
    assert_eq!(col(sub, "detail"), "whole file of 3");
    assert_eq!(col(sub, "reason"), "[subagent] Checking the whole note.");
    let sessions = fx.sessions();
    assert_eq!(sessions.len(), 3, "the subagent is no session of its own");
}

#[test]
fn agy_logs_give_events() {
    // Arrange
    let fx = Fixture::new();
    // Act
    let Some(_) = fx.audit_ok(&[]) else { return };
    let events = fx.events();
    let sessions = fx.sessions();
    // Assert
    let c = session_events(&events, SESSION_C);
    assert_eq!(c.len(), 2);
    assert_eq!(col(c[0], "agent"), "agy");
    assert_eq!(col(c[0], "task"), "T901");
    assert_eq!(col(c[0], "kind"), "read");
    assert_eq!(col(c[0], "files"), "notes.md");
    assert_eq!(col(c[0], "detail"), "lines 1-2 of 3");
    assert_eq!(
        num(c[0], "result_chars"),
        12,
        "two of the file's three lines"
    );
    assert_eq!(col(c[1], "kind"), "search");
    assert!(
        c.iter()
            .all(|e| num(e, "added_tokens") == 0 && num(e, "context_tokens") == 0)
    );
    let s = session(&sessions, SESSION_C);
    assert_eq!(col(s, "model"), "gemini-test");
    assert_eq!(col(s, "run"), "1");
}

#[test]
fn filters_select_sessions() {
    let ids = |fx: &Fixture| -> Vec<String> {
        let mut ids: Vec<String> = fx
            .sessions()
            .iter()
            .map(|s| col(s, "session").to_owned())
            .collect();
        ids.sort();
        ids
    };
    // --task
    let fx = Fixture::new();
    let Some(_) = fx.audit_ok(&["--task", "T900"]) else {
        return;
    };
    assert_eq!(ids(&fx), [SESSION_A]);
    // --batch-only: the runner's session and agy, not the interactive one
    let fx = Fixture::new();
    let Some(_) = fx.audit_ok(&["--batch-only"]) else {
        return;
    };
    assert_eq!(ids(&fx), [SESSION_A, SESSION_C]);
    // --since drops the session of 2026-12-10
    let fx = Fixture::new();
    let Some(_) = fx.audit_ok(&["--since", "2026-12-11", "--task", "T902"]) else {
        return;
    };
    assert_eq!(ids(&fx), [SESSION_B]);
    // no match
    let fx = Fixture::new();
    let Some(output) = fx.audit(&["--task", "T999"]) else {
        return;
    };
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("no sessions match"));
}

#[test]
fn report_has_every_section() {
    // Arrange
    let fx = Fixture::new();
    // Act
    let Some(_) = fx.audit_ok(&[]) else { return };
    let report = fx.report();
    // Assert
    for section in [
        "## Totals",
        "## Fixed overhead",
        "## Tool calls by kind",
        "## Files read or searched",
        "## What was looked for",
        "## Most repeated searches",
        "## Other shell commands",
        "## Largest single tool results",
        "## Per task",
        "## Per session",
    ] {
        assert!(report.contains(section), "missing {section}");
    }
    // notes.md: three reads in session A (two of them re-reads, one whole),
    // a grep in session B and a read under agy.
    assert!(
        report.contains("| `notes.md` | 5 | 3 | 2 | 1 |"),
        "notes.md row:\n{report}"
    );
    assert!(report.contains("`CLAUDE.md (40 chars)`"), "{report}");
}

#[test]
fn inputs_are_untouched_and_bad_lines_skipped() {
    // Arrange
    let fx = Fixture::new();
    let repo_before = snapshot_tree(&fx.repo());
    let project_before = snapshot_tree(&fx.project());
    // Act
    let Some(_) = fx.audit_ok(&[]) else { return };
    // Assert
    assert_eq!(snapshot_tree(&fx.repo()), repo_before);
    assert_eq!(snapshot_tree(&fx.project()), project_before);
    let mut written: Vec<String> = fs::read_dir(fx.out())
        .expect("out folder")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    written.sort();
    assert_eq!(written, ["events.csv", "report.md", "sessions.csv"]);
    let mut top: Vec<String> = fs::read_dir(&fx.root)
        .expect("root")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    top.sort();
    assert_eq!(top, ["out", "project", "repo"]);
}
