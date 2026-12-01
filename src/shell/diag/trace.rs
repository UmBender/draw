//! A dump as a Chrome JSON trace for the Perfetto interface (T202).
//!
//! The dump's text is parsed back: frames become complete events (`X`),
//! zoom and shape count become counter tracks (`C`), marks, anomalies and
//! segment starts become global instants (`i`). The JSON is written by
//! hand. Typed text is not in a dump, so it is not in the export.

use std::fmt;
use std::path::Path;

/// Why a dump could not be exported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// The line, from 1.
    pub line: usize,
    /// What is wrong with it.
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

/// `text` as a quoted JSON string.
#[must_use]
pub fn json_string(text: &str) -> String {
    let _ = text;
    todo!("escape the text")
}

/// The Chrome JSON trace of the dump in `dump`.
///
/// # Errors
///
/// When `dump` is not a diagnostics dump, or a frame line is malformed.
pub fn export(dump: &str) -> Result<String, ParseError> {
    let _ = dump;
    todo!("parse the dump")
}

/// Reads the dump in `input` and writes its trace to `output`; the
/// message says where.
///
/// # Errors
///
/// A message naming the file that cannot be read or written, or the line
/// of a dump that cannot be exported.
pub fn run(input: &Path, output: &Path) -> Result<String, String> {
    let _ = (input, output);
    todo!("read, export and write")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &str = "draw diagnostics dump
reason: manual
version: 2.0.2
build id: unknown
started: 2026-12-01T10:00:00.000Z
written: 2026-12-01T10:00:05.000Z
level: info
records: 7 (oldest first, seconds since start)
       1.000000 start
       1.200000 key-down text
       2.500000 frame full 1.234+0.500 ms 9 shapes zoom 100%
       3.000000 mark 3
       4.000000 anomaly: held key pressed again
       4.500000 frame overlay 0.250+0.000 ms 12 shapes zoom 250%
       4.600000 char letter
anomalies: held key pressed again 1;
segments: 2 kept (oldest first), none merged
seg 1 start 0.000 s length 2.000 s reason start zoom mid 100-100% shapes 9-9 size small tool Pen page 1
  kind full frames 1 cpu p50 1.234 p95 1.234 max 1.234 ms over16 0 present p50 0.500 p95 0.500 max 0.500 ms
seg 2 start 2.000 s length 3.000 s reason mark 3 zoom near 250-250% shapes 12-12 size small tool Pen page 1
";

    fn export_ok(dump: &str) -> String {
        match export(dump) {
            Ok(json) => json,
            Err(problem) => panic!("export failed: {problem}"),
        }
    }

    /// Whether `json` is balanced and its strings are closed and free of
    /// raw control characters.
    fn looks_valid(json: &str) -> bool {
        let mut stack = Vec::new();
        let mut in_string = false;
        let mut escaped = false;
        for ch in json.chars() {
            if in_string {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    in_string = false;
                } else if ch < ' ' {
                    return false;
                }
                continue;
            }
            match ch {
                '"' => in_string = true,
                '{' | '[' => stack.push(ch),
                '}' => {
                    if stack.pop() != Some('{') {
                        return false;
                    }
                }
                ']' => {
                    if stack.pop() != Some('[') {
                        return false;
                    }
                }
                _ => {}
            }
        }
        !in_string && stack.is_empty()
    }

    #[test]
    fn frame_becomes_complete_event_with_duration() {
        // Act
        let json = export_ok(DUMP);

        // Assert
        assert!(
            json.contains(concat!(
                r#"{"name":"frame full","cat":"frame","ph":"X","ts":2498766,"dur":1234,"#,
                r#""pid":1,"tid":1,"args":{"present_us":500,"shapes":9,"zoom_pct":100}}"#
            )),
            "{json}"
        );
        assert!(json.contains(r#""name":"frame overlay""#), "{json}");
        assert_eq!(json.matches(r#""ph":"X""#).count(), 2, "{json}");
    }

    #[test]
    fn frame_near_the_start_is_clamped_at_zero() {
        // Arrange
        let dump = "draw diagnostics dump\n       0.000100 frame full 5.000+0.000 ms 1 shapes zoom 100%\n";

        // Act
        let json = export_ok(dump);

        // Assert
        assert!(json.contains(r#""ts":0,"dur":5000"#), "{json}");
    }

    #[test]
    fn zoom_and_shapes_become_counter_events() {
        // Act
        let json = export_ok(DUMP);

        // Assert
        assert!(
            json.contains(concat!(
                r#"{"name":"zoom %","cat":"counter","ph":"C","ts":2500000,"#,
                r#""pid":1,"tid":1,"args":{"zoom %":100}}"#
            )),
            "{json}"
        );
        assert!(
            json.contains(concat!(
                r#"{"name":"shapes","cat":"counter","ph":"C","ts":4500000,"#,
                r#""pid":1,"tid":1,"args":{"shapes":12}}"#
            )),
            "{json}"
        );
        assert_eq!(json.matches(r#""ph":"C""#).count(), 4, "{json}");
    }

    #[test]
    fn marks_anomalies_and_segment_starts_become_instants() {
        // Act
        let json = export_ok(DUMP);

        // Assert
        assert!(
            json.contains(
                r#"{"name":"mark 3","cat":"mark","ph":"i","s":"g","ts":3000000,"pid":1,"tid":1}"#
            ),
            "{json}"
        );
        assert!(
            json.contains(concat!(
                r#"{"name":"held key pressed again","cat":"anomaly","ph":"i","s":"g","#,
                r#""ts":4000000,"pid":1,"tid":1}"#
            )),
            "{json}"
        );
        assert!(
            json.contains(concat!(
                r#"{"name":"segment 2: mark 3","cat":"segment","ph":"i","s":"g","#,
                r#""ts":2000000,"pid":1,"tid":1}"#
            )),
            "{json}"
        );
        assert!(json.contains(r#""name":"segment 1: start""#), "{json}");
        assert_eq!(json.matches(r#""ph":"i""#).count(), 4, "{json}");
    }

    #[test]
    fn json_string_escapes_quotes_backslashes_and_controls() {
        // Act
        let text = json_string("a\"b\\c\nd\te\u{1}f é");

        // Assert
        assert_eq!(text, "\"a\\\"b\\\\c\\nd\\te\\u0001f é\"");
    }

    #[test]
    fn export_is_balanced_json_with_trace_events() {
        // Act
        let json = export_ok(DUMP);

        // Assert
        assert!(json.starts_with(r#"{"traceEvents":["#), "{json}");
        assert!(json.contains(r#""displayTimeUnit":"ms""#), "{json}");
        assert!(looks_valid(&json), "{json}");
        assert!(json.ends_with("}\n"), "{json}");
    }

    #[test]
    fn export_escapes_the_reason_in_the_metadata() {
        // Arrange
        let dump = "draw diagnostics dump\nreason: say \"hi\"\\\n";

        // Act
        let json = export_ok(dump);

        // Assert
        assert!(json.contains(r#"say \"hi\"\\"#), "{json}");
        assert!(looks_valid(&json), "{json}");
    }

    #[test]
    fn dump_without_header_is_refused() {
        // Act
        let problem = export("not a dump\n1.0 frame\n");

        // Assert
        let Err(problem) = problem else {
            panic!("a text that is not a dump was exported");
        };
        assert_eq!(problem.line, 1);
    }

    #[test]
    fn malformed_frame_line_names_its_line() {
        // Arrange
        let dump = "draw diagnostics dump\nreason: x\n       1.000000 frame full x+y ms 9 shapes zoom 100%\n";

        // Act
        let problem = export(dump);

        // Assert
        let Err(problem) = problem else {
            panic!("a bad frame line was exported");
        };
        assert_eq!(problem.line, 3);
        assert!(problem.to_string().contains("line 3"), "{problem}");
    }

    #[test]
    fn typed_text_stays_hidden_in_the_export() {
        // Act
        let json = export_ok(DUMP);

        // Assert
        assert!(!json.contains("key-"), "{json}");
        assert!(!json.contains("char"), "{json}");
    }

    #[test]
    fn run_writes_the_file_and_names_it() -> std::io::Result<()> {
        // Arrange
        let dir = std::env::temp_dir().join(format!("draw-trace-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let input = dir.join("dump.log");
        let output = dir.join("out.json");
        std::fs::write(&input, DUMP)?;

        // Act
        let message = run(&input, &output);

        // Assert
        assert!(message.is_ok(), "{message:?}");
        let json = std::fs::read_to_string(&output)?;
        assert!(looks_valid(&json), "{json}");
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn run_of_a_missing_dump_names_the_file() {
        // Act
        let result = run(Path::new("/nonexistent/dump.log"), Path::new("/tmp/x.json"));

        // Assert
        let Err(message) = result else {
            panic!("a missing dump was exported");
        };
        assert!(message.contains("/nonexistent/dump.log"), "{message}");
    }
}
