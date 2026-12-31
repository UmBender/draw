//! What the Back key and gesture of Android close (T245): the topmost layer,
//! and on the bare canvas draw itself. No GPU here.

use draw_core::machine::Effect;
use draw_sys::platform::Platform;

use crate::core::command::Command;
use crate::core::editor::Editor;
use crate::core::input::{InputEvent, Key, Modifiers};
use crate::shell::app::{TabletShell, step_editor};
use crate::shell::drawing_store::DrawingStore;
use crate::shell::image_edit::{self, CropEdit};
use crate::shell::message::MessageTap;
use crate::shell::pages_panel::PagesPanel;
use crate::shell::pdf_chooser::PdfFlow;
use crate::shell::tablet_ui::{ActivePopover, SelectionSubPopover};
use crate::shell::text_selection;

/// What is on top, the thing one Back acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackLayer {
    /// A stroke, a drag or a finger on the interface is in progress.
    Gesture,
    /// The bar of the open text (T282).
    TextBar,
    /// The selection of the open text (T282).
    TextSelection,
    /// A text is being edited.
    Text,
    /// A sub-menu of the selection.
    SubMenu,
    /// The soft keyboard of the search field (T265).
    Search,
    /// A menu, a popover, the palette or the shortcut sheet.
    Menu,
    /// A message that offers a choice.
    Message,
    /// Selected shapes.
    Selection,
    /// Nothing but the canvas.
    Canvas,
    /// The drawings screen (T247).
    Drawings,
}

/// What one Back did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackOutcome {
    /// Nothing changed.
    Ignored,
    /// The topmost layer was closed.
    Closed,
    /// There was no layer: the app has to go to the background.
    Leave,
    /// The canvas was bare: the drawings screen has to open (T247).
    OpenDrawings,
}

/// What the Backs of one turn of the loop did together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BackTurn {
    /// A layer was closed, so the screen has to be drawn again.
    pub dirty: bool,
    /// The app has to go to the background.
    pub leave: bool,
    /// The drawings screen has to open.
    pub open_drawings: bool,
}

/// What one Back would act on. `touching`: a finger is down on the interface.
pub fn topmost(editor: &Editor, shell: &TabletShell, touching: bool) -> BackLayer {
    let offers_choice = || {
        shell
            .messages
            .message()
            .is_some_and(|message| message.action.is_some())
    };
    let cropping = shell.crop.as_ref().is_some_and(CropEdit::is_dragging);
    if editor.active_gesture().is_some() || shell.ui.dragging_grip || cropping || touching {
        BackLayer::Gesture
    } else if matches!(shell.pdf, PdfFlow::Choosing(_)) || shell.canvas_menu.is_some() {
        BackLayer::Menu
    } else if let Some(screen) = &shell.drawings {
        // It covers the canvas and everything on it.
        if screen.menu.is_some() || screen.rename.is_some() {
            BackLayer::Menu
        } else if offers_choice() {
            BackLayer::Message
        } else {
            BackLayer::Drawings
        }
    } else if shell.renaming.is_some()
        || shell.settings_open
        || shell.gesture_guide.is_some()
        || shell.crop.is_some()
    {
        // The field of the canvas, the settings, the gesture guide and the crop
        // take every event, above the rest.
        BackLayer::Menu
    } else if let Some(panel) = &shell.pages {
        if panel.menu.is_some() {
            BackLayer::SubMenu
        } else {
            BackLayer::Menu
        }
    } else if editor.palette().is_some() && shell.palette.searching && shell.ui.ime_bottom_dp > 0 {
        BackLayer::Search
    } else if editor.palette().is_some() || editor.sheet().is_some() {
        // They cover everything and take the keys, an open text included.
        BackLayer::Menu
    } else if let Some(edit) = editor.text_edit() {
        if text_selection::shows_bar(&shell.ui, editor) {
            BackLayer::TextBar
        } else if edit.selection().is_some() {
            BackLayer::TextSelection
        } else {
            BackLayer::Text
        }
    } else if shell.ui.selection_popover != SelectionSubPopover::None {
        BackLayer::SubMenu
    } else if shell.ui.popover != ActivePopover::None {
        BackLayer::Menu
    } else if offers_choice() {
        BackLayer::Message
    } else if !editor.selection().is_empty() {
        BackLayer::Selection
    } else {
        BackLayer::Canvas
    }
}

/// Serves one Back.
pub fn back(
    editor: &mut Editor,
    shell: &mut TabletShell,
    touching: bool,
    effects: &mut Vec<Effect>,
) -> BackOutcome {
    shell
        .messages
        .drop_stale(editor.document_revision(), editor.page());
    image_edit::drop_stale(&mut shell.crop, editor);
    let escape = InputEvent::KeyDown {
        key: Key::Escape,
        mods: Modifiers::NONE,
    };
    match topmost(editor, shell, touching) {
        BackLayer::Gesture => return BackOutcome::Ignored,
        BackLayer::TextBar => shell.ui.text.close_bar(editor),
        BackLayer::TextSelection => {
            // It leaves the caret at the end of the selection.
            let right = InputEvent::KeyDown {
                key: Key::ArrowRight,
                mods: Modifiers::NONE,
            };
            step_editor(editor, right, effects);
        }
        BackLayer::Text => {
            step_editor(editor, escape, effects);
        }
        BackLayer::Menu if matches!(shell.pdf, PdfFlow::Choosing(_)) => {
            shell.pdf_closing = shell.pdf.stop();
        }
        BackLayer::Menu if shell.canvas_menu.is_some() => shell.canvas_menu = None,
        BackLayer::SubMenu | BackLayer::Menu if shell.pages.is_some() => {
            if !shell.pages.as_mut().is_some_and(PagesPanel::close_top) {
                shell.pages = None;
            }
        }
        BackLayer::SubMenu => shell.ui.selection_popover = SelectionSubPopover::None,
        BackLayer::Search => shell.palette.searching = false,
        BackLayer::Menu if shell.drawings.is_some() => {
            if let Some(screen) = &mut shell.drawings {
                screen.close_top();
            }
        }
        BackLayer::Menu if shell.renaming.is_some() => shell.renaming = None,
        BackLayer::Menu if shell.settings_open => shell.settings_open = false,
        BackLayer::Menu if shell.gesture_guide.is_some() => shell.gesture_guide = None,
        BackLayer::Menu if shell.crop.is_some() => shell.crop = None,
        BackLayer::Menu if editor.palette().is_some() || editor.sheet().is_some() => {
            step_editor(editor, escape, effects);
        }
        BackLayer::Menu => shell.ui.popover = ActivePopover::None,
        BackLayer::Message => {
            // The choice is dropped, so its action does not run.
            let _ = shell.messages.tap(MessageTap::Action);
        }
        BackLayer::Selection => {
            editor.apply(Command::Cancel);
        }
        BackLayer::Canvas => return BackOutcome::OpenDrawings,
        BackLayer::Drawings => return BackOutcome::Leave,
    }
    BackOutcome::Closed
}

/// Serves every Back that waits; after [`BackOutcome::Leave`] the rest are
/// taken and dropped.
pub fn serve<P: Platform>(
    platform: &mut P,
    editor: &mut Editor,
    shell: &mut TabletShell,
    touching: bool,
    effects: &mut Vec<Effect>,
) -> BackTurn {
    let mut turn = BackTurn::default();
    while platform.take_back() {
        // The screen is not open yet, so another Back has nothing to act on.
        if turn.leave || turn.open_drawings {
            continue;
        }
        match back(editor, shell, touching, effects) {
            BackOutcome::Ignored => {}
            BackOutcome::Closed => turn.dirty = true,
            BackOutcome::Leave => turn.leave = true,
            BackOutcome::OpenDrawings => turn.open_drawings = true,
        }
    }
    turn
}

/// Flushes the drawing, then [`Platform::leave`].
pub fn leave<P: Platform>(platform: &mut P, store: &mut Option<DrawingStore>, editor: &Editor) {
    // The system may end a task in the background without another turn.
    if let Some(store) = store {
        store.flush(editor);
    }
    platform.leave();
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::future::Future;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    use draw_core::machine::Effect;
    use draw_sys::android::pdf::{PdfInfo, PdfRequests};
    use draw_sys::platform::{Platform, RawEvent, WindowMetrics};

    use crate::shell::pdf_chooser::{PdfChooser, PdfEntry, PdfFlow};

    use super::{BackLayer, BackOutcome, BackTurn, back, leave, serve, topmost};
    use crate::core::command::{Command, Tool};
    use crate::core::command_palette::CommandPalette;
    use crate::core::editor::Editor;
    use crate::core::geom::Vec2;
    use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
    use crate::core::tools::text::TextEdit;
    use crate::shell::app::TabletShell;
    use crate::shell::drawing_store::DrawingStore;
    use crate::shell::drawings_screen::{DrawingsScreen, RenameField};
    use crate::shell::message::Message;
    use crate::shell::pages_panel::PagesPanel;
    use crate::shell::tablet_ui::{
        self, ActivePopover, SelectionSubPopover, TabletRoute, TouchMetrics,
    };
    use std::ops::Range;

    const SHIFT: Modifiers = Modifiers {
        shift: true,
        ctrl: false,
        alt: false,
    };

    /// A platform with Backs waiting, that looks at the files folder when the
    /// app leaves.
    #[derive(Default)]
    struct BackPlatform {
        backs: u32,
        leaves: usize,
        files: Option<PathBuf>,
        /// The text of every drawing found in `files` inside `leave`.
        found: Vec<String>,
    }

    impl Platform for BackPlatform {
        fn poll(&mut self, _out: &mut Vec<RawEvent>) {}

        fn window(&mut self) -> WindowMetrics {
            WindowMetrics {
                width: 1280.0,
                height: 800.0,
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

        fn take_back(&mut self) -> bool {
            let waits = self.backs > 0;
            self.backs = self.backs.saturating_sub(1);
            waits
        }

        fn leave(&mut self) {
            self.leaves += 1;
            let entries = self.files.as_ref().and_then(|dir| fs::read_dir(dir).ok());
            self.found = entries
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .filter_map(|entry| fs::read_to_string(entry.path()).ok())
                .collect();
        }
    }

    /// The tablet interface over one rectangle, with nothing open.
    struct Rig {
        editor: Editor,
        shell: TabletShell,
        effects: Vec<Effect>,
    }

    impl Rig {
        fn new() -> Self {
            let mut rig = Self {
                editor: Editor::new(),
                shell: TabletShell::new(true),
                effects: Vec::new(),
            };
            rig.editor.handle(InputEvent::Resize {
                size: Vec2::new(1280.0, 800.0),
            });
            rig.start_rect();
            rig.release(Vec2::new(500.0, 460.0));
            assert_eq!(rig.editor.document().len(), 1);
            rig.editor.apply(Command::Cancel);
            assert_eq!(rig.editor.selection(), []);
            rig
        }

        /// Presses and moves with the Rectangle tool, without the release.
        fn start_rect(&mut self) {
            self.editor.apply(Command::SetTool(Tool::Rect));
            self.press(Vec2::new(320.0, 320.0));
            self.editor.handle(InputEvent::PointerMove {
                pos: Vec2::new(500.0, 460.0),
                mods: Modifiers::NONE,
            });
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

        fn select_all(&mut self) {
            self.editor.apply(Command::SelectAll);
            assert_eq!(self.editor.selection().len(), 1);
        }

        fn show(&mut self, message: Message) {
            self.shell.say(message, Instant::now());
        }

        fn topmost(&self) -> BackLayer {
            topmost(&self.editor, &self.shell, false)
        }

        fn back(&mut self) -> BackOutcome {
            self.back_touching(false)
        }

        fn back_touching(&mut self, touching: bool) -> BackOutcome {
            back(
                &mut self.editor,
                &mut self.shell,
                touching,
                &mut self.effects,
            )
        }

        fn serve(&mut self, platform: &mut BackPlatform) -> BackTurn {
            serve(
                platform,
                &mut self.editor,
                &mut self.shell,
                false,
                &mut self.effects,
            )
        }

        /// Whether the sub-menu, menu, message and selection are open.
        fn open(&self) -> [bool; 4] {
            [
                self.shell.ui.selection_popover != SelectionSubPopover::None,
                self.shell.ui.popover != ActivePopover::None,
                self.shell.messages.message().is_some(),
                !self.editor.selection().is_empty(),
            ]
        }
    }

    // ---- AC-2 order ---------------------------------------------------------

    #[test]
    fn back_closes_one_layer_at_a_time() {
        // Arrange
        let mut rig = Rig::new();
        rig.select_all();
        rig.shell.ui.selection_popover = SelectionSubPopover::Color;
        rig.shell.ui.popover = ActivePopover::Style;
        rig.show(Message::save_failed("no folder"));
        assert_eq!(rig.open(), [true; 4]);

        for (layer, left) in [
            (BackLayer::SubMenu, [false, true, true, true]),
            (BackLayer::Menu, [false, false, true, true]),
            (BackLayer::Message, [false, false, false, true]),
            (BackLayer::Selection, [false; 4]),
        ] {
            // Act, Assert
            assert_eq!(rig.topmost(), layer);
            assert_eq!(rig.back(), BackOutcome::Closed, "{layer:?}");
            assert_eq!(rig.open(), left, "{layer:?}");
        }
        assert_eq!(rig.topmost(), BackLayer::Canvas);
        assert_eq!(rig.back(), BackOutcome::OpenDrawings);
        assert_eq!(rig.editor.document().len(), 1);
        assert_eq!(rig.effects, [] as [Effect; 0]);
    }

    /// The drawings screen with no drawing in it.
    fn drawings_screen() -> DrawingsScreen {
        DrawingsScreen::new(Path::new("no-such-folder"), None)
    }

    #[test]
    fn back_goes_to_the_drawings_then_leaves() {
        // Arrange
        let mut rig = Rig::new();
        assert_eq!(rig.topmost(), BackLayer::Canvas);

        // Act, Assert: the loop opens the screen, not `back`.
        assert_eq!(rig.back(), BackOutcome::OpenDrawings);
        assert_eq!(rig.shell.drawings, None);

        // Arrange: the screen covers a menu and a selection.
        rig.select_all();
        rig.shell.ui.popover = ActivePopover::Style;
        rig.shell.drawings = Some(drawings_screen());
        assert_eq!(rig.topmost(), BackLayer::Drawings);

        // Act, Assert: a finger on the screen comes first.
        assert_eq!(rig.back_touching(true), BackOutcome::Ignored);

        // Act, Assert
        assert_eq!(rig.back(), BackOutcome::Leave);
        assert_eq!(rig.open(), [false, true, false, true]);
        assert_eq!(rig.shell.drawings, Some(drawings_screen()));
    }

    #[test]
    fn back_closes_the_rename_field_on_the_canvas() {
        // Arrange: the field over a selection.
        let mut rig = Rig::new();
        rig.select_all();
        let selected = rig.open();
        rig.shell.renaming = Some(RenameField {
            path: PathBuf::from("A.draw"),
            text: "A".to_owned(),
            error: None,
        });
        assert_eq!(rig.topmost(), BackLayer::Menu);

        // Act, Assert: only the field closes.
        assert_eq!(rig.back(), BackOutcome::Closed);
        assert_eq!(rig.shell.renaming, None);
        assert_eq!(rig.open(), selected);
    }

    /// T260 AC-1.
    #[test]
    fn back_closes_the_settings() {
        // Arrange: the panel over a selection.
        let mut rig = Rig::new();
        rig.select_all();
        let selected = rig.open();
        rig.shell.settings_open = true;
        assert_eq!(rig.topmost(), BackLayer::Menu);

        // Act, Assert: only the panel closes.
        assert_eq!(rig.back(), BackOutcome::Closed);
        assert!(!rig.shell.settings_open);
        assert_eq!(rig.open(), selected);
        assert_eq!(rig.topmost(), BackLayer::Selection);
    }

    /// T266 AC-1.
    #[test]
    fn back_closes_the_gesture_guide() {
        use crate::shell::gesture_guide::GestureGuide;

        // Arrange: the guide over a selection.
        let mut rig = Rig::new();
        rig.select_all();
        let selected = rig.open();
        rig.shell.gesture_guide = Some(GestureGuide::default());
        assert_eq!(rig.topmost(), BackLayer::Menu);

        // Act, Assert: only the guide closes.
        assert_eq!(rig.back(), BackOutcome::Closed);
        assert_eq!(rig.shell.gesture_guide, None);
        assert_eq!(rig.open(), selected);
        assert_eq!(rig.topmost(), BackLayer::Selection);
    }

    /// T262 AC-4.
    #[test]
    fn back_closes_the_tool_options() {
        for panel in [
            ActivePopover::Pen,
            ActivePopover::Shapes,
            ActivePopover::Eraser,
        ] {
            // Arrange: the panel over a selection.
            let mut rig = Rig::new();
            rig.select_all();
            let selected = rig.open();
            rig.shell.ui.popover = panel;
            assert_eq!(rig.topmost(), BackLayer::Menu, "{panel:?}");

            // Act, Assert: only the panel closes.
            assert_eq!(rig.back(), BackOutcome::Closed);
            assert_eq!(rig.shell.ui.popover, ActivePopover::None);
            assert_eq!(rig.open(), selected);
            assert_eq!(rig.topmost(), BackLayer::Selection);
        }
    }

    /// T259 AC-1.
    #[test]
    fn back_closes_the_insert_menu() {
        let mut rig = Rig::new();
        rig.shell.ui.popover = ActivePopover::Insert;
        assert_eq!(rig.topmost(), BackLayer::Menu);
        assert_eq!(rig.back(), BackOutcome::Closed);
        assert_eq!(rig.shell.ui.popover, ActivePopover::None);
        assert_eq!(rig.shell.image_asked, None);
        assert_eq!(rig.topmost(), BackLayer::Canvas);
    }

    /// T263 AC-4.
    #[test]
    fn back_closes_the_canvas_menu() {
        // Arrange: the menu over a selection.
        let mut rig = Rig::new();
        rig.select_all();
        rig.shell.canvas_menu = Some(crate::shell::canvas_menu::CanvasMenu::open(
            &rig.editor,
            Vec2::new(700.0, 300.0),
        ));

        // Act / Assert: the menu alone, then the selection.
        assert_eq!(rig.topmost(), BackLayer::Menu);
        assert_eq!(rig.back(), BackOutcome::Closed);
        assert_eq!(rig.shell.canvas_menu, None);
        assert_eq!(rig.editor.selection().len(), 1);
        assert!(!rig.shell.paste_asked);
        assert_eq!(rig.shell.image_asked, None);
        assert_ne!(rig.topmost(), BackLayer::Menu);
    }

    /// T254 AC-5.
    #[test]
    fn back_closes_the_chooser() {
        // Arrange: the chooser over the drawings screen.
        let mut rig = Rig::new();
        rig.shell.drawings = Some(drawings_screen());
        let doc = PdfRequests::new()
            .begin_open()
            .unwrap_or_else(|err| panic!("document: {err}"));
        let info = PdfInfo {
            name: "Lista.pdf".to_owned(),
            pages: Vec::new(),
        };
        let chooser = PdfChooser::new(doc, info, PdfEntry::Drawings);
        rig.shell.pdf = PdfFlow::Choosing(chooser);
        assert_eq!(rig.topmost(), BackLayer::Menu);

        // Act, Assert
        assert_eq!(rig.back(), BackOutcome::Closed);
        assert_eq!(rig.shell.pdf, PdfFlow::Idle);
        assert_eq!(rig.shell.pdf_closing, Some(doc));
        assert_eq!(rig.editor.page_count(), 1);
        assert_eq!(rig.topmost(), BackLayer::Drawings);
    }

    #[test]
    fn back_closes_the_page_menu_then_the_panel() {
        // Arrange: the panel, with the menu of page 1, over a selection.
        let mut rig = Rig::new();
        rig.select_all();
        let selected = rig.open();
        let mut panel = PagesPanel::open(
            &rig.editor,
            rig.editor.viewport(),
            rig.shell.insets,
            rig.shell.ui.handedness,
        );
        panel.menu = Some(0);
        rig.shell.pages = Some(panel);

        for (layer, left) in [(BackLayer::SubMenu, Some(None)), (BackLayer::Menu, None)] {
            // Act, Assert
            assert_eq!(rig.topmost(), layer);
            assert_eq!(rig.back(), BackOutcome::Closed, "{layer:?}");
            let menu = rig.shell.pages.as_ref().map(|panel| panel.menu);
            assert_eq!(menu, left, "{layer:?}");
            assert_eq!(rig.open(), selected, "{layer:?}");
        }
        assert_eq!(rig.topmost(), BackLayer::Selection);
        assert_eq!(rig.editor.document().len(), 1);
    }

    #[test]
    fn back_closes_the_rename_field_and_the_card_menu_first() {
        // Arrange
        let mut rig = Rig::new();
        let mut screen = drawings_screen();
        screen.menu = Some(0);
        screen.rename = Some(RenameField {
            path: PathBuf::from("A.draw"),
            text: "A".to_owned(),
            error: None,
        });
        rig.shell.drawings = Some(screen);
        rig.show(Message::save_failed("no folder"));
        let left = |rig: &Rig| {
            let screen = rig.shell.drawings.as_ref();
            (
                screen.is_some_and(|screen| screen.rename.is_some()),
                screen.is_some_and(|screen| screen.menu.is_some()),
                rig.shell.messages.message().is_some(),
            )
        };

        for (layer, open) in [
            (BackLayer::Menu, (false, true, true)),
            (BackLayer::Menu, (false, false, true)),
            (BackLayer::Message, (false, false, false)),
        ] {
            // Act, Assert
            assert_eq!(rig.topmost(), layer);
            assert_eq!(rig.back(), BackOutcome::Closed, "{layer:?}");
            assert_eq!(left(&rig), open, "{layer:?}");
        }
        assert_eq!(rig.topmost(), BackLayer::Drawings);
        assert_eq!(rig.back(), BackOutcome::Leave);
    }

    #[test]
    fn back_closes_the_palette_and_the_sheet() {
        let palette = InputEvent::KeyDown {
            key: Key::P,
            mods: Modifiers {
                shift: true,
                ctrl: true,
                alt: false,
            },
        };
        let sheet = InputEvent::Char {
            ch: '?',
            mods: Modifiers::NONE,
        };
        for event in [palette, sheet] {
            // Arrange: over a dock menu and a selection.
            let mut rig = Rig::new();
            rig.select_all();
            rig.shell.ui.popover = ActivePopover::Zoom;
            rig.editor.handle(event.clone());
            assert!(rig.editor.palette().is_some() || rig.editor.sheet().is_some());
            let below = rig.open();
            assert_eq!(rig.topmost(), BackLayer::Menu, "{event:?}");

            // Act
            let outcome = rig.back();

            // Assert: only what covers everything is gone.
            assert_eq!(outcome, BackOutcome::Closed, "{event:?}");
            assert!(rig.editor.palette().is_none(), "{event:?}");
            assert!(rig.editor.sheet().is_none(), "{event:?}");
            assert_eq!(rig.open(), below, "{event:?}");
        }
    }

    /// T265 AC-1.
    #[test]
    fn back_closes_the_keyboard_then_the_list() {
        // The height of the keyboard; 0 when it was already dismissed.
        for (ime_bottom_dp, first) in [(300, BackLayer::Search), (0, BackLayer::Menu)] {
            // Arrange
            let mut rig = Rig::new();
            for event in [
                InputEvent::KeyDown {
                    key: Key::P,
                    mods: Modifiers {
                        shift: true,
                        ctrl: true,
                        alt: false,
                    },
                },
                InputEvent::Char {
                    ch: 'u',
                    mods: Modifiers::NONE,
                },
            ] {
                rig.editor.handle(event);
            }
            rig.shell.palette.searching = true;
            rig.shell.ui.ime_bottom_dp = ime_bottom_dp;
            assert_eq!(rig.topmost(), first);

            // Act, Assert: the keyboard alone, with the query kept.
            if first == BackLayer::Search {
                assert_eq!(rig.back(), BackOutcome::Closed);
                assert!(!rig.shell.palette.searching);
                assert_eq!(rig.editor.palette().map(CommandPalette::query), Some("u"));
                assert_eq!(rig.topmost(), BackLayer::Menu);
            }

            // Then the list.
            assert_eq!(rig.back(), BackOutcome::Closed);
            assert!(rig.editor.palette().is_none());
        }
    }

    #[test]
    fn back_drops_the_choice_of_a_message() {
        // Arrange
        let mut rig = Rig::new();
        let revision = rig.editor.document_revision();
        let undo = Message::page_cleared(rig.editor.page(), false, revision);
        for message in [undo, Message::save_failed("no folder")] {
            rig.show(message);
            assert_eq!(rig.topmost(), BackLayer::Message);

            // Act
            let outcome = rig.back();

            // Assert: nothing was undone or saved.
            assert_eq!(outcome, BackOutcome::Closed);
            assert_eq!(rig.shell.messages.message(), None);
            assert_eq!(rig.editor.document_revision(), revision);
            assert_eq!(rig.editor.document().len(), 1);
            assert_eq!(rig.effects, [] as [Effect; 0]);
        }

        // Act, Assert: an Undo of an older change is stale, so no layer.
        rig.show(Message::page_cleared(
            rig.editor.page(),
            false,
            revision.wrapping_add(1),
        ));
        assert_eq!(rig.back(), BackOutcome::OpenDrawings);
        assert_eq!(rig.shell.messages.message(), None);
    }

    #[test]
    fn a_message_without_a_choice_is_no_layer() {
        for message in [Message::done("Saved"), Message::failed("Could not save")] {
            // Arrange
            let mut rig = Rig::new();
            rig.show(message.clone());

            // Act, Assert
            assert_eq!(rig.topmost(), BackLayer::Canvas);
            assert_eq!(rig.back(), BackOutcome::OpenDrawings);
            assert_eq!(rig.shell.messages.message(), Some(&message));
        }
    }

    #[test]
    fn two_backs_in_one_turn_close_two_layers() {
        // Arrange
        let mut rig = Rig::new();
        rig.select_all();
        rig.shell.ui.popover = ActivePopover::Zoom;
        let mut platform = BackPlatform {
            backs: 2,
            ..BackPlatform::default()
        };

        // Act
        let turn = rig.serve(&mut platform);

        // Assert
        let closed = BackTurn {
            dirty: true,
            ..BackTurn::default()
        };
        assert_eq!(turn, closed);
        assert_eq!(rig.open(), [false; 4]);

        // Act, Assert: no Back waits.
        assert_eq!(rig.serve(&mut platform), BackTurn::default());

        // Act, Assert: what waits after the one that opens the drawings is
        // dropped, so it does not leave.
        rig.select_all();
        platform.backs = 4;
        let opened = BackTurn {
            dirty: true,
            leave: false,
            open_drawings: true,
        };
        assert_eq!(rig.serve(&mut platform), opened);
        assert_eq!(platform.backs, 0);

        // Act, Assert: the same after the one that leaves.
        let mut screen = drawings_screen();
        screen.menu = Some(0);
        rig.shell.drawings = Some(screen);
        platform.backs = 4;
        let left = BackTurn {
            dirty: true,
            leave: true,
            open_drawings: false,
        };
        assert_eq!(rig.serve(&mut platform), left);
        assert_eq!(platform.backs, 0);

        // `serve` only asks to leave; `leave` does it, after the save.
        assert_eq!(platform.leaves, 0);
    }

    // ---- AC-3 text ----------------------------------------------------------

    #[test]
    fn back_commits_the_text() {
        // Arrange
        let mut rig = Rig::new();
        rig.editor.apply(Command::SetTool(Tool::Text));
        let pos = Vec2::new(700.0, 600.0);
        rig.press(pos);
        rig.release(pos);
        for ch in "hello".chars() {
            rig.editor.handle(InputEvent::Char {
                ch,
                mods: Modifiers::NONE,
            });
        }
        rig.shell.ui.selection_popover = SelectionSubPopover::Overflow;
        assert_eq!(rig.topmost(), BackLayer::Text);

        // Act
        let outcome = rig.back();

        // Assert
        assert_eq!(outcome, BackOutcome::Closed);
        assert!(rig.editor.text_edit().is_none());
        assert_eq!(rig.editor.document().len(), 2);
        assert!(rig.editor.file().to_text().contains("hello"));
        assert_eq!(
            rig.shell.ui.selection_popover,
            SelectionSubPopover::Overflow
        );
        assert_eq!(rig.topmost(), BackLayer::SubMenu);
    }

    // ---- T282 AC-4 the open text --------------------------------------------

    /// A rig with "hello" open for editing.
    fn hello_rig() -> Rig {
        let mut rig = Rig::new();
        rig.editor.apply(Command::SetTool(Tool::Text));
        let pos = Vec2::new(700.0, 400.0);
        rig.press(pos);
        rig.release(pos);
        for ch in "hello".chars() {
            rig.editor.handle(InputEvent::Char {
                ch,
                mods: Modifiers::NONE,
            });
        }
        assert_eq!(rig.topmost(), BackLayer::Text);
        rig
    }

    /// The selected bytes and the caret; `None` when no text is open.
    fn text_ends(rig: &Rig) -> Option<(Option<Range<usize>>, usize)> {
        rig.editor
            .text_edit()
            .map(|edit| (edit.selection(), edit.caret()))
    }

    #[test]
    fn back_closes_the_text_bar_then_the_selection_then_the_text() {
        // Arrange: "ell" is selected, the caret at its start.
        let mut rig = hello_rig();
        for (key, mods) in [
            (Key::ArrowLeft, Modifiers::NONE),
            (Key::ArrowLeft, SHIFT),
            (Key::ArrowLeft, SHIFT),
            (Key::ArrowLeft, SHIFT),
        ] {
            rig.editor.handle(InputEvent::KeyDown { key, mods });
        }
        assert_eq!(text_ends(&rig), Some((Some(1..4), 1)));

        // Act / Assert
        for (layer, left) in [
            (BackLayer::TextBar, Some((Some(1..4), 1))),
            (BackLayer::TextSelection, Some((None, 4))),
            (BackLayer::Text, None),
        ] {
            assert_eq!(rig.topmost(), layer);
            assert_eq!(rig.back(), BackOutcome::Closed, "{layer:?}");
            assert_eq!(text_ends(&rig), left, "{layer:?}");
        }
        assert!(rig.editor.file().to_text().contains("hello"));
    }

    #[test]
    fn back_closes_the_caret_bar_then_the_text() {
        // Arrange: a tap on the caret, through the routes of the interface.
        let mut rig = hello_rig();
        let Some([top, bottom]) = rig.editor.text_edit().map(TextEdit::caret_line) else {
            panic!("a text is open");
        };
        let pos = rig.editor.camera().world_to_screen((top + bottom) * 0.5);
        let (button, mods) = (PointerButton::Left, Modifiers::NONE);
        for event in [
            InputEvent::PointerDown { pos, button, mods },
            InputEvent::PointerUp { pos, button, mods },
        ] {
            let route = tablet_ui::route(
                rig.editor.viewport(),
                rig.shell.insets,
                TouchMetrics::for_dpi(1.0),
                &mut rig.shell.ui,
                &rig.editor,
                event,
            );
            let TabletRoute::Forward(event) = route else {
                panic!("the tap goes on to the text: {route:?}");
            };
            rig.editor.handle(event);
        }

        // Act / Assert
        assert_eq!(rig.topmost(), BackLayer::TextBar);
        assert_eq!(rig.back(), BackOutcome::Closed);
        assert_eq!(text_ends(&rig), Some((None, 5)));
        assert_eq!(rig.topmost(), BackLayer::Text);
        assert_eq!(rig.back(), BackOutcome::Closed);
        assert_eq!(text_ends(&rig), None);
    }

    // ---- AC-4 leaving -------------------------------------------------------

    #[test]
    fn back_on_the_canvas_saves_and_leaves() -> io::Result<()> {
        // Arrange: a change the store has seen and not written yet.
        let root = std::env::temp_dir().join(format!("draw-back-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root)?;
        let files = root.join("files");
        let blank = Editor::new();
        let mut store = Some(DrawingStore::new(
            Some(files.clone()),
            Some(root.join("state")),
            None,
            &blank,
        ));
        let mut rig = Rig::new();
        if let Some(store) = store.as_mut() {
            store.tick(&rig.editor, Instant::now());
        }
        let mut platform = BackPlatform {
            backs: 1,
            files: Some(files),
            ..BackPlatform::default()
        };

        // Act: the first Back opens the drawings, the next one leaves.
        let turn = rig.serve(&mut platform);
        assert!(turn.open_drawings && !turn.leave);
        rig.shell.drawings = Some(drawings_screen());
        platform.backs = 1;
        let turn = rig.serve(&mut platform);
        assert!(turn.leave && !turn.open_drawings);
        leave(&mut platform, &mut store, &rig.editor);

        // Assert: the file was complete before the app left.
        assert_eq!(platform.leaves, 1);
        assert_eq!(platform.found, [rig.editor.file().to_text()]);
        assert_eq!(rig.editor.document().len(), 1);
        fs::remove_dir_all(&root)
    }

    #[test]
    fn leaving_without_a_store_still_leaves() {
        // Arrange
        let rig = Rig::new();
        let mut platform = BackPlatform::default();

        // Act
        leave(&mut platform, &mut None, &rig.editor);

        // Assert
        assert_eq!(platform.leaves, 1);
    }

    // ---- T257 crop ----------------------------------------------------------

    #[test]
    fn back_cancels_the_crop() {
        use draw_sys::android::lifecycle::SafeInsets;

        use crate::shell::app::dispatch_with_shell;
        use crate::shell::image_edit::{self, CropEdit, testkit::editor_with_image};

        // Arrange: the left side of the crop is held and moved.
        let mut rig = Rig::new();
        let (editor, id) = editor_with_image();
        rig.editor = editor;
        rig.shell.crop = CropEdit::open(&rig.editor);
        let revision = rig.editor.document_revision();
        let layout = rig.shell.crop.as_ref().and_then(|edit| {
            let viewport = rig.editor.viewport();
            image_edit::layout(edit, &rig.editor, viewport, SafeInsets::default())
        });
        let from = layout.unwrap_or_else(|| panic!("no layout")).handles[0];
        let to = from + Vec2::new(100.0, 0.0);
        let (button, mods) = (PointerButton::Left, Modifiers::NONE);
        for event in [
            InputEvent::PointerDown {
                pos: from,
                button,
                mods,
            },
            InputEvent::PointerMove { pos: to, mods },
        ] {
            dispatch_with_shell(&mut rig.editor, &mut rig.shell, event, &mut rig.effects);
        }

        // Act, Assert: Back is ignored during the drag.
        let held = rig.shell.crop.clone();
        assert!(held.as_ref().is_some_and(CropEdit::is_dragging));
        assert_eq!(rig.topmost(), BackLayer::Gesture);
        assert_eq!(rig.back(), BackOutcome::Ignored);
        assert_eq!(rig.shell.crop, held);

        // Act, Assert: then it closes only the crop.
        let lift = InputEvent::PointerUp {
            pos: to,
            button,
            mods,
        };
        dispatch_with_shell(&mut rig.editor, &mut rig.shell, lift, &mut rig.effects);
        assert_eq!(rig.topmost(), BackLayer::Menu);
        assert_eq!(rig.back(), BackOutcome::Closed);
        assert_eq!(rig.shell.crop, None);
        assert_eq!(rig.editor.document_revision(), revision);
        assert_eq!(rig.editor.selection(), [id]);
        assert_eq!(rig.topmost(), BackLayer::Selection);

        // Act, Assert: a crop without its image is no layer.
        rig.shell.crop = CropEdit::open(&rig.editor);
        assert!(rig.editor.apply(Command::DeleteSelection));
        assert_eq!(rig.back(), BackOutcome::OpenDrawings);
        assert_eq!(rig.shell.crop, None);
    }

    // ---- AC-5 gesture -------------------------------------------------------

    #[test]
    fn back_during_a_gesture_is_ignored() {
        // Arrange: a shape half drawn, with a menu open.
        let mut rig = Rig::new();
        rig.start_rect();
        rig.shell.ui.popover = ActivePopover::Style;
        assert!(rig.editor.active_gesture().is_some());
        assert_eq!(rig.topmost(), BackLayer::Gesture);

        // Act, Assert
        assert_eq!(rig.back(), BackOutcome::Ignored);
        assert!(rig.editor.active_gesture().is_some());
        assert_eq!(rig.shell.ui.popover, ActivePopover::Style);
        let mut platform = BackPlatform {
            backs: 1,
            ..BackPlatform::default()
        };
        assert_eq!(rig.serve(&mut platform), BackTurn::default());

        // The shape can still be finished.
        rig.release(Vec2::new(500.0, 460.0));
        assert_eq!(rig.editor.document().len(), 2);

        // Act, Assert: the grip of the dock is dragged.
        rig.shell.ui.dragging_grip = true;
        assert_eq!(rig.topmost(), BackLayer::Gesture);
        assert_eq!(rig.back(), BackOutcome::Ignored);
        assert_eq!(rig.shell.ui.popover, ActivePopover::Style);
        rig.shell.ui.dragging_grip = false;

        // Act, Assert: a finger is down on the interface.
        assert_eq!(topmost(&rig.editor, &rig.shell, true), BackLayer::Gesture);
        assert_eq!(rig.back_touching(true), BackOutcome::Ignored);
        assert_eq!(rig.shell.ui.popover, ActivePopover::Style);

        // Act, Assert: with nothing in progress the same Back counts.
        assert_eq!(rig.back(), BackOutcome::Closed);
        assert_eq!(rig.shell.ui.popover, ActivePopover::None);
    }
}
