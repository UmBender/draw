//! The insert menu: photos, image files, PDF pages and what draw copied (T259).

use std::collections::VecDeque;
use std::path::Path;
use std::time::Instant;

use draw_core::machine::Effect;
use draw_sys::android::clipboard::{ClipInfo, ClipKind};
use draw_sys::android::images::{ImageOutcome, ImageRequestError, ImageSource};
use draw_sys::android::incoming::IncomingFile;
use draw_sys::android::lifecycle::SafeInsets;
use draw_sys::platform::Platform;

use crate::core::background::BackgroundImage;
use crate::core::camera::Camera;
use crate::core::command::{Command, Tool};
use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::shell::app::{TabletShell, apply_editor};
use crate::shell::image_source::ImagePicker;
use crate::shell::message::{Message, MessageAction};
use crate::shell::pdf_chooser::{DOCK_MARGIN, MARGIN, PdfEntry};
use crate::shell::tablet_ui::{ActivePopover, DockControl, DockControlKind, DockEdge, safe_rect};
use crate::shell::ui_shapes::Icon;

/// One row of the insert menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertItem {
    /// An image from the gallery.
    Photo,
    /// A new photo from the camera.
    Camera,
    /// An image from a file.
    File,
    /// Pages of a PDF.
    Pdf,
    /// The shapes draw copied.
    Paste,
}

impl InsertItem {
    /// Every row, in the order of the menu.
    pub const ALL: [Self; 5] = [
        Self::Photo,
        Self::Camera,
        Self::File,
        Self::Pdf,
        Self::Paste,
    ];

    /// The text of the row.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Photo => "Photo",
            Self::Camera => "Take a photo",
            Self::File => "Image file",
            Self::Pdf => "PDF",
            Self::Paste => "Paste",
        }
    }

    /// The muted text under the label; only *Paste* depends on `paste`.
    #[must_use]
    pub const fn note(self, paste: PasteKind) -> &'static str {
        match self {
            Self::Photo => "From the gallery",
            Self::Camera => "",
            Self::File => "PNG, JPEG, WebP, HEIF",
            Self::Pdf => "Choose which pages",
            Self::Paste => match paste {
                PasteKind::Shapes => "Copied shapes",
                PasteKind::Text => "Text",
                PasteKind::Image => "Image",
                PasteKind::Other => "Cannot be pasted here",
                PasteKind::Nothing => "Nothing copied",
            },
        }
    }

    /// The icon of the row.
    #[must_use]
    pub const fn icon(self) -> Icon {
        match self {
            Self::Photo => Icon::Photo,
            Self::Camera => Icon::Camera,
            Self::File => Icon::ImageFile,
            Self::Pdf => Icon::Pdf,
            Self::Paste => Icon::Paste,
        }
    }

    /// Whether the row can be chosen; only *Paste* depends on `paste`.
    #[must_use]
    pub const fn is_enabled(self, paste: PasteKind) -> bool {
        !matches!(
            (self, paste),
            (Self::Paste, PasteKind::Other | PasteKind::Nothing)
        )
    }
}

/// What *Paste* gives now (ADR-T261-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteKind {
    /// The shapes copied in draw.
    Shapes,
    /// The text of the clipboard.
    Text,
    /// The image of the clipboard.
    Image,
    /// A clip draw cannot use.
    Other,
    /// Nothing was copied.
    Nothing,
}

/// The newest copy: `copied` says whether draw copied shapes, `remembered` is
/// the stamp of the clip at that moment.
#[must_use]
pub fn paste_kind(clip: Option<ClipInfo>, copied: bool, remembered: Option<i64>) -> PasteKind {
    let clip = clip.unwrap_or(ClipInfo::EMPTY);
    let from_draw = clip.own || remembered == Some(clip.stamp);
    match clip.kind {
        ClipKind::Empty if copied => PasteKind::Shapes,
        ClipKind::Empty => PasteKind::Nothing,
        _ if copied && from_draw => PasteKind::Shapes,
        ClipKind::Text => PasteKind::Text,
        ClipKind::Image => PasteKind::Image,
        ClipKind::Other => PasteKind::Other,
    }
}

/// Width of the popover when the window has room for it.
const WIDTH: f32 = 350.0;
/// Height of one row.
const ROW: f32 = 56.0;
/// Room around the rows.
const PAD: f32 = 8.0;

/// The controls of the popover, in local coordinates, and its size: one column
/// of rows 56 dp high, 350 dp wide or as wide as `safe`.
#[must_use]
pub fn layout(safe: Aabb) -> (Vec2, Vec<DockControl>) {
    let width = safe.width().min(WIDTH);
    let mut bottom = PAD;
    let rows = InsertItem::ALL
        .into_iter()
        .map(|item| {
            let min = Vec2::new(PAD, bottom);
            bottom += ROW;
            DockControl {
                kind: DockControlKind::Insert(item),
                rect: Aabb::from_corners(min, Vec2::new(width - PAD, bottom)),
            }
        })
        .collect();
    (Vec2::new(width, bottom + PAD), rows)
}

/// Runs a choice; returns whether to draw again.
pub fn choose(
    item: InsertItem,
    editor: &mut Editor,
    shell: &mut TabletShell,
    effects: &mut Vec<Effect>,
) -> bool {
    shell.ui.popover = ActivePopover::None;
    match item {
        InsertItem::Photo => shell.image_asked = Some(ImageSource::Photos),
        InsertItem::Camera => shell.image_asked = Some(ImageSource::Camera),
        InsertItem::File => shell.image_asked = Some(ImageSource::File),
        InsertItem::Pdf => shell.pdf_asked = Some(PdfEntry::Canvas),
        // The app reads the clipboard after the input (ADR-T261-1).
        InsertItem::Paste => {
            if editor.text_edit().is_none() {
                apply_editor(editor, Command::SetTool(Tool::Select), effects);
            }
            shell.paste_asked = true;
        }
    }
    true
}

/// The screen rectangle an image may use: the safe area less the margin, and
/// less the dock margin on the side of the dock. The safe area when that leaves
/// nothing.
#[must_use]
pub fn free_view(viewport: Vec2, insets: SafeInsets, dock: DockEdge) -> Aabb {
    let safe = safe_rect(viewport, insets);
    let margin = |side| if dock == side { DOCK_MARGIN } else { MARGIN };
    let min = safe.min + Vec2::new(margin(DockEdge::Left), margin(DockEdge::Top));
    let max = safe.max - Vec2::new(margin(DockEdge::Right), MARGIN);
    if min.x < max.x && min.y < max.y {
        Aabb { min, max }
    } else {
        safe
    }
}

/// The world box of an image of `size` pixels, centred in `free`: as large as
/// it allows when `fill`, else a third of its width. `None` for a size or a view
/// that is not finite and positive.
#[must_use]
pub fn image_box(size: Vec2, camera: &Camera, free: Aabb, fill: bool) -> Option<Aabb> {
    let usable = |v: f32| v.is_finite() && v > 0.0;
    if ![size.x, size.y, free.width(), free.height()]
        .into_iter()
        .all(usable)
    {
        return None;
    }
    let width = if fill {
        free.width()
    } else {
        free.width() / 3.0
    };
    let scale = (width / size.x).min(free.height() / size.y);
    let half = size * (scale * 0.5);
    let center = free.center();
    Some(Aabb::from_corners(
        camera.screen_to_world(center - half),
        camera.screen_to_world(center + half),
    ))
}

/// Whether the page has no shape and no background.
#[must_use]
pub fn is_empty_page(editor: &Editor) -> bool {
    editor.document().is_empty() && editor.background().is_none()
}

/// What the messages call an image of `source`.
const fn what(source: ImageSource) -> &'static str {
    match source {
        ImageSource::Photos | ImageSource::Camera => "photo",
        ImageSource::File | ImageSource::Clipboard | ImageSource::Received => "image",
    }
}

/// Says why the image of `source` was not inserted.
fn fail(shell: &mut TabletShell, source: ImageSource, reason: &str, now: Instant) {
    let verb = match source {
        ImageSource::Clipboard => "paste",
        ImageSource::Received => "open",
        ImageSource::Photos | ImageSource::File | ImageSource::Camera => "insert",
    };
    let text = format!("Could not {verb} the {}: {reason}", what(source));
    shell.say(Message::failed(text), now);
}

/// The image of an outcome, read from its file; the reason when there is none.
fn read(outcome: ImageOutcome) -> Option<Result<BackgroundImage, String>> {
    match outcome {
        ImageOutcome::Cancelled => None,
        ImageOutcome::Failed(error) => Some(Err(error.to_string())),
        ImageOutcome::Done(image) => Some(
            std::fs::read(&image.path)
                .map_err(|error| error.to_string())
                .and_then(|bytes| {
                    BackgroundImage::from_png(bytes, Vec2::ZERO, 1.0)
                        .map_err(|error| error.to_string())
                }),
        ),
    }
}

/// Puts `image` on the page shown: locked and filling it when the page is empty,
/// else centred at the world point `at`, if there is one (T263).
pub(super) fn place(
    source: ImageSource,
    image: &BackgroundImage,
    at: Option<Vec2>,
    shell: &mut TabletShell,
    editor: &mut Editor,
    now: Instant,
) {
    let empty = is_empty_page(editor);
    let free = free_view(editor.viewport(), shell.insets, shell.ui.dock_edge);
    let bounds = image.bounds();
    let id = image_box(bounds.max - bounds.min, editor.camera(), free, empty)
        .map(|usual| match at {
            Some(at) if !empty => {
                let half = (usual.max - usual.min) * 0.5;
                Aabb::from_corners(at - half, at + half)
            }
            _ => usual,
        })
        .and_then(|bounds| editor.insert_image(image, bounds, empty));
    match id {
        None => fail(shell, source, "there is no room", now),
        Some(id) if empty => {
            editor.apply(Command::SetTool(Tool::Pen));
            let text = format!(
                "The {} fills the page and is locked. Write on it.",
                what(source)
            );
            let page = editor.page();
            shell.say(
                Message::done(text).with_action(MessageAction::MoveImage { id, page }),
                now,
            );
        }
        Some(_) => {}
    }
}

/// Asks for images and puts the ones read on the page.
#[derive(Debug)]
pub struct ImageDesk {
    /// The requests to the system.
    picker: ImagePicker,
    /// Read images that wait for their place.
    waiting: VecDeque<(ImageSource, BackgroundImage, Option<Vec2>)>,
    /// The world point of the request in flight (T263).
    at: Option<Vec2>,
    /// The image of another app that waits for its new drawing (T264).
    received: Option<BackgroundImage>,
}

impl ImageDesk {
    /// A desk whose picker keeps its files under `files_dir`.
    #[must_use]
    pub fn new(files_dir: Option<&Path>) -> Self {
        Self {
            picker: ImagePicker::new(files_dir),
            waiting: VecDeque::new(),
            at: None,
            received: None,
        }
    }

    /// Asks for the image of another app. It does not go to the open page:
    /// [`ImageDesk::take_received`] gives it when it is read.
    ///
    /// # Errors
    /// The reason the request did not start; with [`ImageRequestError::Busy`]
    /// `file` is still there.
    pub fn open_file<P: Platform>(
        &mut self,
        platform: &mut P,
        file: &IncomingFile,
    ) -> Result<(), ImageRequestError> {
        platform.request_image_file(file).map(drop)
    }

    /// Takes the image of another app, once, when it is read.
    pub fn take_received(&mut self) -> Option<BackgroundImage> {
        self.received.take()
    }

    /// Takes the request of `shell`, reads the results and places what waits.
    /// Returns whether to draw again.
    pub fn step<P: Platform>(
        &mut self,
        platform: &mut P,
        shell: &mut TabletShell,
        editor: &mut Editor,
        now: Instant,
    ) -> bool {
        let mut changed = false;
        if let Some(source) = shell.image_asked.take() {
            let at = shell.image_at.take();
            match self.picker.request(platform, source) {
                Ok(_) => self.at = at,
                Err(error) => {
                    fail(shell, source, &error.to_string(), now);
                    changed = true;
                }
            }
        }
        while let Some(result) = self.picker.poll(platform) {
            let at = if result.source == ImageSource::Clipboard {
                self.at.take()
            } else {
                None
            };
            match read(result.outcome) {
                Some(Ok(image)) if result.source == ImageSource::Received => {
                    self.received = Some(image);
                }
                Some(Ok(image)) => self.waiting.push_back((result.source, image, at)),
                Some(Err(reason)) => {
                    fail(shell, result.source, &reason, now);
                    changed = true;
                }
                None => {}
            }
        }
        while editor.active_gesture().is_none()
            && editor.text_edit().is_none()
            && shell.crop.is_none()
            && shell.drawings.is_none()
        {
            let Some((source, image, at)) = self.waiting.pop_front() else {
                break;
            };
            place(source, &image, at, shell, editor, now);
            changed = true;
        }
        changed
    }

    /// Whether a request is still running.
    #[must_use]
    pub fn is_working(&self) -> bool {
        self.picker.is_working()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::future::Future;
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    use draw_sys::android::images::{
        ImageFailure, ImageOutcome, ImageRequestError, ImageRequestId, ImageRequests, ImageResult,
        ImageSource, PickedImage,
    };
    use draw_sys::android::lifecycle::SafeInsets;
    use draw_sys::android::pdf::{PdfInfo, PdfRequests};
    use draw_sys::platform::{Platform, RawEvent, WindowMetrics};

    use draw_sys::android::clipboard::{ClipInfo, ClipKind};

    use super::{
        ImageDesk, InsertItem, PasteKind, choose, free_view, image_box, is_empty_page, layout,
        paste_kind,
    };
    use crate::core::background::BackgroundImage;
    use crate::core::camera::Camera;
    use crate::core::command::{Command, Tool};
    use crate::core::document::ShapeId;
    use crate::core::editor::Editor;
    use crate::core::geom::{Aabb, Vec2};
    use crate::core::input::{InputEvent, Modifiers, PointerButton};
    use crate::core::shape::Shape;
    use crate::shell::app::{TabletShell, dispatch_with_shell};
    use crate::shell::drawings_screen::DrawingsScreen;
    use crate::shell::export::encode_png;
    use crate::shell::image_edit::CropEdit;
    use crate::shell::message::{MessageAction, MessageKind};
    use crate::shell::pdf_chooser::{PdfChooser, PdfEntry, PdfTarget};
    use crate::shell::tablet_ui::{
        ActivePopover, DockControlKind, DockEdge, layout_dock, layout_message, layout_popover,
    };
    use crate::shell::ui_shapes::Icon;

    const VIEW: Vec2 = Vec2::new(1280.0, 800.0);

    fn must<T>(value: Option<T>, what: &str) -> T {
        value.unwrap_or_else(|| panic!("no {what}"))
    }

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Aabb {
        Aabb::from_corners(Vec2::new(x0, y0), Vec2::new(x1, y1))
    }

    #[track_caller]
    fn assert_near(found: Aabb, expected: Aabb) {
        let far = [
            found.min.x - expected.min.x,
            found.min.y - expected.min.y,
            found.max.x - expected.max.x,
            found.max.y - expected.max.y,
        ];
        assert!(
            far.iter().all(|d| d.abs() < 0.1),
            "{found:?} is not {expected:?}"
        );
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let pixels = vec![200; width as usize * height as usize * 4];
        must(encode_png(width, height, &pixels).ok(), "PNG")
    }

    /// A platform with images, whose results the test gives.
    struct ImagePlatform {
        /// `None` for a platform with no images.
        images: Option<ImageRequests>,
        asked: Vec<ImageSource>,
    }

    impl Platform for ImagePlatform {
        fn poll(&mut self, _out: &mut Vec<RawEvent>) {}

        fn window(&mut self) -> WindowMetrics {
            WindowMetrics {
                width: VIEW.x,
                height: VIEW.y,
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

        fn request_image(
            &mut self,
            source: ImageSource,
        ) -> Result<ImageRequestId, ImageRequestError> {
            self.asked.push(source);
            self.images
                .as_mut()
                .map_or(Err(ImageRequestError::Unsupported), |images| {
                    images.begin(source)
                })
        }

        fn poll_image(&mut self) -> Option<ImageResult> {
            self.images.as_mut().and_then(ImageRequests::poll)
        }
    }

    /// The whole flow over an empty page and a folder for the picked files.
    struct Rig {
        folder: PathBuf,
        platform: ImagePlatform,
        desk: ImageDesk,
        shell: TabletShell,
        editor: Editor,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    impl Rig {
        fn new(test: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("draw-insert-{}-{test}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap_or_else(|err| panic!("{}: {err}", folder.display()));
            let mut editor = Editor::new();
            editor.handle(InputEvent::Resize { size: VIEW });
            Self {
                folder,
                platform: ImagePlatform {
                    images: Some(ImageRequests::new()),
                    asked: Vec::new(),
                },
                desk: ImageDesk::new(None),
                shell: TabletShell::new(true),
                editor,
            }
        }

        /// A rig whose page has one rectangle.
        fn used(test: &str) -> Self {
            let mut rig = Self::new(test);
            rig.start_rect();
            rig.release(Vec2::new(300.0, 300.0));
            assert_eq!(rig.count(), 1);
            rig
        }

        fn count(&self) -> usize {
            self.editor.document().len()
        }

        fn press(&mut self, pos: Vec2) {
            self.editor.handle(InputEvent::PointerDown {
                pos,
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            });
        }

        fn release(&mut self, pos: Vec2) {
            self.editor.handle(InputEvent::PointerUp {
                pos,
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            });
        }

        /// Presses and moves with the Rectangle tool, without the release.
        fn start_rect(&mut self) {
            self.editor.apply(Command::SetTool(Tool::Rect));
            self.press(Vec2::new(150.0, 150.0));
            self.editor.handle(InputEvent::PointerMove {
                pos: Vec2::new(300.0, 300.0),
                mods: Modifiers::NONE,
            });
        }

        /// Taps through the events of the app.
        fn tap(&mut self, pos: Vec2) {
            let (button, mods) = (PointerButton::Left, Modifiers::NONE);
            for event in [
                InputEvent::PointerDown { pos, button, mods },
                InputEvent::PointerUp { pos, button, mods },
            ] {
                dispatch_with_shell(&mut self.editor, &mut self.shell, event, &mut Vec::new());
            }
        }

        /// Opens the menu with the `+` of the dock and taps a row.
        fn tap_item(&mut self, item: InsertItem) {
            let dock = layout_dock(VIEW, self.shell.insets, &self.shell.ui, &self.editor);
            let plus = DockControlKind::OpenPopover(ActivePopover::Insert);
            let plus = must(dock.controls.iter().find(|c| c.kind == plus), "plus").rect;
            self.tap(plus.center());
            assert_eq!(self.shell.ui.popover, ActivePopover::Insert);
            let menu = must(
                layout_popover(&dock, &self.shell.ui, &self.editor),
                "insert menu",
            );
            let row = DockControlKind::Insert(item);
            let row = must(menu.controls.iter().find(|c| c.kind == row), "row").rect;
            self.tap(row.center());
        }

        fn step(&mut self) -> bool {
            self.desk.step(
                &mut self.platform,
                &mut self.shell,
                &mut self.editor,
                Instant::now(),
            )
        }

        /// Asks for an image, which the platform then waits for.
        fn ask(&mut self, source: ImageSource) {
            self.shell.image_asked = Some(source);
            self.step();
            assert_eq!(self.shell.image_asked, None);
            assert_eq!(self.platform.asked.last(), Some(&source));
        }

        /// Asks for an image and ends the request with `outcome`.
        fn deliver(&mut self, source: ImageSource, outcome: ImageOutcome) -> bool {
            self.ask(source);
            let images = must(self.platform.images.as_mut(), "images");
            let id = must(images.pending(), "request");
            assert!(images.deliver(id.get(), outcome));
            self.step()
        }

        /// Picks a file with these bytes.
        fn pick(&mut self, source: ImageSource, bytes: &[u8]) -> bool {
            let path = self.folder.join("picked.png");
            fs::write(&path, bytes).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            self.deliver(source, done(&path))
        }

        /// The shape on top, which must be an image, and its box on the screen.
        fn image(&self) -> (ShapeId, Aabb) {
            match self.editor.document().shapes().last() {
                Some((id, Shape::Image { a, b, .. })) => {
                    let camera = self.editor.camera();
                    let corners = [*a, *b].map(|corner| camera.world_to_screen(corner));
                    (id, Aabb::from_corners(corners[0], corners[1]))
                }
                other => panic!("no image on top: {other:?}"),
            }
        }

        fn is_locked(&self, id: ShapeId) -> bool {
            self.editor.document().is_locked(id)
        }

        fn failure(&self) -> String {
            let message = must(self.shell.messages.message(), "message");
            assert_eq!(message.kind, MessageKind::Failed, "{message:?}");
            message.text.clone()
        }
    }

    fn done(path: &Path) -> ImageOutcome {
        ImageOutcome::Done(PickedImage {
            name: "picked.png".to_owned(),
            path: path.to_path_buf(),
        })
    }

    // ---- AC-1 menu ----------------------------------------------------------

    #[test]
    fn menu_lists_the_sources() {
        let expected = [
            (InsertItem::Photo, "Photo", "From the gallery", Icon::Photo),
            (InsertItem::Camera, "Take a photo", "", Icon::Camera),
            (
                InsertItem::File,
                "Image file",
                "PNG, JPEG, WebP, HEIF",
                Icon::ImageFile,
            ),
            (InsertItem::Pdf, "PDF", "Choose which pages", Icon::Pdf),
            (InsertItem::Paste, "Paste", "Copied shapes", Icon::Paste),
        ];
        assert_eq!(InsertItem::ALL, expected.map(|(item, ..)| item));
        for (item, label, note, icon) in expected {
            assert_eq!(item.label(), label);
            assert_eq!(item.note(PasteKind::Shapes), note);
            assert_eq!(item.icon(), icon);
            assert!(Icon::ALL.contains(&icon), "{icon:?}");
            assert!(item.is_enabled(PasteKind::Shapes));
            let is_paste = item == InsertItem::Paste;
            assert_eq!(item.is_enabled(PasteKind::Nothing), !is_paste);
            let without = if is_paste { "Nothing copied" } else { note };
            assert_eq!(item.note(PasteKind::Nothing), without);
        }

        // One column, in that order.
        let (size, rows) = layout(rect(0.0, 0.0, 1280.0, 800.0));
        assert!((size.x - 350.0).abs() < 0.1, "{size:?}");
        let kinds: Vec<_> = rows.iter().map(|row| row.kind).collect();
        assert_eq!(kinds, InsertItem::ALL.map(DockControlKind::Insert));
        assert!(rows.iter().all(|r| (r.rect.height() - 56.0).abs() < 0.1));
        let is_below = |pair: &[_]| {
            let [a, b]: [Aabb; 2] = [pair[0], pair[1]];
            b.min.y >= a.max.y && (a.min.x - b.min.x).abs() < 0.1
        };
        let rects: Vec<Aabb> = rows.iter().map(|row| row.rect).collect();
        assert!(rects.windows(2).all(is_below), "{rects:?}");
    }

    #[test]
    fn choices_ask_for_their_source() {
        for (item, source) in [
            (InsertItem::Photo, ImageSource::Photos),
            (InsertItem::Camera, ImageSource::Camera),
            (InsertItem::File, ImageSource::File),
        ] {
            // Act: by the menu itself.
            let mut rig = Rig::new(&format!("choice-{item:?}"));
            rig.tap_item(item);

            // Assert
            assert_eq!(rig.shell.image_asked, Some(source));
            assert_eq!(rig.shell.pdf_asked, None);
            assert_eq!(rig.shell.ui.popover, ActivePopover::None);
            assert_eq!(rig.count(), 0);

            // Act, Assert: the platform is asked once.
            rig.step();
            rig.step();
            assert_eq!(rig.platform.asked, [source]);
            assert_eq!(rig.shell.image_asked, None);
        }
    }

    /// T261 AC-2: the table of *Which copy is pasted*, row by row.
    #[test]
    fn paste_takes_the_newest_copy() {
        let clip = |kind, own, stamp| Some(ClipInfo { kind, own, stamp });
        let kinds = [
            (ClipKind::Text, PasteKind::Text),
            (ClipKind::Image, PasteKind::Image),
            (ClipKind::Other, PasteKind::Other),
        ];

        // No system clipboard, or an empty one: the shapes of draw.
        for none in [None, clip(ClipKind::Empty, false, 0)] {
            for remembered in [None, Some(0), Some(7)] {
                assert_eq!(paste_kind(none, true, remembered), PasteKind::Shapes);
                assert_eq!(paste_kind(none, false, remembered), PasteKind::Nothing);
            }
        }
        for (kind, theirs) in kinds {
            // The clip of draw, or the one that was there at the last copy.
            assert_eq!(
                paste_kind(clip(kind, true, 9), true, None),
                PasteKind::Shapes
            );
            let same = paste_kind(clip(kind, false, 7), true, Some(7));
            assert_eq!(same, PasteKind::Shapes);
            // A newer clip of another app.
            for remembered in [None, Some(7)] {
                let newer = paste_kind(clip(kind, false, 9), true, remembered);
                assert_eq!(newer, theirs, "{kind:?} {remembered:?}");
            }
            // No shapes: what the clip has, whoever wrote it.
            for own in [false, true] {
                let found = paste_kind(clip(kind, own, 7), false, Some(7));
                assert_eq!(found, theirs, "{kind:?} own {own}");
            }
        }
    }

    /// T261 AC-2.
    #[test]
    fn paste_row_names_the_kind_of_the_clip() {
        for (kind, note, enabled) in [
            (PasteKind::Shapes, "Copied shapes", true),
            (PasteKind::Text, "Text", true),
            (PasteKind::Image, "Image", true),
            (PasteKind::Other, "Cannot be pasted here", false),
            (PasteKind::Nothing, "Nothing copied", false),
        ] {
            assert_eq!(InsertItem::Paste.note(kind), note);
            assert_eq!(InsertItem::Paste.is_enabled(kind), enabled, "{kind:?}");
            for item in InsertItem::ALL {
                if item != InsertItem::Paste {
                    assert!(item.is_enabled(kind), "{item:?} {kind:?}");
                    assert_eq!(item.note(kind), item.note(PasteKind::Nothing));
                }
            }
        }
    }

    /// T261 AC-3.
    #[test]
    fn pasted_image_is_placed_like_an_inserted_one() {
        for used in [false, true] {
            // Act: the same image from a file and from the clipboard.
            let placed = [ImageSource::File, ImageSource::Clipboard].map(|source| {
                let name = format!("pasted-{used}-{source:?}");
                let mut rig = if used {
                    Rig::used(&name)
                } else {
                    Rig::new(&name)
                };
                assert!(rig.pick(source, &png(40, 10)));
                let (id, bounds) = rig.image();
                let message = rig.shell.messages.message().cloned();
                let state = (rig.is_locked(id), rig.editor.tool(), rig.count(), message);
                (bounds, state)
            });

            // Assert
            let [file, pasted] = placed;
            assert_near(pasted.0, file.0);
            assert_eq!(pasted.1, file.1, "used {used}");
        }

        // A failure is one of *Paste*.
        let mut rig = Rig::new("pasted-failure");
        let failed = ImageOutcome::Failed(ImageFailure::NoCamera);
        rig.deliver(ImageSource::Clipboard, failed);
        let text = format!("Could not paste the image: {}", ImageFailure::NoCamera);
        assert_eq!(rig.failure(), text);
    }

    /// T263 AC-3.
    #[test]
    fn pasted_image_is_centred_at_the_finger() {
        let finger = Vec2::new(420.0, 380.0);
        let bytes = png(40, 10);

        // Arrange: where the image goes without a point.
        let mut plain = Rig::used("at-plain");
        assert!(plain.pick(ImageSource::Clipboard, &bytes));
        let (_, usual) = plain.image();

        // Act: a page with content.
        let mut rig = Rig::used("at-used");
        rig.shell.image_at = Some(rig.editor.camera().screen_to_world(finger));
        assert!(rig.pick(ImageSource::Clipboard, &bytes));

        // Assert: the same size, around the finger, selected and free.
        let (id, bounds) = rig.image();
        let half = (usual.max - usual.min) * 0.5;
        assert_near(bounds, Aabb::from_corners(finger - half, finger + half));
        assert!(!rig.is_locked(id));
        assert_eq!(rig.editor.selection(), [id]);
        assert_eq!(rig.shell.image_at, None, "used once");

        // Act / Assert: the next one goes to the usual place.
        assert!(rig.pick(ImageSource::Clipboard, &bytes));
        assert_near(rig.image().1, usual);

        // Act / Assert: a request that fails does not leave its point behind.
        rig.shell.image_at = Some(Vec2::ZERO);
        let failed = ImageOutcome::Failed(ImageFailure::NoCamera);
        rig.deliver(ImageSource::Clipboard, failed);
        assert!(rig.pick(ImageSource::Clipboard, &bytes));
        assert_near(rig.image().1, usual);

        // Act / Assert: on an empty page it fills the page and is locked.
        let mut filled = Rig::new("at-filled");
        assert!(filled.pick(ImageSource::Clipboard, &bytes));
        let mut empty = Rig::new("at-empty");
        empty.shell.image_at = Some(empty.editor.camera().screen_to_world(finger));
        assert!(empty.pick(ImageSource::Clipboard, &bytes));
        assert_near(empty.image().1, filled.image().1);
        assert!(empty.is_locked(empty.image().0));
    }

    #[test]
    fn paste_needs_something_copied() {
        // Arrange, Act: nothing was copied.
        let mut rig = Rig::used("paste");
        rig.editor.apply(Command::SetTool(Tool::Pen));
        rig.tap_item(InsertItem::Paste);

        // Assert: nothing happened, and the menu is still there.
        assert_eq!((rig.count(), rig.editor.tool()), (1, Tool::Pen));
        assert_eq!(rig.shell.ui.popover, ActivePopover::Insert);
        assert!(!rig.shell.paste_asked);
        rig.shell.ui.popover = ActivePopover::None;

        // Act: the rectangle was copied.
        rig.editor.apply(Command::SelectAll);
        rig.editor.apply(Command::Copy);
        rig.editor.apply(Command::SetTool(Tool::Pen));
        rig.tap_item(InsertItem::Paste);

        // Assert
        assert!(rig.shell.paste_asked, "the app pastes after the input");
        assert_eq!(rig.count(), 1);
        assert_eq!(rig.shell.ui.popover, ActivePopover::None);
    }

    // ---- AC-2, AC-3 where the image goes ------------------------------------

    #[test]
    fn image_box_fills_or_takes_a_third() {
        // The view free of the dock and the insets.
        let none = SafeInsets::default();
        let top = SafeInsets { top: 24.0, ..none };
        for (insets, dock, expected) in [
            (none, DockEdge::Top, rect(16.0, 72.0, 1264.0, 784.0)),
            (top, DockEdge::Top, rect(16.0, 96.0, 1264.0, 784.0)),
            (none, DockEdge::Left, rect(72.0, 16.0, 1264.0, 784.0)),
            (none, DockEdge::Right, rect(16.0, 16.0, 1208.0, 784.0)),
        ] {
            assert_near(free_view(VIEW, insets, dock), expected);
        }
        let tiny = free_view(Vec2::new(80.0, 80.0), none, DockEdge::Top);
        assert_near(tiny, rect(0.0, 0.0, 80.0, 80.0));

        // On the screen, whatever the camera: 1248 by 712, around (640, 428).
        let free = rect(16.0, 72.0, 1264.0, 784.0);
        for camera in [
            Camera::default(),
            Camera::new(Vec2::new(-70.0, 35.0), 2.5),
            Camera::new(Vec2::new(900.0, 10.0), 0.4),
        ] {
            for (size, fill, width, height) in [
                ((2000.0, 500.0), true, 1248.0, 312.0),
                ((20.0, 5.0), true, 1248.0, 312.0),
                ((500.0, 1000.0), true, 356.0, 712.0),
                ((2000.0, 500.0), false, 416.0, 104.0),
                ((20.0, 5.0), false, 416.0, 104.0),
                ((500.0, 2000.0), false, 178.0, 712.0),
            ] {
                let size = Vec2::new(size.0, size.1);
                let world = must(image_box(size, &camera, free, fill), "box");
                let min = camera.world_to_screen(world.min);
                let max = camera.world_to_screen(world.max);
                let (x, y) = (width / 2.0, height / 2.0);
                let expected = rect(640.0 - x, 428.0 - y, 640.0 + x, 428.0 + y);
                assert_near(Aabb::from_corners(min, max), expected);
            }
        }

        // No box for no size and no view.
        let camera = Camera::default();
        for fill in [true, false] {
            for width in [0.0, -1.0, f32::NAN, f32::INFINITY] {
                for size in [Vec2::new(width, 10.0), Vec2::new(10.0, width)] {
                    assert_eq!(image_box(size, &camera, free, fill), None, "{size:?}");
                }
            }
            let empty = rect(5.0, 5.0, 5.0, 5.0);
            assert_eq!(image_box(Vec2::new(4.0, 4.0), &camera, empty, fill), None);
        }
    }

    #[test]
    fn image_on_an_empty_page_is_locked() {
        for (source, what) in [
            (ImageSource::Photos, "photo"),
            (ImageSource::Camera, "photo"),
            (ImageSource::File, "image"),
        ] {
            // Arrange: another tool than the pen.
            let mut rig = Rig::new(&format!("empty-{source:?}"));
            rig.editor.apply(Command::SetTool(Tool::Rect));
            let camera = *rig.editor.camera();
            assert!(is_empty_page(&rig.editor));
            assert!(!rig.step(), "nothing to do");

            // Act: a small image.
            assert!(rig.pick(source, &png(40, 10)));

            // Assert
            let (id, bounds) = rig.image();
            assert_near(bounds, rect(16.0, 272.0, 1264.0, 584.0));
            assert_eq!(rig.count(), 1);
            assert!(rig.is_locked(id));
            assert_eq!(rig.editor.selection(), []);
            assert_eq!(rig.editor.tool(), Tool::Pen);
            assert_eq!(*rig.editor.camera(), camera);
            assert!(!is_empty_page(&rig.editor));
            let message = must(rig.shell.messages.message(), "message");
            let text = format!("The {what} fills the page and is locked. Write on it.");
            assert_eq!((message.kind, &message.text), (MessageKind::Done, &text));
            let action = MessageAction::MoveImage { id, page: 0 };
            assert_eq!(message.action, Some(action));
        }
    }

    #[test]
    fn move_it_unlocks_the_image() {
        // Arrange
        let mut rig = Rig::new("move-it");
        rig.pick(ImageSource::Photos, &png(40, 10));
        let (id, bounds) = rig.image();
        let message = must(rig.shell.messages.message(), "message");
        let shown = layout_message(VIEW, rig.shell.insets, &rig.shell.ui, &rig.editor, message);

        // Act
        rig.tap(must(shown.button, "button").center());

        // Assert
        assert!(!rig.is_locked(id));
        assert_eq!(rig.editor.selection(), [id]);
        assert_eq!(rig.editor.tool(), Tool::Select);
        assert_eq!(rig.image(), (id, bounds));
        assert!(rig.shell.messages.message().is_none());
    }

    #[test]
    fn image_on_a_used_page_is_selected() {
        // Arrange: a page with a shape, and one with only a background.
        let shape = Rig::used("used-shape");
        let mut paper = Rig::new("used-paper");
        let image = BackgroundImage::from_png(png(6, 8), Vec2::ZERO, 1.0).ok();
        assert!(paper.editor.set_background(image));

        for mut rig in [shape, paper] {
            assert!(!is_empty_page(&rig.editor));
            let (count, camera) = (rig.count(), *rig.editor.camera());
            rig.editor.apply(Command::SetTool(Tool::Pen));

            // Act
            assert!(rig.pick(ImageSource::File, &png(40, 10)));

            // Assert: on top, a third of the free view wide, with its handles.
            let (id, bounds) = rig.image();
            assert_near(bounds, rect(432.0, 376.0, 848.0, 480.0));
            assert_eq!(rig.count(), count + 1);
            assert!(!rig.is_locked(id));
            assert_eq!(rig.editor.selection(), [id]);
            assert_eq!(rig.editor.tool(), Tool::Select);
            assert_eq!(*rig.editor.camera(), camera);
            assert!(rig.shell.messages.message().is_none());
        }
    }

    // ---- AC-4 PDF -----------------------------------------------------------

    #[test]
    fn pdf_defaults_to_this_drawing() {
        // Act
        let mut rig = Rig::new("pdf");
        rig.shell.ui.popover = ActivePopover::Insert;
        assert!(choose(
            InsertItem::Pdf,
            &mut rig.editor,
            &mut rig.shell,
            &mut Vec::new()
        ));

        // Assert: the flow that starts there ticks *This drawing*.
        assert_eq!(rig.shell.ui.popover, ActivePopover::None);
        assert_eq!(rig.shell.image_asked, None);
        let entry = must(rig.shell.pdf_asked, "PDF");
        assert_eq!(entry, PdfEntry::Canvas);
        let doc = must(PdfRequests::new().begin_open().ok(), "document");
        let info = PdfInfo {
            name: "Lista.pdf".to_owned(),
            pages: Vec::new(),
        };
        let chooser = PdfChooser::new(doc, info, entry);
        assert_eq!(chooser.target, PdfTarget::ThisDrawing);
    }

    // ---- AC-5 undo, failures and waiting ------------------------------------

    #[test]
    fn insert_is_one_undo() {
        // Locked, on an empty page.
        let mut rig = Rig::new("undo-empty");
        rig.pick(ImageSource::Photos, &png(40, 10));
        let placed = rig.image();
        assert!(rig.editor.apply(Command::Undo));
        assert_eq!(rig.count(), 0);
        assert!(!rig.editor.can_undo());
        assert!(rig.editor.apply(Command::Redo));
        assert_eq!(rig.image(), placed);
        assert!(rig.is_locked(placed.0));

        // Selected, on a page in use.
        let mut rig = Rig::used("undo-used");
        rig.pick(ImageSource::Photos, &png(40, 10));
        assert_eq!(rig.count(), 2);
        assert!(rig.editor.apply(Command::Undo));
        assert_eq!(rig.count(), 1);
        assert!(rig.editor.apply(Command::Undo));
        assert_eq!(rig.count(), 0);
    }

    #[test]
    fn failures_say_why_and_cancelling_is_silent() {
        // Cancelled.
        let mut rig = Rig::used("cancelled");
        rig.deliver(ImageSource::Photos, ImageOutcome::Cancelled);
        assert!(rig.shell.messages.message().is_none());
        assert_eq!(rig.count(), 1);

        // The platform failed.
        let failed = ImageOutcome::Failed(ImageFailure::NoCamera);
        rig.deliver(ImageSource::Camera, failed);
        let text = "Could not insert the photo: there is no camera app";
        assert_eq!(rig.failure(), text);

        // The file is not there, or is no PNG.
        let missing = rig.folder.join("missing.png");
        let reason = must(fs::read(&missing).err(), "error");
        rig.deliver(ImageSource::File, done(&missing));
        let text = format!("Could not insert the image: {reason}");
        assert_eq!(rig.failure(), text);
        let wrong = b"not a png";
        let reason = BackgroundImage::from_png(wrong.to_vec(), Vec2::ZERO, 1.0).err();
        rig.pick(ImageSource::Photos, wrong);
        let text = format!("Could not insert the photo: {}", must(reason, "error"));
        assert_eq!(rig.failure(), text);

        // Another one is on its way.
        rig.ask(ImageSource::Photos);
        rig.ask(ImageSource::File);
        let text = "Could not insert the image: another image is on its way";
        assert_eq!(rig.failure(), text);

        // Nothing changed but the first rectangle.
        assert_eq!(rig.count(), 1);
        assert!(rig.editor.apply(Command::Undo));
        assert!(!rig.editor.can_undo());

        // No images at all.
        let mut rig = Rig::new("unsupported");
        rig.platform.images = None;
        rig.ask(ImageSource::Photos);
        let text = "Could not insert the photo: there are no images here";
        assert_eq!(rig.failure(), text);
        assert!(!rig.desk.is_working());
        assert_eq!(rig.count(), 0);
    }

    /// Picks an image that has to wait. Its file goes away meanwhile.
    fn pick_waiting(rig: &mut Rig, what: &str) {
        let count = rig.count();
        rig.pick(ImageSource::Photos, &png(40, 10));
        let path = rig.folder.join("picked.png");
        fs::remove_file(&path).unwrap_or_else(|err| panic!("{what}: {err}"));
        rig.step();
        assert_eq!(rig.count(), count, "{what}");
        assert!(rig.shell.messages.message().is_none(), "{what}");
    }

    #[test]
    fn an_image_waits_for_the_gesture_and_the_text() {
        let mut rig = Rig::used("waits");

        // A gesture, which goes on.
        rig.start_rect();
        pick_waiting(&mut rig, "gesture");
        assert!(rig.editor.active_gesture().is_some());
        rig.release(Vec2::new(300.0, 300.0));
        assert_eq!(rig.count(), 2);
        assert!(rig.step());
        assert_eq!(rig.count(), 3);
        assert_eq!(rig.editor.selection(), [rig.image().0]);

        // A text, away from the shapes.
        rig.editor.apply(Command::SetTool(Tool::Text));
        rig.press(Vec2::new(100.0, 600.0));
        rig.release(Vec2::new(100.0, 600.0));
        assert!(rig.editor.text_edit().is_some());
        pick_waiting(&mut rig, "text");
        assert!(rig.editor.text_edit().is_some());
        rig.editor.apply(Command::GoToPage(0));
        assert!(rig.editor.text_edit().is_none());
        assert!(rig.step());
        assert_eq!(rig.count(), 4);

        // The crop of the image just placed.
        rig.shell.crop = CropEdit::open(&rig.editor);
        assert!(rig.shell.crop.is_some());
        pick_waiting(&mut rig, "crop");
        rig.shell.crop = None;
        assert!(rig.step());
        assert_eq!(rig.count(), 5);

        // The Drawings screen, with two images in the queue.
        let screen = DrawingsScreen::new(Path::new("no-such-folder"), None);
        rig.shell.drawings = Some(screen);
        pick_waiting(&mut rig, "drawings");
        pick_waiting(&mut rig, "drawings");
        rig.shell.drawings = None;
        rig.step();
        rig.step();
        assert_eq!(rig.count(), 7);
        assert!(!rig.step(), "nothing is left");
    }
}
