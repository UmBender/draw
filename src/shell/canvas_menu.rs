//! The menu that a resting finger opens on the canvas (T263).

use draw_core::machine::Effect;
use draw_gfx::gpu::Gpu;
use draw_sys::android::clipboard::ClipInfo;
use draw_sys::android::images::ImageSource;

use crate::core::command::{Command, Tool};
use crate::core::document::ShapeId;
use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::{InputEvent, Key, PointerButton};
use crate::core::shape::Shape;
use crate::core::tools::select;
use crate::shell::app::{TabletShell, apply_editor};
use crate::shell::insert_menu::PasteKind;
use crate::shell::pdf_chooser::PdfFlow;
use crate::shell::render_ctx::RenderCtx;
use crate::shell::tablet_ui::{self, ActivePopover, SelectionSubPopover};
use crate::shell::ui_shapes::Icon;

/// Width of the menu, when the safe area is that wide.
const WIDTH_DP: f32 = 270.0;
/// Height of a row.
const ROW_DP: f32 = 56.0;
/// Room around the rows.
const PADDING_DP: f32 = 8.0;
/// Room between the finger and the menu.
const FINGER_GAP_DP: f32 = 8.0;

/// A row of the canvas menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasMenuItem {
    /// Frees the locked shape under the finger.
    UnlockShape,
    /// Frees the locked image under the finger.
    UnlockImage,
    /// Pastes with its centre at the finger.
    Paste,
    /// Selects everything, with the Select tool.
    SelectAll,
    /// Asks for an image of the photos.
    InsertImage,
}

impl CanvasMenuItem {
    /// The words of the row.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::UnlockShape => "Unlock this shape",
            Self::UnlockImage => "Unlock this image",
            Self::Paste => "Paste here",
            Self::SelectAll => "Select all",
            Self::InsertImage => "Insert image",
        }
    }

    /// The icon of the row.
    #[must_use]
    pub fn icon(self) -> Icon {
        match self {
            Self::UnlockShape | Self::UnlockImage => Icon::Unlock,
            Self::Paste => Icon::Paste,
            Self::SelectAll => Icon::SelectAll,
            Self::InsertImage => Icon::Photo,
        }
    }

    /// Whether a tap on the row does something; only *Paste here* can be dim.
    #[must_use]
    pub fn is_enabled(self, paste: PasteKind) -> bool {
        self != Self::Paste || !matches!(paste, PasteKind::Other | PasteKind::Nothing)
    }
}

/// The locked shape under the finger that opened the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockedShape {
    /// The shape to free.
    pub id: ShapeId,
    /// Whether it is an image, for the words of the row.
    pub image: bool,
}

/// The open canvas menu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasMenu {
    /// Where the finger was, in logical pixels.
    pub at: Vec2,
    /// The locked shape there, if it is the topmost one.
    pub locked: Option<LockedShape>,
    /// What the clipboard holds, once the platform said so.
    pub clip: Option<ClipInfo>,
}

impl CanvasMenu {
    /// The menu for a finger at `at`, with the clipboard not yet described.
    #[must_use]
    pub fn open(editor: &Editor, at: Vec2) -> Self {
        let camera = editor.camera();
        let point = camera.screen_to_world(at);
        let tolerance = camera.world_len(select::HIT_TOLERANCE_PX);
        let doc = editor.document();
        let locked = doc
            .topmost_where(|shape| shape.hit(point, tolerance))
            .filter(|&id| doc.is_locked(id))
            .map(|id| LockedShape {
                id,
                image: doc.get(id).is_some_and(Shape::is_image),
            });
        Self {
            at,
            locked,
            clip: None,
        }
    }

    /// The rows, from the top.
    #[must_use]
    pub fn items(&self) -> Vec<CanvasMenuItem> {
        let unlock = self.locked.map(|locked| {
            if locked.image {
                CanvasMenuItem::UnlockImage
            } else {
                CanvasMenuItem::UnlockShape
            }
        });
        unlock
            .into_iter()
            .chain([
                CanvasMenuItem::Paste,
                CanvasMenuItem::SelectAll,
                CanvasMenuItem::InsertImage,
            ])
            .collect()
    }
}

/// Where the menu and its rows are, in logical pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasMenuLayout {
    /// The panel, padding included.
    pub frame: Aabb,
    /// Each row with its rectangle, from the top.
    pub rows: Vec<(CanvasMenuItem, Aabb)>,
}

/// Places `menu` below its finger, or above when it does not fit, inside
/// `safe`.
#[must_use]
pub fn layout(menu: &CanvasMenu, safe: Aabb) -> CanvasMenuLayout {
    let items = menu.items();
    let width = WIDTH_DP.min(safe.width());
    let rows_height = items.iter().fold(0.0, |height: f32, _| height + ROW_DP);
    let height = rows_height + 2.0 * PADDING_DP;

    let below = menu.at.y + FINGER_GAP_DP;
    let top = if below + height <= safe.max.y {
        below
    } else {
        menu.at.y - FINGER_GAP_DP - height
    };
    // Not `clamp`: a safe area smaller than the menu keeps its top-left corner.
    let min = Vec2::new(
        (menu.at.x - width * 0.5)
            .min(safe.max.x - width)
            .max(safe.min.x),
        top.min(safe.max.y - height).max(safe.min.y),
    );

    let mut row_top = min.y + PADDING_DP;
    let rows = items
        .into_iter()
        .map(|item| {
            let row = Aabb::from_corners(
                Vec2::new(min.x + PADDING_DP, row_top),
                Vec2::new(min.x + width - PADDING_DP, row_top + ROW_DP),
            );
            row_top += ROW_DP;
            (item, row)
        })
        .collect();
    CanvasMenuLayout {
        frame: Aabb::from_corners(min, min + Vec2::new(width, height)),
        rows,
    }
}

/// Whether a finger resting at `pos` may open the menu: nothing else is open,
/// and it is neither on the interface (`touching`) nor on a handle.
#[must_use]
pub fn may_open(editor: &Editor, shell: &TabletShell, pos: Vec2, touching: bool) -> bool {
    let shell_free = shell.enabled
        && !touching
        && shell.canvas_menu.is_none()
        && shell.crop.is_none()
        && shell.pages.is_none()
        && shell.drawings.is_none()
        && shell.renaming.is_none()
        && !shell.settings_open
        && shell.gesture_guide.is_none()
        && !matches!(shell.pdf, PdfFlow::Choosing(_))
        && shell.ui.popover == ActivePopover::None
        && shell.ui.selection_popover == SelectionSubPopover::None;
    shell_free
        && editor.palette().is_none()
        && editor.sheet().is_none()
        && editor.text_edit().is_none()
        && !on_handle(editor, pos)
}

/// Whether `pos` is on a resize handle of the selection. A finger that draws
/// with the Select tool already holds it, so the gesture is not asked.
fn on_handle(editor: &Editor, pos: Vec2) -> bool {
    let radius = tablet_ui::HANDLE_HIT_DP * 0.5;
    editor.tool() == Tool::Select
        && select::handle_centers(editor.document(), editor.selection(), editor.camera())
            .is_some_and(|handles| handles.iter().any(|&h| (h - pos).length() <= radius))
}

/// Gives `event` to the open menu. `Some(redraw)` when the menu took it,
/// `None` when the event goes on.
pub fn handle(
    editor: &mut Editor,
    shell: &mut TabletShell,
    event: &InputEvent,
    effects: &mut Vec<Effect>,
) -> Option<bool> {
    let menu = shell.canvas_menu?;
    match event {
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            ..
        } => Some(press(editor, shell, &menu, *pos, effects)),
        InputEvent::PointerDown { .. }
        | InputEvent::PointerMove { .. }
        | InputEvent::PointerUp { .. }
        | InputEvent::Scroll { .. } => Some(false),
        InputEvent::KeyDown {
            key: Key::Escape, ..
        } => {
            shell.canvas_menu = None;
            Some(true)
        }
        InputEvent::KeyDown { .. } | InputEvent::Resize { .. } => {
            shell.canvas_menu = None;
            None
        }
        InputEvent::KeyUp { .. }
        | InputEvent::Char { .. }
        | InputEvent::Pressure { .. }
        | InputEvent::Paste(_)
        | InputEvent::PasteGrid(_) => None,
    }
}

/// Serves a tap at `pos` with `menu` open. Returns whether to draw again.
fn press(
    editor: &mut Editor,
    shell: &mut TabletShell,
    menu: &CanvasMenu,
    pos: Vec2,
    effects: &mut Vec<Effect>,
) -> bool {
    let found = layout(menu, tablet_ui::safe_rect(editor.viewport(), shell.insets));
    let Some(&(item, _)) = found.rows.iter().find(|(_, row)| row.contains(pos)) else {
        if found.frame.contains(pos) {
            return false;
        }
        shell.canvas_menu = None;
        return true;
    };
    if !item.is_enabled(shell.ui.paste_kind_of(menu.clip, editor)) {
        return false;
    }
    shell.canvas_menu = None;
    match item {
        CanvasMenuItem::UnlockShape | CanvasMenuItem::UnlockImage => {
            if let Some(locked) = menu.locked {
                editor.unlock_shape(locked.id);
            }
        }
        CanvasMenuItem::Paste => {
            apply_editor(editor, Command::SetTool(Tool::Select), effects);
            shell.paste_asked = true;
            shell.paste_at = Some(editor.camera().screen_to_world(menu.at));
        }
        CanvasMenuItem::SelectAll => {
            apply_editor(editor, Command::SetTool(Tool::Select), effects);
            apply_editor(editor, Command::SelectAll, effects);
        }
        CanvasMenuItem::InsertImage => shell.image_asked = Some(ImageSource::Photos),
    }
    true
}

/// Draws the open menu over the rest of the interface.
pub fn draw<G: Gpu>(ctx: &mut RenderCtx<G>, menu: &CanvasMenu, safe: Aabb, paste: PasteKind) {
    let found = layout(menu, safe);
    tablet_ui::draw_menu_panel(ctx, found.frame);
    for (item, row) in found.rows {
        let enabled = item.is_enabled(paste);
        tablet_ui::draw_icon_row(ctx, item.icon(), item.label(), "", enabled, row);
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use draw_core::machine::Effect;
    use draw_sys::android::images::ImageSource;
    use draw_sys::android::lifecycle::SafeInsets;
    use draw_sys::android::pdf::{PdfInfo, PdfRequests};

    use super::{CanvasMenu, CanvasMenuItem, handle, layout, may_open};
    use crate::core::command::{Command, Tool};
    use crate::core::editor::Editor;
    use crate::core::geom::{Aabb, Vec2};
    use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
    use crate::shell::app::TabletShell;
    use crate::shell::drawings_screen::{DrawingsScreen, RenameField};
    use crate::shell::gesture_guide::GestureGuide;
    use crate::shell::image_edit::{CropEdit, testkit::editor_with_image};
    use crate::shell::insert_menu::PasteKind;
    use crate::shell::pages_panel::PagesPanel;
    use crate::shell::pdf_chooser::{PdfChooser, PdfEntry, PdfFlow};
    use crate::shell::tablet_ui::{ActivePopover, safe_rect};
    use crate::shell::ui_shapes::Icon;

    const VIEW: Vec2 = Vec2::new(1280.0, 800.0);
    /// On the left edge of the first rectangle: an empty inside is no hit.
    const EDGE: Vec2 = Vec2::new(300.0, 350.0);
    const EMPTY: Vec2 = Vec2::new(800.0, 300.0);

    fn must<T>(value: Option<T>, what: &str) -> T {
        value.unwrap_or_else(|| panic!("no {what}"))
    }

    fn pointer(pos: Vec2, down: bool) -> InputEvent {
        let (button, mods) = (PointerButton::Left, Modifiers::NONE);
        if down {
            InputEvent::PointerDown { pos, button, mods }
        } else {
            InputEvent::PointerUp { pos, button, mods }
        }
    }

    /// A page with rectangles without a fill, one for each pair of corners.
    fn page(rects: &[(Vec2, Vec2)]) -> (Editor, TabletShell) {
        let mut editor = Editor::new();
        editor.handle(InputEvent::Resize { size: VIEW });
        for &(from, to) in rects {
            editor.apply(Command::SetTool(Tool::Rect));
            editor.handle(pointer(from, true));
            let mods = Modifiers::NONE;
            editor.handle(InputEvent::PointerMove { pos: to, mods });
            editor.handle(pointer(to, false));
        }
        assert_eq!(editor.document().len(), rects.len());
        editor.apply(Command::Cancel);
        (editor, TabletShell::new(true))
    }

    /// Two rectangles apart, both locked, and the pen.
    fn locked_page() -> (Editor, TabletShell) {
        let (mut editor, shell) = page(&[
            (Vec2::new(300.0, 300.0), Vec2::new(400.0, 400.0)),
            (Vec2::new(900.0, 500.0), Vec2::new(990.0, 600.0)),
        ]);
        editor.apply(Command::SelectAll);
        assert!(editor.apply(Command::LockSelection));
        editor.apply(Command::SetTool(Tool::Pen));
        (editor, shell)
    }

    /// Opens the menu at `at` and taps the row of `item`.
    fn choose(editor: &mut Editor, shell: &mut TabletShell, at: Vec2, item: CanvasMenuItem) {
        let menu = CanvasMenu::open(editor, at);
        shell.canvas_menu = Some(menu);
        let rows = layout(&menu, safe_rect(VIEW, shell.insets)).rows;
        let row = must(rows.iter().find(|row| row.0 == item), "row").1;
        let press = pointer(row.center(), true);
        assert!(handle(editor, shell, &press, &mut Vec::new()).is_some());
    }

    #[test]
    fn unlock_frees_one_shape() {
        let (mut editor, mut shell) = locked_page();
        let ids: Vec<_> = editor.document().shapes().map(|(id, _)| id).collect();

        choose(&mut editor, &mut shell, EDGE, CanvasMenuItem::UnlockShape);

        assert_eq!(shell.canvas_menu, None);
        assert_eq!(editor.tool(), Tool::Select);
        assert_eq!(editor.selection(), [ids[0]]);
        assert!(!editor.document().is_locked(ids[0]));
        assert!(editor.document().is_locked(ids[1]));
        assert!(editor.apply(Command::Undo));
        assert!(editor.document().is_locked(ids[0]));
    }

    #[test]
    fn unlock_row_only_for_a_locked_topmost_shape() {
        // On a locked shape, and beside it.
        let (mut editor, _) = locked_page();
        let id = must(editor.document().shapes().next(), "shape").0;
        let locked = must(CanvasMenu::open(&editor, EDGE).locked, "locked shape");
        assert_eq!((locked.id, locked.image), (id, false));
        assert_eq!(CanvasMenu::open(&editor, EMPTY).locked, None);

        // A free shape on top of the same edge hides the locked one.
        editor.apply(Command::SetTool(Tool::Rect));
        editor.handle(pointer(Vec2::new(300.0, 300.0), true));
        let (pos, mods) = (Vec2::new(420.0, 420.0), Modifiers::NONE);
        editor.handle(InputEvent::PointerMove { pos, mods });
        editor.handle(pointer(pos, false));
        assert_eq!(editor.document().len(), 3);
        assert_eq!(CanvasMenu::open(&editor, EDGE).locked, None);

        // A locked image has its own words; a free one has no row.
        let (mut editor, id) = editor_with_image();
        editor.apply(Command::SelectAll);
        let bounds = must(editor.selection_bounds(), "image");
        let at = editor.camera().world_to_screen(bounds.center());
        assert_eq!(CanvasMenu::open(&editor, at).locked, None);
        assert!(editor.apply(Command::LockSelection));
        let menu = CanvasMenu::open(&editor, at);
        let locked = must(menu.locked, "locked image");
        assert_eq!((locked.id, locked.image), (id, true));
        assert_eq!(menu.items()[0], CanvasMenuItem::UnlockImage);
    }

    #[test]
    fn rows_and_labels_follow_the_order() {
        use CanvasMenuItem::{InsertImage, Paste, SelectAll, UnlockImage, UnlockShape};

        let (editor, _) = locked_page();
        let usual = [Paste, SelectAll, InsertImage];
        assert_eq!(CanvasMenu::open(&editor, EMPTY).items(), usual);
        let on_shape = CanvasMenu::open(&editor, EDGE).items();
        assert_eq!(on_shape, [UnlockShape, Paste, SelectAll, InsertImage]);
        for (item, label, icon) in [
            (UnlockShape, "Unlock this shape", Icon::Unlock),
            (UnlockImage, "Unlock this image", Icon::Unlock),
            (Paste, "Paste here", Icon::Paste),
            (SelectAll, "Select all", Icon::SelectAll),
            (InsertImage, "Insert image", Icon::Photo),
        ] {
            assert_eq!((item.label(), item.icon()), (label, icon));
        }
    }

    #[test]
    fn select_all_takes_the_select_tool() {
        let (mut editor, mut shell) = page(&[(Vec2::new(300.0, 300.0), Vec2::new(400.0, 400.0))]);
        editor.apply(Command::SetTool(Tool::Pen));
        choose(&mut editor, &mut shell, EMPTY, CanvasMenuItem::SelectAll);
        assert_eq!((editor.tool(), editor.selection().len()), (Tool::Select, 1));
        assert_eq!(shell.canvas_menu, None);
    }

    #[test]
    fn insert_image_asks_for_photos() {
        let (mut editor, mut shell) = page(&[]);
        choose(&mut editor, &mut shell, EMPTY, CanvasMenuItem::InsertImage);
        assert_eq!(shell.image_asked, Some(ImageSource::Photos));
        assert_eq!((shell.image_at, shell.canvas_menu), (None, None));
    }

    #[test]
    fn paste_row_is_dim_with_nothing_to_paste() {
        for (kind, enabled) in [
            (PasteKind::Shapes, true),
            (PasteKind::Text, true),
            (PasteKind::Image, true),
            (PasteKind::Other, false),
            (PasteKind::Nothing, false),
        ] {
            assert_eq!(CanvasMenuItem::Paste.is_enabled(kind), enabled, "{kind:?}");
            assert!(CanvasMenuItem::SelectAll.is_enabled(kind));
        }

        // Nothing was copied: a tap leaves the menu and asks for nothing.
        let (mut editor, mut shell) = page(&[(Vec2::new(300.0, 300.0), Vec2::new(400.0, 400.0))]);
        editor.apply(Command::SetTool(Tool::Pen));
        choose(&mut editor, &mut shell, EMPTY, CanvasMenuItem::Paste);
        assert!(shell.canvas_menu.is_some() && !shell.paste_asked);
        assert_eq!((shell.paste_at, editor.tool()), (None, Tool::Pen));

        // Shapes were copied: the point of the finger goes with the request.
        editor.apply(Command::SelectAll);
        editor.apply(Command::Copy);
        choose(&mut editor, &mut shell, EMPTY, CanvasMenuItem::Paste);
        assert!(shell.canvas_menu.is_none() && shell.paste_asked);
        assert_eq!(shell.paste_at, Some(editor.camera().screen_to_world(EMPTY)));
        assert_eq!(editor.tool(), Tool::Select);
    }

    #[test]
    fn menu_stays_in_the_safe_area() {
        let (editor, _) = locked_page();
        let insets = SafeInsets {
            top: 40.0,
            bottom: 30.0,
            left: 20.0,
            right: 50.0,
        };
        let inside = |outer: Aabb, inner: Aabb| {
            inner.min.x >= outer.min.x - 0.01
                && inner.min.y >= outer.min.y - 0.01
                && inner.max.x <= outer.max.x + 0.01
                && inner.max.y <= outer.max.y + 0.01
        };
        for view in [VIEW, Vec2::new(360.0, 640.0)] {
            let safe = safe_rect(view, insets);
            for x in [0.0, 0.3, 0.5, 1.0] {
                for y in [0.0, 0.4, 0.8, 1.0] {
                    let mut menu = CanvasMenu::open(&editor, EDGE);
                    menu.at = Vec2::new(view.x * x, view.y * y);
                    let found = layout(&menu, safe);
                    assert!(inside(safe, found.frame), "{:?}: {found:?}", menu.at);
                    assert_eq!(found.rows.len(), 4);
                    for (_, row) in &found.rows {
                        assert!(inside(found.frame, *row), "{found:?}");
                        assert!((row.max.y - row.min.y - 56.0).abs() < 0.01);
                    }
                }
            }
        }

        // With room it hangs 8 dp below the finger, centred on it.
        let frame = layout(&CanvasMenu::open(&editor, EMPTY), safe_rect(VIEW, insets)).frame;
        assert!((frame.center().x - EMPTY.x).abs() < 0.01);
        assert!((frame.min.y - EMPTY.y - 8.0).abs() < 0.01);
        assert!((frame.max.x - frame.min.x - 270.0).abs() < 0.01);
    }

    #[test]
    fn tap_outside_only_closes_it() {
        let (mut editor, mut shell) = locked_page();
        let before = editor.document().len();
        let menu = CanvasMenu::open(&editor, EMPTY);
        shell.canvas_menu = Some(menu);
        let mut effects: Vec<Effect> = Vec::new();

        // The padding, and the lift of the finger, change nothing.
        let frame = layout(&menu, safe_rect(VIEW, shell.insets)).frame;
        let padding = frame.min + Vec2::new(2.0, 2.0);
        for event in [pointer(padding, true), pointer(EMPTY, false)] {
            let taken = handle(&mut editor, &mut shell, &event, &mut effects);
            assert_eq!(taken, Some(false));
            assert_eq!(shell.canvas_menu, Some(menu));
        }

        let outside = pointer(Vec2::new(200.0, 700.0), true);
        let taken = handle(&mut editor, &mut shell, &outside, &mut effects);
        assert_eq!((taken, shell.canvas_menu), (Some(true), None));
        assert_eq!(
            (editor.document().len(), editor.tool()),
            (before, Tool::Pen)
        );
        assert!(editor.active_gesture().is_none());
        // With no menu the event is for others.
        let taken = handle(&mut editor, &mut shell, &outside, &mut effects);
        assert_eq!(taken, None);
    }

    #[test]
    fn keys_and_resize_close_it() {
        let key = |key| InputEvent::KeyDown {
            key,
            mods: Modifiers::NONE,
        };
        for (event, taken) in [
            (key(Key::Escape), Some(true)),
            (key(Key::P), None),
            (InputEvent::Resize { size: VIEW }, None),
        ] {
            let (mut editor, mut shell) = locked_page();
            shell.canvas_menu = Some(CanvasMenu::open(&editor, EMPTY));
            let found = handle(&mut editor, &mut shell, &event, &mut Vec::new());
            assert_eq!((found, shell.canvas_menu), (taken, None), "{event:?}");
        }
    }

    #[test]
    fn never_opens_over_something_open() {
        let (mut editor, shell) = page(&[(Vec2::new(300.0, 300.0), Vec2::new(400.0, 400.0))]);
        assert!(may_open(&editor, &shell, EMPTY, false));
        assert!(!may_open(&editor, &shell, EMPTY, true), "on the interface");
        assert!(!may_open(&editor, &TabletShell::new(false), EMPTY, false));

        // What the shell has open.
        let menu = CanvasMenu::open(&editor, EMPTY);
        let doc = PdfRequests::new()
            .begin_open()
            .unwrap_or_else(|err| panic!("document: {err}"));
        let open = [
            "pages", "chooser", "menu", "popover", "settings", "guide", "drawings", "rename",
        ];
        for name in open {
            let mut shell = TabletShell::new(true);
            match name {
                "pages" => {
                    let (insets, hand) = (shell.insets, shell.ui.handedness);
                    shell.pages = Some(PagesPanel::open(&editor, VIEW, insets, hand));
                }
                "chooser" => {
                    let info = PdfInfo {
                        name: "Lista.pdf".to_owned(),
                        pages: Vec::new(),
                    };
                    let chooser = PdfChooser::new(doc, info, PdfEntry::Drawings);
                    shell.pdf = PdfFlow::Choosing(chooser);
                }
                "menu" => shell.canvas_menu = Some(menu),
                "popover" => shell.ui.popover = ActivePopover::Insert,
                "settings" => shell.settings_open = true,
                "guide" => shell.gesture_guide = Some(GestureGuide::default()),
                "drawings" => {
                    shell.drawings = Some(DrawingsScreen::new(Path::new("no-such-folder"), None));
                }
                "rename" => {
                    shell.renaming = Some(RenameField {
                        path: PathBuf::from("A.draw"),
                        text: "A".to_owned(),
                        error: None,
                    });
                }
                _ => panic!("no set-up for {name}"),
            }
            assert!(!may_open(&editor, &shell, EMPTY, false), "{name}");
        }

        // The palette and the shortcut sheet.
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
            let (mut editor, shell) = page(&[]);
            editor.handle(event);
            assert!(editor.palette().is_some() || editor.sheet().is_some());
            assert!(!may_open(&editor, &shell, EMPTY, false), "palette or sheet");
        }

        let (image, _) = editor_with_image();
        let mut cropping = TabletShell::new(true);
        cropping.crop = CropEdit::open(&image);
        assert!(cropping.crop.is_some());
        assert!(!may_open(&image, &cropping, EMPTY, false), "crop");

        // A handle of the selection, and an open text.
        editor.apply(Command::SetTool(Tool::Select));
        editor.apply(Command::SelectAll);
        let corner = must(editor.selection_handles(), "handles")[0];
        assert!(!may_open(&editor, &shell, corner, false), "handle");
        assert!(may_open(&editor, &shell, EMPTY, false), "a selection");
        editor.apply(Command::SetTool(Tool::Text));
        editor.handle(pointer(EMPTY, true));
        editor.handle(pointer(EMPTY, false));
        assert!(editor.text_edit().is_some());
        assert!(!may_open(&editor, &shell, Vec2::new(600.0, 600.0), false));
    }
}
