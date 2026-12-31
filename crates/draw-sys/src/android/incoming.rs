//! Files that other apps hand to draw (ADR-T264-1): what they are, why one
//! could not be taken, and the queue that gives each of them once.

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{
        Incoming, IncomingFailure, IncomingFile, IncomingFiles, IncomingKind, MAX_INCOMING_BYTES,
    };

    const UNKNOWN: &str = "application/octet-stream";
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    fn file(name: &str) -> Incoming {
        Ok(IncomingFile {
            kind: IncomingKind::Drawing,
            name: name.to_owned(),
            path: PathBuf::from(name),
        })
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
        assert!(!files.deliver(0, file("zero")));
        assert!(files.deliver(1, file("one")));
        assert!(!files.deliver(1, file("one again")));
        assert!(files.deliver(3, Err(IncomingFailure::TooLarge)));
        assert!(!files.deliver(2, file("two")));
        assert!(!files.deliver(3, file("three")));
        assert!(files.deliver(4, file("four")));

        // Assert: first in, first out, and once.
        assert_eq!(files.poll(), Some(file("one")));
        assert_eq!(files.poll(), Some(Err(IncomingFailure::TooLarge)));
        assert_eq!(files.poll(), Some(file("four")));
        assert_eq!(files.poll(), None);

        // Assert: a file that was read does not come back.
        assert!(!files.deliver(4, file("four")));
        assert_eq!(files.poll(), None);
    }
}
