//! The screen with a card for each drawing (T247, ADR-T247-1).

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{Hash as _, Hasher as _};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::Builder;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use draw_gfx::gpu::{Color, Filter, Gpu, TextureDesc};
use draw_sys::android::lifecycle::SafeInsets;

use crate::core::command::{Command, Tool};
use crate::core::editor::Editor;
use crate::core::file::DocFile;
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::{InputEvent, Key, PointerButton};
use crate::shell::app::TabletShell;
use crate::shell::diag::file::utc_stamp;
use crate::shell::drawing_store::DrawingStore;
use crate::shell::drawings::{self, DrawingEntry, DrawingError, MAX_NAME_CHARS, Trashed};
use crate::shell::file::{self, Opened};
use crate::shell::message::{Message, MessageAction};
use crate::shell::page_image::{self, Content};
use crate::shell::pdf_chooser::{PdfEntry, PdfPreviews};
use crate::shell::render::hex_color;
use crate::shell::render_ctx::RenderCtx;
use crate::shell::ui_shapes::Icon;
use crate::shell::{export, tablet_ui, ui_shapes, ui_text};
use crate::theme;

/// Width and height of a preview, in pixels.
pub const PREVIEW_SIZE: (u32, u32) = (480, 300);

/// The folder of the previews, inside the state folder.
pub const PREVIEWS_DIR: &str = "previews";

/// The size in bytes of a file whose preview would hold the loop.
const READ_AWAY_FROM: u64 = 4 * 1024 * 1024;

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
    /// Give the open drawing the name typed on the canvas (T248).
    RenameOpen {
        /// The name as typed.
        typed: String,
    },
    /// Copy a drawing.
    Duplicate(PathBuf),
    /// Move a drawing to the trash.
    Delete(PathBuf),
    /// Bring a deleted drawing back.
    Restore(Trashed),
    /// Pick a PDF to add its pages (T254).
    OpenPdf,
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

impl RenameField {
    /// Adds a typed character. True when the field changed.
    pub fn type_char(&mut self, ch: char) -> bool {
        if ch.is_control() || self.text.chars().count() >= MAX_NAME_CHARS {
            return false;
        }
        self.text.push(ch);
        self.error = None;
        true
    }

    /// Removes the last character.
    pub fn backspace(&mut self) {
        self.text.pop();
        self.error = None;
    }
}

/// Where the rename panel of the canvas is (T248).
#[must_use]
pub fn rename_layout(viewport: Vec2, insets: SafeInsets) -> RenameLayout {
    Grid::new(0, viewport, insets).rename()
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
        Self {
            entries: drawings::list(files_dir),
            open: open.map(Path::to_path_buf),
            scroll: 0.0,
            menu: None,
            rename: None,
            press: None,
        }
    }

    /// Reads the list again, closes the menu, keeps the scroll in range.
    pub fn refresh(&mut self, files_dir: &Path, open: Option<&Path>) {
        self.entries = drawings::list(files_dir);
        self.open = open.map(Path::to_path_buf);
        self.menu = None;
        self.press = None;
        // The range needs the viewport: the next event or frame has it.
        if self.entries.is_empty() {
            self.scroll = 0.0;
        }
    }

    /// Reads the list again after a save, unless that would move a card under
    /// a finger, an open menu or the rename field. Whether it did.
    pub fn read_again(&mut self, files_dir: &Path, open: Option<&Path>) -> bool {
        let free = self.menu.is_none() && self.rename.is_none() && self.press.is_none();
        if free {
            self.refresh(files_dir, open);
        }
        free
    }

    /// Whether anything changed, and what to do. Swallows every event.
    pub fn handle(
        &mut self,
        event: &InputEvent,
        viewport: Vec2,
        insets: SafeInsets,
    ) -> (bool, Option<ScreenRequest>) {
        let max = Grid::new(self.entries.len(), viewport, insets).max_scroll;
        let clamped = self.scroll_to(self.scroll, max);
        let (changed, request) = match *event {
            InputEvent::PointerDown {
                pos,
                button: PointerButton::Left,
                ..
            } => {
                self.press = Some(Press {
                    start: pos,
                    last: pos,
                    scrolling: false,
                });
                (false, None)
            }
            InputEvent::PointerMove { pos, .. } => (self.drag(pos, max), None),
            InputEvent::PointerUp {
                pos,
                button: PointerButton::Left,
                ..
            } => self.release(pos, viewport, insets),
            InputEvent::Scroll { delta, .. } if self.menu.is_none() && self.rename.is_none() => {
                (self.scroll_to(self.scroll - delta * WHEEL_DP, max), None)
            }
            InputEvent::Char { ch, .. } => (self.type_char(ch), None),
            InputEvent::KeyDown { key, .. } => self.key(key),
            InputEvent::PointerDown { .. }
            | InputEvent::PointerUp { .. }
            | InputEvent::Scroll { .. }
            | InputEvent::KeyUp { .. }
            | InputEvent::Pressure { .. }
            | InputEvent::Paste(_)
            | InputEvent::PasteGrid(_)
            | InputEvent::Resize { .. } => (false, None),
        };
        (changed || clamped, request)
    }

    /// Forgets the press.
    pub fn cancel_press(&mut self) {
        self.press = None;
    }

    /// Closes the rename field, else the menu. False when neither is open.
    pub fn close_top(&mut self) -> bool {
        self.press = None;
        self.rename.take().is_some() || self.menu.take().is_some()
    }

    fn scroll_to(&mut self, to: f32, max: f32) -> bool {
        let to = to.clamp(0.0, max);
        let moved = (to - self.scroll).abs() > 0.0;
        self.scroll = to;
        moved
    }

    fn drag(&mut self, pos: Vec2, max: f32) -> bool {
        let Some(press) = self.press.as_mut() else {
            return false;
        };
        press.scrolling |= (pos - press.start).length() > TAP_SLOP_DP;
        if !press.scrolling {
            return false;
        }
        let by = pos.y - press.last.y;
        press.last = pos;
        if self.menu.is_some() || self.rename.is_some() {
            return false;
        }
        self.scroll_to(self.scroll - by, max)
    }

    fn target(&self, pos: Vec2, viewport: Vec2, insets: SafeInsets) -> Target {
        let found = layout(self, viewport, insets);
        if let Some(panel) = found.rename {
            return if panel.cancel.contains(pos) {
                Target::Cancel
            } else if panel.confirm.contains(pos) {
                Target::Confirm
            } else if panel.panel.contains(pos) {
                Target::Panel
            } else {
                Target::Outside
            };
        }
        if let Some(items) = found.menu {
            let item = items.iter().find(|(_, row)| row.contains(pos));
            return item.map_or(Target::Outside, |&(action, _)| Target::Item(action));
        }
        if found.new_button.contains(pos) {
            return Target::New;
        }
        if found.pdf_button.contains(pos) {
            return Target::OpenPdf;
        }
        if !found.clip.contains(pos) {
            return Target::Nothing;
        }
        let card = found.cards.iter().find(|card| card.card.contains(pos));
        card.map_or(Target::Nothing, |card| {
            if card.more.contains(pos) {
                Target::More(card.index)
            } else {
                Target::Card(card.index)
            }
        })
    }

    /// The pointer went up: a tap when it hits what it went down on.
    fn release(
        &mut self,
        pos: Vec2,
        viewport: Vec2,
        insets: SafeInsets,
    ) -> (bool, Option<ScreenRequest>) {
        let Some(press) = self.press.take() else {
            return (false, None);
        };
        if press.scrolling || (pos - press.start).length() > TAP_SLOP_DP {
            return (false, None);
        }
        let target = self.target(pos, viewport, insets);
        if self.target(press.start, viewport, insets) != target {
            return (false, None);
        }
        match target {
            Target::Nothing | Target::Panel => (false, None),
            Target::New => (true, Some(ScreenRequest::New)),
            Target::OpenPdf => (true, Some(ScreenRequest::OpenPdf)),
            Target::Card(index) => {
                let entry = self.entries.get(index);
                let open = entry.map(|entry| ScreenRequest::Open(entry.path.clone()));
                (open.is_some(), open)
            }
            Target::More(index) => {
                self.menu = Some(index);
                (true, None)
            }
            Target::Item(action) => (true, self.choose(action)),
            Target::Outside | Target::Cancel => (self.close_top(), None),
            Target::Confirm => (false, self.confirm()),
        }
    }

    /// Runs a row of the menu, which closes.
    fn choose(&mut self, action: CardAction) -> Option<ScreenRequest> {
        let entry = self.entries.get(self.menu.take()?)?;
        let path = entry.path.clone();
        match action {
            CardAction::Rename => {
                self.rename = Some(RenameField {
                    path,
                    text: entry.name.clone(),
                    error: None,
                });
                None
            }
            CardAction::Duplicate => Some(ScreenRequest::Duplicate(path)),
            CardAction::Delete => Some(ScreenRequest::Delete(path)),
        }
    }

    fn confirm(&self) -> Option<ScreenRequest> {
        self.rename.as_ref().map(|field| ScreenRequest::Rename {
            path: field.path.clone(),
            typed: field.text.clone(),
        })
    }

    fn type_char(&mut self, ch: char) -> bool {
        self.rename
            .as_mut()
            .is_some_and(|field| field.type_char(ch))
    }

    fn key(&mut self, key: Key) -> (bool, Option<ScreenRequest>) {
        if key == Key::Escape {
            (self.close_top(), None)
        } else if key == Key::Enter {
            (false, self.confirm())
        } else if key == Key::Backspace
            && let Some(field) = self.rename.as_mut()
        {
            field.backspace();
            (true, None)
        } else {
            (false, None)
        }
    }
}

const PADDING: f32 = 24.0;
const GAP: f32 = 16.0;
const ROW: f32 = 48.0;
const CARD_MIN: f32 = 240.0;
const FOOTER: f32 = 64.0;
const NEW_WIDTH: f32 = 180.0;
const PDF_WIDTH: f32 = 140.0;
const MENU_WIDTH: f32 = 200.0;
const PANEL_WIDTH: f32 = 420.0;
const PANEL_HEIGHT: f32 = 192.0;
const PANEL_BUTTON: f32 = 120.0;
const WHEEL_DP: f32 = 60.0;
const RADIUS: f32 = 14.0;
const TEXT_PX: u16 = 16;
const SMALL_PX: u16 = 13;
const TITLE_PX: u16 = 22;

/// What a point of the screen is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Nothing,
    New,
    OpenPdf,
    Card(usize),
    More(usize),
    Item(CardAction),
    /// Outside the open menu or panel.
    Outside,
    Panel,
    Cancel,
    Confirm,
}

fn area(x: f32, y: f32, width: f32, height: f32) -> Aabb {
    Aabb {
        min: Vec2::new(x, y),
        max: Vec2::new(x + width, y + height),
    }
}

/// The frame of the grid and where each card goes.
struct Grid {
    safe: Aabb,
    new_button: Aabb,
    clip: Aabb,
    columns: usize,
    card: Vec2,
    max_scroll: f32,
}

impl Grid {
    fn new(count: usize, viewport: Vec2, insets: SafeInsets) -> Self {
        let safe = tablet_ui::safe_rect(viewport, insets);
        let top = safe.min.y + PADDING;
        let right = safe.max.x - PADDING;
        let new_button = area(right - NEW_WIDTH, top, NEW_WIDTH, ROW);
        let clip = Aabb {
            min: Vec2::new(safe.min.x, (top + ROW + GAP).min(safe.max.y)),
            max: safe.max,
        };
        let width = (safe.width() - 2.0 * PADDING).max(0.0);
        let columns = (((width + GAP) / (CARD_MIN + GAP)) as usize).clamp(2, 4);
        let card_width = ((width - GAP * (columns - 1) as f32) / columns as f32).max(0.0);
        let card = Vec2::new(card_width, card_width / 1.6 + FOOTER);
        let rows = count.div_ceil(columns) as f32;
        let content = (rows * (card.y + GAP) - GAP).max(0.0) + PADDING;
        Self {
            safe,
            new_button,
            clip,
            columns,
            card,
            max_scroll: (content - clip.height()).max(0.0),
        }
    }

    fn card(&self, index: usize, scroll: f32, open: bool) -> CardLayout {
        let x = self.safe.min.x + PADDING + (index % self.columns) as f32 * (self.card.x + GAP);
        let y = self.clip.min.y + (index / self.columns) as f32 * (self.card.y + GAP) - scroll;
        let card = area(x, y, self.card.x, self.card.y);
        let preview = area(x, y, self.card.x, self.card.y - FOOTER);
        let more = area(card.max.x - ROW, preview.max.y + 8.0, ROW, ROW);
        CardLayout {
            index,
            card,
            preview,
            more,
            open,
        }
    }

    /// The rows of the menu of the card `more` is on, kept in the insets.
    fn menu(&self, more: Aabb) -> [(CardAction, Aabb); 3] {
        let height = 3.0 * ROW;
        let below = more.max.y;
        let y = if below + height <= self.safe.max.y {
            below
        } else {
            more.min.y - height
        };
        let y = y.min(self.safe.max.y - height).max(self.safe.min.y);
        let x = (more.max.x - MENU_WIDTH)
            .min(self.safe.max.x - MENU_WIDTH)
            .max(self.safe.min.x);
        let row = |number: f32| area(x, y + number * ROW, MENU_WIDTH, ROW);
        [
            (CardAction::Rename, row(0.0)),
            (CardAction::Duplicate, row(1.0)),
            (CardAction::Delete, row(2.0)),
        ]
    }

    fn rename(&self) -> RenameLayout {
        let width = PANEL_WIDTH.min((self.safe.width() - 2.0 * PADDING).max(0.0));
        let x = self.safe.center().x - width * 0.5;
        let panel = area(x, self.safe.min.y + PADDING, width, PANEL_HEIGHT);
        let field = area(x + GAP, panel.min.y + ROW, width - 2.0 * GAP, ROW);
        let y = panel.max.y - GAP - ROW;
        let confirm = area(panel.max.x - GAP - PANEL_BUTTON, y, PANEL_BUTTON, ROW);
        let cancel = area(confirm.min.x - 8.0 - PANEL_BUTTON, y, PANEL_BUTTON, ROW);
        RenameLayout {
            panel,
            field,
            cancel,
            confirm,
        }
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
    /// *Open PDF* (T254).
    pub pdf_button: Aabb,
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
    let count = screen.entries.len();
    let grid = Grid::new(count, viewport, insets);
    let is_open = |index: usize| {
        let entry = screen.entries.get(index);
        entry.is_some_and(|entry| screen.open.as_ref() == Some(&entry.path))
    };
    let cards = (0..count)
        .map(|index| grid.card(index, screen.scroll, is_open(index)))
        .filter(|found| found.card.max.y > grid.clip.min.y && found.card.min.y < grid.clip.max.y)
        .collect();
    let menu = screen
        .menu
        .filter(|&index| index < count)
        .map(|index| grid.menu(grid.card(index, screen.scroll, false).more));
    ScreenLayout {
        new_button: grid.new_button,
        pdf_button: {
            let new = grid.new_button;
            Aabb::from_corners(
                Vec2::new(new.min.x - 12.0 - PDF_WIDTH, new.min.y),
                Vec2::new(new.min.x - 12.0, new.max.y),
            )
        },
        clip: grid.clip,
        columns: grid.columns,
        max_scroll: grid.max_scroll,
        cards,
        menu,
        rename: screen.rename.as_ref().map(|_| grid.rename()),
    }
}

/// The date of a card: `Today`, `Yesterday`, `18 Dec` or `18 Dec 2025`.
#[must_use]
pub fn date_label(modified: SystemTime, now: SystemTime) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let secs = |time: SystemTime| time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (modified, now) = (secs(modified), secs(now));
    let (day, today) = (modified / 86_400, now / 86_400);
    if day >= today {
        return "Today".to_owned();
    }
    if day + 1 == today {
        return "Yesterday".to_owned();
    }
    // `YYYYMMDD…`
    let (date, present) = (utc_stamp(modified), utc_stamp(now));
    let number = |from: usize, to: usize| {
        let digits = date
            .get(from..to)
            .and_then(|text| text.parse::<usize>().ok());
        digits.unwrap_or(1)
    };
    let month = MONTHS.get(number(4, 6).saturating_sub(1)).unwrap_or(&"");
    let short = format!("{} {month}", number(6, 8));
    match date.get(..4) {
        Some(year) if present.get(..4) != Some(year) => format!("{short} {year}"),
        _ => short,
    }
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
    // Another drawing must not get the pages of a PDF.
    let leaves = match &request {
        ScreenRequest::Open(_) | ScreenRequest::New => true,
        ScreenRequest::Delete(path) => store.path() == Some(path.as_path()),
        ScreenRequest::Rename { .. }
        | ScreenRequest::RenameOpen { .. }
        | ScreenRequest::Duplicate(_)
        | ScreenRequest::Restore(_)
        | ScreenRequest::OpenPdf => false,
    };
    if leaves && let Some(doc) = shell.pdf.stop() {
        shell.pdf_closing = Some(doc);
    }
    let done = match request {
        ScreenRequest::Open(path) => store.switch(editor, Some(&path)).map(|()| {
            shell.drawings = None;
        }),
        ScreenRequest::OpenPdf => {
            shell.pdf_asked = Some(PdfEntry::Drawings);
            Ok(())
        }
        ScreenRequest::New => store.switch(editor, None).map(|()| {
            editor.apply(Command::SetTool(Tool::Pen));
            shell.drawings = None;
        }),
        ScreenRequest::Rename { path, typed } => {
            let renamed = if store.path() == Some(path.as_path()) {
                store.rename_open(editor, &typed)
            } else {
                drawings::rename(&path, &typed).map(|_| ())
            };
            let field = shell.drawings.as_mut().and_then(|screen| {
                if renamed.is_ok() {
                    screen.rename = None;
                }
                screen.rename.as_mut()
            });
            match (renamed, field) {
                (Err(error), Some(field)) => {
                    field.error = Some(error.to_string());
                    Ok(())
                }
                (renamed, _) => renamed,
            }
        }
        ScreenRequest::RenameOpen { typed } => {
            match (store.rename_open(editor, &typed), shell.renaming.as_mut()) {
                (Ok(()), _) => {
                    shell.renaming = None;
                    Ok(())
                }
                (Err(error), Some(field)) => {
                    field.error = Some(error.to_string());
                    Ok(())
                }
                (Err(error), None) => Err(error),
            }
        }
        ScreenRequest::Duplicate(path) => duplicate(&path, store, editor).map(|()| {
            // The screen shows the copy; the canvas has to say it.
            if shell.drawings.is_none() {
                let text = format!("{} duplicated", drawings::name_of(&path));
                shell.messages.show(Message::done(text), now);
            }
        }),
        ScreenRequest::Delete(path) => {
            delete(&path, store, editor, files_dir, unix_secs).map(|trashed| {
                let text = format!("{} deleted", drawings::name_of(&path));
                let message = Message::done(text).with_action(MessageAction::RestoreDrawing);
                shell.messages.show(message, now);
                shell.trashed = Some(trashed);
            })
        }
        ScreenRequest::Restore(trashed) => drawings::restore(&trashed).map(|_| ()),
    };
    if let Err(error) = done {
        shell.messages.show(Message::failed(error.to_string()), now);
    }
    if let Some(screen) = shell.drawings.as_mut() {
        screen.refresh(files_dir, store.path());
    }
}

/// Copies the drawing at `path`, with the last change if it is the open one.
fn duplicate(path: &Path, store: &mut DrawingStore, editor: &Editor) -> Result<(), DrawingError> {
    if store.path() == Some(path) {
        store.flush(editor);
        if let Some(failure) = store.failure() {
            return Err(DrawingError::NotSaved(failure.to_owned()));
        }
    }
    drawings::duplicate(path).map(|_| ())
}

/// Moves the drawing at `path` to the trash. The open one is left first, so
/// that no save brings it back.
fn delete(
    path: &Path,
    store: &mut DrawingStore,
    editor: &mut Editor,
    files_dir: &Path,
    unix_secs: u64,
) -> Result<Trashed, DrawingError> {
    if store.path() == Some(path) {
        let others = drawings::list(files_dir);
        let mut others = others
            .iter()
            .filter(|entry| entry.path != path && entry.pages.is_ok());
        loop {
            let next = others.next().map(|entry| entry.path.as_path());
            match store.switch(editor, next) {
                Ok(()) => break,
                // Damaged past its head: try the one after it.
                Err(DrawingError::NotOpened(_)) if next.is_some() => {}
                Err(error) => return Err(error),
            }
        }
    }
    drawings::delete(path, unix_secs)
}

/// A file that a thread reads for its preview.
struct Reading {
    /// The [`preview_file`] of its entry.
    key: String,
    /// The drawing, `None` when it cannot be opened.
    drawing: Receiver<Option<Box<DocFile>>>,
}

/// The preview textures of the cards, and the folder that keeps them.
pub struct Previews<G: Gpu> {
    dir: Option<PathBuf>,
    /// By [`preview_file`]; `None` is a drawing that has no preview.
    textures: HashMap<String, Option<G::Texture>>,
    rendered: u32,
    /// The large drawing that a thread reads.
    reading: Option<Reading>,
    /// Files of this many bytes are read on a thread.
    read_away_from: u64,
    /// The page previews of the PDF chooser (T254).
    pub pdf: PdfPreviews<G>,
}

impl<G: Gpu> Previews<G> {
    /// Previews kept in `dir`, or only in memory.
    #[must_use]
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            textures: HashMap::new(),
            rendered: 0,
            reading: None,
            read_away_from: READ_AWAY_FROM,
            pdf: PdfPreviews::new(),
        }
    }

    /// Makes or loads at most one missing preview of `cards`; drops the
    /// textures of the others. True when one was missing: draw, then call
    /// again.
    pub fn step(&mut self, ctx: &mut RenderCtx<G>, cards: &[&DrawingEntry], samples: u8) -> bool {
        self.step_with(ctx, cards, samples, None)
    }

    /// Whether a thread reads a drawing: step again soon.
    #[must_use]
    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    /// [`Previews::step`], where `open` is the file and the editor of the
    /// open drawing, which need not be read. A large file is read on a
    /// thread, and its preview is made by a later step (ADR-T274-1).
    pub fn step_with(
        &mut self,
        ctx: &mut RenderCtx<G>,
        cards: &[&DrawingEntry],
        samples: u8,
        open: Option<(&Path, &Editor)>,
    ) -> bool {
        if let Some(reading) = self.reading.take() {
            match reading.drawing.try_recv() {
                Err(TryRecvError::Empty) => {
                    self.reading = Some(reading);
                    return false;
                }
                Ok(Some(drawing)) => {
                    let texture = self.render(ctx, *drawing, &reading.key, samples);
                    self.textures.insert(reading.key, texture);
                }
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    self.textures.insert(reading.key, None);
                }
            }
            return true;
        }
        let keys: Vec<String> = cards.iter().map(|entry| preview_file(entry)).collect();
        self.textures
            .retain(|key, texture| texture.is_none() || keys.contains(key));
        let missing = keys
            .into_iter()
            .zip(cards)
            .find(|(key, _)| !self.textures.contains_key(key));
        let Some((key, entry)) = missing else {
            return false;
        };
        let mut texture = self.load(ctx, &key);
        if texture.is_none() && entry.pages.is_ok() {
            let editor = open.filter(|(path, _)| *path == entry.path);
            if let Some((_, editor)) = editor {
                texture = self.render_editor(ctx, editor, &key, samples);
            } else if entry.bytes >= self.read_away_from && self.read_away(entry, &key) {
                return false;
            } else if let Opened::Loaded(drawing) = file::open(&entry.path) {
                texture = self.render(ctx, *drawing, &key, samples);
            }
        }
        self.textures.insert(key, texture);
        true
    }

    /// The preview of `entry`, if it is made.
    #[must_use]
    pub fn texture(&self, entry: &DrawingEntry) -> Option<&G::Texture> {
        self.textures.get(&preview_file(entry))?.as_ref()
    }

    /// How many were rendered from a drawing, not read from the folder.
    #[must_use]
    pub fn rendered(&self) -> u32 {
        self.rendered
    }

    /// Removes the files in the folder that no entry names.
    pub fn prune(&self, entries: &[DrawingEntry]) {
        let Some(folder) = self.dir.as_ref().and_then(|dir| fs::read_dir(dir).ok()) else {
            return;
        };
        let kept: HashSet<String> = entries.iter().map(preview_file).collect();
        for file in folder.flatten() {
            let name = file.file_name();
            let Some(name) = name.to_str() else { continue };
            let png = Path::new(name).extension().is_some_and(|ext| ext == "png");
            if png && !kept.contains(name) {
                // A file that stays only takes space.
                let _ = fs::remove_file(file.path());
            }
        }
    }

    /// The preview kept in the folder, if it decodes.
    fn load(&self, ctx: &mut RenderCtx<G>, key: &str) -> Option<G::Texture> {
        let bytes = fs::read(self.dir.as_ref()?.join(key)).ok()?;
        upload(ctx, PREVIEW_SIZE, &decode(&bytes)?)
    }

    /// Starts to read the drawing of `entry` on a thread; `false` when none
    /// can be started.
    fn read_away(&mut self, entry: &DrawingEntry, key: &str) -> bool {
        let (send, drawing) = channel();
        let path = entry.path.clone();
        let started = Builder::new()
            .name("draw-previews".to_owned())
            .spawn(move || {
                let drawing = match file::open(&path) {
                    Opened::Loaded(drawing) => Some(drawing),
                    Opened::Missing | Opened::Empty | Opened::Refused(_) => None,
                };
                // Nobody waits for it when the screen is gone.
                let _ = send.send(drawing);
            });
        if started.is_ok() {
            let key = key.to_owned();
            self.reading = Some(Reading { key, drawing });
        }
        started.is_ok()
    }

    /// The preview made from the drawing, kept in the folder if it can be.
    fn render(
        &mut self,
        ctx: &mut RenderCtx<G>,
        drawing: DocFile,
        key: &str,
        samples: u8,
    ) -> Option<G::Texture> {
        let mut editor = Editor::new();
        editor.apply_file(drawing);
        self.render_editor(ctx, &editor, key, samples)
    }

    /// The preview of the drawing in `editor`, kept as by [`Self::render`].
    fn render_editor(
        &mut self,
        ctx: &mut RenderCtx<G>,
        editor: &Editor,
        key: &str,
        samples: u8,
    ) -> Option<G::Texture> {
        let page = (0..editor.page_count())
            .find(|&page| page_image::content_box(editor, Content::Page(page)).is_some())?;
        let image = page_image::thumbnail(ctx, editor, page, PREVIEW_SIZE, samples).ok()?;
        self.rendered += 1;
        let (width, height) = image.size;
        if let Some(dir) = &self.dir
            && let Ok(png) = export::encode_png(width, height, &image.rgba)
            && fs::create_dir_all(dir).is_ok()
        {
            // Without the file it is made again on the next run.
            let _ = fs::write(dir.join(key), png);
        }
        upload(ctx, PREVIEW_SIZE, &image.rgba)
    }
}

/// The pixels of a kept preview: RGBA of [`PREVIEW_SIZE`], else `None`.
fn decode(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().ok()?;
    let info = reader.info();
    let expected = (info.width, info.height) == PREVIEW_SIZE
        && info.color_type == png::ColorType::Rgba
        && info.bit_depth == png::BitDepth::Eight;
    if !expected {
        return None;
    }
    let mut rgba = vec![0; reader.output_buffer_size()];
    reader.next_frame(&mut rgba).ok()?;
    Some(rgba)
}

pub(crate) fn upload<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    size: (u32, u32),
    rgba: &[u8],
) -> Option<G::Texture> {
    let desc = TextureDesc {
        width: size.0,
        height: size.1,
        filter: Filter::Linear,
    };
    ctx.gpu_mut().create_texture(desc, rgba).ok()
}

/// The file name of the preview of `entry`.
#[must_use]
pub fn preview_file(entry: &DrawingEntry) -> String {
    let mut hasher = DefaultHasher::new();
    (&entry.path, entry.modified, entry.bytes).hash(&mut hasher);
    format!("{:016x}.png", hasher.finish())
}

/// `text`, cut with `…` to fit `width`.
pub(crate) fn cut(text: &str, px: u16, width: f32) -> String {
    if ui_text::measure(text, px).width <= width {
        return text.to_owned();
    }
    let mut kept = text.to_owned();
    while kept.pop().is_some() {
        let cut = format!("{kept}…");
        if ui_text::measure(&cut, px).width <= width {
            return cut;
        }
    }
    "…".to_owned()
}

/// `text` with its left end at `x`, centred on the height `middle`.
pub(crate) fn label<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    text: &str,
    x: f32,
    middle: f32,
    px: u16,
    color: Color,
) {
    let y = middle + ui_text::measure("A", px).offset_y * 0.5;
    ctx.draw_menu_label(text, x, y, px, color);
}

pub(crate) fn centred<G: Gpu>(ctx: &mut RenderCtx<G>, text: &str, rect: Aabb, color: Color) {
    let x = rect.center().x - ui_text::measure(text, TEXT_PX).width * 0.5;
    label(ctx, text, x, rect.center().y, TEXT_PX, color);
}

/// A rounded box with a border.
pub(crate) fn boxed<G: Gpu>(ctx: &mut RenderCtx<G>, rect: Aabb) {
    ui_shapes::fill(ctx, rect, RADIUS, hex_color(theme::MENU_ISLAND));
    ui_shapes::ring(ctx, rect, RADIUS, 1.0, hex_color(theme::MENU_BORDER));
}

fn draw_card<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    card: &CardLayout,
    entry: &DrawingEntry,
    preview: Option<&G::Texture>,
    now: SystemTime,
) {
    let text = hex_color(theme::TOOLBAR_TEXT);
    boxed(ctx, card.card);
    if let Some(texture) = preview {
        ctx.draw_texture_quad(texture, card.preview, false);
    }
    if card.open {
        let accent = hex_color(theme::TOOLBAR_ACTIVE);
        ui_shapes::ring(ctx, card.card, RADIUS, 3.0, accent);
    }
    let x = card.card.min.x + 12.0;
    let width = card.more.min.x - x;
    let name = cut(&entry.name, TEXT_PX, width);
    label(ctx, &name, x, card.preview.max.y + 22.0, TEXT_PX, text);
    let detail = match entry.pages {
        Ok(1) => format!("{} · 1 page", date_label(entry.modified, now)),
        Ok(pages) => format!("{} · {pages} pages", date_label(entry.modified, now)),
        Err(_) => "Damaged".to_owned(),
    };
    let detail = cut(&detail, SMALL_PX, width);
    let dim = hex_color(theme::MENU_DIM_TEXT);
    label(ctx, &detail, x, card.preview.max.y + 44.0, SMALL_PX, dim);
    let half = Vec2::new(12.0, 12.0);
    let dots = Aabb {
        min: card.more.center() - half,
        max: card.more.center() + half,
    };
    ui_shapes::icon(ctx, Icon::Overflow, dots, 2.0, text);
}

pub(crate) fn draw_rename<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    panel: &RenameLayout,
    field: &RenameField,
) {
    let text = hex_color(theme::TOOLBAR_TEXT);
    boxed(ctx, panel.panel);
    let x = panel.field.min.x;
    let title = panel.panel.min.y + 24.0;
    label(ctx, "Rename drawing", x, title, TEXT_PX, text);
    let accent = hex_color(theme::TOOLBAR_ACTIVE);
    ui_shapes::ring(ctx, panel.field, 8.0, 2.0, accent);
    // The end of a long name stays in sight, with the caret.
    let mut shown = format!("{}|", field.text);
    while shown.len() > 1 && ui_text::measure(&shown, TEXT_PX).width > panel.field.width() - 24.0 {
        shown.remove(0);
    }
    label(ctx, &shown, x + 12.0, panel.field.center().y, TEXT_PX, text);
    if let Some(error) = &field.error {
        let error = cut(error, SMALL_PX, panel.field.width());
        let red = hex_color(theme::RED);
        label(ctx, &error, x, panel.field.max.y + 14.0, SMALL_PX, red);
    }
    let dim = hex_color(theme::MENU_DIM_TEXT);
    centred(ctx, "Cancel", panel.cancel, dim);
    boxed(ctx, panel.confirm);
    centred(ctx, "Rename", panel.confirm, text);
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
    let found = layout(screen, viewport, insets);
    let background = hex_color(theme::CANVAS);
    let text = hex_color(theme::TOOLBAR_TEXT);
    ui_shapes::fill(ctx, area(0.0, 0.0, viewport.x, viewport.y), 0.0, background);
    for card in &found.cards {
        if let Some(entry) = screen.entries.get(card.index) {
            draw_card(ctx, card, entry, previews.texture(entry), now);
        }
    }

    // The header covers the cards that are scrolled under it.
    let header = area(0.0, 0.0, viewport.x, found.clip.min.y);
    ui_shapes::fill(ctx, header, 0.0, background);
    let new = found.new_button;
    let x = found.clip.min.x + PADDING;
    label(ctx, "Drawings", x, new.center().y, TITLE_PX, text);
    boxed(ctx, new);
    let plus = area(new.min.x + 16.0, new.center().y - 10.0, 20.0, 20.0);
    ui_shapes::icon(ctx, Icon::Plus, plus, 2.0, text);
    let x = plus.max.x + 10.0;
    label(ctx, "New drawing", x, new.center().y, TEXT_PX, text);
    let pdf = found.pdf_button;
    boxed(ctx, pdf);
    let mark = area(pdf.min.x + 16.0, pdf.center().y - 10.0, 20.0, 20.0);
    ui_shapes::icon(ctx, Icon::Pdf, mark, 2.0, text);
    let x = mark.max.x + 10.0;
    label(ctx, "Open PDF", x, pdf.center().y, TEXT_PX, text);

    if let Some(items) = found.menu {
        let whole = Aabb {
            min: items[0].1.min,
            max: items[2].1.max,
        };
        boxed(ctx, whole);
        for (action, row) in items {
            let (name, color) = match action {
                CardAction::Rename => ("Rename", text),
                CardAction::Duplicate => ("Duplicate", text),
                CardAction::Delete => ("Delete", hex_color(theme::RED)),
            };
            label(ctx, name, row.min.x + 16.0, row.center().y, TEXT_PX, color);
        }
    }

    if let Some((panel, field)) = found.rename.zip(screen.rename.as_ref()) {
        draw_rename(ctx, &panel, field);
    }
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

        // T254 AC-1: *Open PDF* beside it, in every window.
        let pdf = mid(found.pdf_button);
        assert_eq!(tap(&mut screen, pdf), Some(ScreenRequest::OpenPdf));
        for view in [VIEW, Vec2::new(800.0, 1280.0), Vec2::new(540.0, 900.0)] {
            let found = layout(&screen, view, SafeInsets::default());
            let (new, pdf) = (found.new_button, found.pdf_button);
            assert!(is_target(pdf) && near(pdf.min.y, new.min.y));
            assert!(inside(Aabb::from_corners(Vec2::ZERO, view), pdf));
            let gap = (pdf.min.x - new.max.x).max(new.min.x - pdf.max.x);
            assert!(gap >= 7.9, "{view:?}");
        }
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
        assert_eq!(rig.names(), Vec::<String>::new());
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
            assert_eq!(
                Path::new(&preview_file(entry)).extension(),
                Some("png".as_ref())
            );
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

    // ---- T274 books of many pages ---------------------------------------------

    #[test]
    fn large_drawing_preview_is_read_on_a_thread() -> io::Result<()> {
        // Arrange: every file counts as a large one.
        let rig = Rig::new("large", &[("B", 2, 1_000)])?;
        let entries = drawings::list(&rig.files);
        let cards: Vec<&DrawingEntry> = entries.iter().collect();
        let mut ctx = ctx();
        let mut previews = Previews::new(None);
        previews.read_away_from = 0;

        // Act: one starts, and only one at a time.
        assert!(!previews.step(&mut ctx, &cards, SAMPLES));
        assert!(previews.is_reading());
        assert_eq!(previews.rendered(), 0);

        // Act, Assert: each arrives in a later step.
        for _ in 0..10_000 {
            previews.step(&mut ctx, &cards, SAMPLES);
            if previews.rendered() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(!previews.is_reading());
        assert_eq!(previews.rendered(), 2);
        assert!(
            entries
                .iter()
                .all(|entry| previews.texture(entry).is_some())
        );
        rig.end()
    }

    #[test]
    fn open_drawing_preview_needs_no_file() -> io::Result<()> {
        // Arrange: the file is damaged after it was opened.
        let rig = Rig::new("open-preview", &[])?;
        let entries = drawings::list(&rig.files);
        fs::write(rig.path("A"), "not a drawing")?;
        let cards: Vec<&DrawingEntry> = entries.iter().collect();
        let mut ctx = ctx();
        let mut previews = Previews::new(None);
        previews.read_away_from = 0;

        // Act
        let open = Some((entries[0].path.as_path(), &rig.editor));
        let made = previews.step_with(&mut ctx, &cards, SAMPLES, open);

        // Assert
        assert!(made && !previews.is_reading());
        assert!(previews.texture(&entries[0]).is_some());
        rig.end()
    }

    #[test]
    fn list_is_read_again_only_while_nothing_is_open_on_it() -> io::Result<()> {
        // Arrange: a drawing that the screen does not know.
        let mut rig = Rig::new("read-again", &[])?;
        let files = rig.files.clone();
        fs::write(rig.path("B"), drawing(1))?;

        // Act, Assert: not under an open menu, whose card would move.
        rig.screen().menu = Some(0);
        assert!(!rig.screen().read_again(&files, None));
        assert_eq!(rig.names(), ["A"]);
        rig.screen().menu = None;
        assert!(rig.screen().read_again(&files, None));
        assert_eq!(rig.screen().entries.len(), 2);
        rig.end()
    }
}
