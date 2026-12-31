//! The messages of a study session (ADR-T232-1): what another app or the
//! command line may ask, how a message is judged, and the queue that gives
//! each of them once.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::{
        Address, LentPage, MAX_ADDRESS_BYTES, MAX_REFERENCE_CHARS, MAX_SESSION_ID_BYTES, Question,
        SESSION_VERSION, SessionError, SessionMessage, SessionQueue, SessionStep, parse, reference,
        session_id,
    };
    use crate::android::incoming::{Incoming, IncomingFailure, IncomingFile, IncomingKind};

    const DOCUMENT: &str = "content://study.files/document/1";
    const PICTURE: &str = "content://study.files/picture/12";

    /// The six fields of a message, one on each line, as Java gives them.
    fn fields(all: [&str; 6]) -> String {
        all.join("\n")
    }

    fn question_fields(page: &str) -> String {
        fields(["question", "list-1", "12 b", page, DOCUMENT, PICTURE])
    }

    fn content(address: &str) -> Address {
        Address::Content(address.to_owned())
    }

    fn pdf(path: &Path) -> IncomingFile {
        IncomingFile {
            kind: IncomingKind::Pdf,
            name: "List.pdf".to_owned(),
            path: path.to_path_buf(),
        }
    }

    fn question(id: &str, about: &str, sheet: Option<LentPage>) -> SessionMessage {
        SessionMessage {
            id: id.to_owned(),
            step: SessionStep::Question(Question {
                reference: about.to_owned(),
                document: content(DOCUMENT),
                picture: content(PICTURE),
                sheet,
            }),
        }
    }

    fn end(id: &str) -> SessionMessage {
        SessionMessage {
            id: id.to_owned(),
            step: SessionStep::End,
        }
    }

    /// T232 AC-6: each kind, with what it needs.
    #[test]
    fn session_message_is_read() {
        assert_eq!(SESSION_VERSION, 1);

        // A start has a document; an end has nothing.
        assert_eq!(
            parse(1, &fields(["start", "list-1", "", "", DOCUMENT, ""]), None),
            Ok(SessionMessage {
                id: "list-1".to_owned(),
                step: SessionStep::Start {
                    document: content(DOCUMENT),
                },
            })
        );
        assert_eq!(
            parse(1, &fields(["end", "list-1", "", "", "", ""]), None),
            Ok(end("list-1"))
        );

        // A question; a page number without a PDF says nothing.
        for page in ["", "3"] {
            assert_eq!(
                parse(1, &question_fields(page), None),
                Ok(question("list-1", "12 b", None)),
                "page {page:?}"
            );
        }

        // With a PDF: the pages count from 1 outside and from 0 inside. A copy
        // that failed is still a question, which gets a blank page.
        let failed: Incoming = Err(IncomingFailure::NoSpace);
        for file in [Ok(pdf(Path::new("/cache/incoming/4"))), failed] {
            for (text, page) in [("1", 0), ("3", 2)] {
                let sheet = LentPage {
                    file: file.clone(),
                    page,
                };
                assert_eq!(
                    parse(1, &question_fields(text), Some(file.clone())),
                    Ok(question("list-1", "12 b", Some(sheet)))
                );
            }
        }

        // The spaces around a reference go; letters count, not bytes.
        assert_eq!(reference(" 12 b "), Ok("12 b".to_owned()));
        let longest = "é".repeat(MAX_REFERENCE_CHARS);
        assert_eq!(reference(&longest), Ok(longest.clone()));
        for id in ["a", "A.b_c-9", &"x".repeat(MAX_SESSION_ID_BYTES)] {
            assert_eq!(session_id(id), Ok(id.to_owned()));
        }
        let longest = format!("content://{}", "a".repeat(MAX_ADDRESS_BYTES - 10));
        assert_eq!(Address::content(&longest), Ok(content(&longest)));
    }

    /// T232 AC-6: nothing of a message is trusted.
    #[test]
    fn bad_session_message_is_refused() {
        assert_eq!(
            (MAX_SESSION_ID_BYTES, MAX_REFERENCE_CHARS, MAX_ADDRESS_BYTES),
            (64, 120, 2048)
        );

        // The version comes first: the rest may mean something else there.
        for version in [i32::MIN, -1, 0, 2] {
            for text in [question_fields(""), "junk".to_owned()] {
                assert_eq!(
                    parse(version, &text, None),
                    Err(SessionError::Version(version))
                );
            }
        }

        // Six lines, not one more or less.
        let whole = question_fields("");
        for text in [
            "",
            "question",
            whole.rsplit_once('\n').map_or("", |(start, _)| start),
            &format!("{whole}\n"),
            &question_fields("").replace("12 b", "12\nb"),
        ] {
            assert_eq!(parse(1, text, None), Err(SessionError::Malformed), "{text}");
        }

        // One field is wrong.
        for kind in ["", "Start", "pause", " end"] {
            let text = fields([kind, "list-1", "12 b", "", DOCUMENT, PICTURE]);
            assert_eq!(parse(1, &text, None), Err(SessionError::Kind), "{kind:?}");
        }
        let long_id = "x".repeat(MAX_SESSION_ID_BYTES + 1);
        for id in ["", " ", "a b", "../a", "a/b", "é", &long_id] {
            assert_eq!(session_id(id), Err(SessionError::Id), "{id:?}");
            for kind in ["start", "question", "end"] {
                let text = fields([kind, id, "12 b", "", DOCUMENT, PICTURE]);
                assert_eq!(parse(1, &text, None), Err(SessionError::Id), "{id:?}");
            }
        }
        let long_reference = "x".repeat(MAX_REFERENCE_CHARS + 1);
        for about in ["", "   ", "a\tb", "a\u{0}b", "a\u{85}b", &long_reference] {
            assert_eq!(reference(about), Err(SessionError::Reference), "{about:?}");
            let text = fields(["question", "list-1", about, "", DOCUMENT, PICTURE]);
            assert_eq!(parse(1, &text, None), Err(SessionError::Reference));
        }
        let long_address = format!("content://{}", "a".repeat(MAX_ADDRESS_BYTES - 9));
        for address in [
            "",
            "content:",
            "content://",
            "content:///document/1",
            "file:///sdcard/a.draw",
            "/sdcard/a.draw",
            "https://example.org/a",
            "contents://study/1",
            &long_address,
        ] {
            assert_eq!(
                Address::content(address),
                Err(SessionError::Address),
                "{address:?}"
            );
            for text in [
                fields(["start", "list-1", "", "", address, ""]),
                fields(["question", "list-1", "12 b", "", address, PICTURE]),
                fields(["question", "list-1", "12 b", "", DOCUMENT, address]),
            ] {
                assert_eq!(parse(1, &text, None), Err(SessionError::Address), "{text}");
            }
        }
        for page in ["", "0", "-1", "x", "1.5", "99999999999999999999999"] {
            let file = Ok(pdf(Path::new("/cache/incoming/4")));
            assert_eq!(
                parse(1, &question_fields(page), Some(file)),
                Err(SessionError::Page),
                "{page:?}"
            );
        }

        // Each has its own reason, the end of a sentence of the shell.
        let reasons = [
            SessionError::Version(7),
            SessionError::Kind,
            SessionError::Id,
            SessionError::Reference,
            SessionError::Address,
            SessionError::Page,
            SessionError::Malformed,
        ]
        .map(|error| error.to_string());
        assert!(reasons[0].contains('7'), "{}", reasons[0]);
        for (at, reason) in reasons.iter().enumerate() {
            assert!(!reason.is_empty() && !reason.ends_with('.'), "{reason:?}");
            assert!(!reasons[..at].contains(reason), "{reason:?} twice");
        }
    }

    /// A folder of its own, removed at the end.
    struct TempFolder(PathBuf);

    impl TempFolder {
        fn new(name: &str) -> Self {
            let folder = format!("draw-session-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(folder);
            fs::create_dir_all(&folder).unwrap_or_else(|err| panic!("{err}"));
            Self(folder)
        }

        fn file(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, b"%PDF-1.7\n").unwrap_or_else(|err| panic!("{err}"));
            path
        }
    }

    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// T232 AC-2: of the questions that wait one after the other, the last one
    /// is given; everything else keeps its place.
    #[test]
    fn session_queue_keeps_the_last_question() {
        // Arrange
        let folder = TempFolder::new("queue");
        let (old, new) = (folder.file("1"), folder.file("2"));
        let sheet = |path: &Path| {
            Some(LentPage {
                file: Ok(pdf(path)),
                page: 0,
            })
        };
        let mut queue = SessionQueue::default();
        assert_eq!(queue.pop(), None);

        // Act
        queue.push(Ok(question("a", "1", sheet(&old))));
        queue.push(Ok(question("a", "2", sheet(&new))));
        assert!(!old.exists(), "nobody reads the copy of the first one");
        assert!(new.exists());
        for message in [
            Ok(end("a")),
            Ok(question("a", "3", None)),
            Ok(question("b", "4", None)),
            Err(SessionError::Kind),
            Ok(question("b", "5", None)),
            Ok(question("b", "6", None)),
            Ok(question("b", "7", None)),
        ] {
            queue.push(message);
        }

        // Assert
        for expected in [
            Ok(question("a", "2", sheet(&new))),
            Ok(end("a")),
            Ok(question("a", "3", None)),
            Ok(question("b", "4", None)),
            Err(SessionError::Kind),
            Ok(question("b", "7", None)),
        ] {
            assert_eq!(queue.pop(), Some(expected));
        }
        assert_eq!(queue.pop(), None);
        assert!(new.exists(), "the shell has it now");
    }
}
