//! Files that other apps hand to draw (ADR-T264-1): what they are, why one
//! could not be taken, and the queue that gives each of them once.

use std::collections::VecDeque;
use std::fmt;
use std::path::PathBuf;

/// The largest file draw takes from another app; `IncomingBridge.java` stops
/// its copy there.
pub const MAX_INCOMING_BYTES: u64 = 256 << 20;

/// What a received file is, and so which way it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IncomingKind {
    /// A PDF, for the page chooser.
    Pdf,
    /// An image, for a new drawing.
    Image,
    /// Anything else: only the parser of drawings knows whether it is one.
    Drawing,
}

impl IncomingKind {
    /// The kind of a file that starts with `head`. The signature decides; the
    /// type `mime` that the other app gives counts only when there is none.
    #[must_use]
    pub fn of(mime: &str, head: &[u8]) -> Self {
        let is = |start: &[u8]| head.starts_with(start);
        let at = |from: usize, bytes: &[u8]| head.get(from..).is_some_and(|h| h.starts_with(bytes));
        let image = is(b"\x89PNG\r\n\x1a\n")
            || is(b"\xff\xd8\xff")
            || is(b"GIF87a")
            || is(b"GIF89a")
            // Two letters are little: the reserved bytes must be 0 too.
            || (is(b"BM") && at(6, &[0; 4]))
            || (is(b"RIFF") && at(8, b"WEBP"))
            || at(4, b"ftyp");
        let start = &head[..head.len().min(1024)];
        let mime = mime.to_ascii_lowercase();
        if image {
            Self::Image
        } else if start.windows(5).any(|bytes| bytes == b"%PDF-") || mime == "application/pdf" {
            Self::Pdf
        } else if mime.starts_with("image/") {
            Self::Image
        } else {
            Self::Drawing
        }
    }
}

/// A file of another app, copied into the cache of draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingFile {
    /// What it is.
    pub kind: IncomingKind,
    /// The name as the other app gave it: not trusted, so never part of a path
    /// before `safe_name`.
    pub name: String,
    /// The copy.
    pub path: PathBuf,
}

/// Why a file of another app could not be taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IncomingFailure {
    /// The address is not one draw reads, or the other app does not give it.
    Refused,
    /// It is larger than [`MAX_INCOMING_BYTES`].
    TooLarge,
    /// The storage is full.
    NoSpace,
    /// Any other reason, as Android words it.
    Other(String),
}

impl IncomingFailure {
    /// The failure of a code of `IncomingBridge.java`: 1 is refused, 2 too
    /// large, 3 no space, any other keeps `text`.
    #[must_use]
    pub fn from_code(code: i32, text: &str) -> Self {
        match code {
            1 => Self::Refused,
            2 => Self::TooLarge,
            3 => Self::NoSpace,
            _ => Self::Other(text.to_owned()),
        }
    }
}

impl fmt::Display for IncomingFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused => f.write_str("the other app gave no file draw can read"),
            Self::TooLarge => write!(f, "it is larger than {} MB", MAX_INCOMING_BYTES >> 20),
            Self::NoSpace => f.write_str("there is no space left"),
            Self::Other(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for IncomingFailure {}

/// How the copy of one file ended.
pub type Incoming = Result<IncomingFile, IncomingFailure>;

/// The files that wait for the shell, each given once.
#[derive(Debug, Default)]
pub struct IncomingFiles {
    /// The newest id taken; 0 before the first.
    newest: u64,
    /// The oldest is in front.
    waiting: VecDeque<Incoming>,
}

impl IncomingFiles {
    /// An empty queue.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes the result of `id`. `false`, and nothing is kept, for 0 and for an
    /// id that is not above the newest one.
    pub fn deliver(&mut self, id: u64, incoming: Incoming) -> bool {
        // 0 is never above the newest.
        let taken = id > self.newest;
        if taken {
            self.newest = id;
            self.waiting.push_back(incoming);
        }
        taken
    }

    /// Takes out the oldest result.
    pub fn poll(&mut self) -> Option<Incoming> {
        self.waiting.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{IncomingFailure, IncomingFile, IncomingFiles, IncomingKind, MAX_INCOMING_BYTES};

    const UNKNOWN: &str = "application/octet-stream";
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    fn file(name: &str) -> IncomingFile {
        IncomingFile {
            kind: IncomingKind::Drawing,
            name: name.to_owned(),
            path: PathBuf::from(name),
        }
    }

    /// `%PDF-` after `before` other bytes.
    fn late_pdf(before: usize) -> Vec<u8> {
        let mut head = vec![b' '; before];
        head.extend_from_slice(b"%PDF-1.7\n");
        head
    }

    /// T264 AC-6: a signature wins over the type; the type is believed only
    /// when there is none.
    #[test]
    fn incoming_kind_follows_the_content() {
        let (early, late) = (late_pdf(1_000), late_pdf(1_024));
        let cases: [(&str, &[u8], IncomingKind); 23] = [
            // The signature, whatever the type says.
            (UNKNOWN, b"%PDF-1.7\n", IncomingKind::Pdf),
            ("image/png", b"%PDF-1.7\n", IncomingKind::Pdf),
            (UNKNOWN, &early, IncomingKind::Pdf),
            (UNKNOWN, PNG, IncomingKind::Image),
            ("application/pdf", PNG, IncomingKind::Image),
            (UNKNOWN, b"\xff\xd8\xff\xe0\0\x10JFIF", IncomingKind::Image),
            (UNKNOWN, b"GIF87a\x01\0\x01\0", IncomingKind::Image),
            (UNKNOWN, b"GIF89a\x01\0\x01\0", IncomingKind::Image),
            (
                UNKNOWN,
                b"BM\x46\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0",
                IncomingKind::Image,
            ),
            (UNKNOWN, b"RIFF\x24\0\0\0WEBPVP8 ", IncomingKind::Image),
            (UNKNOWN, b"\0\0\0\x18ftypheic\0\0\0\0", IncomingKind::Image),
            (UNKNOWN, b"\0\0\0\x18ftypavif\0\0\0\0", IncomingKind::Image),
            // No signature: the type.
            ("application/pdf", b"junk", IncomingKind::Pdf),
            ("Application/PDF", b"", IncomingKind::Pdf),
            ("image/x-new", b"junk", IncomingKind::Image),
            ("IMAGE/JPEG", b"", IncomingKind::Image),
            // The rest is for the parser of drawings.
            (UNKNOWN, b"draw-file 1\n[pages]\n", IncomingKind::Drawing),
            (UNKNOWN, &late, IncomingKind::Drawing),
            (UNKNOWN, b"RIFF\x24\0\0\0WAVEfmt ", IncomingKind::Drawing),
            (UNKNOWN, b"\x89PN", IncomingKind::Drawing),
            (UNKNOWN, b"", IncomingKind::Drawing),
            ("", b"", IncomingKind::Drawing),
            ("text/plain", b"hello", IncomingKind::Drawing),
        ];
        for (mime, head, kind) in cases {
            assert_eq!(
                IncomingKind::of(mime, head),
                kind,
                "{mime:?}, {:?}",
                String::from_utf8_lossy(&head[..head.len().min(24)])
            );
        }
    }

    /// T264 AC-6: the reasons are the ends of the messages of the shell.
    #[test]
    fn incoming_failures_have_a_reason() {
        assert_eq!(MAX_INCOMING_BYTES, 256 * 1024 * 1024);
        for (code, failure, reason) in [
            (
                1,
                IncomingFailure::Refused,
                "the other app gave no file draw can read",
            ),
            (2, IncomingFailure::TooLarge, "it is larger than 256 MB"),
            (3, IncomingFailure::NoSpace, "there is no space left"),
            (4, IncomingFailure::Other("gone".to_owned()), "gone"),
            (99, IncomingFailure::Other("gone".to_owned()), "gone"),
            (-1, IncomingFailure::Other("gone".to_owned()), "gone"),
        ] {
            let found = IncomingFailure::from_code(code, "gone");
            assert_eq!(found, failure, "code {code}");
            assert_eq!(found.to_string(), reason, "code {code}");
        }
    }

    /// T264 AC-5: each id counts once, in rising order, whatever its result.
    #[test]
    fn incoming_file_is_delivered_once() {
        // Arrange
        let mut files = IncomingFiles::new();
        assert_eq!(files.poll(), None);

        // Act, Assert: 0 is no id; an id that is not above the newest is old.
        assert!(!files.deliver(0, Ok(file("zero"))));
        assert!(files.deliver(1, Ok(file("one"))));
        assert!(!files.deliver(1, Ok(file("one again"))));
        assert!(files.deliver(3, Err(IncomingFailure::TooLarge)));
        assert!(!files.deliver(2, Ok(file("two"))));
        assert!(!files.deliver(3, Ok(file("three"))));
        assert!(files.deliver(4, Ok(file("four"))));

        // Assert: first in, first out, and once.
        assert_eq!(files.poll(), Some(Ok(file("one"))));
        assert_eq!(files.poll(), Some(Err(IncomingFailure::TooLarge)));
        assert_eq!(files.poll(), Some(Ok(file("four"))));
        assert_eq!(files.poll(), None);

        // Assert: a file that was read does not come back.
        assert!(!files.deliver(4, Ok(file("four"))));
        assert_eq!(files.poll(), None);
    }
}
