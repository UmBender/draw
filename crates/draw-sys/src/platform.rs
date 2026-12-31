//! The `Platform` trait and the raw events it delivers (ADR-T140-1).
//!
//! `draw-sys` cannot depend on `draw-core` (`tests/deps.rs`), so the events
//! are raw: the shell translates them into editor input.

use std::future::Future;
use std::time::{Duration, Instant};

use crate::android::images::{ImageRequestError, ImageRequestId, ImageResult, ImageSource};
use crate::android::incoming::{Incoming, IncomingFile};
use crate::android::pdf::{PdfError, PdfEvent, PdfId, PdfPageRequest};
use crate::android::session::{
    AddressResult, AddressWrite, AddressWriteId, SessionError, SessionMessage,
};
use crate::android::storage::{FileRequest, FileRequestError, FileRequestId, FileResult};

/// A seat device of a Wayland seat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Device {
    /// `wl_keyboard`.
    Keyboard,
    /// `wl_pointer`.
    Pointer,
    /// `wl_touch`.
    Touch,
}

/// One backend event worth recording (ADR-T47-1): the seat, keyboard and
/// tablet events that explain input bugs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendEvent {
    /// `wl_seat.capabilities`, with the announced devices.
    Capabilities {
        /// The seat has a keyboard.
        keyboard: bool,
        /// The seat has a pointer.
        pointer: bool,
        /// The seat has a touch screen.
        touch: bool,
    },
    /// The backend asked the seat for a device.
    DeviceCreated(Device),
    /// The backend released a device whose capability went away.
    DeviceReleased(Device),
    /// `wl_keyboard.enter`: the window got keyboard focus.
    KeyboardEnter,
    /// `wl_keyboard.leave`: the window lost keyboard focus.
    KeyboardLeave,
    /// `wl_keyboard.key`.
    Key {
        /// evdev scancode (the XKB keycode minus 8).
        code: u32,
        /// 0 released, 1 pressed, 2 repeated by the compositor.
        state: u32,
        /// `Ctrl` was held.
        ctrl: bool,
        /// `Alt` was held.
        alt: bool,
    },
    /// `wl_keyboard.repeat_info`.
    RepeatInfo {
        /// Repeats per second; 0 turns repeat off.
        rate: i32,
        /// Delay before the first repeat, in milliseconds.
        delay: i32,
    },
    /// The key repeat timer woke the loop.
    RepeatTimer {
        /// Timer expirations since the last read.
        expirations: u64,
    },
    /// `wl_keyboard.keymap`.
    Keymap,
    /// `wl_keyboard.keymap` with no usable keymap; the last one stays
    /// (ADR-T79-1).
    KeymapIgnored {
        /// `wl_keyboard.keymap_format`; 0 is `no_keymap`.
        format: u32,
        /// Size of the keymap in bytes.
        size: u32,
    },
    /// A tablet tool was added.
    ToolAdded,
    /// A tablet tool was removed.
    ToolRemoved,
    /// A tablet tool came into proximity of the window.
    ProximityIn,
    /// A tablet tool left proximity.
    ProximityOut,
    /// The display connection failed with a protocol error.
    ProtocolError {
        /// `wl_display_get_error`.
        errno: i32,
    },
}

/// A [`BackendEvent`] and when the backend saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendRecord {
    /// When the backend saw the event.
    pub at: Instant,
    /// The event.
    pub event: BackendEvent,
}

/// What a `wl_seat.capabilities` event does to one seat device (ADR-T44-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceChange {
    /// Ask the seat for the device and add its listener.
    Create,
    /// Release the device: its capability is gone.
    Release,
    /// Leave the device as it is.
    Keep,
}

/// What to do with a seat device that `exists` (or not) when its
/// capability is `announced` (or not) by a `capabilities` event. A
/// capability announced again keeps the device it already has.
#[must_use]
pub fn device_change(exists: bool, announced: bool) -> DeviceChange {
    match (exists, announced) {
        (false, true) => DeviceChange::Create,
        (true, false) => DeviceChange::Release,
        _ => DeviceChange::Keep,
    }
}

/// Whether seat devices of a `wl_seat` bound at `version` have the
/// `release` request (version 3 and later).
#[must_use]
pub fn has_release_request(version: u32) -> bool {
    version >= 3
}

/// Whether a plain pointer motion or button event is dropped because a
/// tablet tool is in proximity of the window (ADR-T40-1). `in_proximity`
/// holds, for every known tool, whether it is in proximity.
#[must_use]
pub fn pointer_shadowed_by_pen(in_proximity: impl IntoIterator<Item = bool>) -> bool {
    in_proximity.into_iter().any(|focused| focused)
}

/// A key as the platform reports it. Only the keys the shell reads have
/// their own variant; the rest are [`RawKey::Other`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RawKey {
    /// A letter key, `'A'..='Z'`.
    Letter(char),
    /// A digit key on the main row, `0..=9`.
    Digit(u8),
    /// Escape.
    Escape,
    /// Space bar.
    Space,
    /// Tab.
    Tab,
    /// Backspace.
    Backspace,
    /// Delete.
    Delete,
    /// Enter, either the main or the keypad one.
    Enter,
    /// Home.
    Home,
    /// End.
    End,
    /// Left arrow.
    ArrowLeft,
    /// Right arrow.
    ArrowRight,
    /// Up arrow.
    ArrowUp,
    /// Down arrow.
    ArrowDown,
    /// `[`.
    BracketLeft,
    /// `]`.
    BracketRight,
    /// Left shift.
    LeftShift,
    /// Right shift.
    RightShift,
    /// Left control.
    LeftControl,
    /// Right control.
    RightControl,
    /// Left alt.
    LeftAlt,
    /// Right alt.
    RightAlt,
    /// Any other key, by the platform's code.
    Other(u32),
}

/// Modifiers the platform reports with a key or character (the logo key
/// is not reported: the shell ignores it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RawMods {
    /// Shift held.
    pub shift: bool,
    /// Control held.
    pub ctrl: bool,
    /// Alt held.
    pub alt: bool,
}

/// A pointer button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawButton {
    /// Primary.
    Left,
    /// Wheel button.
    Middle,
    /// Secondary.
    Right,
    /// Any other button.
    Other,
}

/// A seat (input device group) change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeatChange {
    /// A seat with this id appeared.
    Added(u32),
    /// The seat with this id went away.
    Removed(u32),
}

/// One input or window event, positions in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RawEvent {
    /// A key went down (`down`) or up.
    Key {
        /// The key.
        key: RawKey,
        /// Modifiers reported with it.
        mods: RawMods,
        /// Pressed or released.
        down: bool,
        /// An auto-repeat of a held key.
        repeat: bool,
    },
    /// A character was typed.
    Char {
        /// The character.
        ch: char,
        /// Modifiers reported with it.
        mods: RawMods,
        /// An auto-repeat of a held key.
        repeat: bool,
    },
    /// The pointer moved.
    PointerMove {
        /// Physical x.
        x: f32,
        /// Physical y.
        y: f32,
    },
    /// A pointer button went down (`down`) or up.
    Button {
        /// The button.
        button: RawButton,
        /// Physical x.
        x: f32,
        /// Physical y.
        y: f32,
        /// Pressed or released.
        down: bool,
    },
    /// The wheel turned, in platform units.
    Wheel {
        /// Horizontal amount.
        dx: f32,
        /// Vertical amount.
        dy: f32,
    },
    /// A pen sample.
    Tablet {
        /// Physical x.
        x: f32,
        /// Physical y.
        y: f32,
        /// Tip pressure in `0..=1`.
        pressure: f32,
    },
    /// The window changed size or scale.
    Resize(WindowMetrics),
    /// Keyboard focus came (`true`) or went.
    Focus(bool),
    /// A seat came or went.
    Seat(SeatChange),
    /// A backend diagnostics record, in order with the input
    /// (ADR-T162-1).
    Backend(BackendRecord),
}

/// Window size in logical pixels and physical pixels per logical pixel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowMetrics {
    /// Width in logical pixels.
    pub width: f32,
    /// Height in logical pixels.
    pub height: f32,
    /// Physical pixels per logical pixel.
    pub scale: f32,
}

/// Whether and why the app should leave its loop (ADR-T203-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseState {
    /// Nobody asked.
    Open,
    /// The user or the system asked to close the window.
    Requested,
    /// The session ends: flush the autosave before leaving (ADR-T188-1).
    SessionEnding,
}

/// The timeout of an idle wait, in milliseconds: 0 when a frame is
/// `scheduled`, -1 (no limit) without a `wait`, else `wait` rounded up and
/// at most [`i32::MAX`].
#[must_use]
pub fn idle_timeout_ms(scheduled: bool, wait: Option<Duration>) -> i32 {
    if scheduled {
        return 0;
    }
    wait.map_or(-1, |wait| {
        i32::try_from(wait.as_nanos().div_ceil(1_000_000)).unwrap_or(i32::MAX)
    })
}

/// A window and its input (ADR-T140-1). The shell is generic over it: no
/// trait objects.
pub trait Platform {
    /// Appends the events that arrived since the last poll to `out`, oldest
    /// first.
    fn poll(&mut self, out: &mut Vec<RawEvent>);

    /// The window's current size and scale.
    fn window(&mut self) -> WindowMetrics;

    /// Describes the clip without reading its content; `None` on a platform
    /// that does not describe it (ADR-T261-1).
    fn clip_info(&mut self) -> Option<crate::android::clipboard::ClipInfo> {
        None
    }

    /// The clipboard's text, `None` when empty or unavailable.
    fn clipboard_text(&mut self) -> Option<String>;

    /// Puts `text` on the clipboard.
    fn set_clipboard_text(&mut self, text: &str);

    /// Puts a PNG image on the clipboard.
    fn set_clipboard_png(&mut self, png: &[u8]);

    /// Asks for one more frame even without input.
    fn schedule_update(&mut self);

    /// Whether [`Platform::next_idle`] skips swapping buffers when nothing
    /// new was drawn.
    fn skips_idle_swap(&self) -> bool {
        false
    }

    /// Whether the window is paused or hidden and should draw nothing
    /// (T147 AC-2).
    fn paused(&self) -> bool {
        false
    }

    /// Whether the window asked to close or the session is ending (ADR-T203-2).
    fn close_state(&self) -> CloseState {
        CloseState::Open
    }

    /// Makes [`Platform::next_frame`] wait on `handle`, the raw handle of
    /// the interpreter's swap chain; `None` goes back to the platform's own
    /// pace (ADR-T218-1). A platform that swaps the buffers itself keeps
    /// the default, which does nothing.
    fn pace_frames(&mut self, _handle: Option<usize>) {}

    /// Presents the frame, unless the interpreter does (ADR-T218-1), and
    /// waits until the next one is due.
    fn next_frame(&mut self) -> impl Future<Output = ()>;

    /// Waits for events or a scheduled update when nothing needed a redraw;
    /// defaults to [`Platform::next_frame`].
    fn next_idle(&mut self) -> impl Future<Output = ()> {
        self.next_frame()
    }

    /// Current screen-edge safe-area insets in logical dp (non-zero on Android
    /// edge-to-edge displays; zero on desktop platforms).
    fn safe_insets(&self) -> crate::android::lifecycle::SafeInsets {
        crate::android::lifecycle::SafeInsets::default()
    }

    /// Drains queued multi-pointer touch/pen motion batches since the last poll
    /// (Android touch/stylus path; empty on desktop platforms).
    fn drain_motion_batches(&mut self, _out: &mut Vec<crate::android::input::MotionBatch>) {}

    /// Returns `true` once when the platform requested an immediate autosave
    /// flush (e.g. Android `onPause`/`onStop`/`onSaveInstanceState`).
    fn take_flush_autosave(&mut self) -> bool {
        false
    }

    /// Makes the next [`Platform::next_idle`] return within `wait`, `None`
    /// for no limit. The limit holds for that one call. A platform without
    /// a timed wake keeps the default, which does nothing (ADR-T240-1).
    fn wake_within(&mut self, _wait: Option<Duration>) {}

    /// Returns `true` once when the platform requested an explicit redraw
    /// (e.g. Android `onNativeWindowRedrawNeeded` or lagging `EGLSurface`
    /// dequeue); defaults to `false` on desktop platforms.
    fn take_redraw_needed(&mut self) -> bool {
        false
    }

    /// Pops the next platform diagnostic debug line, if any; defaults to
    /// `None` on desktop platforms.
    fn take_debug_log(&mut self) -> Option<String> {
        None
    }

    /// Shows or hides the soft keyboard (Android IME); does nothing on
    /// desktop platforms (ADR-T236-1).
    fn set_ime_visible(&mut self, _visible: bool) {}

    /// Whether a hardware keyboard is attached (Android); desktop platforms
    /// always have one.
    fn has_hardware_keyboard(&self) -> bool {
        true
    }

    /// Makes the soft keyboard forget its current composition, after the text
    /// changed by other means; does nothing on desktop platforms.
    fn restart_ime(&mut self) {}

    /// Tells the soft keyboard whether text is selected, which its next text
    /// or deletion replaces; does nothing on desktop platforms (T282).
    fn set_ime_selecting(&mut self, _selecting: bool) {}

    /// True once for each Back the user pressed; false on desktop platforms.
    fn take_back(&mut self) -> bool {
        false
    }

    /// Sends the app to the background, still running; does nothing on
    /// desktop platforms.
    fn leave(&mut self) {}

    /// Height in logical dp the soft keyboard covers at the bottom of the
    /// window; zero while it is closed and on desktop platforms.
    fn ime_inset_bottom_dp(&self) -> f32 {
        0.0
    }

    /// Hands a file out of the app: to the gallery, a chosen folder or the
    /// share screen (ADR-T242-1). The result comes later, from
    /// [`Platform::poll_file_result`].
    ///
    /// # Errors
    /// The reason the request did not start; always
    /// [`FileRequestError::Unsupported`] on desktop platforms.
    fn request_file(&mut self, _request: FileRequest) -> Result<FileRequestId, FileRequestError> {
        Err(FileRequestError::Unsupported)
    }

    /// Pops the oldest result of [`Platform::request_file`]; defaults to
    /// `None` on desktop platforms.
    fn poll_file_result(&mut self) -> Option<FileResult> {
        None
    }

    /// Lets the person choose a PDF and opens it (ADR-T253-1). How it ends
    /// comes later, from [`Platform::poll_pdf`]. One document is open at a
    /// time, until [`Platform::close_pdf`].
    ///
    /// # Errors
    /// The reason the opening did not start; always
    /// [`PdfError::Unsupported`] on desktop platforms.
    fn open_pdf(&mut self) -> Result<PdfId, PdfError> {
        Err(PdfError::Unsupported)
    }

    /// Asks for one page of the open document as a PNG file. The page comes
    /// later, from [`Platform::poll_pdf`].
    ///
    /// # Errors
    /// The reason the page cannot be asked for; always
    /// [`PdfError::Unsupported`] on desktop platforms.
    fn request_pdf_page(&mut self, _request: PdfPageRequest) -> Result<(), PdfError> {
        Err(PdfError::Unsupported)
    }

    /// Pops the oldest event of a PDF; defaults to `None` on desktop
    /// platforms.
    fn poll_pdf(&mut self) -> Option<PdfEvent> {
        None
    }

    /// Closes a PDF, open or opening: drops the pages that wait and removes
    /// its files. Does nothing for another document and on desktop platforms.
    fn close_pdf(&mut self, _doc: PdfId) {}

    /// Asks for one image from `source`. Its result comes from
    /// [`Platform::poll_image`].
    ///
    /// # Errors
    /// The reason the request did not start; always
    /// [`ImageRequestError::Unsupported`] on desktop platforms.
    fn request_image(&mut self, _source: ImageSource) -> Result<ImageRequestId, ImageRequestError> {
        Err(ImageRequestError::Unsupported)
    }

    /// Pops the oldest result of an image request; defaults to `None` on
    /// desktop platforms.
    fn poll_image(&mut self) -> Option<ImageResult> {
        None
    }

    /// Pops the oldest file that another app gave to draw, or why it did not
    /// arrive (ADR-T264-1); defaults to `None` on desktop platforms. The copy
    /// belongs to the caller, who opens it with [`Platform::open_pdf_file`] or
    /// [`Platform::request_image_file`], or removes it.
    fn poll_incoming(&mut self) -> Option<Incoming> {
        None
    }

    /// Pops the oldest message of a study session, or why one was refused
    /// (ADR-T232-1); defaults to `None` on desktop platforms. The copy of a
    /// lent PDF belongs to the caller, as with [`Platform::poll_incoming`].
    fn poll_session(&mut self) -> Option<Result<SessionMessage, SessionError>> {
        None
    }

    /// Asks for a file to be copied to an address that another app lends. The
    /// file has to stay until the result is in [`Platform::poll_address`].
    ///
    /// # Errors
    /// The reason the write did not start; always
    /// [`FileRequestError::Unsupported`] on desktop platforms.
    fn write_address(&mut self, _write: AddressWrite) -> Result<AddressWriteId, FileRequestError> {
        Err(FileRequestError::Unsupported)
    }

    /// Pops the oldest result of a write to an address; defaults to `None` on
    /// desktop platforms.
    fn poll_address(&mut self) -> Option<AddressResult> {
        None
    }

    /// Opens a received PDF, as [`Platform::open_pdf`] does with the one the
    /// person chooses. The copy moves to the files of the document.
    ///
    /// # Errors
    /// The reason the opening did not start; always
    /// [`PdfError::Unsupported`] on desktop platforms.
    fn open_pdf_file(&mut self, _file: &IncomingFile) -> Result<PdfId, PdfError> {
        Err(PdfError::Unsupported)
    }

    /// Asks for a received image as a PNG file, as
    /// [`Platform::request_image`] does with one from a source. The copy moves
    /// to the files of the request; with
    /// [`ImageRequestError::Busy`] it stays where it is.
    ///
    /// # Errors
    /// The reason the request did not start; always
    /// [`ImageRequestError::Unsupported`] on desktop platforms.
    fn request_image_file(
        &mut self,
        _file: &IncomingFile,
    ) -> Result<ImageRequestId, ImageRequestError> {
        Err(ImageRequestError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn device_change_announced_without_device_creates() {
        // Act
        let change = device_change(false, true);

        // Assert
        assert_eq!(change, DeviceChange::Create);
    }

    #[test]
    fn device_change_announced_with_device_keeps() {
        // Act
        let change = device_change(true, true);

        // Assert
        assert_eq!(change, DeviceChange::Keep);
    }

    #[test]
    fn device_change_withdrawn_with_device_releases() {
        // Act
        let change = device_change(true, false);

        // Assert
        assert_eq!(change, DeviceChange::Release);
    }

    #[test]
    fn device_change_withdrawn_without_device_keeps() {
        // Act
        let change = device_change(false, false);

        // Assert
        assert_eq!(change, DeviceChange::Keep);
    }

    #[test]
    fn has_release_request_needs_version_three() {
        // Act / Assert
        assert!(!has_release_request(2));
        assert!(has_release_request(3));
        assert!(has_release_request(9));
    }

    #[test]
    fn pointer_shadowed_by_pen_with_a_tool_in_proximity_is_true() {
        // Arrange: a pen in proximity, its eraser end not.
        let tools = [false, true];

        // Act
        let dropped = pointer_shadowed_by_pen(tools);

        // Assert
        assert!(dropped);
    }

    #[test]
    fn pointer_shadowed_by_pen_without_tools_in_proximity_is_false() {
        // Arrange
        let none: [bool; 0] = [];
        let away = [false, false];

        // Act / Assert
        assert!(!pointer_shadowed_by_pen(none));
        assert!(!pointer_shadowed_by_pen(away));
    }

    /// A platform with only the required methods, as the desktop ones are.
    struct Bare;

    impl Platform for Bare {
        fn poll(&mut self, _out: &mut Vec<RawEvent>) {}

        fn window(&mut self) -> WindowMetrics {
            WindowMetrics {
                width: 100.0,
                height: 100.0,
                scale: 1.0,
            }
        }

        fn clipboard_text(&mut self) -> Option<String> {
            None
        }

        fn set_clipboard_text(&mut self, _text: &str) {}

        fn set_clipboard_png(&mut self, _png: &[u8]) {}

        fn schedule_update(&mut self) {}

        fn next_frame(&mut self) -> impl Future<Output = ()> {
            std::future::ready(())
        }
    }

    #[test]
    fn platform_ime_defaults_are_no_ops() {
        // Arrange
        let mut platform = Bare;

        // Act
        platform.set_ime_visible(true);
        platform.restart_ime();
        let mut events = Vec::new();
        platform.poll(&mut events);

        // Assert
        assert!(platform.ime_inset_bottom_dp().abs() < f32::EPSILON);
        assert_eq!(events, []);
        platform.set_ime_visible(false);
    }

    /// T245 AC-1: a desktop platform has no Back and does not leave.
    #[test]
    fn platform_back_defaults_are_no_ops() {
        // Arrange
        let mut platform = Bare;

        // Act
        platform.leave();

        // Assert
        assert!(!platform.take_back());
        assert_eq!(platform.close_state(), CloseState::Open);
    }

    /// T242 AC-1: a desktop platform refuses file requests and has no results.
    #[test]
    fn platform_file_request_defaults_are_no_ops() {
        use crate::android::storage::{FileRequest, FileRequestError, FileTarget, SafMimeType};

        for target in [FileTarget::Gallery, FileTarget::Folder, FileTarget::Share] {
            // Arrange
            let mut platform = Bare;

            // Act
            let answer = platform.request_file(FileRequest {
                target,
                name: "graph.png".to_owned(),
                mime_type: SafMimeType::PngImage,
                bytes: vec![1, 2, 3],
            });

            // Assert
            assert_eq!(answer, Err(FileRequestError::Unsupported));
            assert_eq!(platform.poll_file_result(), None);
        }
    }

    /// T253 AC-1: a desktop platform refuses PDF requests and has no events.
    #[test]
    fn platform_pdf_defaults_are_no_ops() {
        use crate::android::pdf::{PdfError, PdfPageRequest, PdfRequests, PdfScale};

        // Arrange
        let mut platform = Bare;
        let doc = PdfRequests::new()
            .begin_open()
            .unwrap_or_else(|err| panic!("the opening was refused: {err}"));

        // Act
        let open = platform.open_pdf();
        let page = platform.request_pdf_page(PdfPageRequest {
            doc,
            page: 0,
            scale: PdfScale::Page,
        });
        platform.close_pdf(doc);

        // Assert
        assert_eq!(open, Err(PdfError::Unsupported));
        assert_eq!(page, Err(PdfError::Unsupported));
        assert_eq!(platform.poll_pdf(), None);
    }

    /// T258 AC-1: a desktop platform refuses image requests and has no results.
    #[test]
    fn platform_image_defaults_are_no_ops() {
        use crate::android::images::{ImageRequestError, ImageSource};

        let mut platform = Bare;
        for source in [ImageSource::Photos, ImageSource::File, ImageSource::Camera] {
            assert_eq!(
                platform.request_image(source),
                Err(ImageRequestError::Unsupported)
            );
            assert_eq!(platform.poll_image(), None);
        }
    }

    #[test]
    fn idle_timeout_covers_every_wake() {
        // Arrange: scheduled, limit, timeout in milliseconds.
        let second = Duration::from_secs(1);
        let cases = [
            (true, None, 0),
            (true, Some(second), 0),
            (false, None, -1),
            (false, Some(Duration::ZERO), 0),
            // Rounded up: a wake before the limit would find nothing to do.
            (false, Some(Duration::from_nanos(1)), 1),
            (false, Some(Duration::from_micros(1500)), 2),
            (false, Some(second * 2), 2000),
            (false, Some(Duration::MAX), i32::MAX),
        ];

        // Act, Assert
        for (scheduled, wait, timeout) in cases {
            assert_eq!(
                idle_timeout_ms(scheduled, wait),
                timeout,
                "{scheduled} {wait:?}"
            );
        }
        // A platform without a timed wake ignores the limit.
        Bare.wake_within(Some(second));
        Bare.wake_within(None);
    }

    #[test]
    fn raw_event_backend_keeps_the_record() {
        // Arrange
        let record = BackendRecord {
            at: Instant::now(),
            event: BackendEvent::Key {
                code: 44,
                state: 1,
                ctrl: true,
                alt: false,
            },
        };

        // Act
        let event = RawEvent::Backend(record);

        // Assert
        assert_eq!(event, RawEvent::Backend(record));
    }
}
