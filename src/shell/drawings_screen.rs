//! The screen with a card for each drawing (T247, ADR-T247-1).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use draw_gfx::gpu::Gpu;
use draw_sys::android::lifecycle::SafeInsets;

use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::InputEvent;
use crate::shell::app::TabletShell;
use crate::shell::drawing_store::DrawingStore;
use crate::shell::drawings::{DrawingEntry, Trashed};
use crate::shell::render_ctx::RenderCtx;

/// Width and height of a preview, in pixels.
pub const PREVIEW_SIZE: (u32, u32) = (480, 300);

/// The folder of the previews, inside the state folder.
pub const PREVIEWS_DIR: &str = "previews";

/// How far a finger may move and still tap, in dp.
pub const TAP_SLOP_DP: f32 = 10.0;

/// What the screen asks the app to do with the drawings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenRequest {
    /// Open this drawing.
    Open(PathBuf),
    /// Start an empty drawing.
    New,
    /// Give a drawing the name in the field.
    Rename {
        /// The drawing.
        path: PathBuf,
        /// The name as typed.
        typed: String,
    },
    /// Copy a drawing.
    Duplicate(PathBuf),
    /// Move a drawing to the trash.
    Delete(PathBuf),
    /// Bring a deleted drawing back.
    Restore(Trashed),
}

/// A row of the menu of a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardAction {
    /// Open the rename field.
    Rename,
    /// Copy the drawing.
    Duplicate,
    /// Delete the drawing.
    Delete,
}

/// The text field that renames a drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameField {
    /// The drawing being renamed.
    pub path: PathBuf,
    /// The name in the field.
    pub text: String,
    /// Why the name was refused, until the next edit.
    pub error: Option<String>,
}

/// A pointer that is down on the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Press {
    start: Vec2,
    last: Vec2,
    scrolling: bool,
}

/// The state of the drawings screen.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawingsScreen {
    /// The drawings, newest first.
    pub entries: Vec<DrawingEntry>,
    /// The file of the open drawing.
    pub open: Option<PathBuf>,
    /// How far the grid is scrolled, in dp.
    pub scroll: f32,
    /// The entry whose menu is open.
    pub menu: Option<usize>,
    /// The rename field, while it is open.
    pub rename: Option<RenameField>,
    press: Option<Press>,
}

impl DrawingsScreen {
    /// The screen over the drawings of `files_dir`.
    #[must_use]
    pub fn new(files_dir: &Path, open: Option<&Path>) -> Self {
        todo!()
    }

    /// Reads the list again, closes the menu, keeps the scroll in range.
    pub fn refresh(&mut self, files_dir: &Path, open: Option<&Path>) {
        todo!()
    }

    /// Whether anything changed, and what to do. Swallows every event.
    pub fn handle(
        &mut self,
        event: &InputEvent,
        viewport: Vec2,
        insets: SafeInsets,
    ) -> (bool, Option<ScreenRequest>) {
        todo!()
    }

    /// Forgets the press.
    pub fn cancel_press(&mut self) {
        todo!()
    }

    /// Closes the rename field, else the menu. False when neither is open.
    pub fn close_top(&mut self) -> bool {
        todo!()
    }
}

/// Where one card is.
#[derive(Debug, Clone, PartialEq)]
pub struct CardLayout {
    /// The entry it shows.
    pub index: usize,
    /// The whole card.
    pub card: Aabb,
    /// The preview.
    pub preview: Aabb,
    /// The `⋯` button.
    pub more: Aabb,
    /// Whether it is the open drawing.
    pub open: bool,
}

/// Where the rename panel is.
#[derive(Debug, Clone, PartialEq)]
pub struct RenameLayout {
    /// The whole panel.
    pub panel: Aabb,
    /// The text field.
    pub field: Aabb,
    /// The button that closes it.
    pub cancel: Aabb,
    /// The button that renames.
    pub confirm: Aabb,
}

/// Where everything on the screen is.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenLayout {
    /// *New drawing*.
    pub new_button: Aabb,
    /// The area the grid shows in.
    pub clip: Aabb,
    /// Cards in a row.
    pub columns: usize,
    /// The largest scroll.
    pub max_scroll: f32,
    /// Only the cards that meet `clip`.
    pub cards: Vec<CardLayout>,
    /// The rows of the card menu, while it is open.
    pub menu: Option<[(CardAction, Aabb); 3]>,
    /// The rename panel, while it is open.
    pub rename: Option<RenameLayout>,
}

/// The layout of `screen` in `viewport`.
#[must_use]
pub fn layout(screen: &DrawingsScreen, viewport: Vec2, insets: SafeInsets) -> ScreenLayout {
    todo!()
}

/// The date of a card: `Today`, `Yesterday`, `18 Dec` or `18 Dec 2025`.
#[must_use]
pub fn date_label(modified: SystemTime, now: SystemTime) -> String {
    todo!()
}

/// Does `request` and says how it went through `shell`.
pub fn serve(
    request: ScreenRequest,
    shell: &mut TabletShell,
    store: &mut DrawingStore,
    editor: &mut Editor,
    files_dir: &Path,
    unix_secs: u64,
    now: Instant,
) {
    todo!()
}

/// The preview textures of the cards, and the folder that keeps them.
pub struct Previews<G: Gpu> {
    dir: Option<PathBuf>,
    /// By [`preview_file`]; `None` is a drawing that has no preview.
    textures: HashMap<String, Option<G::Texture>>,
    rendered: u32,
}

impl<G: Gpu> Previews<G> {
    /// Previews kept in `dir`, or only in memory.
    #[must_use]
    pub fn new(dir: Option<PathBuf>) -> Self {
        todo!()
    }

    /// Makes or loads at most one missing preview of `cards`; drops the
    /// textures of the others. True when one was missing: draw, then call
    /// again.
    pub fn step(&mut self, ctx: &mut RenderCtx<G>, cards: &[&DrawingEntry], samples: u8) -> bool {
        todo!()
    }

    /// The preview of `entry`, if it is made.
    #[must_use]
    pub fn texture(&self, entry: &DrawingEntry) -> Option<&G::Texture> {
        todo!()
    }

    /// How many were rendered from a drawing, not read from the folder.
    #[must_use]
    pub fn rendered(&self) -> u32 {
        todo!()
    }

    /// Removes the files in the folder that no entry names.
    pub fn prune(&self, entries: &[DrawingEntry]) {
        todo!()
    }
}

/// The file name of the preview of `entry`.
#[must_use]
pub fn preview_file(entry: &DrawingEntry) -> String {
    todo!()
}

/// Draws the screen.
pub fn draw<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    screen: &DrawingsScreen,
    previews: &Previews<G>,
    viewport: Vec2,
    insets: SafeInsets,
    now: SystemTime,
) {
    todo!()
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::io;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use super::{
        CardAction, CardLayout, DrawingsScreen, Previews, RenameLayout, ScreenLayout,
        ScreenRequest, date_label, layout, preview_file, serve,
    };
    use crate::core::command::{Command, Tool};
    use crate::core::editor::Editor;
    use crate::core::geom::{Aabb, Vec2};
    use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
    use crate::shell::app::{TabletShell, dispatch_with_shell};
    use crate::shell::drawing_store::DrawingStore;
    use crate::shell::drawings::{self, DrawingEntry, DrawingError, MAX_NAME_CHARS};
    use crate::shell::message::{MessageAction, MessageKind};
    use crate::shell::recording::RecordingGpu;
    use crate::shell::render_ctx::RenderCtx;
    use crate::shell::tablet_ui;
    use draw_sys::android::lifecycle::SafeInsets;

    const VIEW: Vec2 = Vec2::new(1280.0, 800.0);
    const NONE: Modifiers = Modifiers::NONE;
    const DAY: u64 = 86_400;
    /// 2026-12-22 00:00:00 UTC.
    const DEC_22: u64 = 1_797_897_600;
    const SAMPLES: u8 = 4;

    fn must<T>(value: Option<T>, what: &str) -> T {
        value.unwrap_or_else(|| panic!("no {what}"))
    }

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn set_date(path: &Path, secs: u64) -> io::Result<()> {
        File::options()
            .write(true)
            .open(path)?
            .set_modified(at(secs))
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.1
    }

    fn mid(area: Aabb) -> Vec2 {
        Vec2::new(
            f32::midpoint(area.min.x, area.max.x),
            f32::midpoint(area.min.y, area.max.y),
        )
    }

    /// Whether `inner` is in `outer`, but for rounding.
    fn inside(outer: Aabb, inner: Aabb) -> bool {
        inner.min.x >= outer.min.x - 0.1
            && inner.min.y >= outer.min.y - 0.1
            && inner.max.x <= outer.max.x + 0.1
            && inner.max.y <= outer.max.y + 0.1
    }

    fn apart(a: Aabb, b: Aabb) -> bool {
        a.max.x <= b.min.x || b.max.x <= a.min.x || a.max.y <= b.min.y || b.max.y <= a.min.y
    }

    /// Whether a finger can hit `area`: 48 dp on both sides.
    fn is_target(area: Aabb) -> bool {
        area.max.x - area.min.x >= 47.9 && area.max.y - area.min.y >= 47.9
    }

    fn down(pos: Vec2) -> InputEvent {
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            mods: NONE,
        }
    }

    fn moved(pos: Vec2) -> InputEvent {
        InputEvent::PointerMove { pos, mods: NONE }
    }

    fn up(pos: Vec2) -> InputEvent {
        InputEvent::PointerUp {
            pos,
            button: PointerButton::Left,
            mods: NONE,
        }
    }

    fn key(key: Key) -> InputEvent {
        InputEvent::KeyDown { key, mods: NONE }
    }

    /// Draws one more rectangle.
    fn draw(editor: &mut Editor) {
        let len = editor.document().len();
        editor.apply(Command::SetTool(Tool::Rect));
        editor.handle(down(Vec2::new(320.0, 320.0)));
        editor.handle(moved(Vec2::new(500.0, 460.0)));
        editor.handle(up(Vec2::new(500.0, 460.0)));
        assert_eq!(editor.document().len(), len + 1);
    }

    /// The text of a drawing with `shapes` rectangles.
    fn drawing(shapes: usize) -> String {
        let mut editor = Editor::new();
        for _ in 0..shapes {
            draw(&mut editor);
        }
        editor.file().to_text()
    }

    /// An entry of a file that is not there.
    fn entry(number: usize) -> DrawingEntry {
        DrawingEntry {
            path: PathBuf::from(format!("none/{number}.draw")),
            name: number.to_string(),
            modified: at(DEC_22),
            bytes: 1,
            pages: Ok(1),
        }
    }

    /// A screen of `count` drawings that are not on the disk.
    fn screen_of(count: usize) -> DrawingsScreen {
        let mut screen = DrawingsScreen::new(Path::new("no-such-folder"), None);
        assert_eq!(screen.entries, []);
        screen.entries = (0..count).map(entry).collect();
        screen
    }

    fn laid(screen: &DrawingsScreen) -> ScreenLayout {
        layout(screen, VIEW, SafeInsets::default())
    }

    /// Sends `events`; the only request they made.
    fn send(screen: &mut DrawingsScreen, events: &[InputEvent]) -> Option<ScreenRequest> {
        let mut asked = None;
        for event in events {
            let (_, request) = screen.handle(event, VIEW, SafeInsets::default());
            assert!(asked.is_none() || request.is_none(), "two requests");
            asked = asked.or(request);
        }
        asked
    }

    fn tap(screen: &mut DrawingsScreen, pos: Vec2) -> Option<ScreenRequest> {
        send(screen, &[down(pos), up(pos)])
    }

    /// The screen over a real folder, with `A` (one shape) open.
    struct Rig {
        root: PathBuf,
        files: PathBuf,
        editor: Editor,
        store: DrawingStore,
        shell: TabletShell,
    }

    impl Rig {
        /// `others` are the name, the shapes and the date of more drawings;
        /// `A` has the date 5000.
        fn new(test: &str, others: &[(&str, usize, u64)]) -> io::Result<Self> {
            let root =
                std::env::temp_dir().join(format!("draw-screen-{}-{test}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let files = root.join("files");
            fs::create_dir_all(&files)?;
            for &(name, shapes, date) in [("A", 1, 5_000)].iter().chain(others) {
                let path = files.join(format!("{name}.draw"));
                fs::write(&path, drawing(shapes))?;
                set_date(&path, date)?;
            }
            let mut editor = Editor::new();
            editor.handle(InputEvent::Resize { size: VIEW });
            let state = Some(root.join("state"));
            let mut store = DrawingStore::new(Some(files.clone()), state, None, &editor);
            store
                .switch(&mut editor, Some(&files.join("A.draw")))
                .map_err(io::Error::other)?;
            let mut shell = TabletShell::new(true);
            shell.drawings = Some(DrawingsScreen::new(&files, store.path()));
            Ok(Self {
                root,
                files,
                editor,
                store,
                shell,
            })
        }

        fn path(&self, name: &str) -> PathBuf {
            self.files.join(format!("{name}.draw"))
        }

        /// Writes a file that is no drawing.
        fn put_damaged(&mut self, name: &str, date: u64) -> io::Result<()> {
            let path = self.path(name);
            fs::write(&path, "not a drawing\n")?;
            set_date(&path, date)?;
            let files = self.files.clone();
            let open = self.store.path().map(Path::to_path_buf);
            self.screen().refresh(&files, open.as_deref());
            Ok(())
        }

        fn screen(&mut self) -> &mut DrawingsScreen {
            must(self.shell.drawings.as_mut(), "screen")
        }

        fn names(&mut self) -> Vec<String> {
            let entries = &self.screen().entries;
            entries.iter().map(|entry| entry.name.clone()).collect()
        }

        fn card(&mut self, name: &str) -> CardLayout {
            let screen = self.screen();
            let index = screen.entries.iter().position(|entry| entry.name == name);
            let index = must(index, name);
            let cards = laid(screen).cards;
            must(cards.into_iter().find(|card| card.index == index), name)
        }

        fn tap(&mut self, pos: Vec2) -> Option<ScreenRequest> {
            tap(self.screen(), pos)
        }

        /// Opens the menu of `name` and taps `action`.
        fn choose(&mut self, name: &str, action: CardAction) -> Option<ScreenRequest> {
            let more = mid(self.card(name).more);
            assert_eq!(self.tap(more), None);
            let menu = must(laid(self.screen()).menu, "menu");
            let item = menu.iter().find(|(found, _)| *found == action);
            let pos = mid(must(item, "item").1);
            self.tap(pos)
        }

        fn serve(&mut self, request: ScreenRequest) {
            serve(
                request,
                &mut self.shell,
                &mut self.store,
                &mut self.editor,
                &self.files,
                DEC_22,
                Instant::now(),
            );
        }

        fn rename_layout(&mut self) -> RenameLayout {
            must(laid(self.screen()).rename, "rename panel")
        }

        fn field(&mut self) -> (String, Option<String>) {
            let field = must(self.screen().rename.clone(), "field");
            (field.text, field.error)
        }

        fn end(self) -> io::Result<()> {
            drop(self.store);
            fs::remove_dir_all(&self.root)
        }
    }

    // ---- AC-1 cards ---------------------------------------------------------

    #[test]
    fn cards_reflow_by_width() {
        let edges = SafeInsets {
            top: 40.0,
            bottom: 20.0,
            left: 30.0,
            right: 30.0,
        };
        for (width, height, insets, columns) in [
            (540.0, 900.0, SafeInsets::default(), 2),
            (800.0, 1280.0, SafeInsets::default(), 3),
            (1280.0, 800.0, SafeInsets::default(), 4),
            (1440.0, 900.0, SafeInsets::default(), 4),
            (1280.0, 800.0, edges, 4),
            (600.0, 800.0, edges, 2),
        ] {
            // Arrange
            let screen = screen_of(30);
            let safe = Aabb {
                min: Vec2::new(insets.left, insets.top),
                max: Vec2::new(width - insets.right, height - insets.bottom),
            };

            // Act
            let found = layout(&screen, Vec2::new(width, height), insets);

            // Assert: the frame around the cards.
            assert_eq!(found.columns, columns, "{width}");
            assert!(found.max_scroll > 0.0, "{width}");
            assert!(inside(safe, found.clip) && inside(safe, found.new_button));
            assert!(is_target(found.new_button), "{width}");
            assert!(apart(found.clip, found.new_button), "{width}");
            assert_eq!((&found.menu, &found.rename), (&None, &None));

            // Assert: the cards, row by row in the order of the entries.
            assert!(found.cards.len() > columns, "{width}");
            for (index, card) in found.cards.iter().enumerate() {
                assert_eq!(card.index, index, "{width}");
                assert!(!card.open);
                assert!(card.card.min.x >= safe.min.x && card.card.max.x <= safe.max.x);
                assert!(!apart(card.card, found.clip), "{width}: {index}");
                assert!(inside(card.card, card.preview) && inside(card.card, card.more));
                assert!(is_target(card.more) && apart(card.more, card.preview));
                let size = card.preview.max - card.preview.min;
                assert!((size.x / size.y - 1.6).abs() < 0.02, "{size:?}");
                for other in &found.cards[..index] {
                    assert!(apart(card.card, other.card), "{width}: {index}");
                }
                if index % columns > 0 {
                    let left = found.cards[index - 1].card;
                    assert!(near(card.card.min.y, left.min.y), "{width}: {index}");
                    assert!(card.card.min.x > left.max.x, "{width}: {index}");
                } else if index > 0 {
                    let above = found.cards[index - columns].card;
                    assert!(near(card.card.min.x, above.min.x), "{width}: {index}");
                    assert!(card.card.min.y > above.max.y, "{width}: {index}");
                }
            }
        }
    }

    #[test]
    fn a_drag_scrolls_and_opens_nothing() {
        let (low, high) = (Vec2::new(200.0, 700.0), Vec2::new(200.0, 200.0));
        // Arrange
        let mut screen = screen_of(30);
        let max = laid(&screen).max_scroll;

        // Act, Assert: the content follows the finger.
        assert_eq!(send(&mut screen, &[down(low)]), None);
        let to = moved(low - Vec2::new(0.0, 100.0));
        assert_eq!(
            screen.handle(&to, VIEW, SafeInsets::default()),
            (true, None)
        );
        assert!((80.0..=100.1).contains(&screen.scroll), "{}", screen.scroll);

        // Act, Assert: back where it began, it is still no tap.
        assert_eq!(send(&mut screen, &[moved(low), up(low)]), None);

        // Act, Assert: it stops at both ends.
        for _ in 0..10 {
            assert_eq!(send(&mut screen, &[down(low), moved(high), up(high)]), None);
        }
        assert!(near(screen.scroll, max), "{} {max}", screen.scroll);
        let last = laid(&screen).cards.last().map(|card| card.index);
        assert_eq!(last, Some(29));
        // Scrolled cards are under the header, which keeps its button.
        let new = mid(laid(&screen).new_button);
        assert_eq!(tap(&mut screen, new), Some(ScreenRequest::New));
        for _ in 0..10 {
            assert_eq!(send(&mut screen, &[down(high), moved(low), up(low)]), None);
        }
        assert!(near(screen.scroll, 0.0), "{}", screen.scroll);

        // Act, Assert: the wheel.
        for (delta, end) in [(-100.0, max), (100.0, 0.0)] {
            for _ in 0..10 {
                assert_eq!(
                    send(&mut screen, &[InputEvent::Scroll { pos: low, delta }]),
                    None
                );
            }
            assert!(near(screen.scroll, end), "{} {end}", screen.scroll);
        }

        // Act, Assert: a finger that shakes still taps.
        let shaken = high + Vec2::new(4.0, 4.0);
        let request = send(&mut screen, &[down(high), moved(shaken), up(shaken)]);
        assert_eq!(request, Some(ScreenRequest::Open(entry(0).path)));

        // Act, Assert: a short list does not move.
        let mut short = screen_of(2);
        assert!(near(laid(&short).max_scroll, 0.0));
        assert_eq!(send(&mut short, &[down(low), moved(high), up(high)]), None);
        assert!(near(short.scroll, 0.0));
    }

    #[test]
    fn the_open_drawing_is_marked() -> io::Result<()> {
        let mut rig = Rig::new("marked", &[("B", 1, 9_000), ("C", 1, 1_000)])?;
        assert_eq!(rig.names(), ["B", "A", "C"]);
        let marked = |rig: &mut Rig| ["A", "B", "C"].map(|name| rig.card(name).open);
        assert_eq!(marked(&mut rig), [true, false, false]);
        let files = rig.files.clone();
        rig.screen().refresh(&files, Some(&files.join("C.draw")));
        assert_eq!(marked(&mut rig), [false, false, true]);
        rig.screen().refresh(&files, None);
        assert_eq!(marked(&mut rig), [false; 3]);
        rig.end()
    }

    #[test]
    fn an_empty_list_shows_only_new_drawing() {
        let mut screen = screen_of(0);
        let found = laid(&screen);
        assert_eq!(found.cards, []);
        assert!(near(found.max_scroll, 0.0));
        assert_eq!(tap(&mut screen, mid(found.clip)), None);
        assert_eq!(
            tap(&mut screen, mid(found.new_button)),
            Some(ScreenRequest::New)
        );
    }

    #[test]
    fn dates_are_short() {
        let now = DEC_22 + DAY + DAY / 2;
        for (modified, label) in [
            (now - 60, "Today"),
            (DEC_22 + DAY, "Today"),
            (now + 2 * DAY, "Today"),
            (DEC_22 + DAY - 1, "Yesterday"),
            (DEC_22, "Yesterday"),
            (DEC_22 - 1, "21 Dec"),
            (DEC_22 - 4 * DAY, "18 Dec"),
            (DEC_22 - 355 * DAY, "1 Jan"),
            (DEC_22 - 355 * DAY - 1, "31 Dec 2025"),
            (DEC_22 - 369 * DAY, "18 Dec 2025"),
        ] {
            assert_eq!(date_label(at(modified), at(now)), label, "{modified}");
        }
        // Yesterday may be in another year.
        let new_year = DEC_22 + 10 * DAY;
        assert_eq!(date_label(at(new_year - 1), at(new_year)), "Yesterday");
    }

    // ---- AC-2 open and new --------------------------------------------------

    #[test]
    fn tap_opens_the_drawing() -> io::Result<()> {
        // Arrange
        let mut rig = Rig::new("open", &[("B", 2, 1_000)])?;
        let b = rig.path("B");

        // Act
        let pos = mid(rig.card("B").preview);
        let request = rig.tap(pos);

        // Assert: the tap only asks.
        assert_eq!(request, Some(ScreenRequest::Open(b.clone())));
        assert_eq!(rig.editor.document().len(), 1);

        // Act, Assert
        rig.serve(ScreenRequest::Open(b.clone()));
        assert_eq!(rig.shell.drawings, None);
        assert_eq!(rig.editor.document().len(), 2);
        assert_eq!(rig.store.path(), Some(b.as_path()));
        assert_eq!(rig.shell.messages.message(), None);
        rig.end()
    }

    #[test]
    fn new_drawing_has_the_pen_ready() -> io::Result<()> {
        // Arrange
        let mut rig = Rig::new("new", &[])?;
        rig.editor.apply(Command::SetTool(Tool::Rect));

        // Act
        let pos = mid(laid(rig.screen()).new_button);
        let request = must(rig.tap(pos), "request");
        assert_eq!(request, ScreenRequest::New);
        rig.serve(request);

        // Assert
        assert_eq!(rig.shell.drawings, None);
        assert_eq!(rig.editor.document().len(), 0);
        assert_eq!(rig.editor.tool(), Tool::Pen);
        assert_eq!(rig.store.path(), None);
        assert!(rig.path("A").exists());
        rig.end()
    }

    #[test]
    fn a_damaged_drawing_is_refused_with_the_reason() -> io::Result<()> {
        // Arrange
        let mut rig = Rig::new("refused", &[])?;
        rig.put_damaged("Bad", 9_000)?;

        // Act
        let pos = mid(rig.card("Bad").preview);
        let request = must(rig.tap(pos), "request");
        rig.serve(request);

        // Assert
        let message = must(rig.shell.messages.message(), "message");
        assert_eq!(message.kind, MessageKind::Failed);
        assert!(message.text.contains("Bad.draw"), "{}", message.text);
        assert_eq!(rig.names(), ["Bad", "A"]);
        assert_eq!(rig.editor.document().len(), 1);
        assert_eq!(rig.store.path(), Some(rig.path("A").as_path()));
        rig.end()
    }

    #[test]
    fn a_cancelled_touch_does_nothing() {
        let mut screen = screen_of(3);
        let found = laid(&screen);
        let card = &found.cards[0];
        for pos in [mid(card.preview), mid(card.more), mid(found.new_button)] {
            assert_eq!(send(&mut screen, &[down(pos)]), None);
            screen.cancel_press();
            assert_eq!(send(&mut screen, &[up(pos)]), None);
            assert_eq!(screen.menu, None);
        }
    }

    // ---- AC-3 card menu -----------------------------------------------------

    #[test]
    fn card_menu_runs_the_operation() -> io::Result<()> {
        // Arrange
        let mut rig = Rig::new("menu", &[("B", 2, 1_000)])?;
        let b = rig.path("B");

        // Act, Assert: duplicate.
        let request = must(rig.choose("B", CardAction::Duplicate), "request");
        assert_eq!(request, ScreenRequest::Duplicate(b.clone()));
        assert_eq!(rig.screen().menu, None);
        rig.serve(request);
        assert_eq!(fs::read(rig.path("B copy"))?, fs::read(&b)?);
        assert!(rig.names().contains(&"B copy".to_owned()));

        // Act, Assert: the copy of the open drawing has its last change.
        draw(&mut rig.editor);
        rig.serve(ScreenRequest::Duplicate(rig.path("A")));
        let copy = fs::read_to_string(rig.path("A copy"))?;
        assert_eq!(copy, rig.editor.file().to_text());

        // Act, Assert: rename opens the field with the name.
        assert_eq!(rig.choose("B", CardAction::Rename), None);
        assert_eq!(rig.screen().menu, None);
        assert_eq!(rig.field(), ("B".to_owned(), None));
        assert!(rig.screen().close_top());

        // Act, Assert: delete.
        let request = must(rig.choose("B", CardAction::Delete), "request");
        assert_eq!(request, ScreenRequest::Delete(b.clone()));
        rig.serve(request);
        assert!(!b.exists());
        assert!(!rig.names().contains(&"B".to_owned()));
        let message = must(rig.shell.messages.message(), "message");
        assert_eq!(message.text, "B deleted");
        assert_eq!(message.kind, MessageKind::Done);
        assert_eq!(message.action, Some(MessageAction::RestoreDrawing));
        assert_eq!(rig.store.path(), Some(rig.path("A").as_path()));

        // Assert: the menu of every card is whole on the screen.
        let window = Aabb {
            min: Vec2::ZERO,
            max: VIEW,
        };
        let mut screen = screen_of(30);
        for index in laid(&screen).cards.iter().map(|card| card.index) {
            screen.menu = Some(index);
            let items = must(laid(&screen).menu, "menu");
            let actions = items.map(|(action, _)| action);
            let all = [
                CardAction::Rename,
                CardAction::Duplicate,
                CardAction::Delete,
            ];
            assert_eq!(actions, all);
            for (_, area) in items {
                assert!(is_target(area) && inside(window, area), "{index}: {area:?}");
            }
        }
        rig.end()
    }

    #[test]
    fn undo_brings_the_deleted_drawing_back() -> io::Result<()> {
        // Arrange
        let mut rig = Rig::new("undo", &[("B", 2, 1_000)])?;
        let b = rig.path("B");
        let text = fs::read(&b)?;
        rig.serve(ScreenRequest::Delete(b.clone()));
        let trashed = must(rig.shell.trashed.clone(), "trashed");
        assert_eq!(trashed.from, b);
        assert_eq!(MessageAction::RestoreDrawing.label(), "Undo");
        assert_eq!(MessageAction::RestoreDrawing.command(), None);

        // Act: the button of the message, over the screen.
        let message = must(rig.shell.messages.message(), "message");
        let (insets, ui) = (rig.shell.insets, &rig.shell.ui);
        let place = tablet_ui::layout_message(VIEW, insets, ui, &rig.editor, message);
        let button = mid(must(place.button, "button"));
        for event in [down(button), up(button)] {
            dispatch_with_shell(&mut rig.editor, &mut rig.shell, event, &mut Vec::new());
        }

        // Assert
        let request = must(rig.shell.drawing_asked.take(), "request");
        assert_eq!(request, ScreenRequest::Restore(trashed));
        assert_eq!(rig.shell.messages.message(), None);

        // Act, Assert
        rig.serve(request);
        assert_eq!(fs::read(&b)?, text);
        assert_eq!(rig.names(), ["A", "B"]);
        rig.end()
    }

    #[test]
    fn deleting_the_open_drawing_opens_another() -> io::Result<()> {
        // Arrange: the newest other drawing is damaged.
        let mut rig = Rig::new("delete-open", &[("Old", 3, 1_000), ("B", 2, 2_000)])?;
        rig.put_damaged("Bad", 9_000)?;
        let a = rig.path("A");
        draw(&mut rig.editor);
        let changed = rig.editor.file().to_text();

        // Act
        rig.serve(ScreenRequest::Delete(a.clone()));

        // Assert: the screen stays; B is open and marked.
        assert_eq!(rig.store.path(), Some(rig.path("B").as_path()));
        assert_eq!(rig.editor.document().len(), 2);
        assert!(!rig.names().contains(&"A".to_owned()));
        assert!(rig.card("B").open);
        let trashed = must(rig.shell.trashed.clone(), "trashed");
        assert_eq!(fs::read_to_string(trashed.trashed)?, changed);

        // Act, Assert: the next save is of B.
        draw(&mut rig.editor);
        rig.store.flush(&rig.editor);
        assert!(!a.exists());
        let saved = fs::read_to_string(rig.path("B"))?;
        assert_eq!(saved, rig.editor.file().to_text());
        rig.end()?;

        // Act, Assert: with no other one, a blank drawing.
        let mut rig = Rig::new("delete-last", &[])?;
        let a = rig.path("A");
        rig.serve(ScreenRequest::Delete(a.clone()));
        assert_eq!(rig.store.path(), None);
        assert_eq!(rig.editor.document().len(), 0);
        assert!(rig.names().is_empty());
        draw(&mut rig.editor);
        rig.store.flush(&rig.editor);
        assert!(!a.exists());
        assert!(rig.store.path().is_some_and(Path::exists));
        rig.end()
    }

    #[test]
    fn a_tap_outside_closes_the_menu() {
        // Arrange: the menu of the last card of the first row.
        let mut screen = screen_of(4);
        let found = laid(&screen);
        let more = mid(found.cards[3].more);
        for outside in [mid(found.new_button), mid(found.cards[0].preview)] {
            assert_eq!(tap(&mut screen, more), None);
            assert_eq!(screen.menu, Some(3));

            // Act, Assert: it closes the menu and does nothing else.
            assert_eq!(tap(&mut screen, outside), None);
            assert_eq!(screen.menu, None);
        }

        // Act, Assert: Escape.
        assert_eq!(tap(&mut screen, more), None);
        assert_eq!(send(&mut screen, &[key(Key::Escape)]), None);
        assert_eq!(screen.menu, None);
        let before = screen.clone();
        assert_eq!(send(&mut screen, &[key(Key::Escape)]), None);
        assert_eq!(screen, before);
    }

    // ---- AC-4 rename --------------------------------------------------------

    /// Types `text` into the open field.
    fn type_text(rig: &mut Rig, text: &str) {
        for ch in text.chars() {
            let event = InputEvent::Char { ch, mods: NONE };
            assert_eq!(send(rig.screen(), &[event]), None);
        }
    }

    #[test]
    fn rename_refuses_empty_and_repeated_names() -> io::Result<()> {
        // Arrange
        let mut rig = Rig::new("refuses", &[("B", 2, 1_000)])?;
        let b = rig.path("B");
        let asked = |typed: &str| ScreenRequest::Rename {
            path: rig_path(&b),
            typed: typed.to_owned(),
        };
        rig.choose("B", CardAction::Rename);
        send(rig.screen(), &[key(Key::Backspace)]);

        // Act, Assert: an empty name.
        let request = must(send(rig.screen(), &[key(Key::Enter)]), "request");
        assert_eq!(request, asked(""));
        rig.serve(request);
        let empty = DrawingError::EmptyName.to_string();
        assert_eq!(rig.field(), (String::new(), Some(empty)));

        // Act, Assert: the next key takes the error away.
        type_text(&mut rig, "A");
        assert_eq!(rig.field(), ("A".to_owned(), None));

        // Act, Assert: the name of another drawing.
        let request = must(send(rig.screen(), &[key(Key::Enter)]), "request");
        assert_eq!(request, asked("A"));
        rig.serve(request);
        let taken = DrawingError::Taken("A".to_owned()).to_string();
        assert_eq!(rig.field(), ("A".to_owned(), Some(taken)));
        assert!(b.exists());
        assert_eq!(rig.shell.messages.message(), None);

        // Act, Assert: a free name, with the button.
        type_text(&mut rig, "2");
        let confirm = mid(rig.rename_layout().confirm);
        let request = must(rig.tap(confirm), "request");
        assert_eq!(request, asked("A2"));
        rig.serve(request);
        assert_eq!(rig.screen().rename, None);
        assert!(!b.exists() && rig.path("A2").exists());
        assert!(rig.names().contains(&"A2".to_owned()));
        rig.end()
    }

    fn rig_path(path: &Path) -> PathBuf {
        path.to_path_buf()
    }

    #[test]
    fn rename_of_the_open_drawing_keeps_saving_to_it() -> io::Result<()> {
        // Arrange
        let mut rig = Rig::new("rename-open", &[])?;
        let (a, renamed) = (rig.path("A"), rig.path("A new"));
        rig.choose("A", CardAction::Rename);
        type_text(&mut rig, " new");

        // Act
        let request = must(send(rig.screen(), &[key(Key::Enter)]), "request");
        rig.serve(request);

        // Assert
        assert_eq!(rig.store.path(), Some(renamed.as_path()));
        assert!(rig.card("A new").open);
        draw(&mut rig.editor);
        rig.store.flush(&rig.editor);
        assert!(!a.exists());
        let saved = fs::read_to_string(&renamed)?;
        assert_eq!(saved, rig.editor.file().to_text());
        rig.end()
    }

    #[test]
    fn rename_field_edits_the_name() -> io::Result<()> {
        // Arrange
        let mut rig = Rig::new("field", &[])?;
        rig.choose("A", CardAction::Rename);

        // Act, Assert: characters, not control characters.
        type_text(&mut rig, " \u{8}\r\u{1b}\u{7f}é");
        assert_eq!(rig.field().0, "A é");
        send(rig.screen(), &[key(Key::Backspace)]);
        assert_eq!(rig.field().0, "A ");
        type_text(&mut rig, &"é".repeat(2 * MAX_NAME_CHARS));
        assert_eq!(rig.field().0.chars().count(), MAX_NAME_CHARS);

        // Act, Assert: the panel keeps the field open.
        let panel = rig.rename_layout();
        assert!(inside(panel.panel, panel.field) && apart(panel.cancel, panel.confirm));
        for button in [panel.cancel, panel.confirm] {
            assert!(inside(panel.panel, button) && is_target(button));
        }
        assert_eq!(rig.tap(mid(panel.field)), None);
        assert!(rig.screen().rename.is_some());

        // Act, Assert: three ways to close it, and nothing else happens.
        let outside = Vec2::new(200.0, 780.0);
        let cancel = mid(panel.cancel);
        for events in [
            vec![key(Key::Escape)],
            vec![down(cancel), up(cancel)],
            vec![down(outside), up(outside)],
        ] {
            assert_eq!(send(rig.screen(), &events), None);
            assert_eq!(rig.screen().rename, None, "{events:?}");
            rig.choose("A", CardAction::Rename);
        }
        assert!(rig.path("A").exists());
        rig.end()
    }

    // ---- AC-5 previews ------------------------------------------------------

    fn ctx() -> RenderCtx<RecordingGpu> {
        RenderCtx::new(RecordingGpu::new())
    }

    /// Steps until nothing is missing; how many steps did something.
    fn step_all(
        previews: &mut Previews<RecordingGpu>,
        ctx: &mut RenderCtx<RecordingGpu>,
        entries: &[DrawingEntry],
    ) -> usize {
        let cards: Vec<&DrawingEntry> = entries.iter().collect();
        let steps = (0..=entries.len()).take_while(|_| previews.step(ctx, &cards, SAMPLES));
        let steps = steps.count();
        assert!(steps <= entries.len(), "it never ends");
        steps
    }

    #[test]
    fn previews_are_made_once() -> io::Result<()> {
        // Arrange: the folder is not there yet.
        let rig = Rig::new("once", &[("B", 2, 1_000)])?;
        let dir = rig.root.join("state").join("previews");
        let entries = drawings::list(&rig.files);
        let mut ctx = ctx();

        // Act, Assert
        let mut first = Previews::new(Some(dir.clone()));
        assert_eq!(step_all(&mut first, &mut ctx, &entries), 2);
        assert_eq!(first.rendered(), 2);
        for entry in &entries {
            assert!(first.texture(entry).is_some());
            assert!(preview_file(entry).ends_with(".png"));
            assert!(fs::read(dir.join(preview_file(entry)))?.starts_with(b"\x89PNG"));
        }

        // Act, Assert: only the cards in view keep a texture.
        step_all(&mut first, &mut ctx, &entries[..1]);
        assert!(first.texture(&entries[0]).is_some());
        assert!(first.texture(&entries[1]).is_none());
        step_all(&mut first, &mut ctx, &entries);
        assert!(first.texture(&entries[1]).is_some());
        assert_eq!(first.rendered(), 2);

        // Act, Assert: the next run reads them.
        let mut second = Previews::new(Some(dir.clone()));
        step_all(&mut second, &mut ctx, &entries);
        assert_eq!(second.rendered(), 0);
        assert!(entries.iter().all(|entry| second.texture(entry).is_some()));

        // Act, Assert: a broken file is made again.
        let broken = dir.join(preview_file(&entries[0]));
        fs::write(&broken, "broken")?;
        let mut third = Previews::new(Some(dir));
        step_all(&mut third, &mut ctx, &entries);
        assert_eq!(third.rendered(), 1);
        assert!(third.texture(&entries[0]).is_some());
        assert!(fs::read(&broken)?.starts_with(b"\x89PNG"));

        // Act, Assert: with no folder they are in memory only.
        let mut memory = Previews::new(None);
        assert_eq!(step_all(&mut memory, &mut ctx, &entries), 2);
        assert!(entries.iter().all(|entry| memory.texture(entry).is_some()));
        assert_eq!(step_all(&mut memory, &mut ctx, &entries), 0);
        rig.end()
    }

    #[test]
    fn a_changed_drawing_gets_a_new_preview() -> io::Result<()> {
        // Arrange
        let rig = Rig::new("changed", &[])?;
        let mut ctx = ctx();
        let mut previews = Previews::new(Some(rig.root.join("previews")));
        let old = drawings::list(&rig.files);
        step_all(&mut previews, &mut ctx, &old);

        // Act: another date, then another size.
        set_date(&rig.path("A"), 6_000)?;
        let dated = drawings::list(&rig.files);
        step_all(&mut previews, &mut ctx, &dated);
        assert_eq!(previews.rendered(), 2);
        fs::write(rig.path("A"), drawing(3))?;
        set_date(&rig.path("A"), 6_000)?;
        let sized = drawings::list(&rig.files);
        step_all(&mut previews, &mut ctx, &sized);

        // Assert
        assert_eq!(previews.rendered(), 3);
        let [old, dated, sized] = [&old, &dated, &sized].map(|list| preview_file(&list[0]));
        assert!(old != dated && dated != sized && old != sized);
        rig.end()
    }

    #[test]
    fn one_preview_per_step_then_idle() -> io::Result<()> {
        // Arrange
        let rig = Rig::new("idle", &[("B", 1, 1_000), ("C", 1, 2_000)])?;
        let entries = drawings::list(&rig.files);
        let cards: Vec<&DrawingEntry> = entries.iter().collect();
        let mut ctx = ctx();
        let mut previews = Previews::new(Some(rig.root.join("previews")));

        // Act, Assert
        for made in 1..=3 {
            assert!(previews.step(&mut ctx, &cards, SAMPLES));
            assert_eq!(previews.rendered(), made);
        }
        ctx.gpu_mut().take_calls();
        assert!(!previews.step(&mut ctx, &cards, SAMPLES));
        assert_eq!(ctx.gpu_mut().take_calls().len(), 0);
        rig.end()
    }

    #[test]
    fn a_drawing_without_a_preview_is_not_tried_again() -> io::Result<()> {
        // Arrange
        let mut rig = Rig::new("without", &[("Blank", 0, 1_000)])?;
        rig.put_damaged("Bad", 2_000)?;
        fs::write(rig.path("Empty"), "")?;
        fs::remove_file(rig.path("A"))?;
        let entries = drawings::list(&rig.files);
        assert_eq!(entries.len(), 3);
        let mut ctx = ctx();
        let mut previews = Previews::new(Some(rig.root.join("previews")));

        // Act, Assert
        step_all(&mut previews, &mut ctx, &entries);
        assert_eq!(previews.rendered(), 0);
        assert!(
            entries
                .iter()
                .all(|entry| previews.texture(entry).is_none())
        );
        assert_eq!(step_all(&mut previews, &mut ctx, &entries), 0);
        rig.end()
    }

    #[test]
    fn old_previews_are_removed() -> io::Result<()> {
        // Arrange
        let rig = Rig::new("prune", &[("B", 1, 1_000)])?;
        let dir = rig.root.join("previews");
        let mut previews = Previews::new(Some(dir.clone()));
        step_all(&mut previews, &mut ctx(), &drawings::list(&rig.files));
        assert_eq!(fs::read_dir(&dir)?.count(), 2);
        fs::remove_file(rig.path("B"))?;
        let left = drawings::list(&rig.files);

        // Act
        previews.prune(&left);

        // Assert
        assert_eq!(fs::read_dir(&dir)?.count(), 1);
        assert!(dir.join(preview_file(&left[0])).exists());
        Previews::<RecordingGpu>::new(None).prune(&left);
        rig.end()
    }
}
