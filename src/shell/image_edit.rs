//! Cropping an image with the tablet interface (T257, ADR-T257-1).

use draw_gfx::gpu::Gpu;
use draw_sys::android::lifecycle::SafeInsets;

use crate::core::command::Side;
use crate::core::document::ShapeId;
use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::image::Crop;
use crate::core::input::{InputEvent, Key, PointerButton};
use crate::core::shape::Shape;
use crate::shell::render::{hex_color, hex_color_alpha};
use crate::shell::render_ctx::RenderCtx;
use crate::shell::tablet_ui::{
    HANDLE_VISUAL_DP, TouchMetrics, draw_centered_text, hit_selection_handle, safe_rect,
};
use crate::shell::ui_shapes;
use crate::theme;

/// Least part of a side that a drag leaves, as a fraction of the whole image.
pub const MIN_CROP: f32 = 0.08;

/// Height of the buttons of the bar.
const BUTTON_DP: f32 = 48.0;
/// Space around and between the buttons of the bar.
const BAR_GAP_DP: f32 = 8.0;
/// Space between the bar and the bottom of the safe area.
const BAR_MARGIN_DP: f32 = 20.0;
/// Colour and opacity (0.72) over the parts that the crop leaves out.
const DIM_RGB: u32 = 0x000A_0909;
const DIM_ALPHA: u8 = 184;

/// A crop in progress: the image and the part that *Done* would keep.
#[derive(Debug, Clone, PartialEq)]
pub struct CropEdit {
    /// The image being cropped.
    id: ShapeId,
    /// The page it is on, from 0.
    page: usize,
    /// The pending crop.
    crop: Crop,
    /// The dragged side and the distance from the pointer to its handle
    /// along its axis, in dp.
    drag: Option<(Side, f32)>,
    /// Least width or height the drag leaves, as a fraction of the whole
    /// image, fixed at the press.
    gap: f32,
}

impl CropEdit {
    /// For the one selected image; `None` for any other selection, or when
    /// its whole box is not finite.
    #[must_use]
    pub fn open(editor: &Editor) -> Option<Self> {
        let id = selected_image(editor)?;
        let (crop, whole) = image_boxes(editor, id)?;
        (whole.min.is_finite() && whole.max.is_finite()).then_some(Self {
            id,
            page: editor.page(),
            crop,
            drag: None,
            gap: MIN_CROP,
        })
    }

    /// The image being cropped.
    #[must_use]
    pub const fn id(&self) -> ShapeId {
        self.id
    }

    /// The pending crop.
    #[must_use]
    pub const fn crop(&self) -> Crop {
        self.crop
    }

    /// Whether a side is being dragged.
    #[must_use]
    pub const fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Whether the page or the image is gone, or the image is locked.
    #[must_use]
    pub fn is_stale(&self, editor: &Editor) -> bool {
        editor.page() != self.page
            || editor.document().is_locked(self.id)
            || image_boxes(editor, self.id).is_none()
    }

    /// Starts dragging `side`, whose handle is at `handle`, from `pos`.
    fn grab(&mut self, side: Side, handle: Vec2, pos: Vec2) {
        let (off, span) = match side {
            Side::Left | Side::Right => (pos.x - handle.x, self.crop.max().x - self.crop.min().x),
            Side::Top | Side::Bottom => (pos.y - handle.y, self.crop.max().y - self.crop.min().y),
        };
        self.drag = Some((side, off));
        self.gap = MIN_CROP.min(span);
    }

    /// Moves the dragged side under the pointer at `pos`, over the image shown
    /// at `whole`. Returns whether the crop changed.
    fn drag_to(&mut self, whole: Aabb, pos: Vec2) -> bool {
        let Some((side, off)) = self.drag else {
            return false;
        };
        let at = match side {
            Side::Left | Side::Right => (pos.x - off - whole.min.x) / (whole.max.x - whole.min.x),
            Side::Top | Side::Bottom => (pos.y - off - whole.min.y) / (whole.max.y - whole.min.y),
        };
        if !at.is_finite() {
            return false;
        }
        let (mut min, mut max) = (self.crop.min(), self.crop.max());
        match side {
            Side::Left => min.x = at.min(max.x - self.gap).max(0.0),
            Side::Right => max.x = at.max(min.x + self.gap).min(1.0),
            Side::Top => min.y = at.min(max.y - self.gap).max(0.0),
            Side::Bottom => max.y = at.max(min.y + self.gap).min(1.0),
        }
        let Some(crop) = Crop::new(min, max) else {
            return false;
        };
        let changed = crop != self.crop;
        self.crop = crop;
        changed
    }
}

/// The crop of the image `id` and the box of its whole image in the world;
/// `None` when the page shown holds no image `id`.
fn image_boxes(editor: &Editor, id: ShapeId) -> Option<(Crop, Aabb)> {
    let shape = editor.document().get(id)?;
    let Shape::Image { crop, .. } = shape else {
        return None;
    };
    Some((*crop, crop.whole_box(shape.bounds())))
}

/// A button of the crop bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropButton {
    /// Close and leave the image as it was.
    Cancel,
    /// Set the pending crop back to the whole image.
    WholeImage,
    /// Apply the pending crop and close.
    Done,
}

impl CropButton {
    /// The text of the button.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Cancel => "Cancel",
            Self::WholeImage => "Whole image",
            Self::Done => "Done",
        }
    }
}

/// Where the parts of an open crop are on the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct CropLayout {
    /// The whole image on screen, in dp.
    pub whole: Aabb,
    /// The pending crop on screen.
    pub shown: Aabb,
    /// The handles: left, right, top, bottom.
    pub handles: [Vec2; 4],
    /// The bar under the buttons.
    pub bar: Aabb,
    /// The buttons, in the order of [`CropButton`].
    pub buttons: [(CropButton, Aabb); 3],
}

/// The layout of an open crop; `None` when the edit is stale or the box is
/// not finite on screen.
#[must_use]
pub fn layout(
    edit: &CropEdit,
    editor: &Editor,
    viewport: Vec2,
    insets: SafeInsets,
) -> Option<CropLayout> {
    if edit.is_stale(editor) {
        return None;
    }
    let (_, world) = image_boxes(editor, edit.id)?;
    let camera = editor.camera();
    let whole = Aabb::from_corners(
        camera.world_to_screen(world.min),
        camera.world_to_screen(world.max),
    );
    if !(whole.min.is_finite() && whole.max.is_finite()) {
        return None;
    }
    let shown = edit.crop.shown_box(whole);
    let mid = shown.center();
    let handles = [
        Vec2::new(shown.min.x, mid.y),
        Vec2::new(shown.max.x, mid.y),
        Vec2::new(mid.x, shown.min.y),
        Vec2::new(mid.x, shown.max.y),
    ];

    let safe = safe_rect(viewport, insets);
    let sizes = [
        (CropButton::Cancel, 96.0),
        (CropButton::WholeImage, 140.0),
        (CropButton::Done, 96.0),
    ];
    let width = sizes.iter().map(|(_, w)| w + BAR_GAP_DP).sum::<f32>() + BAR_GAP_DP;
    let height = BUTTON_DP + 2.0 * BAR_GAP_DP;
    let corner = Vec2::new(
        safe.center().x - width * 0.5,
        safe.max.y - BAR_MARGIN_DP - height,
    );
    let bar = Aabb::from_corners(corner, corner + Vec2::new(width, height));
    let mut left = corner.x + BAR_GAP_DP;
    let buttons = sizes.map(|(kind, w)| {
        let min = Vec2::new(left, corner.y + BAR_GAP_DP);
        left += w + BAR_GAP_DP;
        (kind, Aabb::from_corners(min, min + Vec2::new(w, BUTTON_DP)))
    });
    Some(CropLayout {
        whole,
        shown,
        handles,
        bar,
        buttons,
    })
}

/// The one selected shape, when it is an image.
#[must_use]
pub fn selected_image(editor: &Editor) -> Option<ShapeId> {
    let [id] = *editor.selection() else {
        return None;
    };
    image_boxes(editor, id).map(|_| id)
}

/// Closes a stale edit. Returns whether it did.
pub fn drop_stale(crop: &mut Option<CropEdit>, editor: &Editor) -> bool {
    let stale = crop.as_ref().is_some_and(|edit| edit.is_stale(editor));
    if stale {
        *crop = None;
    }
    stale
}

/// Whether a finger at `pos` is for the crop: its bar or a handle.
#[must_use]
pub fn hits(
    edit: &CropEdit,
    editor: &Editor,
    insets: SafeInsets,
    metrics: TouchMetrics,
    pos: Vec2,
) -> bool {
    layout(edit, editor, editor.viewport(), insets).is_some_and(|found| {
        found.bar.contains(pos) || hit_selection_handle(&found.handles, pos, metrics).is_some()
    })
}

/// Serves one event other than `Resize` and `Scroll`. Returns whether to
/// redraw.
pub fn handle(
    crop: &mut Option<CropEdit>,
    editor: &mut Editor,
    insets: SafeInsets,
    metrics: TouchMetrics,
    event: &InputEvent,
) -> bool {
    let Some(edit) = crop.as_mut() else {
        return false;
    };
    let Some(found) = layout(edit, editor, editor.viewport(), insets) else {
        return false;
    };
    let button = match *event {
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            ..
        } => {
            let pressed = found.buttons.iter().find(|(_, rect)| rect.contains(pos));
            if let Some(&(kind, _)) = pressed {
                kind
            } else {
                if found.bar.contains(pos) {
                    return false;
                }
                let Some((index, handle)) = hit_selection_handle(&found.handles, pos, metrics)
                else {
                    return false;
                };
                let side = [Side::Left, Side::Right, Side::Top, Side::Bottom][index];
                edit.grab(side, handle, pos);
                return true;
            }
        }
        InputEvent::PointerMove { pos, .. } => return edit.drag_to(found.whole, pos),
        InputEvent::PointerUp {
            button: PointerButton::Left,
            ..
        } => return edit.drag.take().is_some(),
        InputEvent::KeyDown {
            key: Key::Escape, ..
        } => CropButton::Cancel,
        InputEvent::KeyDown {
            key: Key::Enter, ..
        } => CropButton::Done,
        InputEvent::PointerDown { .. }
        | InputEvent::PointerUp { .. }
        | InputEvent::Scroll { .. }
        | InputEvent::KeyDown { .. }
        | InputEvent::KeyUp { .. }
        | InputEvent::Char { .. }
        | InputEvent::Pressure { .. }
        | InputEvent::Paste(_)
        | InputEvent::PasteGrid(_)
        | InputEvent::Resize { .. } => return false,
    };
    match button {
        CropButton::Cancel => *crop = None,
        CropButton::WholeImage => edit.crop = Crop::FULL,
        CropButton::Done => {
            editor.crop_image(edit.id, edit.crop);
            *crop = None;
        }
    }
    true
}

/// Draws the whole image dimmed around the pending crop, the handles and the
/// bar.
pub fn draw<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    edit: &CropEdit,
    editor: &Editor,
    viewport: Vec2,
    insets: SafeInsets,
) {
    let Some(found) = layout(edit, editor, viewport, insets) else {
        return;
    };
    let Some(mut shape) = editor.document().get(edit.id).cloned() else {
        return;
    };
    let Some((_, world)) = image_boxes(editor, edit.id) else {
        return;
    };
    if let Shape::Image { a, b, crop, .. } = &mut shape {
        (*a, *b, *crop) = (world.min, world.max, Crop::FULL);
    }
    ctx.draw_image(&shape, editor.camera());

    let (whole, shown) = (found.whole, found.shown);
    let dim = hex_color_alpha(DIM_RGB, DIM_ALPHA);
    for (min, max) in [
        (whole.min, Vec2::new(whole.max.x, shown.min.y)),
        (Vec2::new(whole.min.x, shown.max.y), whole.max),
        (
            Vec2::new(whole.min.x, shown.min.y),
            Vec2::new(shown.min.x, shown.max.y),
        ),
        (
            Vec2::new(shown.max.x, shown.min.y),
            Vec2::new(whole.max.x, shown.max.y),
        ),
    ] {
        ui_shapes::rect_xywh(ctx, min.x, min.y, max.x - min.x, max.y - min.y, dim);
    }
    let outline = hex_color(theme::SELECTION_OUTLINE);
    ui_shapes::ring(ctx, shown, 0.0, 2.0, outline);
    let half = Vec2::new(HANDLE_VISUAL_DP, HANDLE_VISUAL_DP) * 0.5;
    for center in found.handles {
        let rect = Aabb::from_corners(center - half, center + half);
        ui_shapes::fill(ctx, rect, 4.0, hex_color(theme::MENU_ISLAND));
        ui_shapes::ring(ctx, rect, 4.0, 2.0, outline);
    }

    let panel = hex_color_alpha(theme::MENU_ISLAND, theme::MENU_PANEL_ALPHA);
    ui_shapes::fill(ctx, found.bar, 14.0, panel);
    ui_shapes::ring(ctx, found.bar, 14.0, 1.5, outline);
    for (kind, rect) in found.buttons {
        let (back, text) = if kind == CropButton::Done {
            (theme::TOOLBAR_ACTIVE, theme::TEXT_ON_FILL)
        } else {
            (theme::MENU_KEY_FILL, theme::TOOLBAR_TEXT)
        };
        ui_shapes::fill(ctx, rect, 12.0, hex_color(back));
        draw_centered_text(ctx, kind.label(), rect, hex_color(text));
    }
}

/// Images on the canvas for the tests of the shell.
#[cfg(test)]
pub(crate) mod testkit {
    use crate::core::background::BackgroundImage;
    use crate::core::command::{Command, Tool};
    use crate::core::document::ShapeId;
    use crate::core::editor::Editor;
    use crate::core::geom::Vec2;
    use crate::core::input::InputEvent;
    use crate::shell::export::encode_png;

    /// Puts an unlocked image of 400 × 200 with its corner at `origin` below
    /// everything. Unlocks the rest, selects nothing, takes the Select tool.
    pub(crate) fn add_image(editor: &mut Editor, origin: Vec2) -> ShapeId {
        let png =
            encode_png(4, 2, &[200, 200, 200, 255].repeat(8)).unwrap_or_else(|err| panic!("{err}"));
        let image =
            BackgroundImage::from_png(png, origin, 100.0).unwrap_or_else(|err| panic!("{err}"));
        assert!(editor.set_background(Some(image)));
        assert!(editor.background_to_image());
        assert!(editor.apply(Command::UnlockAll));
        editor.apply(Command::SetTool(Tool::Select));
        editor.apply(Command::Cancel);
        let first = editor.document().shapes().next().map(|(id, _)| id);
        first.unwrap_or_else(|| panic!("no image"))
    }

    /// 1280 × 800 with one selected image, from (440, 300) to (840, 500).
    pub(crate) fn editor_with_image() -> (Editor, ShapeId) {
        let mut editor = Editor::new();
        editor.handle(InputEvent::Resize {
            size: Vec2::new(1280.0, 800.0),
        });
        let id = add_image(&mut editor, Vec2::new(440.0, 300.0));
        editor.apply(Command::SelectAll);
        assert_eq!(editor.selection(), [id]);
        (editor, id)
    }
}

#[cfg(test)]
mod tests {
    use draw_sys::android::lifecycle::SafeInsets;

    use super::testkit::editor_with_image;
    use super::*;
    use crate::core::command::Command;
    use crate::core::document::ShapeId;
    use crate::core::editor::Editor;
    use crate::core::geom::{Aabb, Vec2};
    use crate::core::image::Crop;
    use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
    use crate::core::shape::Shape;
    use crate::shell::app::{TabletShell, dispatch_with_shell};
    use crate::shell::tablet_ui::{TouchMetrics, safe_rect};

    const NONE: Modifiers = Modifiers::NONE;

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

    fn shape(editor: &Editor) -> Shape {
        let first = editor.document().shapes().next();
        first.unwrap_or_else(|| panic!("no shape")).1.clone()
    }

    /// The crop open over the image of `editor_with_image`.
    struct Rig {
        editor: Editor,
        id: ShapeId,
        crop: Option<CropEdit>,
    }

    impl Rig {
        fn new() -> Self {
            let (editor, id) = editor_with_image();
            let crop = CropEdit::open(&editor);
            assert!(crop.is_some());
            Self { editor, id, crop }
        }

        fn reopen(&mut self) {
            assert_eq!(self.crop, None);
            self.crop = CropEdit::open(&self.editor);
        }

        fn send(&mut self, event: &InputEvent) -> bool {
            let metrics = TouchMetrics::for_dpi(1.0);
            let insets = SafeInsets::default();
            handle(&mut self.crop, &mut self.editor, insets, metrics, event)
        }

        fn edit(&self) -> &CropEdit {
            self.crop.as_ref().unwrap_or_else(|| panic!("closed"))
        }

        fn layout(&self) -> CropLayout {
            let viewport = self.editor.viewport();
            layout(self.edit(), &self.editor, viewport, SafeInsets::default())
                .unwrap_or_else(|| panic!("no layout"))
        }

        fn drag(&mut self, side: usize, delta: Vec2) {
            let from = self.layout().handles[side];
            self.send(&down(from));
            self.send(&moved(from + delta));
            self.send(&up(from + delta));
        }

        fn tap(&mut self, button: CropButton) {
            let buttons = self.layout().buttons;
            let found = buttons.iter().find(|(kind, _)| *kind == button);
            let pos = found.unwrap_or_else(|| panic!("{button:?}")).1.center();
            self.send(&down(pos));
            self.send(&up(pos));
        }

        #[track_caller]
        fn assert_crop(&self, min: (f32, f32), max: (f32, f32)) {
            let crop = self.edit().crop();
            assert!(
                crop.min().approx_eq(Vec2::new(min.0, min.1), 1e-3),
                "{crop:?}"
            );
            assert!(
                crop.max().approx_eq(Vec2::new(max.0, max.1), 1e-3),
                "{crop:?}"
            );
        }
    }

    // ---- AC-1 handles ---------------------------------------------------------

    #[test]
    fn corner_drag_keeps_the_opposite_corner() {
        for corner in 0..4 {
            // Arrange: a press 20 dp off the centre, away from the image.
            let (mut editor, _) = editor_with_image();
            let mut shell = TabletShell::new(true);
            let before = shape(&editor);
            let old = before.bounds();
            let handles = editor
                .selection_handles()
                .unwrap_or_else(|| panic!("handles"));
            let center = old.center();
            let out = Vec2::new(
                (handles[corner].x - center.x).signum(),
                (handles[corner].y - center.y).signum(),
            );
            let from = handles[corner] + out * 20.0;
            let to = from + out * 60.0;

            // Act
            for event in [down(from), moved(to), up(to)] {
                dispatch_with_shell(&mut editor, &mut shell, event, &mut Vec::new());
            }

            // Assert
            let new = shape(&editor).bounds();
            let opposite = |b: Aabb| {
                Vec2::new(
                    if out.x > 0.0 { b.min.x } else { b.max.x },
                    if out.y > 0.0 { b.min.y } else { b.max.y },
                )
            };
            assert!(opposite(new).approx_eq(opposite(old), 1e-2), "{new:?}");
            let size = new.max - new.min;
            assert!(size.x > 420.0, "{corner}: {new:?}");
            assert!((size.x - 2.0 * size.y).abs() < 1e-1, "{corner}: {new:?}");
            assert!(editor.apply(Command::Undo));
            assert_eq!(shape(&editor), before, "{corner}");
        }
    }

    // ---- AC-2 crop ------------------------------------------------------------

    #[test]
    fn crop_applies_on_done_only() {
        // Arrange
        let mut rig = Rig::new();
        let before = shape(&rig.editor);
        let revision = rig.editor.document_revision();
        let escape = InputEvent::KeyDown {
            key: Key::Escape,
            mods: NONE,
        };

        // Act, Assert: a drag is pending, and both ways out drop it.
        for by_key in [true, false] {
            rig.drag(0, Vec2::new(100.0, 0.0));
            rig.assert_crop((0.25, 0.0), (1.0, 1.0));
            assert_eq!(shape(&rig.editor), before);
            if by_key {
                assert!(rig.send(&escape));
            } else {
                rig.tap(CropButton::Cancel);
            }
            assert_eq!(rig.editor.document_revision(), revision);
            assert_eq!(rig.editor.selection(), [rig.id]);
            rig.reopen();
            assert_eq!(rig.edit().crop(), Crop::FULL);
        }

        // Act, Assert: Done without a change is no step.
        rig.tap(CropButton::Done);
        assert_eq!(rig.editor.document_revision(), revision);
        rig.reopen();

        // Act, Assert: Done is one step.
        rig.drag(0, Vec2::new(100.0, 0.0));
        rig.tap(CropButton::Done);
        assert_eq!(rig.crop, None);
        let bounds = shape(&rig.editor).bounds();
        assert!(bounds.min.approx_eq(Vec2::new(540.0, 300.0), 1e-1));
        assert!(bounds.max.approx_eq(Vec2::new(840.0, 500.0), 1e-1));
        assert!(rig.editor.apply(Command::Undo));
        assert_eq!(shape(&rig.editor), before);
    }

    #[test]
    fn whole_image_resets_the_crop() {
        // Arrange: a cropped image, open again.
        let mut rig = Rig::new();
        rig.drag(3, Vec2::new(0.0, -100.0));
        rig.tap(CropButton::Done);
        let cropped = shape(&rig.editor);
        rig.reopen();
        rig.assert_crop((0.0, 0.0), (1.0, 0.5));

        // Act
        rig.tap(CropButton::WholeImage);

        // Assert: pending only.
        assert_eq!(rig.edit().crop(), Crop::FULL);
        assert_eq!(shape(&rig.editor), cropped);
        rig.tap(CropButton::Cancel);
        assert_eq!(shape(&rig.editor), cropped);
    }

    #[test]
    fn crop_can_be_reopened() {
        // Arrange
        let mut rig = Rig::new();
        let first = shape(&rig.editor).bounds();
        rig.drag(0, Vec2::new(100.0, 0.0));
        rig.drag(2, Vec2::new(0.0, 50.0));
        rig.tap(CropButton::Done);

        // Act
        rig.reopen();
        rig.assert_crop((0.25, 0.25), (1.0, 1.0));
        rig.tap(CropButton::WholeImage);
        rig.tap(CropButton::Done);

        // Assert
        let last = shape(&rig.editor).bounds();
        assert!(last.min.approx_eq(first.min, 1e-1), "{last:?}");
        assert!(last.max.approx_eq(first.max, 1e-1), "{last:?}");
    }

    #[test]
    fn crop_sides_stop_at_the_image_and_at_each_other() {
        let far = 5_000.0;
        for (side, inward, min, max) in [
            (0, Vec2::new(far, 0.0), (1.0 - MIN_CROP, 0.0), (1.0, 1.0)),
            (1, Vec2::new(-far, 0.0), (0.0, 0.0), (MIN_CROP, 1.0)),
            (2, Vec2::new(0.0, far), (0.0, 1.0 - MIN_CROP), (1.0, 1.0)),
            (3, Vec2::new(0.0, -far), (0.0, 0.0), (1.0, MIN_CROP)),
        ] {
            let mut rig = Rig::new();
            rig.drag(side, inward);
            rig.assert_crop(min, max);
            rig.drag(side, inward * -1.0);
            rig.assert_crop((0.0, 0.0), (1.0, 1.0));
        }

        // Arrange: a crop narrower than the least one.
        let mut rig = Rig::new();
        let narrow = Crop::new(Vec2::new(0.5, 0.0), Vec2::new(0.52, 1.0));
        let narrow = narrow.unwrap_or_else(|| panic!("crop"));
        assert!(rig.editor.crop_image(rig.id, narrow));
        rig.crop = CropEdit::open(&rig.editor);

        // Act, Assert: it neither grows by itself nor gets narrower.
        rig.drag(0, Vec2::new(far, 0.0));
        rig.assert_crop((0.5, 0.0), (0.52, 1.0));
        rig.drag(1, Vec2::new(-far, 0.0));
        rig.assert_crop((0.5, 0.0), (0.52, 1.0));
        rig.drag(0, Vec2::new(-far, 0.0));
        rig.assert_crop((0.0, 0.0), (0.52, 1.0));
    }

    #[test]
    fn crop_side_does_not_jump_to_the_finger() {
        for (side, off) in [
            (0, Vec2::new(20.0, 0.0)),
            (1, Vec2::new(-20.0, 0.0)),
            (2, Vec2::new(0.0, -20.0)),
            (3, Vec2::new(0.0, 20.0)),
        ] {
            let mut rig = Rig::new();
            let pos = rig.layout().handles[side] + off;
            rig.send(&down(pos));
            assert!(rig.edit().is_dragging(), "{side}");
            assert_eq!(rig.edit().crop(), Crop::FULL, "{side}");
            rig.send(&up(pos));
            assert!(!rig.edit().is_dragging(), "{side}");
            assert_eq!(rig.edit().crop(), Crop::FULL, "{side}");
        }

        // The side moves as far as the finger does.
        let mut rig = Rig::new();
        let pos = rig.layout().handles[0] + Vec2::new(20.0, 0.0);
        rig.send(&down(pos));
        rig.send(&moved(pos + Vec2::new(40.0, 0.0)));
        rig.assert_crop((0.1, 0.0), (1.0, 1.0));
    }

    #[test]
    fn crop_layout_fits_the_safe_area() {
        let insets = SafeInsets {
            top: 24.0,
            bottom: 32.0,
            ..SafeInsets::default()
        };
        for (w, h) in [(1440.0, 900.0), (800.0, 1280.0), (540.0, 900.0)] {
            let rig = Rig::new();
            let viewport = Vec2::new(w, h);
            let safe = safe_rect(viewport, insets);
            let Some(found) = layout(rig.edit(), &rig.editor, viewport, insets) else {
                panic!("no layout at {w} x {h}");
            };
            let inside = |a: Aabb, b: Aabb| {
                a.min.x >= b.min.x && a.min.y >= b.min.y && a.max.x <= b.max.x && a.max.y <= b.max.y
            };
            assert!(inside(found.bar, safe), "{w} x {h}: {:?}", found.bar);
            assert!((found.bar.max.y - (safe.max.y - 20.0)).abs() < 1e-2);
            assert!((found.bar.center().x - safe.center().x).abs() < 1e-2);
            let kinds = found.buttons.map(|(kind, _)| kind);
            assert_eq!(
                kinds,
                [CropButton::Cancel, CropButton::WholeImage, CropButton::Done]
            );
            for (at, (kind, rect)) in found.buttons.iter().enumerate() {
                assert!(inside(*rect, found.bar), "{kind:?}");
                let size = rect.max - rect.min;
                assert!(size.x >= 47.99 && size.y >= 47.99, "{kind:?} {size:?}");
                if let Some((_, next)) = found.buttons.get(at + 1) {
                    assert!(rect.max.x <= next.min.x, "{kind:?}");
                }
            }
        }
    }

    #[test]
    fn crop_takes_every_press() {
        // Arrange
        let (mut editor, id) = editor_with_image();
        let mut shell = TabletShell::new(true);
        shell.crop = CropEdit::open(&editor);
        let opened = shell.crop.clone();
        let revision = editor.document_revision();

        // Act: beside the image, and in the middle of it.
        for pos in [Vec2::new(300.0, 620.0), Vec2::new(640.0, 400.0)] {
            let to = pos + Vec2::new(50.0, 30.0);
            for event in [down(pos), moved(to), up(to)] {
                dispatch_with_shell(&mut editor, &mut shell, event, &mut Vec::new());
            }

            // Assert
            assert_eq!(shell.crop, opened);
            assert_eq!(editor.document_revision(), revision);
            assert_eq!(editor.selection(), [id]);
            assert_eq!(editor.active_gesture(), None);
        }

        // Act, Assert: the view still moves.
        let camera = *editor.camera();
        let scroll = InputEvent::Scroll {
            pos: Vec2::new(640.0, 400.0),
            delta: 1.0,
        };
        dispatch_with_shell(&mut editor, &mut shell, scroll, &mut Vec::new());
        assert_ne!(*editor.camera(), camera);
        assert_eq!(shell.crop, opened);
    }

    #[test]
    fn crop_closes_when_its_image_is_gone() {
        for command in [
            Command::DeleteSelection,
            Command::LockSelection,
            Command::GoToPage(1),
        ] {
            // Arrange
            let mut rig = Rig::new();
            assert!(!drop_stale(&mut rig.crop, &rig.editor));
            assert!(!rig.edit().is_stale(&rig.editor));

            // Act
            assert!(rig.editor.apply(command), "{command:?}");

            // Assert
            let viewport = rig.editor.viewport();
            assert!(rig.edit().is_stale(&rig.editor), "{command:?}");
            let found = layout(rig.edit(), &rig.editor, viewport, SafeInsets::default());
            assert_eq!(found, None, "{command:?}");
            assert!(drop_stale(&mut rig.crop, &rig.editor), "{command:?}");
            assert_eq!(rig.crop, None, "{command:?}");
            assert!(!drop_stale(&mut rig.crop, &rig.editor), "{command:?}");
        }
    }
}
