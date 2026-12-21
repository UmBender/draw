//! Adaptive tablet touch interface: floating dock, style/shapes/zoom popovers,
//! page & background drawer, contextual selection bar, safe-area clamping, and
//! system gesture exclusion rects (T231, ADR-T231-1).

use draw_gfx::gpu::Gpu;
use draw_sys::android::lifecycle::SafeInsets;

use crate::core::background::BackgroundImage;
use crate::core::command::{Axis, Command, Side, Tool};
use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::InputEvent;
use crate::core::palette::ColorId;
use crate::shell::render_ctx::RenderCtx;

/// Minimum touch target dimension in density-independent pixels (Material 3, T1).
pub const MIN_TARGET_DP: f32 = 48.0;

/// Minimum recommended spacing between adjacent touch targets in dp (T1).
pub const MIN_GAP_DP: f32 = 8.0;

/// Enlarged corner resize handle touch hit box size in dp (T1).
pub const HANDLE_HIT_DP: f32 = 48.0;

/// Visual corner resize handle size in dp on tablet (T1).
pub const HANDLE_VISUAL_DP: f32 = 18.0;

/// Maximum per-vertical-edge system gesture exclusion height in dp allowed by
/// Android (T2).
pub const MAX_EXCLUSION_HEIGHT_DP: f32 = 200.0;

/// Density-scaled touch layout metrics in dp and physical pixels (T1, ADR-T231-1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchMetrics {
    /// Sanitized display density scale (`> 0.0` and finite, defaulting to `1.0`).
    pub dpi_scale: f32,
    /// Minimum touch target size in dp (`>= 48.0`).
    pub min_target_dp: f32,
    /// Minimum spacing between adjacent touch targets in dp.
    pub min_gap_dp: f32,
    /// Corner resize handle touch hit box width and height in dp.
    pub handle_hit_dp: f32,
    /// Visual corner resize handle width and height in dp.
    pub handle_visual_dp: f32,
}

impl TouchMetrics {
    /// Builds touch metrics for `dpi_scale`, sanitizing non-finite or
    /// non-positive scales to `1.0`.
    #[must_use]
    pub fn for_dpi(dpi_scale: f32) -> Self {
        let _ = dpi_scale;
        todo!("T231 behaviour: TouchMetrics::for_dpi")
    }

    /// Converts a length in density-independent pixels `dp` to physical pixels.
    /// Non-finite inputs return `0.0`.
    #[must_use]
    pub fn to_physical_px(self, dp: f32) -> f32 {
        let _ = dp;
        todo!("T231 behaviour: TouchMetrics::to_physical_px")
    }

    /// Returns the minimum `48 dp` target size in physical pixels.
    #[must_use]
    pub fn min_target_px(self) -> f32 {
        todo!("T231 behaviour: TouchMetrics::min_target_px")
    }
}

/// Physical-pixel screen rectangle excluded from Android system edge gestures
/// (T2, ADR-T231-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GestureExclusionRect {
    /// Left edge in physical pixels (inclusive).
    pub left: i32,
    /// Top edge in physical pixels (inclusive).
    pub top: i32,
    /// Right edge in physical pixels (exclusive).
    pub right: i32,
    /// Bottom edge in physical pixels (exclusive).
    pub bottom: i32,
}

/// Material 3 adaptive viewport width classes (L1, ADR-T231-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeClass {
    /// Landscape / wide tablet (`>= 840 dp`).
    Expanded,
    /// Portrait tablet (`600..840 dp`).
    Medium,
    /// Split-screen / narrow window (`< 600 dp`).
    Compact,
}

impl SizeClass {
    /// Classifies `width_dp` into [`SizeClass`]; non-finite or non-positive
    /// widths map to [`SizeClass::Compact`].
    #[must_use]
    pub fn from_width_dp(width_dp: f32) -> Self {
        let _ = width_dp;
        todo!("T231 behaviour: SizeClass::from_width_dp")
    }
}

/// Viewport edge where the floating tablet dock is anchored (L2, ADR-T231-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DockEdge {
    /// Horizontal floating island along the top safe edge (default).
    #[default]
    Top,
    /// Vertical floating island along the left safe edge.
    Left,
    /// Vertical floating island along the right safe edge.
    Right,
}

/// User handedness controlling dock mirror order and collapsed pill anchor
/// (L2, ADR-T231-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Handedness {
    /// Standard right-handed layout (default).
    #[default]
    RightHanded,
    /// Mirrored left-handed layout.
    LeftHanded,
}

/// Mutually exclusive dock popover currently open (M1, M4, ADR-T231-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActivePopover {
    /// No dock popover is open.
    #[default]
    None,
    /// Colours, stroke width, smoothing, helper toggles, and Grid steppers.
    Style,
    /// Grouped geometric and editing tools (Medium / side-docked / Compact).
    Shapes,
    /// Reset view, Fit view, and shell-pinned minimap toggle.
    Zoom,
    /// Page switcher tiles and background layer drawer (M4).
    Pages,
}

/// Sub-popover attached to the floating contextual selection bar (M2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectionSubPopover {
    /// No selection bar sub-popover is open.
    #[default]
    None,
    /// Six-colour swatch strip.
    Color,
    /// Overflow actions (Paste, Select All, Z-order, Align, Distribute).
    Overflow,
}

/// Persistent shell UI state for the adaptive tablet touch interface (T231).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TabletUiState {
    /// Current dock edge (`Top`, `Left`, or `Right`).
    pub dock_edge: DockEdge,
    /// Current handedness mirroring mode.
    pub handedness: Handedness,
    /// Currently open dock popover, if any.
    pub popover: ActivePopover,
    /// Currently open contextual selection bar sub-popover, if any.
    pub selection_popover: SelectionSubPopover,
    /// Whether the minimap overlay is pinned open from the Zoom popover.
    pub minimap_pinned: bool,
    /// Whether the user is currently dragging the dock grip handle to move edges.
    pub dragging_grip: bool,
}

/// Semantic action or role of a button on the tablet dock or its popovers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockControlKind {
    /// Drag grip handle used to move the dock between `Top`, `Left`, and `Right`.
    Grip,
    /// Select a drawing or editing tool.
    Tool(Tool),
    /// Select one of the palette colours.
    ColorDot(ColorId),
    /// Toggle a dock popover.
    OpenPopover(ActivePopover),
    /// Undo last action.
    Undo,
    /// Redo last undone action.
    Redo,
    /// Step to the previous page.
    PagePrev,
    /// Step to the next page.
    PageNext,
    /// Jump directly to a specific zero-based page index.
    PageTile(usize),
    /// Decrease stroke width (`Command::WidthDown`).
    WidthDown,
    /// Increase stroke width (`Command::WidthUp`).
    WidthUp,
    /// Cycle stroke smoothing (`Command::CycleSmoothing`).
    CycleSmoothing,
    /// Toggle Smart Snap (`Command::ToggleSmartSnap`).
    SmartSnap,
    /// Toggle Grid Snap / dot-grid guide (`Command::ToggleGridSnap`).
    GridSnap,
    /// Toggle auto-numbering (`Command::ToggleNumbering`).
    Numbering,
    /// Adjust Grid tool column count (`Command::GridCols`).
    GridCols(i32),
    /// Adjust Grid tool row count (`Command::GridRows`).
    GridRows(i32),
    /// Reset camera to 100% (`Command::ResetView`).
    ResetView,
    /// Fit all content in view (`Command::FitView`).
    FitView,
    /// Toggle the shell-pinned minimap overlay.
    ToggleMinimap,
    /// Clear the active page's background image.
    ClearBackground,
    /// Open the touch command palette & document menu (`...`).
    OpenPalette,
    /// Collapse or expand the floating dock (`Command::ToggleToolbar`).
    ToggleCollapse,
}

/// One laid-out control inside the floating dock or a popover.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockControl {
    /// Semantic kind of this control.
    pub kind: DockControlKind,
    /// Hit and visual rectangle in logical dp.
    pub rect: Aabb,
}

/// Complete layout of the floating dock island (or collapsed pill).
#[derive(Debug, Clone, PartialEq)]
pub struct DockLayout {
    /// Viewport width classification used for this layout.
    pub size_class: SizeClass,
    /// Edge where the dock is anchored.
    pub edge: DockEdge,
    /// Sanitized safe-area rectangle in logical dp.
    pub safe: Aabb,
    /// Outer dock island (or collapsed pill) rectangle in logical dp.
    pub frame: Aabb,
    /// Whether the dock is collapsed to a single floating pill.
    pub collapsed: bool,
    /// Laid-out dock controls (`>= 48 dp` each).
    pub controls: Vec<DockControl>,
}

/// Occupancy state of one page tile in the page drawer (M4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageTileState {
    /// Currently active page.
    Current,
    /// Non-current page that contains at least one shape.
    Used,
    /// Non-current page with no shapes.
    Empty,
}

/// One laid-out page tile in the page & background drawer (M4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageTile {
    /// Zero-based page index.
    pub page: usize,
    /// Current / Used / Empty visual state.
    pub state: PageTileState,
    /// Tile hit rectangle in logical dp (`>= 48 dp`).
    pub rect: Aabb,
}

/// Display metadata for the active page's background image layer (M4, T228).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackgroundSummary {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Whether the background layer is locked.
    pub locked: bool,
}

impl BackgroundSummary {
    /// Extracts display metadata from `image`, or returns `None` when no
    /// background image is loaded on the active page.
    #[must_use]
    pub fn from_image(image: Option<&BackgroundImage>) -> Option<Self> {
        let _ = image;
        todo!("T231 behaviour: BackgroundSummary::from_image")
    }
}

/// Page switcher and background layer section inside the Pages popover (M4).
#[derive(Debug, Clone, PartialEq)]
pub struct PageDrawerLayout {
    /// Laid-out page tiles (`0..PAGE_COUNT`).
    pub tiles: Vec<PageTile>,
    /// Active page background metadata, if a background image is loaded.
    pub background: Option<BackgroundSummary>,
    /// Background section controls (dot-grid toggle, optional clear action).
    pub controls: Vec<DockControl>,
}

/// Laid-out dock popover surface (`Style`, `Shapes`, `Zoom`, or `Pages`).
#[derive(Debug, Clone, PartialEq)]
pub struct PopoverLayout {
    /// Which popover this layout describes.
    pub kind: ActivePopover,
    /// Outer popover card rectangle in logical dp, clamped inside `safe`.
    pub frame: Aabb,
    /// Flat list of all interactive `>= 48 dp` controls in this popover.
    pub controls: Vec<DockControl>,
    /// Structured page & background drawer details when `kind == Pages`.
    pub page_drawer: Option<PageDrawerLayout>,
}

/// Semantic action of a button on the contextual selection bar or its
/// sub-popovers (M2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionControlKind {
    /// Duplicate the selection (`Command::Duplicate`).
    Duplicate,
    /// Copy the selection (`Command::Copy`).
    Copy,
    /// Cut the selection (`Command::Cut`).
    Cut,
    /// Toggle the 6-colour swatch sub-popover.
    ToggleColor,
    /// Lock the selection (`Command::LockSelection`).
    Lock,
    /// Delete the selection (`Command::DeleteSelection`).
    Delete,
    /// Toggle the overflow action sub-popover (`...`).
    ToggleOverflow,
    /// Apply a colour swatch to the selection (`Command::SetColor`).
    Color(ColorId),
    /// Paste clipboard (`Command::Paste`).
    Paste,
    /// Select all shapes (`Command::SelectAll`).
    SelectAll,
    /// Raise selection (`Command::RaiseSelection`).
    Raise,
    /// Lower selection (`Command::LowerSelection`).
    Lower,
    /// Move selection to top (`Command::SelectionToTop`).
    ToTop,
    /// Move selection to bottom (`Command::SelectionToBottom`).
    ToBottom,
    /// Align selected shapes (`Command::Align`).
    Align(Side),
    /// Distribute selected shapes (`Command::Distribute`).
    Distribute(Axis),
}

/// One laid-out button on the contextual selection bar or its sub-popover.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionControl {
    /// Semantic action of this control.
    pub kind: SelectionControlKind,
    /// Hit and visual rectangle in logical dp (`>= 48 dp`).
    pub rect: Aabb,
}

/// Laid-out floating contextual selection bar and optional sub-popover (M2).
#[derive(Debug, Clone, PartialEq)]
pub struct SelectionBarLayout {
    /// Outer bar rectangle in logical dp, clamped inside `safe`.
    pub frame: Aabb,
    /// Primary bar controls (`>= 48 dp` each).
    pub controls: Vec<SelectionControl>,
    /// Optional sub-popover outer rectangle (`Color` or `Overflow`).
    pub sub_frame: Option<Aabb>,
    /// Controls inside the open sub-popover, if any.
    pub sub_controls: Vec<SelectionControl>,
}

/// Outcome of routing one [`InputEvent`] through the tablet touch interface.
#[derive(Debug, Clone, PartialEq)]
pub enum TabletRoute {
    /// Tablet chrome did not consume the event; forward it to the editor.
    Forward(InputEvent),
    /// Apply an editor [`Command`].
    Apply(Command),
    /// Tablet UI state changed (popover toggled, grip dragged, minimap pinned);
    /// redraw overlay without changing document state.
    Redraw,
    /// Event was consumed by tablet chrome with no further action.
    Swallow,
    /// Open the touch command palette modal.
    OpenPalette,
    /// Clear the active page's background image (`Editor::set_background(None)`).
    ClearBackground,
}

/// Computes the usable safe rectangle inside `viewport` after applying
/// sanitized `insets` (T2, ADR-T231-1).
#[must_use]
pub fn safe_rect(viewport: Vec2, insets: SafeInsets) -> Aabb {
    let _ = (viewport, insets);
    todo!("T231 behaviour: safe_rect")
}

/// Tests whether logical pointer `pos` hits the enlarged `48 dp × 48 dp` touch
/// area around any of the four selection corner `handles`, returning the
/// closest hit handle index and centre (T1, ADR-T231-1).
#[must_use]
pub fn hit_selection_handle(
    handles: &[Vec2; 4],
    pos: Vec2,
    metrics: TouchMetrics,
) -> Option<(usize, Vec2)> {
    let _ = (handles, pos, metrics);
    todo!("T231 behaviour: hit_selection_handle")
}

/// Computes physical-pixel Android system gesture exclusion rectangles for pen
/// writing bands and side-docked grip handles, capped at
/// [`MAX_EXCLUSION_HEIGHT_DP`] per vertical edge (T2, ADR-T231-1).
#[must_use]
pub fn system_gesture_exclusion_rects(
    viewport: Vec2,
    insets: SafeInsets,
    dpi_scale: f32,
    dock_edge: DockEdge,
    dock_rect: Option<Aabb>,
    pen_active: bool,
) -> Vec<GestureExclusionRect> {
    let _ = (
        viewport, insets, dpi_scale, dock_edge, dock_rect, pen_active,
    );
    todo!("T231 behaviour: system_gesture_exclusion_rects")
}

/// Snaps a dragged grip handle position `pos` to the nearest allowed
/// [`DockEdge`] inside `safe` (L2, ADR-T231-1).
#[must_use]
pub fn snap_dock_edge(pos: Vec2, safe: Aabb) -> DockEdge {
    let _ = (pos, safe);
    todo!("T231 behaviour: snap_dock_edge")
}

/// Lays out the floating tablet dock (or collapsed pill) strictly inside
/// [`safe_rect`] for the given viewport, insets, UI state, and editor state
/// (M1, L1, L2).
#[must_use]
pub fn layout_dock(
    viewport: Vec2,
    insets: SafeInsets,
    state: &TabletUiState,
    editor: &Editor,
) -> DockLayout {
    let _ = (viewport, insets, state, editor);
    todo!("T231 behaviour: layout_dock")
}

/// Lays out the active dock popover (`Style`, `Shapes`, `Zoom`, or `Pages`),
/// clamped strictly inside `dock.safe`, or returns `None` when no popover is
/// open or the dock is collapsed (M1, M4).
#[must_use]
pub fn layout_popover(
    dock: &DockLayout,
    state: &TabletUiState,
    editor: &Editor,
) -> Option<PopoverLayout> {
    let _ = (dock, state, editor);
    todo!("T231 behaviour: layout_popover")
}

/// Lays out the floating contextual selection bar near the selection's screen
/// bounds, avoiding `dock.frame` and clamping inside [`safe_rect`], or returns
/// `None` when selection is empty or a drag, text edit, or palette is active
/// (M2).
#[must_use]
pub fn layout_selection_bar(
    viewport: Vec2,
    insets: SafeInsets,
    dock: &DockLayout,
    state: &TabletUiState,
    editor: &Editor,
) -> Option<SelectionBarLayout> {
    let _ = (viewport, insets, dock, state, editor);
    todo!("T231 behaviour: layout_selection_bar")
}

/// Routes one [`InputEvent`] against the tablet floating dock, popovers,
/// contextual selection bar, and enlarged corner resize handles (T1, M1, M2,
/// M4, L2).
#[must_use]
pub fn route(
    viewport: Vec2,
    insets: SafeInsets,
    metrics: TouchMetrics,
    state: &mut TabletUiState,
    editor: &Editor,
    event: InputEvent,
) -> TabletRoute {
    let _ = (viewport, insets, metrics, state, editor, event);
    todo!("T231 behaviour: tablet_ui::route")
}

/// Draws the floating tablet dock, active popover, contextual selection bar,
/// and enlarged `18 dp` selection handles in the overlay pass (T1, M1, M2, M4).
pub fn draw<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    editor: &Editor,
    viewport: Vec2,
    insets: SafeInsets,
    metrics: TouchMetrics,
    state: &TabletUiState,
) {
    let _ = (ctx, editor, viewport, insets, metrics, state);
    todo!("T231 behaviour: tablet_ui::draw")
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::time::{Duration, Instant};

    use draw_sys::android::lifecycle::SafeInsets;

    use crate::core::background::BackgroundImage;
    use crate::core::command::{Axis, Command, Side, Tool};
    use crate::core::editor::{Editor, PAGE_COUNT};
    use crate::core::geom::{Aabb, Vec2, approx_eq};
    use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
    use crate::core::palette::{ColorId, PALETTE_LEN};
    use crate::shell::export::encode_png;

    fn assert_inside(inner: Aabb, outer: Aabb, label: &str) {
        assert!(
            inner.min.x >= outer.min.x - 1e-3
                && inner.min.y >= outer.min.y - 1e-3
                && inner.max.x <= outer.max.x + 1e-3
                && inner.max.y <= outer.max.y + 1e-3,
            "{label}: {inner:?} not inside {outer:?}"
        );
    }

    fn rects_disjoint(a: Aabb, b: Aabb) -> bool {
        a.max.x <= b.min.x + 1e-3
            || b.max.x <= a.min.x + 1e-3
            || a.max.y <= b.min.y + 1e-3
            || b.max.y <= a.min.y + 1e-3
    }

    fn editor_with_viewport(viewport: Vec2) -> Editor {
        let mut editor = Editor::new();
        editor.handle(InputEvent::Resize { size: viewport });
        editor
    }

    fn draw_selected_rect(editor: &mut Editor, a: Vec2, b: Vec2) {
        editor.apply(Command::SetTool(Tool::Rect));
        editor.handle(InputEvent::PointerDown {
            pos: a,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        });
        editor.handle(InputEvent::PointerMove {
            pos: b,
            mods: Modifiers::NONE,
        });
        editor.handle(InputEvent::PointerUp {
            pos: b,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        });
        editor.apply(Command::SetTool(Tool::Select));
        editor.apply(Command::SelectAll);
        assert!(!editor.selection().is_empty());
    }

    fn left_down(pos: Vec2) -> InputEvent {
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        }
    }

    fn left_move(pos: Vec2) -> InputEvent {
        InputEvent::PointerMove {
            pos,
            mods: Modifiers::NONE,
        }
    }

    fn left_up(pos: Vec2) -> InputEvent {
        InputEvent::PointerUp {
            pos,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        }
    }

    #[test]
    fn touch_metrics_scales_48dp_targets_and_sanitizes_invalid_dpi() {
        // Arrange / Act
        let hidpi = TouchMetrics::for_dpi(1.5);
        let zero = TouchMetrics::for_dpi(0.0);
        let neg = TouchMetrics::for_dpi(-2.0);
        let nan = TouchMetrics::for_dpi(f32::NAN);
        let inf = TouchMetrics::for_dpi(f32::INFINITY);

        // Assert
        assert!(approx_eq(hidpi.dpi_scale, 1.5, 1e-4));
        assert!(approx_eq(hidpi.min_target_dp, MIN_TARGET_DP, 1e-4));
        assert!(approx_eq(hidpi.min_gap_dp, MIN_GAP_DP, 1e-4));
        assert!(approx_eq(hidpi.handle_hit_dp, HANDLE_HIT_DP, 1e-4));
        assert!(approx_eq(hidpi.handle_visual_dp, HANDLE_VISUAL_DP, 1e-4));
        assert!(approx_eq(hidpi.to_physical_px(48.0), 72.0, 1e-3));
        assert!(approx_eq(hidpi.min_target_px(), 72.0, 1e-3));
        assert!(approx_eq(hidpi.to_physical_px(f32::NAN), 0.0, 1e-4));

        for invalid in [zero, neg, nan, inf] {
            assert!(approx_eq(invalid.dpi_scale, 1.0, 1e-4));
            assert!(approx_eq(invalid.min_target_px(), MIN_TARGET_DP, 1e-4));
        }
    }

    #[test]
    fn dock_and_popover_controls_meet_48dp_minimum_target_size() {
        // Arrange
        let insets = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 8.0,
            right: 8.0,
        };
        let viewports = [
            Vec2::new(1440.0, 900.0),
            Vec2::new(800.0, 1280.0),
            Vec2::new(540.0, 900.0),
        ];

        for viewport in viewports {
            let mut editor = editor_with_viewport(viewport);
            draw_selected_rect(
                &mut editor,
                Vec2::new(200.0, 320.0),
                Vec2::new(360.0, 440.0),
            );
            editor.apply(Command::SetTool(Tool::Grid));

            let mut state = TabletUiState::default();
            let dock = layout_dock(viewport, insets, &state, &editor);
            assert!(!dock.controls.is_empty());
            for (i, ctrl) in dock.controls.iter().enumerate() {
                assert!(ctrl.rect.width() >= MIN_TARGET_DP - 1e-3, "{ctrl:?}");
                assert!(ctrl.rect.height() >= MIN_TARGET_DP - 1e-3, "{ctrl:?}");
                for other in &dock.controls[i + 1..] {
                    assert!(
                        rects_disjoint(ctrl.rect, other.rect),
                        "dock controls overlap: {ctrl:?} vs {other:?}"
                    );
                }
            }

            for pop in [
                ActivePopover::Style,
                ActivePopover::Shapes,
                ActivePopover::Zoom,
                ActivePopover::Pages,
            ] {
                state.popover = pop;
                let popover = layout_popover(&dock, &state, &editor)
                    .unwrap_or_else(|| panic!("popover {pop:?} missing at {viewport:?}"));
                assert!(!popover.controls.is_empty());
                for (i, ctrl) in popover.controls.iter().enumerate() {
                    assert!(
                        ctrl.rect.width() >= MIN_TARGET_DP - 1e-3,
                        "{pop:?}: {ctrl:?}"
                    );
                    assert!(
                        ctrl.rect.height() >= MIN_TARGET_DP - 1e-3,
                        "{pop:?}: {ctrl:?}"
                    );
                    for other in &popover.controls[i + 1..] {
                        assert!(
                            rects_disjoint(ctrl.rect, other.rect),
                            "{pop:?} controls overlap: {ctrl:?} vs {other:?}"
                        );
                    }
                }
            }

            state.popover = ActivePopover::None;
            for sub in [
                SelectionSubPopover::None,
                SelectionSubPopover::Color,
                SelectionSubPopover::Overflow,
            ] {
                state.selection_popover = sub;
                let bar = layout_selection_bar(viewport, insets, &dock, &state, &editor)
                    .expect("selection bar visible");
                for ctrl in bar.controls.iter().chain(&bar.sub_controls) {
                    assert!(
                        ctrl.rect.width() >= MIN_TARGET_DP - 1e-3,
                        "{sub:?}: {ctrl:?}"
                    );
                    assert!(
                        ctrl.rect.height() >= MIN_TARGET_DP - 1e-3,
                        "{sub:?}: {ctrl:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn selection_handle_touch_hit_enlarges_48dp_area_and_snaps_to_center() {
        // Arrange
        let handles = [
            Vec2::new(100.0, 100.0),
            Vec2::new(300.0, 100.0),
            Vec2::new(300.0, 250.0),
            Vec2::new(100.0, 250.0),
        ];
        let metrics = TouchMetrics::for_dpi(1.5);

        // Act
        let hit_near_tr = hit_selection_handle(&handles, Vec2::new(320.0, 80.0), metrics);
        let miss_outside = hit_selection_handle(&handles, Vec2::new(326.0, 100.0), metrics);
        let nan_miss = hit_selection_handle(&handles, Vec2::new(f32::NAN, 100.0), metrics);

        // Tight overlapping handles: picks the closest corner center.
        let tight = [
            Vec2::new(100.0, 100.0),
            Vec2::new(120.0, 100.0),
            Vec2::new(120.0, 120.0),
            Vec2::new(100.0, 120.0),
        ];
        let closest = hit_selection_handle(&tight, Vec2::new(118.0, 117.0), metrics);

        // Assert
        assert_eq!(hit_near_tr, Some((1, handles[1])));
        assert_eq!(miss_outside, None);
        assert_eq!(nan_miss, None);
        assert_eq!(closest, Some((2, tight[2])));
    }

    #[test]
    fn safe_rect_clamps_insets_and_sanitizes_non_finite_values() {
        // Arrange / Act
        let normal = safe_rect(
            Vec2::new(1280.0, 800.0),
            SafeInsets {
                top: 24.0,
                bottom: 20.0,
                left: 12.0,
                right: 16.0,
            },
        );
        let dirty = safe_rect(
            Vec2::new(1000.0, 600.0),
            SafeInsets {
                top: -10.0,
                bottom: f32::NAN,
                left: f32::INFINITY,
                right: f32::NEG_INFINITY,
            },
        );
        let overlapping = safe_rect(
            Vec2::new(1000.0, 600.0),
            SafeInsets {
                top: 400.0,
                bottom: 400.0,
                left: 700.0,
                right: 700.0,
            },
        );
        let invalid_vp = safe_rect(Vec2::new(f32::NAN, -50.0), SafeInsets::default());

        // Assert
        assert!(normal.min.approx_eq(Vec2::new(12.0, 24.0), 1e-4));
        assert!(normal.max.approx_eq(Vec2::new(1264.0, 780.0), 1e-4));
        assert!(dirty.min.approx_eq(Vec2::ZERO, 1e-4));
        assert!(dirty.max.approx_eq(Vec2::new(1000.0, 600.0), 1e-4));
        assert!(overlapping.min.x <= overlapping.max.x);
        assert!(overlapping.min.y <= overlapping.max.y);
        assert!(overlapping.min.x >= 0.0 && overlapping.max.x <= 1000.0);
        assert!(overlapping.min.y >= 0.0 && overlapping.max.y <= 600.0);
        assert!(invalid_vp.min.approx_eq(Vec2::ZERO, 1e-4));
        assert!(invalid_vp.max.approx_eq(Vec2::ZERO, 1e-4));
    }

    #[test]
    fn all_tablet_ui_surfaces_stay_strictly_inside_safe_insets() {
        // Arrange
        let insets = SafeInsets {
            top: 48.0,
            bottom: 40.0,
            left: 36.0,
            right: 28.0,
        };
        let viewports = [
            Vec2::new(1440.0, 900.0),
            Vec2::new(800.0, 1280.0),
            Vec2::new(540.0, 900.0),
        ];

        for viewport in viewports {
            let safe = safe_rect(viewport, insets);
            let mut editor = editor_with_viewport(viewport);
            draw_selected_rect(
                &mut editor,
                Vec2::new(viewport.x - 100.0, 60.0),
                Vec2::new(viewport.x - 20.0, 140.0),
            );

            for edge in [DockEdge::Top, DockEdge::Left, DockEdge::Right] {
                let mut state = TabletUiState {
                    dock_edge: edge,
                    ..TabletUiState::default()
                };
                let dock = layout_dock(viewport, insets, &state, &editor);
                assert_inside(dock.frame, safe, "dock frame");
                for ctrl in &dock.controls {
                    assert_inside(ctrl.rect, safe, "dock control");
                }

                for pop in [
                    ActivePopover::Style,
                    ActivePopover::Shapes,
                    ActivePopover::Zoom,
                    ActivePopover::Pages,
                ] {
                    state.popover = pop;
                    let popover = layout_popover(&dock, &state, &editor).expect("popover");
                    assert_inside(popover.frame, safe, "popover frame");
                    for ctrl in &popover.controls {
                        assert_inside(ctrl.rect, safe, "popover control");
                    }
                }

                state.popover = ActivePopover::None;
                for sub in [
                    SelectionSubPopover::None,
                    SelectionSubPopover::Color,
                    SelectionSubPopover::Overflow,
                ] {
                    state.selection_popover = sub;
                    let bar = layout_selection_bar(viewport, insets, &dock, &state, &editor)
                        .expect("selection bar");
                    assert_inside(bar.frame, safe, "selection bar frame");
                    for ctrl in &bar.controls {
                        assert_inside(ctrl.rect, safe, "selection bar control");
                    }
                    if let Some(sub_frame) = bar.sub_frame {
                        assert_inside(sub_frame, safe, "selection sub-popover frame");
                    }
                    for ctrl in &bar.sub_controls {
                        assert_inside(ctrl.rect, safe, "selection sub-popover control");
                    }
                }
            }

            // Collapsed pill also stays inside safe_rect.
            editor.apply(Command::ToggleToolbar);
            let collapsed = layout_dock(viewport, insets, &TabletUiState::default(), &editor);
            assert!(collapsed.collapsed);
            assert_inside(collapsed.frame, safe, "collapsed pill");
        }
    }

    #[test]
    fn gesture_exclusion_rects_respect_200dp_per_edge_cap_and_scale_to_px() {
        // Arrange
        let viewport = Vec2::new(1280.0, 800.0);
        let insets = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 0.0,
            right: 0.0,
        };
        let dpi_scale = 1.5;
        let max_px_per_edge = (MAX_EXCLUSION_HEIGHT_DP * dpi_scale).round() as i32;
        let width_px = (viewport.x * dpi_scale).round() as i32;
        let height_px = (viewport.y * dpi_scale).round() as i32;

        let check_edge_caps = |rects: &[GestureExclusionRect]| {
            let mut left_height = 0_i32;
            let mut right_height = 0_i32;
            for r in rects {
                assert!(r.left >= 0 && r.right <= width_px, "{r:?}");
                assert!(r.top >= 0 && r.bottom <= height_px, "{r:?}");
                assert!(r.right > r.left && r.bottom > r.top, "{r:?}");
                if r.left == 0 {
                    left_height += r.bottom - r.top;
                }
                if r.right == width_px {
                    right_height += r.bottom - r.top;
                }
            }
            assert!(
                left_height <= max_px_per_edge,
                "left edge exclusion {left_height} > {max_px_per_edge}"
            );
            assert!(
                right_height <= max_px_per_edge,
                "right edge exclusion {right_height} > {max_px_per_edge}"
            );
        };

        // Act
        let idle_top =
            system_gesture_exclusion_rects(viewport, insets, dpi_scale, DockEdge::Top, None, false);
        let pen_top =
            system_gesture_exclusion_rects(viewport, insets, dpi_scale, DockEdge::Top, None, true);
        let left_dock_rect = Aabb::from_corners(Vec2::new(8.0, 40.0), Vec2::new(72.0, 740.0));
        let left_and_pen = system_gesture_exclusion_rects(
            viewport,
            insets,
            dpi_scale,
            DockEdge::Left,
            Some(left_dock_rect),
            true,
        );
        let right_dock_rect = Aabb::from_corners(Vec2::new(1208.0, 40.0), Vec2::new(1272.0, 740.0));
        let right_only = system_gesture_exclusion_rects(
            viewport,
            insets,
            dpi_scale,
            DockEdge::Right,
            Some(right_dock_rect),
            false,
        );

        // Assert
        assert!(idle_top.is_empty());
        assert!(!pen_top.is_empty());
        check_edge_caps(&pen_top);
        assert!(!left_and_pen.is_empty());
        check_edge_caps(&left_and_pen);
        assert!(!right_only.is_empty());
        assert!(right_only.iter().any(|r| r.right == width_px));
        check_edge_caps(&right_only);
    }

    #[test]
    fn dock_routes_tools_undo_redo_and_collapse_to_pill_toggle() {
        // Arrange
        let viewport = Vec2::new(1440.0, 900.0);
        let insets = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 0.0,
            right: 0.0,
        };
        let metrics = TouchMetrics::for_dpi(1.5);
        let mut editor = editor_with_viewport(viewport);
        let mut state = TabletUiState::default();
        let dock = layout_dock(viewport, insets, &state, &editor);

        let find = |kind: DockControlKind| -> Vec2 {
            dock.controls
                .iter()
                .find(|c| c.kind == kind)
                .unwrap_or_else(|| panic!("missing dock control {kind:?}"))
                .rect
                .center()
        };

        // Act / Assert
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(find(DockControlKind::Tool(Tool::Eraser)))
            ),
            TabletRoute::Apply(Command::SetTool(Tool::Eraser))
        );
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(find(DockControlKind::Undo))
            ),
            TabletRoute::Apply(Command::Undo)
        );
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(find(DockControlKind::Redo))
            ),
            TabletRoute::Apply(Command::Redo)
        );
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(find(DockControlKind::OpenPalette))
            ),
            TabletRoute::OpenPalette
        );
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(find(DockControlKind::ToggleCollapse))
            ),
            TabletRoute::Apply(Command::ToggleToolbar)
        );

        // Collapse the dock and confirm the floating pill expands it back.
        editor.apply(Command::ToggleToolbar);
        let collapsed = layout_dock(viewport, insets, &state, &editor);
        assert!(collapsed.collapsed);
        assert_eq!(collapsed.controls.len(), 1);
        assert_eq!(collapsed.controls[0].kind, DockControlKind::ToggleCollapse);
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(collapsed.controls[0].rect.center())
            ),
            TabletRoute::Apply(Command::ToggleToolbar)
        );
    }

    #[test]
    fn style_popover_routes_six_colours_width_smoothing_helpers_and_grid_steppers() {
        // Arrange
        let viewport = Vec2::new(1440.0, 900.0);
        let insets = SafeInsets::default();
        let metrics = TouchMetrics::for_dpi(1.0);
        let mut editor = editor_with_viewport(viewport);
        editor.apply(Command::SetTool(Tool::Grid));
        let mut state = TabletUiState::default();
        let dock = layout_dock(viewport, insets, &state, &editor);

        let style_trigger = dock
            .controls
            .iter()
            .find(|c| c.kind == DockControlKind::OpenPopover(ActivePopover::Style))
            .expect("Style popover trigger")
            .rect
            .center();

        // Act 1: open Style popover
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(style_trigger)
            ),
            TabletRoute::Redraw
        );
        assert_eq!(state.popover, ActivePopover::Style);

        let pop = layout_popover(&dock, &state, &editor).expect("Style popover");
        let color_controls: Vec<ColorId> = pop
            .controls
            .iter()
            .filter_map(|c| match c.kind {
                DockControlKind::ColorDot(id) => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(color_controls.len(), PALETTE_LEN);

        // Act 2: route every Style control
        let cases = [
            (
                DockControlKind::ColorDot(ColorId::new(2).expect("color 2")),
                Command::SetColor(ColorId::new(2).expect("color 2")),
            ),
            (DockControlKind::WidthDown, Command::WidthDown),
            (DockControlKind::WidthUp, Command::WidthUp),
            (DockControlKind::CycleSmoothing, Command::CycleSmoothing),
            (DockControlKind::SmartSnap, Command::ToggleSmartSnap),
            (DockControlKind::GridSnap, Command::ToggleGridSnap),
            (DockControlKind::Numbering, Command::ToggleNumbering),
            (DockControlKind::GridCols(-1), Command::GridCols(-1)),
            (DockControlKind::GridCols(1), Command::GridCols(1)),
            (DockControlKind::GridRows(-1), Command::GridRows(-1)),
            (DockControlKind::GridRows(1), Command::GridRows(1)),
        ];

        for (kind, expected_cmd) in cases {
            state.popover = ActivePopover::Style;
            let pos = pop
                .controls
                .iter()
                .find(|c| c.kind == kind)
                .unwrap_or_else(|| panic!("missing Style control {kind:?}"))
                .rect
                .center();
            assert_eq!(
                route(
                    viewport,
                    insets,
                    metrics,
                    &mut state,
                    &editor,
                    left_down(pos)
                ),
                TabletRoute::Apply(expected_cmd),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn zoom_popover_routes_reset_fit_and_minimap_toggle() {
        // Arrange
        let viewport = Vec2::new(1440.0, 900.0);
        let insets = SafeInsets::default();
        let metrics = TouchMetrics::for_dpi(1.0);
        let editor = editor_with_viewport(viewport);
        let mut state = TabletUiState::default();
        let dock = layout_dock(viewport, insets, &state, &editor);

        let zoom_btn = dock
            .controls
            .iter()
            .find(|c| c.kind == DockControlKind::OpenPopover(ActivePopover::Zoom))
            .expect("Zoom popover button")
            .rect
            .center();

        // Act
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(zoom_btn)
            ),
            TabletRoute::Redraw
        );
        assert_eq!(state.popover, ActivePopover::Zoom);

        let pop = layout_popover(&dock, &state, &editor).expect("Zoom popover");
        let find = |kind: DockControlKind| -> Vec2 {
            pop.controls
                .iter()
                .find(|c| c.kind == kind)
                .unwrap_or_else(|| panic!("missing Zoom control {kind:?}"))
                .rect
                .center()
        };

        // Assert
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(find(DockControlKind::ResetView))
            ),
            TabletRoute::Apply(Command::ResetView)
        );
        state.popover = ActivePopover::Zoom;
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(find(DockControlKind::FitView))
            ),
            TabletRoute::Apply(Command::FitView)
        );
        state.popover = ActivePopover::Zoom;
        assert!(!state.minimap_pinned);
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(find(DockControlKind::ToggleMinimap))
            ),
            TabletRoute::Redraw
        );
        assert!(state.minimap_pinned);
    }

    #[test]
    fn selection_bar_floats_near_bounds_clamped_inside_safe_insets_and_avoids_dock() {
        // Arrange
        let viewport = Vec2::new(1280.0, 800.0);
        let insets = SafeInsets {
            top: 24.0,
            bottom: 20.0,
            left: 16.0,
            right: 16.0,
        };
        let safe = safe_rect(viewport, insets);
        let state = TabletUiState::default();

        // Case 1: centred shape -> bar floats above selection, avoiding top dock
        let mut mid_editor = editor_with_viewport(viewport);
        draw_selected_rect(
            &mut mid_editor,
            Vec2::new(420.0, 340.0),
            Vec2::new(620.0, 480.0),
        );
        let mid_dock = layout_dock(viewport, insets, &state, &mid_editor);
        let mid_bar = layout_selection_bar(viewport, insets, &mid_dock, &state, &mid_editor)
            .expect("mid selection bar");
        assert!(mid_bar.frame.max.y <= 340.0 + 1e-3);
        assert!(rects_disjoint(mid_bar.frame, mid_dock.frame));
        assert_inside(mid_bar.frame, safe, "mid selection bar");

        // Case 2: shape near top dock -> bar flips below selection
        let mut top_editor = editor_with_viewport(viewport);
        draw_selected_rect(
            &mut top_editor,
            Vec2::new(420.0, 80.0),
            Vec2::new(620.0, 140.0),
        );
        let top_dock = layout_dock(viewport, insets, &state, &top_editor);
        let top_bar = layout_selection_bar(viewport, insets, &top_dock, &state, &top_editor)
            .expect("top selection bar");
        assert!(top_bar.frame.min.y >= 140.0 - 1e-3);
        assert!(rects_disjoint(top_bar.frame, top_dock.frame));
        assert_inside(top_bar.frame, safe, "top selection bar");

        // Case 3: shape near right edge -> bar clamps inside safe_rect
        let mut edge_editor = editor_with_viewport(viewport);
        draw_selected_rect(
            &mut edge_editor,
            Vec2::new(1180.0, 340.0),
            Vec2::new(1260.0, 440.0),
        );
        let edge_dock = layout_dock(viewport, insets, &state, &edge_editor);
        let edge_bar = layout_selection_bar(viewport, insets, &edge_dock, &state, &edge_editor)
            .expect("edge selection bar");
        assert_inside(edge_bar.frame, safe, "edge selection bar");
    }

    #[test]
    fn selection_bar_routes_duplicate_copy_cut_colour_lock_delete_and_overflow() {
        // Arrange
        let viewport = Vec2::new(1280.0, 800.0);
        let insets = SafeInsets::default();
        let metrics = TouchMetrics::for_dpi(1.0);
        let mut editor = editor_with_viewport(viewport);
        draw_selected_rect(
            &mut editor,
            Vec2::new(400.0, 360.0),
            Vec2::new(620.0, 500.0),
        );
        let mut state = TabletUiState::default();
        let dock = layout_dock(viewport, insets, &state, &editor);
        let bar =
            layout_selection_bar(viewport, insets, &dock, &state, &editor).expect("selection bar");

        let find_primary = |kind: SelectionControlKind| -> Vec2 {
            bar.controls
                .iter()
                .find(|c| c.kind == kind)
                .unwrap_or_else(|| panic!("missing selection bar control {kind:?}"))
                .rect
                .center()
        };

        // Act / Assert: primary buttons
        for (kind, expected) in [
            (SelectionControlKind::Duplicate, Command::Duplicate),
            (SelectionControlKind::Copy, Command::Copy),
            (SelectionControlKind::Cut, Command::Cut),
            (SelectionControlKind::Lock, Command::LockSelection),
            (SelectionControlKind::Delete, Command::DeleteSelection),
        ] {
            assert_eq!(
                route(
                    viewport,
                    insets,
                    metrics,
                    &mut state,
                    &editor,
                    left_down(find_primary(kind))
                ),
                TabletRoute::Apply(expected),
                "{kind:?}"
            );
        }

        // Act / Assert: Colour sub-popover
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(find_primary(SelectionControlKind::ToggleColor))
            ),
            TabletRoute::Redraw
        );
        assert_eq!(state.selection_popover, SelectionSubPopover::Color);
        let color_bar = layout_selection_bar(viewport, insets, &dock, &state, &editor)
            .expect("selection bar with color popover");
        let swatches: Vec<_> = color_bar
            .sub_controls
            .iter()
            .filter(|c| matches!(c.kind, SelectionControlKind::Color(_)))
            .collect();
        assert_eq!(swatches.len(), PALETTE_LEN);
        let c3 = ColorId::new(3).expect("color 3");
        let swatch_pos = color_bar
            .sub_controls
            .iter()
            .find(|c| c.kind == SelectionControlKind::Color(c3))
            .expect("color 3 swatch")
            .rect
            .center();
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(swatch_pos)
            ),
            TabletRoute::Apply(Command::SetColor(c3))
        );

        // Act / Assert: Overflow sub-popover
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(find_primary(SelectionControlKind::ToggleOverflow))
            ),
            TabletRoute::Redraw
        );
        assert_eq!(state.selection_popover, SelectionSubPopover::Overflow);
        let overflow_bar = layout_selection_bar(viewport, insets, &dock, &state, &editor)
            .expect("selection bar with overflow");
        let overflow_cases = [
            (SelectionControlKind::Paste, Command::Paste),
            (SelectionControlKind::SelectAll, Command::SelectAll),
            (SelectionControlKind::Raise, Command::RaiseSelection),
            (SelectionControlKind::Lower, Command::LowerSelection),
            (SelectionControlKind::ToTop, Command::SelectionToTop),
            (SelectionControlKind::ToBottom, Command::SelectionToBottom),
            (
                SelectionControlKind::Align(Side::Left),
                Command::Align(Side::Left),
            ),
            (
                SelectionControlKind::Align(Side::Right),
                Command::Align(Side::Right),
            ),
            (
                SelectionControlKind::Align(Side::Top),
                Command::Align(Side::Top),
            ),
            (
                SelectionControlKind::Align(Side::Bottom),
                Command::Align(Side::Bottom),
            ),
            (
                SelectionControlKind::Distribute(Axis::Horizontal),
                Command::Distribute(Axis::Horizontal),
            ),
            (
                SelectionControlKind::Distribute(Axis::Vertical),
                Command::Distribute(Axis::Vertical),
            ),
        ];
        for (kind, expected) in overflow_cases {
            state.selection_popover = SelectionSubPopover::Overflow;
            let pos = overflow_bar
                .sub_controls
                .iter()
                .find(|c| c.kind == kind)
                .unwrap_or_else(|| panic!("missing overflow control {kind:?}"))
                .rect
                .center();
            assert_eq!(
                route(
                    viewport,
                    insets,
                    metrics,
                    &mut state,
                    &editor,
                    left_down(pos)
                ),
                TabletRoute::Apply(expected),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn selection_bar_hidden_when_selection_empty_or_drag_active() {
        // Arrange
        let viewport = Vec2::new(1280.0, 800.0);
        let insets = SafeInsets::default();
        let state = TabletUiState::default();

        // Empty selection -> None
        let mut editor = editor_with_viewport(viewport);
        let dock = layout_dock(viewport, insets, &state, &editor);
        assert!(layout_selection_bar(viewport, insets, &dock, &state, &editor).is_none());

        // Active gesture while selection exists -> None
        draw_selected_rect(
            &mut editor,
            Vec2::new(300.0, 300.0),
            Vec2::new(500.0, 420.0),
        );
        assert!(layout_selection_bar(viewport, insets, &dock, &state, &editor).is_some());
        editor.handle(left_down(Vec2::new(400.0, 360.0)));
        assert!(editor.active_gesture().is_some());
        assert!(layout_selection_bar(viewport, insets, &dock, &state, &editor).is_none());
        editor.apply(Command::Cancel);

        // Open command palette -> None
        draw_selected_rect(
            &mut editor,
            Vec2::new(300.0, 300.0),
            Vec2::new(500.0, 420.0),
        );
        editor.handle(InputEvent::KeyDown {
            key: Key::P,
            mods: Modifiers {
                shift: true,
                ctrl: true,
                alt: false,
            },
        });
        assert!(editor.palette().is_some());
        assert!(layout_selection_bar(viewport, insets, &dock, &state, &editor).is_none());
        editor.handle(InputEvent::KeyDown {
            key: Key::Escape,
            mods: Modifiers::NONE,
        });

        // Open text edit -> None
        editor.apply(Command::SetTool(Tool::Text));
        editor.handle(left_down(Vec2::new(200.0, 250.0)));
        assert!(editor.text_edit().is_some());
        assert!(layout_selection_bar(viewport, insets, &dock, &state, &editor).is_none());
    }

    #[test]
    fn page_pill_steps_pages_and_opens_drawer_with_current_used_empty_tiles() {
        // Arrange
        let viewport = Vec2::new(1440.0, 900.0);
        let insets = SafeInsets::default();
        let metrics = TouchMetrics::for_dpi(1.0);
        let mut editor = editor_with_viewport(viewport);
        draw_selected_rect(
            &mut editor,
            Vec2::new(200.0, 200.0),
            Vec2::new(300.0, 300.0),
        );
        editor.apply(Command::GoToPage(2));
        let mut state = TabletUiState::default();
        let dock = layout_dock(viewport, insets, &state, &editor);

        let prev_pos = dock
            .controls
            .iter()
            .find(|c| c.kind == DockControlKind::PagePrev)
            .expect("PagePrev button")
            .rect
            .center();
        let next_pos = dock
            .controls
            .iter()
            .find(|c| c.kind == DockControlKind::PageNext)
            .expect("PageNext button")
            .rect
            .center();
        let pill_pos = dock
            .controls
            .iter()
            .find(|c| c.kind == DockControlKind::OpenPopover(ActivePopover::Pages))
            .expect("Page pill button")
            .rect
            .center();

        // Act / Assert: step buttons
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(prev_pos)
            ),
            TabletRoute::Apply(Command::GoToPage(1))
        );
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(next_pos)
            ),
            TabletRoute::Apply(Command::GoToPage(3))
        );

        // Open drawer
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(pill_pos)
            ),
            TabletRoute::Redraw
        );
        let pop = layout_popover(&dock, &state, &editor).expect("Pages popover");
        let drawer = pop.page_drawer.as_ref().expect("PageDrawerLayout");
        assert_eq!(drawer.tiles.len(), PAGE_COUNT);
        assert_eq!(drawer.tiles[0].state, PageTileState::Used);
        assert_eq!(drawer.tiles[1].state, PageTileState::Empty);
        assert_eq!(drawer.tiles[2].state, PageTileState::Current);
        for tile in &drawer.tiles {
            assert!(tile.rect.width() >= MIN_TARGET_DP - 1e-3);
            assert!(tile.rect.height() >= MIN_TARGET_DP - 1e-3);
        }

        // Tap tile 4 -> GoToPage(4)
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(drawer.tiles[4].rect.center())
            ),
            TabletRoute::Apply(Command::GoToPage(4))
        );
    }

    #[test]
    fn page_drawer_wires_background_image_metadata_and_clear_action() {
        // Arrange
        let viewport = Vec2::new(1440.0, 900.0);
        let insets = SafeInsets::default();
        let metrics = TouchMetrics::for_dpi(1.0);
        let mut editor = editor_with_viewport(viewport);
        let mut state = TabletUiState {
            popover: ActivePopover::Pages,
            ..TabletUiState::default()
        };
        let dock = layout_dock(viewport, insets, &state, &editor);

        // Act 1: no background
        let empty_pop = layout_popover(&dock, &state, &editor).expect("Pages popover");
        let empty_drawer = empty_pop.page_drawer.as_ref().expect("drawer");
        assert_eq!(empty_drawer.background, None);
        assert!(
            !empty_drawer
                .controls
                .iter()
                .any(|c| c.kind == DockControlKind::ClearBackground)
        );
        assert!(
            empty_drawer
                .controls
                .iter()
                .any(|c| c.kind == DockControlKind::GridSnap)
        );

        // Act 2: load a 64x32 locked PNG background
        let rgba = vec![200u8; 64 * 32 * 4];
        let png = encode_png(64, 32, &rgba).expect("encode test png");
        let bg = BackgroundImage::from_png(png, Vec2::ZERO, 1.0).expect("decode background");
        editor.load_background(bg);

        let summary = BackgroundSummary::from_image(editor.background());
        let loaded_pop = layout_popover(&dock, &state, &editor).expect("Pages popover");
        let loaded_drawer = loaded_pop.page_drawer.as_ref().expect("drawer");
        let clear_btn = loaded_drawer
            .controls
            .iter()
            .find(|c| c.kind == DockControlKind::ClearBackground)
            .expect("ClearBackground button");

        // Assert
        assert_eq!(
            summary,
            Some(BackgroundSummary {
                width: 64,
                height: 32,
                locked: true,
            })
        );
        assert_eq!(loaded_drawer.background, summary);
        assert!(clear_btn.rect.width() >= MIN_TARGET_DP - 1e-3);
        assert!(clear_btn.rect.height() >= MIN_TARGET_DP - 1e-3);
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(clear_btn.rect.center())
            ),
            TabletRoute::ClearBackground
        );
    }

    #[test]
    fn size_class_reflows_expanded_1440x900_medium_800x1280_and_compact_540x900_inside_safe_insets()
    {
        // Arrange
        assert_eq!(SizeClass::from_width_dp(1440.0), SizeClass::Expanded);
        assert_eq!(SizeClass::from_width_dp(840.0), SizeClass::Expanded);
        assert_eq!(SizeClass::from_width_dp(800.0), SizeClass::Medium);
        assert_eq!(SizeClass::from_width_dp(600.0), SizeClass::Medium);
        assert_eq!(SizeClass::from_width_dp(540.0), SizeClass::Compact);
        assert_eq!(SizeClass::from_width_dp(0.0), SizeClass::Compact);
        assert_eq!(SizeClass::from_width_dp(-20.0), SizeClass::Compact);
        assert_eq!(SizeClass::from_width_dp(f32::NAN), SizeClass::Compact);

        let insets = SafeInsets {
            top: 28.0,
            bottom: 20.0,
            left: 12.0,
            right: 12.0,
        };
        let state = TabletUiState::default();

        // Act
        let exp_vp = Vec2::new(1440.0, 900.0);
        let med_vp = Vec2::new(800.0, 1280.0);
        let cmp_vp = Vec2::new(540.0, 900.0);

        let exp = layout_dock(exp_vp, insets, &state, &editor_with_viewport(exp_vp));
        let med = layout_dock(med_vp, insets, &state, &editor_with_viewport(med_vp));
        let cmp = layout_dock(cmp_vp, insets, &state, &editor_with_viewport(cmp_vp));

        // Assert
        assert_eq!(exp.size_class, SizeClass::Expanded);
        assert_eq!(med.size_class, SizeClass::Medium);
        assert_eq!(cmp.size_class, SizeClass::Compact);

        assert_inside(exp.frame, safe_rect(exp_vp, insets), "Expanded dock");
        assert_inside(med.frame, safe_rect(med_vp, insets), "Medium dock");
        assert_inside(cmp.frame, safe_rect(cmp_vp, insets), "Compact dock");

        // Expanded exposes direct geometric tools (e.g. Rect, Line).
        assert!(
            exp.controls
                .iter()
                .any(|c| c.kind == DockControlKind::Tool(Tool::Rect))
        );
        // Medium folds geometric tools into Shapes popover and caps inline colours at 3.
        assert!(
            med.controls
                .iter()
                .any(|c| c.kind == DockControlKind::OpenPopover(ActivePopover::Shapes))
        );
        let med_colors = med
            .controls
            .iter()
            .filter(|c| matches!(c.kind, DockControlKind::ColorDot(_)))
            .count();
        assert!(med_colors <= 3);
        // Compact keeps a minimal floating bar (5 primary targets + collapse pill).
        assert!(
            cmp.controls.len() <= 6,
            "compact controls: {:?}",
            cmp.controls
        );
        assert!(
            cmp.controls
                .iter()
                .any(|c| c.kind == DockControlKind::OpenPalette)
        );
        assert!(
            cmp.controls
                .iter()
                .any(|c| c.kind == DockControlKind::ToggleCollapse)
        );
    }

    #[test]
    fn dock_edge_moves_between_top_left_right_via_menu_and_grip_drag() {
        // Arrange
        let viewport = Vec2::new(1280.0, 800.0);
        let insets = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 12.0,
            right: 12.0,
        };
        let safe = safe_rect(viewport, insets);
        let metrics = TouchMetrics::for_dpi(1.0);
        let editor = editor_with_viewport(viewport);

        // Act 1: snap_dock_edge picks nearest edge
        assert_eq!(snap_dock_edge(Vec2::new(640.0, 40.0), safe), DockEdge::Top);
        assert_eq!(snap_dock_edge(Vec2::new(30.0, 400.0), safe), DockEdge::Left);
        assert_eq!(
            snap_dock_edge(Vec2::new(1250.0, 400.0), safe),
            DockEdge::Right
        );
        assert_eq!(
            snap_dock_edge(Vec2::new(f32::NAN, 40.0), safe),
            DockEdge::Top
        );

        // Act 2: orientations for Top, Left, Right
        let top_dock = layout_dock(viewport, insets, &TabletUiState::default(), &editor);
        let left_dock = layout_dock(
            viewport,
            insets,
            &TabletUiState {
                dock_edge: DockEdge::Left,
                ..TabletUiState::default()
            },
            &editor,
        );
        let right_dock = layout_dock(
            viewport,
            insets,
            &TabletUiState {
                dock_edge: DockEdge::Right,
                ..TabletUiState::default()
            },
            &editor,
        );
        assert!(top_dock.frame.width() > top_dock.frame.height());
        assert!(left_dock.frame.height() > left_dock.frame.width());
        assert!(right_dock.frame.height() > right_dock.frame.width());
        assert!(left_dock.frame.center().x < safe.center().x);
        assert!(right_dock.frame.center().x > safe.center().x);

        // Act 3: drag grip handle from Top to Right edge
        let mut state = TabletUiState::default();
        let grip = top_dock
            .controls
            .iter()
            .find(|c| c.kind == DockControlKind::Grip)
            .expect("Grip control")
            .rect
            .center();
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(grip)
            ),
            TabletRoute::Redraw
        );
        assert!(state.dragging_grip);
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_move(Vec2::new(1240.0, 400.0))
            ),
            TabletRoute::Redraw
        );
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_up(Vec2::new(1240.0, 400.0))
            ),
            TabletRoute::Redraw
        );
        assert!(!state.dragging_grip);
        assert_eq!(state.dock_edge, DockEdge::Right);
    }

    #[test]
    fn handedness_mirrors_dock_controls_and_collapsed_pill_anchor() {
        // Arrange
        let viewport = Vec2::new(1440.0, 900.0);
        let insets = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 16.0,
            right: 16.0,
        };
        let safe = safe_rect(viewport, insets);
        let mut editor = editor_with_viewport(viewport);

        let right_state = TabletUiState {
            handedness: Handedness::RightHanded,
            ..TabletUiState::default()
        };
        let left_state = TabletUiState {
            handedness: Handedness::LeftHanded,
            ..TabletUiState::default()
        };

        // Act 1: expanded dock control order mirrors horizontally
        let right_dock = layout_dock(viewport, insets, &right_state, &editor);
        let left_dock = layout_dock(viewport, insets, &left_state, &editor);
        let pen_x = |d: &DockLayout| {
            d.controls
                .iter()
                .find(|c| c.kind == DockControlKind::Tool(Tool::Pen))
                .expect("Pen")
                .rect
                .center()
                .x
        };
        let palette_x = |d: &DockLayout| {
            d.controls
                .iter()
                .find(|c| c.kind == DockControlKind::OpenPalette)
                .expect("OpenPalette")
                .rect
                .center()
                .x
        };

        // Assert 1: Pen and Palette swap sides
        assert!(pen_x(&right_dock) < palette_x(&right_dock));
        assert!(pen_x(&left_dock) > palette_x(&left_dock));

        // Act 2: collapsed pill anchor mirrors across safe_rect centre
        editor.apply(Command::ToggleToolbar);
        let right_pill = layout_dock(viewport, insets, &right_state, &editor);
        let left_pill = layout_dock(viewport, insets, &left_state, &editor);
        let right_side = right_pill.frame.center().x - safe.center().x;
        let left_side = left_pill.frame.center().x - safe.center().x;
        assert!(
            right_side * left_side < 0.0,
            "expected collapsed pill to mirror across center: right={:?}, left={:?}",
            right_pill.frame,
            left_pill.frame
        );
    }

    #[test]
    fn tablet_ui_uses_no_macroquad_draw_calls_and_overlay_layout_is_fast() {
        // Arrange: check code before `#[cfg(test)]` for forbidden macroquad calls.
        let code = |source: &'static str| source.split("#[cfg(test)]").next().unwrap_or("");
        let files = [
            ("tablet_ui.rs", code(include_str!("tablet_ui.rs"))),
            (
                "command_palette.rs",
                code(include_str!("command_palette.rs")),
            ),
        ];
        let forbidden = [
            "draw_rectangle(",
            "draw_triangle(",
            "draw_line(",
            "draw_mesh(",
            "draw_texture_ex(",
        ];
        for (name, source) in files {
            for call in forbidden {
                assert!(!source.contains(call), "{name} uses {call}");
            }
        }

        // Act: benchmark 100 full layout cycles against the 2 ms overlay budget.
        let viewport = Vec2::new(1440.0, 900.0);
        let insets = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 12.0,
            right: 12.0,
        };
        let mut editor = editor_with_viewport(viewport);
        draw_selected_rect(
            &mut editor,
            Vec2::new(300.0, 300.0),
            Vec2::new(500.0, 440.0),
        );
        let state = TabletUiState {
            popover: ActivePopover::Style,
            selection_popover: SelectionSubPopover::Overflow,
            ..TabletUiState::default()
        };

        let start = Instant::now();
        for _ in 0..100 {
            let dock = layout_dock(viewport, insets, &state, &editor);
            let _ = layout_popover(&dock, &state, &editor);
            let _ = layout_selection_bar(viewport, insets, &dock, &state, &editor);
        }
        let elapsed = start.elapsed();

        // Assert: 100 cycles < 200 ms (< 2 ms per cycle even in debug builds).
        assert!(
            elapsed < Duration::from_millis(200),
            "100 tablet UI layout cycles took {elapsed:?}"
        );
    }
}
