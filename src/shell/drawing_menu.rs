//! The menu on the name of the drawing (T248).

use std::path::{Path, PathBuf};

use draw_core::machine::Effect;

use crate::core::command::Command;
use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::{InputEvent, Key, PointerButton};
use crate::shell::app::{TabletShell, apply_and_report, open_palette};
use crate::shell::drawing_store::{DrawingStore, LOOP_WAIT};
use crate::shell::drawings_screen::{RenameField, ScreenRequest, rename_layout};
use crate::shell::gesture_guide;
use crate::shell::settings;
use crate::shell::tablet_ui::{ActivePopover, DockControl, DockControlKind};
use crate::shell::ui_shapes::Icon;

/// Whether the open drawing is on disk.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SaveState {
    /// Everything is written.
    #[default]
    Saved,
    /// Not written, with the reason.
    NotSaved(String),
}

impl SaveState {
    /// `NotSaved` with the failure of the store, or with "there is no folder
    /// for drawings" when there is no store.
    #[must_use]
    pub fn of(store: Option<&DrawingStore>) -> Self {
        let failure = match store {
            Some(store) => store.failure(),
            None => Some("there is no folder for drawings"),
        };
        failure.map_or(Self::Saved, |reason| Self::NotSaved(reason.to_owned()))
    }

    /// `Saved`, or `Not saved: <reason>`.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Saved => "Saved".to_owned(),
            Self::NotSaved(reason) => format!("Not saved: {reason}"),
        }
    }
}

/// The open drawing as the dock and the menu show it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OpenDrawing {
    /// The name of the drawing.
    pub name: String,
    /// Its file, once it has one.
    pub path: Option<PathBuf>,
    /// Whether it is on disk.
    pub save: SaveState,
}

/// What a control of the drawing menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawingMenuAction {
    /// Open the rename field.
    Rename,
    /// Start an empty drawing.
    New,
    /// Show the drawings screen.
    AllDrawings,
    /// Add the pages of a PDF (T254).
    AddPdf,
    /// Copy the drawing.
    Duplicate,
    /// Fit all content in view.
    FitToScreen,
    /// Open the settings.
    Settings,
    /// Open the gesture guide (T266).
    Gestures,
    /// Open the command list.
    AllCommands,
    /// Write the drawing again.
    TryAgain,
}

impl DrawingMenuAction {
    /// The rows of the menu, in order.
    pub const ALL: [Self; 9] = [
        Self::Rename,
        Self::New,
        Self::AllDrawings,
        Self::AddPdf,
        Self::Duplicate,
        Self::FitToScreen,
        Self::Settings,
        Self::Gestures,
        Self::AllCommands,
    ];

    /// The fixed label; `Rename` for the first row, whose drawn text is the
    /// name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rename => "Rename",
            Self::New => "New drawing",
            Self::AllDrawings => "All drawings",
            Self::AddPdf => "Add PDF pages",
            Self::Duplicate => "Duplicate",
            Self::FitToScreen => "Fit to screen",
            Self::Settings => "Settings",
            Self::Gestures => "Gestures",
            Self::AllCommands => "All commands",
            Self::TryAgain => "Try again",
        }
    }

    /// The icon of the control.
    #[must_use]
    pub const fn icon(self) -> Icon {
        match self {
            Self::Rename => Icon::Rename,
            Self::New => Icon::Plus,
            Self::AllDrawings => Icon::Drawings,
            Self::AddPdf => Icon::Pdf,
            Self::Duplicate => Icon::Duplicate,
            Self::FitToScreen => Icon::FitView,
            Self::Settings => Icon::Settings,
            Self::Gestures => Icon::Hand,
            Self::AllCommands => Icon::Commands,
            Self::TryAgain => Icon::Redo,
        }
    }
}

const MENU_WIDTH: f32 = 330.0;
const PAD: f32 = 12.0;
const FIRST_ROW: f32 = 56.0;
const ROW: f32 = 48.0;
const AGAIN_WIDTH: f32 = 96.0;
const AGAIN_GAP: f32 = 8.0;
/// The rows under the first one.
const MENU_ROWS: usize = DrawingMenuAction::ALL.len() - 1;

/// The height of a menu with `rows` under the first one.
fn height_of(rows: usize) -> f32 {
    2.0 * PAD + FIRST_ROW + rows as f32 * ROW
}

/// Controls local to the popover, and its size.
#[must_use]
pub fn layout(safe: Aabb, save_failed: bool) -> (Vec2, Vec<DockControl>) {
    let width = MENU_WIDTH.min(safe.width()).max(0.0);
    let two_columns = height_of(MENU_ROWS) > safe.height();
    let under = if two_columns {
        MENU_ROWS.div_ceil(2)
    } else {
        MENU_ROWS
    };
    let control = |action, x: f32, y: f32, width: f32, height: f32| DockControl {
        kind: DockControlKind::DrawingMenu(action),
        rect: Aabb {
            min: Vec2::new(x, y),
            max: Vec2::new(x + width, y + height),
        },
    };
    let content = (width - 2.0 * PAD).max(0.0);
    let column = if two_columns { content * 0.5 } else { content };
    let mut controls = Vec::with_capacity(DrawingMenuAction::ALL.len() + 1);
    let mut rows = DrawingMenuAction::ALL.into_iter();
    if let Some(first) = rows.next() {
        let taken = if save_failed {
            AGAIN_WIDTH + AGAIN_GAP
        } else {
            0.0
        };
        controls.push(control(first, PAD, PAD, content - taken, FIRST_ROW));
    }
    if save_failed {
        let x = PAD + content - AGAIN_WIDTH;
        let y = PAD + (FIRST_ROW - ROW) * 0.5;
        controls.push(control(DrawingMenuAction::TryAgain, x, y, AGAIN_WIDTH, ROW));
    }
    for (index, action) in rows.enumerate() {
        let x = PAD + (index / under) as f32 * column;
        let y = PAD + FIRST_ROW + (index % under) as f32 * ROW;
        controls.push(control(action, x, y, column, ROW));
    }
    (Vec2::new(width, height_of(under)), controls)
}

/// Does a row. `Command`s go through `effects` like the rest of the shell.
pub fn choose(
    action: DrawingMenuAction,
    editor: &mut Editor,
    shell: &mut TabletShell,
    effects: &mut Vec<Effect>,
) -> bool {
    match action {
        DrawingMenuAction::TryAgain => {
            shell.save_asked = true;
            return true;
        }
        DrawingMenuAction::Duplicate => {
            let Some(path) = shell.open_drawing.path.clone() else {
                return false;
            };
            shell.drawing_asked = Some(ScreenRequest::Duplicate(path));
        }
        DrawingMenuAction::Rename => {
            shell.renaming = Some(RenameField {
                path: shell.open_drawing.path.clone().unwrap_or_default(),
                text: shell.open_drawing.name.clone(),
                error: None,
            });
        }
        DrawingMenuAction::New => shell.drawing_asked = Some(ScreenRequest::New),
        DrawingMenuAction::AllDrawings => shell.drawings_asked = true,
        DrawingMenuAction::AddPdf => {
            shell.pdf_asked = Some(crate::shell::pdf_chooser::PdfEntry::Canvas);
        }
        DrawingMenuAction::FitToScreen => {
            apply_and_report(editor, shell, Command::FitView, effects);
        }
        DrawingMenuAction::Settings => {
            settings::open(editor, shell, effects);
        }
        DrawingMenuAction::Gestures => {
            gesture_guide::open(editor, shell, effects);
        }
        DrawingMenuAction::AllCommands => {
            open_palette(editor, shell, effects);
        }
    }
    shell.ui.popover = ActivePopover::None;
    true
}

/// Writes what waits when the menu was opened or *Try again* was tapped
/// (`shell.save_asked`), then refreshes `shell.open_drawing` and
/// `shell.ui.save_failed`. True when what is shown changed.
pub fn refresh(
    shell: &mut TabletShell,
    mut store: Option<&mut DrawingStore>,
    editor: &Editor,
    name: String,
) -> bool {
    if std::mem::take(&mut shell.save_asked)
        && let Some(store) = store.as_deref_mut()
    {
        // A longer save goes on in its thread.
        store.save_within(editor, LOOP_WAIT);
    }
    let store = store.as_deref();
    let save = SaveState::of(store);
    let failed = save != SaveState::Saved;
    let next = OpenDrawing {
        name,
        path: store.and_then(DrawingStore::path).map(Path::to_path_buf),
        save,
    };
    let changed = next != shell.open_drawing || failed != shell.ui.save_failed;
    shell.open_drawing = next;
    shell.ui.save_failed = failed;
    changed
}

/// An event while the rename field is open on the canvas.
pub fn handle_rename(shell: &mut TabletShell, event: &InputEvent, viewport: Vec2) -> bool {
    let insets = shell.insets;
    let Some(field) = shell.renaming.as_mut() else {
        return false;
    };
    let (mut close, mut confirm) = (false, false);
    let changed = match *event {
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            ..
        } => {
            let panel = rename_layout(viewport, insets);
            confirm = panel.confirm.contains(pos);
            close = panel.cancel.contains(pos) || !panel.panel.contains(pos);
            false
        }
        InputEvent::Char { ch, .. } => field.type_char(ch),
        InputEvent::KeyDown { key, .. } => {
            close = key == Key::Escape;
            confirm = key == Key::Enter;
            let erase = key == Key::Backspace;
            if erase {
                field.backspace();
            }
            erase
        }
        InputEvent::PointerDown { .. }
        | InputEvent::PointerMove { .. }
        | InputEvent::PointerUp { .. }
        | InputEvent::Scroll { .. }
        | InputEvent::KeyUp { .. }
        | InputEvent::Pressure { .. }
        | InputEvent::Paste(_)
        | InputEvent::PasteGrid(_)
        | InputEvent::Resize { .. } => false,
    };
    if confirm {
        let typed = field.text.clone();
        shell.drawing_asked = Some(ScreenRequest::RenameOpen { typed });
    }
    if close {
        shell.renaming = None;
    }
    changed || confirm || close
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::Instant;
    use std::{fs, io};

    use super::{DrawingMenuAction, OpenDrawing, SaveState, layout};
    use crate::core::command::{Command, Tool};
    use crate::core::command_palette::CommandPalette;
    use crate::core::editor::Editor;
    use crate::core::geom::{Aabb, Vec2};
    use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
    use crate::shell::app::{TabletShell, dispatch_with_shell};
    use crate::shell::drawing_store::DrawingStore;
    use crate::shell::drawings::{self, DrawingError};
    use crate::shell::drawings_screen::{RenameField, ScreenRequest, rename_layout, serve};
    use crate::shell::settings::{self, SettingChoice};
    use crate::shell::tablet_ui::{
        ActivePopover, DockControlKind, DockEdge, Handedness, TabletUiState, layout_dock,
        layout_popover, safe_rect,
    };
    use crate::shell::ui_shapes::Icon;
    use draw_sys::android::lifecycle::SafeInsets;

    const VIEW: Vec2 = Vec2::new(1280.0, 800.0);
    const NONE: Modifiers = Modifiers::NONE;
    const NAME: DockControlKind = DockControlKind::OpenPopover(ActivePopover::Drawing);
    /// The name that the app gives a drawing without a file.
    const BLANK: &str = "Drawing 23 Dec";

    fn must<T>(value: Option<T>, what: &str) -> T {
        value.unwrap_or_else(|| panic!("no {what}"))
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.1
    }

    fn inside(outer: Aabb, inner: Aabb) -> bool {
        inner.min.x >= outer.min.x - 0.1
            && inner.min.y >= outer.min.y - 0.1
            && inner.max.x <= outer.max.x + 0.1
            && inner.max.y <= outer.max.y + 0.1
    }

    fn apart(a: Aabb, b: Aabb) -> bool {
        let (ax, ay) = (a.max.x - 0.1, a.max.y - 0.1);
        let (bx, by) = (b.max.x - 0.1, b.max.y - 0.1);
        ax <= b.min.x || bx <= a.min.x || ay <= b.min.y || by <= a.min.y
    }

    fn down(pos: Vec2) -> InputEvent {
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            mods: NONE,
        }
    }

    fn up(pos: Vec2) -> InputEvent {
        InputEvent::PointerUp {
            pos,
            button: PointerButton::Left,
            mods: NONE,
        }
    }

    /// Draws one more rectangle.
    fn draw(editor: &mut Editor) {
        let len = editor.document().len();
        editor.apply(Command::SetTool(Tool::Rect));
        editor.handle(down(Vec2::new(320.0, 320.0)));
        editor.handle(InputEvent::PointerMove {
            pos: Vec2::new(500.0, 460.0),
            mods: NONE,
        });
        editor.handle(up(Vec2::new(500.0, 460.0)));
        assert_eq!(editor.document().len(), len + 1);
    }

    /// The canvas over a real folder, with `A` (one shape) open.
    struct Rig {
        root: PathBuf,
        files: PathBuf,
        editor: Editor,
        store: DrawingStore,
        shell: TabletShell,
    }

    impl Rig {
        fn new(test: &str) -> io::Result<Self> {
            let root =
                std::env::temp_dir().join(format!("draw-menu-{}-{test}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let files = root.join("files");
            fs::create_dir_all(&files)?;
            let a = files.join("A.draw");
            let mut one = Editor::new();
            draw(&mut one);
            fs::write(&a, one.file().to_text())?;
            let mut editor = Editor::new();
            editor.handle(InputEvent::Resize { size: VIEW });
            let state = Some(root.join("state"));
            let mut store = DrawingStore::new(Some(files.clone()), state, None, &editor);
            store
                .switch(&mut editor, Some(&a))
                .map_err(io::Error::other)?;
            let mut rig = Self {
                root,
                files,
                editor,
                store,
                shell: TabletShell::new(true),
            };
            rig.refresh();
            Ok(rig)
        }

        fn path(&self, name: &str) -> PathBuf {
            self.files.join(format!("{name}.draw"))
        }

        /// The turn of the menu in the loop.
        fn refresh(&mut self) -> bool {
            let path = self.store.path();
            let name = path.map_or_else(|| BLANK.to_owned(), drawings::name_of);
            super::refresh(&mut self.shell, Some(&mut self.store), &self.editor, name)
        }

        fn send(&mut self, event: InputEvent) {
            let mut effects = Vec::new();
            dispatch_with_shell(&mut self.editor, &mut self.shell, event, &mut effects);
        }

        fn key(&mut self, key: Key) {
            self.send(InputEvent::KeyDown { key, mods: NONE });
        }

        fn type_text(&mut self, text: &str) {
            for ch in text.chars() {
                self.send(InputEvent::Char { ch, mods: NONE });
            }
        }

        fn tap_at(&mut self, pos: Vec2) {
            self.send(down(pos));
            self.send(up(pos));
        }

        /// Taps the control `kind` of the dock or of the open menu.
        fn tap(&mut self, kind: DockControlKind) {
            let ui = &self.shell.ui;
            let dock = layout_dock(VIEW, self.shell.insets, ui, &self.editor);
            let menu = layout_popover(&dock, ui, &self.editor);
            let mut controls = menu.map_or_else(Vec::new, |menu| menu.controls);
            controls.extend(dock.controls);
            let found = controls.iter().find(|control| control.kind == kind);
            let pos = must(found, "control").rect.center();
            self.tap_at(pos);
        }

        /// Opens the menu and taps a row, with a loop turn in between.
        fn choose(&mut self, action: DrawingMenuAction) {
            self.tap(NAME);
            assert_eq!(self.shell.ui.popover, ActivePopover::Drawing);
            self.refresh();
            self.tap(DockControlKind::DrawingMenu(action));
        }

        /// Does what was asked, which must be `request`.
        fn serve(&mut self, request: ScreenRequest) {
            assert_eq!(self.shell.drawing_asked.take().as_ref(), Some(&request));
            serve(
                request,
                &mut self.shell,
                &mut self.store,
                &mut self.editor,
                &self.files,
                1_797_897_600,
                Instant::now(),
            );
        }

        fn field(&self) -> &RenameField {
            must(self.shell.renaming.as_ref(), "rename field")
        }

        /// Makes every write fail: a file where the folder was.
        fn block_files(&self) -> io::Result<()> {
            fs::remove_dir_all(&self.files)?;
            fs::write(&self.files, "not a folder")
        }

        fn unblock_files(&self) -> io::Result<()> {
            fs::remove_file(&self.files)?;
            fs::create_dir_all(&self.files)
        }

        fn end(self) -> io::Result<()> {
            drop(self.store);
            fs::remove_dir_all(&self.root)
        }
    }

    fn rename_open(typed: &str) -> ScreenRequest {
        ScreenRequest::RenameOpen {
            typed: typed.to_owned(),
        }
    }

    // ---- AC-2 menu -----------------------------------------------------------

    #[test]
    fn menu_lists_the_drawing_actions() {
        use DrawingMenuAction as Action;

        // Assert: the rows, their labels and their icons.
        let rows = [
            (Action::Rename, "Rename", Icon::Rename),
            (Action::New, "New drawing", Icon::Plus),
            (Action::AllDrawings, "All drawings", Icon::Drawings),
            (Action::AddPdf, "Add PDF pages", Icon::Pdf),
            (Action::Duplicate, "Duplicate", Icon::Duplicate),
            (Action::FitToScreen, "Fit to screen", Icon::FitView),
            (Action::Settings, "Settings", Icon::Settings),
            (Action::Gestures, "Gestures", Icon::Hand),
            (Action::AllCommands, "All commands", Icon::Commands),
        ];
        assert_eq!(Action::ALL, rows.map(|(action, _, _)| action));
        for (action, label, icon) in rows {
            assert_eq!((action.label(), action.icon()), (label, icon));
        }
        assert_eq!(Action::TryAgain.label(), "Try again");
        assert_eq!(Action::TryAgain.icon(), Icon::Redo);

        // Act, Assert: one column, or two when the window is too low.
        for (width, height, menu) in [
            (1440.0, 868.0, (330.0, 464.0)),
            (540.0, 876.0, (330.0, 464.0)),
            (300.0, 876.0, (300.0, 464.0)),
            (900.0, 360.0, (330.0, 272.0)),
        ] {
            for save_failed in [false, true] {
                let corner = Vec2::new(10.0, 24.0);
                let safe = Aabb::from_corners(corner, corner + Vec2::new(width, height));
                let (size, controls) = layout(safe, save_failed);
                assert!(near(size.x, menu.0) && near(size.y, menu.1), "{size:?}");

                let listed: Vec<_> = controls
                    .iter()
                    .map(|control| control.kind)
                    .filter(|kind| *kind != DockControlKind::DrawingMenu(Action::TryAgain))
                    .collect();
                assert_eq!(listed, Action::ALL.map(DockControlKind::DrawingMenu));

                let whole = Aabb::from_corners(Vec2::ZERO, size);
                for (index, control) in controls.iter().enumerate() {
                    let rect = control.rect;
                    assert!(inside(whole, rect), "{control:?}");
                    assert!(rect.width() >= 47.9 && rect.height() >= 47.9, "{rect:?}");
                    for other in &controls[index + 1..] {
                        assert!(apart(rect, other.rect), "{control:?} {other:?}");
                    }
                }
            }
        }

        // Act, Assert: the menu of the dock is on the screen.
        let insets = SafeInsets {
            top: 24.0,
            ..SafeInsets::default()
        };
        for viewport in [VIEW, Vec2::new(800.0, 1280.0), Vec2::new(540.0, 900.0)] {
            let mut editor = Editor::new();
            editor.handle(InputEvent::Resize { size: viewport });
            let ui = TabletUiState {
                popover: ActivePopover::Drawing,
                ..TabletUiState::default()
            };
            let dock = layout_dock(viewport, insets, &ui, &editor);
            let menu = must(layout_popover(&dock, &ui, &editor), "menu");
            assert_eq!(menu.controls.len(), 9);
            assert!(inside(safe_rect(viewport, insets), menu.frame));
            for control in &menu.controls {
                assert!(inside(menu.frame, control.rect), "{control:?}");
            }
        }
    }

    #[test]
    fn each_row_asks_for_its_action() -> io::Result<()> {
        // Act, Assert: the name opens the menu and closes it.
        let mut rig = Rig::new("rows")?;
        rig.tap(NAME);
        assert_eq!(rig.shell.ui.popover, ActivePopover::Drawing);
        rig.tap(NAME);
        assert_eq!(rig.shell.ui.popover, ActivePopover::None);

        // Act, Assert: rename. The finger that opened the field leaves it open.
        rig.choose(DrawingMenuAction::Rename);
        assert_eq!(rig.shell.ui.popover, ActivePopover::None);
        let field = RenameField {
            path: rig.path("A"),
            text: "A".to_owned(),
            error: None,
        };
        assert_eq!(rig.shell.renaming.take(), Some(field));

        // Act, Assert: all drawings.
        assert!(!rig.shell.drawings_asked);
        rig.choose(DrawingMenuAction::AllDrawings);
        assert_eq!(rig.shell.ui.popover, ActivePopover::None);
        assert!(std::mem::take(&mut rig.shell.drawings_asked));

        // Act, Assert: the pages of a PDF (T254 AC-1).
        rig.choose(DrawingMenuAction::AddPdf);
        assert_eq!(rig.shell.ui.popover, ActivePopover::None);
        let asked = rig.shell.pdf_asked.take();
        assert_eq!(asked, Some(crate::shell::pdf_chooser::PdfEntry::Canvas));

        // Act, Assert: a duplicate, and `A` stays open.
        rig.choose(DrawingMenuAction::Duplicate);
        assert_eq!(rig.shell.ui.popover, ActivePopover::None);
        rig.serve(ScreenRequest::Duplicate(rig.path("A")));
        assert!(rig.path("A copy").exists());
        assert_eq!(rig.store.path(), Some(rig.path("A").as_path()));
        let message = must(rig.shell.messages.message(), "message");
        assert_eq!(message.text, "A duplicated");

        // Act, Assert: fit to screen is the command.
        let mut expected = Editor::new();
        expected.handle(InputEvent::Resize { size: VIEW });
        expected.apply_file(rig.editor.file());
        expected.apply(Command::FitView);
        assert_ne!(rig.editor.camera(), expected.camera());
        rig.choose(DrawingMenuAction::FitToScreen);
        assert_eq!(rig.shell.ui.popover, ActivePopover::None);
        assert_eq!(rig.editor.camera(), expected.camera());

        // Act, Assert: the list of commands; the settings have their own test.
        rig.choose(DrawingMenuAction::AllCommands);
        assert_eq!(rig.shell.ui.popover, ActivePopover::None);
        assert!(rig.editor.palette().is_some());
        assert!(!rig.shell.settings_open);
        rig.key(Key::Escape);
        assert!(rig.editor.palette().is_none());

        // Act, Assert: a new drawing.
        rig.choose(DrawingMenuAction::New);
        assert_eq!(rig.shell.ui.popover, ActivePopover::None);
        rig.serve(ScreenRequest::New);
        assert_eq!(rig.store.path(), None);
        assert!(rig.editor.document().is_empty());
        rig.end()
    }

    /// T260 AC-1.
    #[test]
    fn settings_row_opens_the_panel() -> io::Result<()> {
        // Arrange: an open text.
        let mut rig = Rig::new("settings")?;
        let shapes = rig.editor.document().len();
        rig.editor.apply(Command::SetTool(Tool::Text));
        rig.tap_at(Vec2::new(700.0, 600.0));
        rig.type_text("abc");
        assert!(rig.editor.text_edit().is_some());

        // Act
        rig.choose(DrawingMenuAction::Settings);

        // Assert: the panel, not the palette, and the text is a shape.
        assert!(rig.shell.settings_open);
        assert_eq!(rig.shell.ui.popover, ActivePopover::None);
        assert!(rig.editor.palette().is_none());
        assert!(rig.editor.text_edit().is_none());
        assert_eq!(rig.editor.document().len(), shapes + 1);

        // Act, Assert: a key does not reach the canvas, Escape closes it.
        rig.type_text("r");
        assert_eq!(rig.editor.tool(), Tool::Text);
        rig.key(Key::Escape);
        assert!(!rig.shell.settings_open);
        assert_eq!(rig.editor.tool(), Tool::Text);
        rig.end()
    }

    #[test]
    fn duplicate_needs_a_file() -> io::Result<()> {
        // Arrange: a blank drawing.
        let mut rig = Rig::new("blank")?;
        rig.store
            .switch(&mut rig.editor, None)
            .map_err(io::Error::other)?;

        // Act
        rig.choose(DrawingMenuAction::Duplicate);

        // Assert: nothing happens, not even to the menu.
        assert_eq!(rig.shell.open_drawing.path, None);
        assert_eq!(rig.shell.drawing_asked, None);
        assert_eq!(rig.shell.ui.popover, ActivePopover::Drawing);
        rig.end()
    }

    #[test]
    fn rename_from_the_canvas_names_the_open_drawing() -> io::Result<()> {
        // Act: a drawing with a file, with Enter.
        let mut rig = Rig::new("rename")?;
        let shapes = rig.editor.document().len();
        rig.choose(DrawingMenuAction::Rename);
        rig.type_text(" newer");
        rig.key(Key::Backspace);
        rig.key(Key::Backspace);
        assert_eq!(rig.field().text, "A new");
        rig.key(Key::Enter);
        rig.serve(rename_open("A new"));

        // Assert
        assert_eq!(rig.shell.renaming, None);
        assert_eq!(rig.store.path(), Some(rig.path("A new").as_path()));
        assert!(rig.path("A new").exists() && !rig.path("A").exists());
        assert!(rig.refresh());
        assert_eq!(rig.shell.open_drawing.name, "A new");
        assert_eq!(rig.editor.document().len(), shapes);

        // Act: a blank drawing, with the button.
        rig.store
            .switch(&mut rig.editor, None)
            .map_err(io::Error::other)?;
        rig.choose(DrawingMenuAction::Rename);
        assert_eq!(rig.field().text, BLANK);
        assert_eq!(rig.field().path, Path::new(""));
        for _ in BLANK.chars() {
            rig.key(Key::Backspace);
        }
        rig.type_text("B");
        let confirm = rename_layout(VIEW, rig.shell.insets).confirm.center();
        rig.tap_at(confirm);
        rig.serve(rename_open("B"));

        // Assert
        assert_eq!(rig.shell.renaming, None);
        assert_eq!(rig.store.path(), Some(rig.path("B").as_path()));
        assert!(rig.path("B").exists());
        rig.end()
    }

    #[test]
    fn a_refused_name_stays_in_the_field() -> io::Result<()> {
        // Arrange
        let mut rig = Rig::new("refused")?;
        fs::copy(rig.path("A"), rig.path("B"))?;
        rig.choose(DrawingMenuAction::Rename);
        rig.key(Key::Backspace);

        // Act, Assert: an empty name, then the name of another drawing.
        for (typed, error) in [
            ("", DrawingError::EmptyName),
            ("B", DrawingError::Taken("B".to_owned())),
        ] {
            rig.type_text(typed);
            assert_eq!(rig.field().error, None);
            rig.key(Key::Enter);
            rig.serve(rename_open(typed));
            assert_eq!(rig.field().text, typed);
            assert_eq!(rig.field().error, Some(error.to_string()));
            assert_eq!(rig.shell.messages.message(), None);
            assert_eq!(rig.store.path(), Some(rig.path("A").as_path()));
        }

        // Act, Assert: the next key takes the reason away.
        rig.key(Key::Backspace);
        assert_eq!(rig.field().error, None);

        // Act, Assert: three ways to close it, and nothing is renamed.
        let panel = rename_layout(VIEW, rig.shell.insets);
        rig.tap_at(panel.field.center());
        assert!(rig.shell.renaming.is_some());
        rig.key(Key::Escape);
        assert_eq!(rig.shell.renaming, None);
        for pos in [panel.cancel.center(), Vec2::new(200.0, 700.0)] {
            rig.choose(DrawingMenuAction::Rename);
            assert!(rig.shell.renaming.is_some());
            rig.tap_at(pos);
            assert_eq!(rig.shell.renaming, None);
        }
        assert_eq!(rig.shell.drawing_asked, None);
        assert!(rig.path("A").exists());
        rig.end()
    }

    // ---- AC-3 saved ----------------------------------------------------------

    #[test]
    fn menu_shows_the_save_state() -> io::Result<()> {
        // Assert: the texts.
        assert_eq!(SaveState::default(), SaveState::Saved);
        assert_eq!(SaveState::Saved.label(), "Saved");
        let full = SaveState::NotSaved("the disk is full".to_owned());
        assert_eq!(full.label(), "Not saved: the disk is full");
        let no_folder = SaveState::of(None).label();
        assert_eq!(no_folder, "Not saved: there is no folder for drawings");

        // Assert: what a loop turn puts in the shell.
        let mut rig = Rig::new("saved")?;
        let open = OpenDrawing {
            name: "A".to_owned(),
            path: Some(rig.path("A")),
            save: SaveState::Saved,
        };
        assert_eq!(rig.shell.open_drawing, open);
        assert!(!rig.refresh(), "nothing changed");

        // Act, Assert: a change waits for the store until the menu opens.
        draw(&mut rig.editor);
        let text = rig.editor.file().to_text();
        rig.refresh();
        assert_ne!(fs::read_to_string(rig.path("A"))?, text);
        rig.tap(NAME);
        rig.refresh();
        assert_eq!(fs::read_to_string(rig.path("A"))?, text);
        assert_eq!(rig.shell.open_drawing.save, SaveState::Saved);
        assert!(!rig.shell.ui.save_failed && !rig.shell.save_asked);
        rig.end()
    }

    #[test]
    fn try_again_writes_the_drawing() -> io::Result<()> {
        // Arrange: a change that cannot be written.
        let again = DockControlKind::DrawingMenu(DrawingMenuAction::TryAgain);
        let mut rig = Rig::new("again")?;
        rig.block_files()?;
        draw(&mut rig.editor);

        // Act, Assert: the menu says why, and trying again fails again.
        rig.tap(NAME);
        assert!(rig.refresh());
        assert_eq!(rig.store.failed_writes(), 1);
        rig.tap(again);
        rig.refresh();
        assert_eq!(rig.store.failed_writes(), 2);
        let reason = must(rig.store.failure(), "failure").to_owned();
        assert_eq!(rig.shell.open_drawing.save, SaveState::NotSaved(reason));
        assert!(rig.shell.ui.save_failed);

        // Act: the folder is back.
        rig.unblock_files()?;
        rig.tap(again);
        assert!(rig.refresh());

        // Assert: written, and the menu is still open.
        let saved = fs::read_to_string(rig.path("A"))?;
        assert_eq!(saved, rig.editor.file().to_text());
        assert_eq!(rig.shell.open_drawing.save, SaveState::Saved);
        assert!(!rig.shell.ui.save_failed);
        assert_eq!(rig.shell.ui.popover, ActivePopover::Drawing);
        rig.end()
    }

    #[test]
    fn menu_has_no_save_button() {
        let safe = Aabb::from_corners(Vec2::ZERO, VIEW);
        let again = DockControlKind::DrawingMenu(DrawingMenuAction::TryAgain);

        // Assert: saved, there are only the nine rows.
        let (_, saved) = layout(safe, false);
        assert_eq!(saved.len(), 9);
        assert!(saved.iter().all(|control| control.kind != again));
        for action in DrawingMenuAction::ALL {
            assert!(!action.label().contains("Save"), "{action:?}");
        }

        // Assert: not saved, *Try again* is at the end of the first row.
        let (size, failed) = layout(safe, true);
        assert_eq!(failed.len(), 10);
        let button = must(failed.iter().find(|c| c.kind == again), "Try again").rect;
        let row = failed[0].rect;
        assert!(near(button.width(), 96.0) && near(button.height(), 48.0));
        assert!(near(button.max.x, size.x - 12.0));
        assert!(near(row.max.x, button.min.x - 8.0) && near(row.height(), 56.0));
        assert!(button.min.y >= row.min.y - 0.1 && button.max.y <= row.max.y + 0.1);
    }

    // ---- AC-4 nothing lost ---------------------------------------------------

    #[test]
    fn every_old_quick_action_has_a_place() {
        // Assert: save, the two exports, clear and unlock are commands.
        let palette = CommandPalette::new();
        let commands: Vec<Command> = palette.rows().map(|(_, command, _)| command).collect();
        for command in [
            Command::SaveFile,
            Command::ExportView,
            Command::ExportSvg,
            Command::ClearAll,
            Command::UnlockAll,
        ] {
            assert!(commands.contains(&command), "{command:?}");
        }

        // Assert: the other five are settings.
        let panel = settings::layout(VIEW, SafeInsets::default());
        for choice in [
            SettingChoice::Finger(true),
            SettingChoice::Dock(DockEdge::Top),
            SettingChoice::Dock(DockEdge::Left),
            SettingChoice::Dock(DockEdge::Right),
            SettingChoice::Hand(Handedness::LeftHanded),
        ] {
            let found = panel.choices.iter().any(|c| c.0 == choice);
            assert!(found, "{choice:?}");
        }

        // Assert: the dock still leads to the exports.
        let mut editor = Editor::new();
        editor.handle(InputEvent::Resize { size: VIEW });
        let ui = TabletUiState {
            popover: ActivePopover::Export,
            ..TabletUiState::default()
        };
        let dock = layout_dock(VIEW, SafeInsets::default(), &ui, &editor);
        let panel = must(layout_popover(&dock, &ui, &editor), "panel");
        assert_ne!(panel.controls, []);
    }
}
