//! Result messages of the tablet interface: what an action did, with at most
//! one button for the next step (T241).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::core::command::Command;
use crate::core::document::ShapeId;
use crate::shell::export::ExportError;
use crate::shell::export_menu::ExportRequest;

/// How long a message without an action stays.
pub const SHOWN: Duration = Duration::from_secs(4);
/// How long a message with an action stays.
pub const SHOWN_WITH_ACTION: Duration = Duration::from_secs(8);
/// How the reason of a failure names a full storage (`ENOSPC`).
const STORAGE_FULL: &str = "(os error 28)";

/// Whether the message reports work done or a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageKind {
    /// The action worked.
    Done,
    /// The action failed.
    Failed,
}

/// What the button of a message does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageAction {
    /// Undo the change that made document revision `revision` on `page`.
    Undo {
        /// The document revision the change made.
        revision: u64,
        /// The page it was made on, from 0.
        page: usize,
    },
    /// Save the drawing again.
    SaveAgain,
    /// Export the PNG again.
    ExportPngAgain,
    /// Export the SVG again.
    ExportSvgAgain,
    /// Repeat an export of the export menu (T244).
    ExportAgain(ExportRequest),
    /// Bring the deleted drawing back (T247).
    RestoreDrawing,
    /// Stop adding the pages of a PDF (T254).
    StopPdf,
    /// Unlock and select the inserted image `id` of page `page` (T259).
    MoveImage {
        /// The locked image.
        id: ShapeId,
        /// The page it is on, from 0.
        page: usize,
    },
    /// Unlock the image `id` of page `page` (T257).
    Unlock {
        /// The locked image.
        id: ShapeId,
        /// The page it is on, from 0.
        page: usize,
    },
}

impl MessageAction {
    /// The text of the button.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Undo { .. } | Self::RestoreDrawing => "Undo",
            Self::SaveAgain
            | Self::ExportPngAgain
            | Self::ExportSvgAgain
            | Self::ExportAgain(_) => "Try again",
            Self::StopPdf => "Stop",
            Self::Unlock { .. } => "Unlock",
            Self::MoveImage { .. } => "Move it",
        }
    }

    /// The command the button runs; `None` when it is no command.
    #[must_use]
    pub const fn command(self) -> Option<Command> {
        match self {
            Self::Undo { .. } => Some(Command::Undo),
            Self::SaveAgain => Some(Command::SaveFile),
            Self::ExportPngAgain => Some(Command::ExportView),
            Self::ExportSvgAgain => Some(Command::ExportSvg),
            Self::ExportAgain(_)
            | Self::RestoreDrawing
            | Self::StopPdf
            | Self::MoveImage { .. }
            | Self::Unlock { .. } => None,
        }
    }
}

/// One result message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// What is said.
    pub text: String,
    /// Done or failed.
    pub kind: MessageKind,
    /// The button, if there is something to do next.
    pub action: Option<MessageAction>,
}

impl Message {
    /// A message of work done, with no button.
    #[must_use]
    pub fn done(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: MessageKind::Done,
            action: None,
        }
    }

    /// A message of a failure, with no button.
    #[must_use]
    pub fn failed(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: MessageKind::Failed,
            action: None,
        }
    }

    /// The same message with a button for `action`.
    #[must_use]
    pub fn with_action(self, action: MessageAction) -> Self {
        Self {
            action: Some(action),
            ..self
        }
    }

    /// How long it is shown; `None` stays until tapped or replaced.
    #[must_use]
    pub fn lifetime(&self) -> Option<Duration> {
        match (self.kind, self.action) {
            (MessageKind::Failed, _) | (_, Some(MessageAction::StopPdf)) => None,
            (MessageKind::Done, Some(_)) => Some(SHOWN_WITH_ACTION),
            (MessageKind::Done, None) => Some(SHOWN),
        }
    }

    /// Page `page` (from 0) was cleared, which made revision `revision`.
    #[must_use]
    pub fn page_cleared(page: usize, locked_left: bool, revision: u64) -> Self {
        let number = page.saturating_add(1);
        let locked = if locked_left {
            ". What is locked stayed"
        } else {
            ""
        };
        Self::done(format!("Page {number} cleared{locked}"))
            .with_action(MessageAction::Undo { revision, page })
    }

    /// Page `page` (from 0) was deleted, which made revision `revision`;
    /// `shown` is the page shown now.
    #[must_use]
    pub fn page_deleted(page: usize, shown: usize, revision: u64) -> Self {
        Self::done(format!("Page {} deleted", page + 1)).with_action(MessageAction::Undo {
            revision,
            page: shown,
        })
    }

    /// The locked image `id` of page `page` was tapped.
    #[must_use]
    pub fn image_locked(id: ShapeId, page: usize) -> Self {
        Self::done("It is locked.").with_action(MessageAction::Unlock { id, page })
    }

    /// A file was written at `path`: names its folder and the file.
    #[must_use]
    pub fn saved_to(path: &Path) -> Self {
        Self::done(saved_to(path))
    }

    /// How a PNG export went.
    #[must_use]
    pub fn png_exported(result: &Result<PathBuf, ExportError>) -> Self {
        Self::exported(result, "PNG", MessageAction::ExportPngAgain)
    }

    /// How an SVG export went.
    #[must_use]
    pub fn svg_exported(result: &Result<PathBuf, ExportError>) -> Self {
        Self::exported(result, "SVG", MessageAction::ExportSvgAgain)
    }

    /// A save failed for `reason`.
    #[must_use]
    pub fn save_failed(reason: &str) -> Self {
        Self::failure("Could not save", reason).with_action(MessageAction::SaveAgain)
    }

    /// Page `done` of `total` of a PDF is being added; stays, with *Stop*.
    #[must_use]
    pub fn pdf_progress(done: usize, total: usize) -> Self {
        Self::done(format!("Page {done} of {total}")).with_action(MessageAction::StopPdf)
    }

    /// How the export of a `format` file went; `again` retries it.
    fn exported(result: &Result<PathBuf, ExportError>, format: &str, again: MessageAction) -> Self {
        match result {
            Ok(path) => Self::done(saved_to(path)),
            Err(err) => Self::failure(&format!("Could not export the {format}"), &err.to_string())
                .with_action(again),
        }
    }

    /// `what` failed; of the `reason` only a full storage is said, the rest
    /// is in the log.
    fn failure(what: &str, reason: &str) -> Self {
        if reason.contains(STORAGE_FULL) {
            Self::failed(format!("{what}: the storage is full"))
        } else {
            Self::failed(what)
        }
    }
}

/// Names the folder and the file of `path`, never the whole path.
fn saved_to(path: &Path) -> String {
    let file = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy();
    match path.parent().and_then(Path::file_name) {
        Some(folder) => format!("Saved to {}: {file}", folder.to_string_lossy()),
        None => format!("Saved: {file}"),
    }
}

/// Where on a message a tap landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageTap {
    /// On the button.
    Action,
    /// Anywhere else on the message.
    Body,
}

/// The message on the screen, if any, and when it goes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MessageBoard {
    message: Option<Message>,
    /// When the message is hidden; `None` waits for a tap.
    until: Option<Instant>,
    /// What is shown changed since the last `tick`.
    changed: bool,
}

impl MessageBoard {
    /// Shows `message` instead of any other, with its own full time.
    pub fn show(&mut self, message: Message, now: Instant) {
        self.until = message.lifetime().and_then(|life| now.checked_add(life));
        self.message = Some(message);
        self.changed = true;
    }

    /// The message on the screen.
    #[must_use]
    pub fn message(&self) -> Option<&Message> {
        self.message.as_ref()
    }

    /// Hides a message whose time is over. True once after every change of
    /// what is shown (`show`, `tap`, `drop_stale`, the end): redraw.
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.until.is_some_and(|until| now >= until) {
            self.close();
        }
        std::mem::take(&mut self.changed)
    }

    /// Time left until `tick` hides the message; `None` when nothing waits.
    #[must_use]
    pub fn wake_in(&self, now: Instant) -> Option<Duration> {
        self.until.map(|until| until.saturating_duration_since(now))
    }

    /// `Action` closes the message and answers its action. `Body` closes a
    /// failure, leaves a done message and answers `None`.
    pub fn tap(&mut self, tap: MessageTap) -> Option<MessageAction> {
        let message = self.message.as_ref()?;
        let (action, closes) = match tap {
            MessageTap::Action => (message.action, message.action.is_some()),
            MessageTap::Body => (None, message.kind == MessageKind::Failed),
        };
        if closes {
            self.close();
        }
        action
    }

    /// Closes an Undo message made for another revision or page.
    pub fn drop_stale(&mut self, revision: u64, page: usize) {
        let stale = match self.message.as_ref().and_then(|message| message.action) {
            Some(MessageAction::Undo {
                revision: made,
                page: on,
            }) => (made, on) != (revision, page),
            Some(
                MessageAction::Unlock { page: on, .. } | MessageAction::MoveImage { page: on, .. },
            ) => on != page,
            _ => false,
        };
        if stale {
            self.close();
        }
    }

    /// Takes the message off the screen.
    fn close(&mut self) {
        self.message = None;
        self.until = None;
        self.changed = true;
    }
}

/// Turns what the store reports into messages, once each.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SaveWatch {
    /// The count of failed writes of the last turn.
    seen: u32,
    /// The user was told of a failure and not yet that saving works.
    failing: bool,
}

impl SaveWatch {
    /// `failed_writes` went up and there is a `failure`:
    /// [`Message::save_failed`]. Else, failing before and `failure` is `None`
    /// now: "Saved". Else `None`.
    pub fn turn(&mut self, failed_writes: u32, failure: Option<&str>) -> Option<Message> {
        let failed_again = failed_writes > self.seen;
        self.seen = failed_writes;
        match failure {
            Some(reason) if failed_again => {
                self.failing = true;
                Some(Message::save_failed(reason))
            }
            None if self.failing => {
                self.failing = false;
                Some(Message::done("Saved"))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
#[expect(
    clippy::unchecked_time_subtraction,
    reason = "test times are built from constants that cannot underflow"
)]
mod tests {
    use super::*;
    use crate::core::command::Command;
    use crate::shell::export::ExportError;
    use crate::shell::export_menu::{ExportDestination, ExportFormat, ExportRequest, ExportWhat};
    use std::io;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    const MS: Duration = Duration::from_millis(1);
    const HOUR: Duration = Duration::from_secs(3600);

    /// What the system says when the storage is full.
    const FULL: &str = "/files/a.draw: No space left on device (os error 28)";

    fn shown(board: &MessageBoard) -> Option<&str> {
        board.message().map(|message| message.text.as_str())
    }

    fn write_error(code: i32) -> ExportError {
        ExportError::Write {
            path: PathBuf::from("/files/a.png"),
            source: io::Error::from_raw_os_error(code),
        }
    }

    // ---- AC-1 one message ---------------------------------------------------

    #[test]
    fn new_message_replaces_the_old_one() {
        // Arrange: a message with a button, 7 of its 8 seconds gone.
        let start = Instant::now();
        let later = start + Duration::from_secs(7);
        let mut board = MessageBoard::default();
        assert_eq!(board.message(), None);
        board.show(Message::page_cleared(0, false, 3), start);
        assert!(board.tick(start));

        // Act
        board.show(Message::done("Saved"), later);

        // Assert: only the new one, with all of its own time.
        assert_eq!(board.message(), Some(&Message::done("Saved")));
        assert_eq!(board.wake_in(later), Some(SHOWN));
        assert!(board.tick(later), "the new message must be drawn");
        assert!(!board.tick(start + SHOWN_WITH_ACTION));
        assert_eq!(shown(&board), Some("Saved"));

        // Act: a failure replaces it, and is itself replaced.
        board.show(Message::failed("Could not save"), later);
        assert_eq!(shown(&board), Some("Could not save"));
        assert_eq!(board.wake_in(later), None);
        board.show(Message::done("Undone"), later);

        // Assert
        assert_eq!(shown(&board), Some("Undone"));
        assert_eq!(board.wake_in(later), Some(SHOWN));
    }

    // ---- AC-2 timing --------------------------------------------------------

    #[test]
    fn message_expires_once() {
        assert_eq!(SHOWN, Duration::from_secs(4));
        assert_eq!(SHOWN_WITH_ACTION, Duration::from_secs(8));
        for (message, life) in [
            (Message::done("Saved"), SHOWN),
            (Message::page_cleared(0, false, 3), SHOWN_WITH_ACTION),
        ] {
            // Arrange
            let start = Instant::now();
            let mut board = MessageBoard::default();
            assert!(!board.tick(start), "nothing to draw yet");
            assert_eq!(board.wake_in(start), None);
            assert_eq!(message.lifetime(), Some(life));

            // Act
            board.show(message, start);

            // Assert: drawn once, then the loop sleeps until the end.
            assert!(board.tick(start));
            assert!(!board.tick(start));
            assert_eq!(board.wake_in(start), Some(life));
            let second = Duration::from_secs(1);
            assert_eq!(board.wake_in(start + second), Some(life - second));
            assert!(!board.tick(start + life - MS));
            assert!(board.message().is_some());

            // Act, Assert: a late turn does not ask for a negative time.
            assert_eq!(board.wake_in(start + life + MS), Some(Duration::ZERO));

            // Act, Assert: it goes at its end, with one redraw and no wake.
            assert!(board.tick(start + life));
            assert_eq!(board.message(), None);
            assert_eq!(board.wake_in(start + life), None);
            assert!(!board.tick(start + life + MS));
        }
    }

    #[test]
    fn failure_stays_until_tapped() {
        // Arrange
        let start = Instant::now();
        let mut board = MessageBoard::default();
        let failure = Message::save_failed("denied");
        assert_eq!(failure.lifetime(), None);

        // Act
        board.show(failure.clone(), start);

        // Assert: no wake, and still there after an hour.
        assert!(board.tick(start));
        assert_eq!(board.wake_in(start), None);
        assert!(!board.tick(start + HOUR));
        assert_eq!(board.message(), Some(&failure));

        // Act: a tap on its text closes it and runs nothing.
        assert_eq!(board.tap(MessageTap::Body), None);

        // Assert
        assert_eq!(board.message(), None);
        assert!(board.tick(start + HOUR));
        assert!(!board.tick(start + HOUR));

        // Act, Assert: its button closes it too, and answers once.
        board.show(failure, start);
        assert_eq!(
            board.tap(MessageTap::Action),
            Some(MessageAction::SaveAgain)
        );
        assert_eq!(board.message(), None);
        assert_eq!(board.tap(MessageTap::Action), None);
    }

    #[test]
    fn tap_on_the_text_leaves_a_done_message() {
        // Arrange
        let start = Instant::now();
        let mut board = MessageBoard::default();
        let cleared = Message::page_cleared(0, false, 3);
        board.show(cleared.clone(), start);
        assert!(board.tick(start));

        // Act
        let action = board.tap(MessageTap::Body);

        // Assert: a near miss does not lose Undo.
        assert_eq!(action, None);
        assert_eq!(board.message(), Some(&cleared));
        assert!(!board.tick(start));
        assert_eq!(board.wake_in(start), Some(SHOWN_WITH_ACTION));
    }

    #[test]
    fn undo_goes_when_the_drawing_moves_on() {
        let start = Instant::now();
        for (revision, page, stays) in [(7, 1, true), (8, 1, false), (6, 1, false), (7, 0, false)] {
            // Arrange
            let mut board = MessageBoard::default();
            board.show(Message::page_cleared(1, false, 7), start);
            assert!(board.tick(start));

            // Act
            board.drop_stale(revision, page);

            // Assert
            assert_eq!(board.message().is_some(), stays, "{revision} {page}");
            assert_eq!(board.tick(start), !stays, "{revision} {page}");
        }
        for other in [Message::done("Saved"), Message::save_failed("denied")] {
            // Arrange
            let mut board = MessageBoard::default();
            board.show(other.clone(), start);
            assert!(board.tick(start));

            // Act
            board.drop_stale(99, 5);

            // Assert
            assert_eq!(board.message(), Some(&other));
            assert!(!board.tick(start));
        }
    }

    /// T257 AC-5.
    #[test]
    fn unlock_message_is_dropped_on_another_page() {
        let id = crate::core::document::ShapeId(4);
        let message = Message::image_locked(id, 1);
        let unlock = MessageAction::Unlock { id, page: 1 };
        assert_eq!(message, Message::done("It is locked.").with_action(unlock));
        assert_eq!((unlock.label(), unlock.command()), ("Unlock", None));

        // It belongs to a page, not to a revision.
        for (revision, page, stays) in [(7, 1, true), (8, 1, true), (7, 0, false), (7, 2, false)] {
            // Arrange
            let mut board = MessageBoard::default();
            board.show(message.clone(), Instant::now());

            // Act
            board.drop_stale(revision, page);

            // Assert
            assert_eq!(board.message().is_some(), stays, "{revision} {page}");
        }
    }

    /// T259 AC-2.
    #[test]
    fn move_it_is_dropped_on_another_page() {
        let id = crate::core::document::ShapeId(4);
        let action = MessageAction::MoveImage { id, page: 1 };
        assert_eq!((action.label(), action.command()), ("Move it", None));
        for (page, stays) in [(1, true), (0, false), (2, false)] {
            let mut board = MessageBoard::default();
            board.show(Message::done("Done").with_action(action), Instant::now());
            board.drop_stale(7, page);
            assert_eq!(board.message().is_some(), stays, "{page}");
        }
    }

    // ---- AC-5 what is said --------------------------------------------------

    #[test]
    fn page_deleted_names_the_page() {
        // Arrange: page 3 went, and page 2 is the one shown now.
        let start = Instant::now();
        let message = Message::page_deleted(2, 1, 7);

        // Assert: counted from 1, and *Undo* belongs to the page shown.
        let undo = MessageAction::Undo {
            revision: 7,
            page: 1,
        };
        assert_eq!(message, Message::done("Page 3 deleted").with_action(undo));

        // Act, Assert: it stays while that page is shown.
        for (page, stays) in [(1, true), (2, false)] {
            let mut board = MessageBoard::default();
            board.show(message.clone(), start);
            board.drop_stale(7, page);
            assert_eq!(board.message().is_some(), stays, "{page}");
        }
    }

    #[test]
    fn texts_follow_the_outcome() {
        // A cleared page, counted from 1.
        let undo = MessageAction::Undo {
            revision: 7,
            page: 1,
        };
        assert_eq!(
            Message::page_cleared(1, false, 7),
            Message::done("Page 2 cleared").with_action(undo)
        );
        assert_eq!(
            Message::page_cleared(1, true, 7),
            Message::done("Page 2 cleared. What is locked stayed").with_action(undo)
        );
        assert_eq!(Message::done("a").kind, MessageKind::Done);
        assert_eq!(Message::done("a").action, None);
        assert_eq!(Message::failed("a").kind, MessageKind::Failed);
        assert_eq!(Message::failed("a").action, None);

        // Written files: the folder's name and the file's, never the path.
        for (path, text) in [
            ("/home/x/Pictures/a.png", "Saved to Pictures: a.png"),
            ("a.png", "Saved: a.png"),
            ("/a.png", "Saved: a.png"),
        ] {
            assert_eq!(
                Message::png_exported(&Ok(PathBuf::from(path))),
                Message::done(text)
            );
            assert_eq!(
                Message::svg_exported(&Ok(PathBuf::from(path))),
                Message::done(text)
            );
        }

        // Failures: only a full storage is explained.
        let png = |text: &str| Message::failed(text).with_action(MessageAction::ExportPngAgain);
        let svg = |text: &str| Message::failed(text).with_action(MessageAction::ExportSvgAgain);
        let save = |text: &str| Message::failed(text).with_action(MessageAction::SaveAgain);
        let full = Err(write_error(28));
        let denied = Err(write_error(13));
        assert_eq!(
            Message::png_exported(&full),
            png("Could not export the PNG: the storage is full")
        );
        assert_eq!(
            Message::svg_exported(&full),
            svg("Could not export the SVG: the storage is full")
        );
        assert_eq!(
            Message::png_exported(&denied),
            png("Could not export the PNG")
        );
        assert_eq!(
            Message::svg_exported(&denied),
            svg("Could not export the SVG")
        );
        assert_eq!(
            Message::png_exported(&Err(ExportError::Pixels)),
            png("Could not export the PNG")
        );
        assert_eq!(
            Message::save_failed(FULL),
            save("Could not save: the storage is full")
        );
        assert_eq!(
            Message::save_failed("/files/a.draw: Permission denied (os error 13)"),
            save("Could not save")
        );
    }

    /// T254 AC-5.
    #[test]
    fn pdf_progress_stays_and_stops() {
        let message = Message::pdf_progress(2, 12);
        assert_eq!(message.text, "Page 2 of 12");
        assert_eq!(message.action, Some(MessageAction::StopPdf));
        assert_eq!(MessageAction::StopPdf.label(), "Stop");
        assert_eq!(MessageAction::StopPdf.command(), None);

        let now = Instant::now();
        let mut board = MessageBoard::default();
        board.show(message, now);
        board.tick(now + HOUR);
        assert_eq!(shown(&board), Some("Page 2 of 12"));
    }

    #[test]
    fn actions_name_their_button_and_command() {
        let undo = MessageAction::Undo {
            revision: 1,
            page: 0,
        };
        for (action, label, command) in [
            (undo, "Undo", Command::Undo),
            (MessageAction::SaveAgain, "Try again", Command::SaveFile),
            (
                MessageAction::ExportPngAgain,
                "Try again",
                Command::ExportView,
            ),
            (
                MessageAction::ExportSvgAgain,
                "Try again",
                Command::ExportSvg,
            ),
        ] {
            assert_eq!(action.label(), label);
            assert_eq!(action.command(), Some(command));
        }

        // An export with its choices is no command.
        let again = MessageAction::ExportAgain(ExportRequest {
            what: ExportWhat::Page,
            format: ExportFormat::Png,
            transparent: true,
            to: ExportDestination::Share,
            page: 3,
        });
        assert_eq!(again.label(), "Try again");
        assert_eq!(again.command(), None);
    }

    #[test]
    fn saved_to_names_the_folder_and_the_file() {
        for (path, text) in [
            ("/home/x/Documents/a.svg", "Saved to Documents: a.svg"),
            ("a.svg", "Saved: a.svg"),
        ] {
            assert_eq!(Message::saved_to(Path::new(path)), Message::done(text));
        }
    }

    #[test]
    fn save_watch_speaks_once_per_failed_write() {
        // Arrange
        let mut watch = SaveWatch::default();
        let saved = Some(Message::done("Saved"));
        let failed = Some(Message::save_failed(FULL));

        // Act, Assert: saves that work say nothing.
        assert_eq!(watch.turn(0, None), None);

        // Each failed write speaks once, also with the reason of the last.
        assert_eq!(watch.turn(1, Some(FULL)), failed);
        assert_eq!(watch.turn(1, Some(FULL)), None);
        assert_eq!(watch.turn(2, Some(FULL)), failed);
        assert_eq!(watch.turn(2, Some(FULL)), None);

        // The first save that works says so, once.
        assert_eq!(watch.turn(2, None), saved);
        assert_eq!(watch.turn(2, None), None);

        // A write that failed and worked again within one turn is no news,
        // unless the user was told of a failure.
        assert_eq!(watch.turn(3, None), None);
        assert_eq!(watch.turn(4, Some(FULL)), failed);
        assert_eq!(watch.turn(5, None), saved);
        assert_eq!(watch.turn(5, None), None);
    }
}
