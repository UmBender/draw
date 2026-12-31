//! The messages of a study session (ADR-T232-1): what another app or the
//! command line may ask, how a message is judged, and the queue that gives
//! each of them once.

use std::collections::VecDeque;
use std::fmt;
use std::fs;
use std::path::PathBuf;

use super::incoming::Incoming;

/// The version of the messages that draw understands.
pub const SESSION_VERSION: i32 = 1;

/// Longest id of a session, in bytes.
pub const MAX_SESSION_ID_BYTES: usize = 64;

/// Longest reference of a question, in characters.
pub const MAX_REFERENCE_CHARS: usize = 120;

/// Longest address, in bytes.
pub const MAX_ADDRESS_BYTES: usize = 2048;

/// A place that a session writes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Address {
    /// A `content:` address that another app lends.
    Content(String),
    /// A file, from the command line.
    File(PathBuf),
}

impl Address {
    /// The address `text` of another app.
    ///
    /// # Errors
    /// [`SessionError::Address`] when it is not a `content:` address with an
    /// authority, or is longer than [`MAX_ADDRESS_BYTES`].
    pub fn content(text: &str) -> Result<Self, SessionError> {
        let has_authority = text
            .strip_prefix("content://")
            .is_some_and(|rest| !rest.is_empty() && !rest.starts_with(['/', '?', '#']));
        if has_authority && text.len() <= MAX_ADDRESS_BYTES {
            Ok(Self::Content(text.to_owned()))
        } else {
            Err(SessionError::Address)
        }
    }
}

/// The page of a lent PDF that a question is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LentPage {
    /// The copy of the PDF, or why there is none.
    pub file: Incoming,
    /// The page, from 0.
    pub page: usize,
}

/// A question to turn to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// What the study tool calls it: the heading of its page.
    pub reference: String,
    /// Where the document is written.
    pub document: Address,
    /// Where the picture of its page is written.
    pub picture: Address,
    /// The page of a PDF to write on, or `None` for a blank page.
    pub sheet: Option<LentPage>,
}

/// What a message asks of its session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionStep {
    /// Starts the session, or goes on with it.
    Start {
        /// Where the document is written.
        document: Address,
    },
    /// Turns to a question, and starts the session when it is not running.
    Question(Question),
    /// Ends the session.
    End,
}

/// A message that was read and judged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionMessage {
    /// The id of the session.
    pub id: String,
    /// What it asks.
    pub step: SessionStep,
}

/// Why a message is refused: the end of *Could not start the session: …*.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    /// A version other than [`SESSION_VERSION`].
    Version(i32),
    /// Not a start, a question or an end.
    Kind,
    /// The id of the session is not valid.
    Id,
    /// The reference of the question is not valid.
    Reference,
    /// An address is missing or not valid.
    Address,
    /// The page of the PDF is missing or not valid.
    Page,
    /// The message does not have its six fields.
    Malformed,
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Version(version) => {
                write!(
                    f,
                    "this draw does not know version {version} of the messages"
                )
            }
            Self::Kind => f.write_str("the message is of an unknown kind"),
            Self::Id => f.write_str("the id of the session is not valid"),
            Self::Reference => f.write_str("the reference of the question is not valid"),
            Self::Address => f.write_str("an address to write to is not valid"),
            Self::Page => f.write_str("the page of the PDF is not valid"),
            Self::Malformed => f.write_str("the message is damaged"),
        }
    }
}

impl std::error::Error for SessionError {}

/// Reads a message. `fields` is six lines: kind, session, question, page,
/// document and picture. `pdf` is the copy of the lent PDF, if one was lent.
///
/// # Errors
/// The first thing that is wrong, the version before all others.
pub fn parse(
    version: i32,
    fields: &str,
    pdf: Option<Incoming>,
) -> Result<SessionMessage, SessionError> {
    if version != SESSION_VERSION {
        return Err(SessionError::Version(version));
    }
    let lines: Vec<&str> = fields.split('\n').collect();
    let [kind, session, question, page, document, picture] = lines[..] else {
        return Err(SessionError::Malformed);
    };
    if !matches!(kind, "start" | "question" | "end") {
        return Err(SessionError::Kind);
    }
    let id = session_id(session)?;
    let step = match kind {
        "start" => SessionStep::Start {
            document: Address::content(document)?,
        },
        "question" => SessionStep::Question(Question {
            reference: reference(question)?,
            document: Address::content(document)?,
            picture: Address::content(picture)?,
            sheet: pdf.map(|file| lent_page(file, page)).transpose()?,
        }),
        _ => SessionStep::End,
    };
    Ok(SessionMessage { id, step })
}

/// The page `number` of `file`; the message counts from 1.
fn lent_page(file: Incoming, number: &str) -> Result<LentPage, SessionError> {
    let page = number
        .parse::<usize>()
        .ok()
        .and_then(|number| number.checked_sub(1))
        .ok_or(SessionError::Page)?;
    Ok(LentPage { file, page })
}

/// Judges the id of a session: 1 to [`MAX_SESSION_ID_BYTES`] of
/// `A-Z a-z 0-9 . _ -`.
///
/// # Errors
/// [`SessionError::Id`].
pub fn session_id(text: &str) -> Result<String, SessionError> {
    let valid = (1..=MAX_SESSION_ID_BYTES).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    if valid {
        Ok(text.to_owned())
    } else {
        Err(SessionError::Id)
    }
}

/// Judges the reference of a question, and takes the spaces around it away:
/// 1 to [`MAX_REFERENCE_CHARS`] characters, none of them a control character.
///
/// # Errors
/// [`SessionError::Reference`].
pub fn reference(text: &str) -> Result<String, SessionError> {
    let trimmed = text.trim();
    let valid = !text.contains(char::is_control)
        && (1..=MAX_REFERENCE_CHARS).contains(&trimmed.chars().count());
    if valid {
        Ok(trimmed.to_owned())
    } else {
        Err(SessionError::Reference)
    }
}

/// The messages that wait for the shell, oldest first.
#[derive(Debug, Default)]
pub struct SessionQueue {
    waiting: VecDeque<Result<SessionMessage, SessionError>>,
}

impl SessionQueue {
    /// Adds a message. A question replaces the one right before it when both
    /// are of the same session; the PDF copy of the replaced one is removed.
    pub fn push(&mut self, message: Result<SessionMessage, SessionError>) {
        if let (Some(Ok(last)), Ok(next)) = (self.waiting.back(), &message)
            && last.id == next.id
            && matches!(next.step, SessionStep::Question(_))
            && let SessionStep::Question(replaced) = &last.step
        {
            if let Some(LentPage { file: Ok(copy), .. }) = &replaced.sheet {
                // A copy that stays is removed with the leftovers of the cache.
                let _ = fs::remove_file(&copy.path);
            }
            self.waiting.pop_back();
        }
        self.waiting.push_back(message);
    }

    /// Takes the oldest message.
    pub fn pop(&mut self) -> Option<Result<SessionMessage, SessionError>> {
        self.waiting.pop_front()
    }
}

/// A file to copy to an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressWrite {
    /// The whole file, in a folder of draw.
    pub from: PathBuf,
    /// Where it goes.
    pub to: Address,
}

/// Tells the writes to addresses apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AddressWriteId(pub u64);

/// How a write to an address ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressResult {
    /// The write.
    pub id: AddressWriteId,
    /// Why it failed, when it did.
    pub result: Result<(), String>,
}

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
