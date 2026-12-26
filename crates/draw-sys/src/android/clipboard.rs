//! What the clipboard of Android holds, described without reading it (T261).

/// What a clip holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipKind {
    /// Nothing, or nothing draw may see.
    Empty,
    /// Plain or HTML text.
    Text,
    /// An image, with or without text.
    Image,
    /// Anything else.
    Other,
}

/// The description of the current clip (ADR-T261-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipInfo {
    /// What the clip holds.
    pub kind: ClipKind,
    /// Whether draw wrote it as the text of copied shapes.
    pub own: bool,
    /// When it was set; 0 for an empty clip.
    pub stamp: i64,
}

impl ClipInfo {
    /// No clip, or one draw may not see.
    pub const EMPTY: Self = Self {
        kind: ClipKind::Empty,
        own: false,
        stamp: 0,
    };

    /// Reads `kind own stamp`, for example `text 1 1766650000000`.
    #[must_use]
    pub fn parse(line: &str) -> Option<Self> {
        let mut words = line.split(' ');
        let kind = match words.next()? {
            "empty" => ClipKind::Empty,
            "text" => ClipKind::Text,
            "image" => ClipKind::Image,
            "other" => ClipKind::Other,
            _ => return None,
        };
        let own = match words.next()? {
            "0" => false,
            "1" => true,
            _ => return None,
        };
        let stamp = words.next()?.parse().ok()?;
        words.next().is_none().then_some(Self { kind, own, stamp })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::android::AndroidPlatform;
    use crate::platform::Platform;

    /// T261 AC-1.
    #[test]
    fn text_goes_both_ways() {
        // Arrange: nothing copied yet.
        let mut platform = AndroidPlatform::new();
        let empty = ClipInfo {
            kind: ClipKind::Empty,
            own: false,
            stamp: 0,
        };
        assert_eq!(platform.clip_info(), Some(empty));
        assert_eq!(platform.clipboard_text(), None);

        let mut last = 0;
        for text in ["x^2 + y^2", "one\ntwo\n", "ação 🎈"] {
            // Act
            platform.set_clipboard_text(text);

            // Assert: a new clip of draw, read back whole.
            let Some(info) = platform.clip_info() else {
                panic!("no clip for {text:?}");
            };
            assert_eq!((info.kind, info.own), (ClipKind::Text, true));
            assert!(info.stamp > last, "{} after {last}", info.stamp);
            assert_eq!(platform.clipboard_text().as_deref(), Some(text));
            assert_eq!(platform.clip_info(), Some(info), "reading changes nothing");
            last = info.stamp;
        }
    }

    /// T261 AC-1.
    #[test]
    fn description_line_is_parsed_or_refused() {
        for (word, kind) in [
            ("empty", ClipKind::Empty),
            ("text", ClipKind::Text),
            ("image", ClipKind::Image),
            ("other", ClipKind::Other),
        ] {
            for (digit, own) in [("0", false), ("1", true)] {
                let line = format!("{word} {digit} 1766650000000");
                let stamp = 1_766_650_000_000;
                let expected = ClipInfo { kind, own, stamp };
                assert_eq!(ClipInfo::parse(&line), Some(expected), "{line:?}");
            }
        }

        for line in [
            "",
            "text",
            "text 1",
            "text 1 ",
            "text 2 5",
            "text yes 5",
            "Text 1 5",
            "video 1 5",
            "text 1 5.5",
            "text 1 now",
            "text 1 99999999999999999999",
            "text 1 5 6",
        ] {
            assert_eq!(ClipInfo::parse(line), None, "{line:?}");
        }
    }
}
