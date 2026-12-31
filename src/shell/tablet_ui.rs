//! Adaptive tablet touch interface: floating dock, style/shapes/zoom popovers,
//! page buttons, contextual selection bar, safe-area clamping, and
//! system gesture exclusion rects (T231, ADR-T231-1).

use draw_gfx::gpu::{Color, Gpu};
use draw_sys::android::lifecycle::SafeInsets;

use crate::core::command::{Axis, Command, PageAction, Side, Tool};
use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
use crate::core::palette::{ColorId, PALETTE_LEN, palette};
use crate::core::shape::Shape;
use crate::core::smoothing::SmoothingLevel;
use crate::core::tools::text::TextEnd;
use crate::shell::drawing_menu::{self, DrawingMenuAction, OpenDrawing, SaveState};
use crate::shell::drawings_screen;
use crate::shell::export_menu::{
    ExportControl, ExportDestination, ExportFormat, ExportMenu, ExportRequest, ExportWhat,
    control_label,
};
use crate::shell::image_edit;
use crate::shell::insert_menu::{self, InsertItem, PasteKind};
use crate::shell::message::{Message, MessageKind, MessageTap};
use crate::shell::render::{hex_color, hex_color_alpha, rgba_color};
use crate::shell::render_ctx::RenderCtx;
use crate::shell::text_selection::{self, TextTouch};
use crate::shell::tool_options;
use crate::shell::ui_shapes::Icon;
use crate::shell::{ui_shapes, ui_text};
use crate::theme;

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

/// Narrowest dock button that still shows the name of the drawing (T248).
pub const NAME_MIN_DP: f32 = 96.0;

/// Widest name button in landscape (T248).
pub const NAME_MAX_LANDSCAPE_DP: f32 = 220.0;

/// Widest name button in portrait (T248).
pub const NAME_MAX_PORTRAIT_DP: f32 = 160.0;

/// Text size of the name in the dock (T248).
const NAME_TEXT_PX: u16 = 16;
/// Room before the icon of a drawing menu row, and after it.
const MENU_ROW_INSET_DP: f32 = 12.0;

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
        let dpi_scale = if dpi_scale.is_finite() && dpi_scale > 0.0 {
            dpi_scale
        } else {
            1.0
        };
        Self {
            dpi_scale,
            min_target_dp: MIN_TARGET_DP,
            min_gap_dp: MIN_GAP_DP,
            handle_hit_dp: HANDLE_HIT_DP,
            handle_visual_dp: HANDLE_VISUAL_DP,
        }
    }

    /// Converts a length in density-independent pixels `dp` to physical pixels.
    /// Non-finite inputs return `0.0`.
    #[must_use]
    pub fn to_physical_px(self, dp: f32) -> f32 {
        if dp.is_finite() {
            dp * self.dpi_scale
        } else {
            0.0
        }
    }

    /// Returns the minimum `48 dp` target size in physical pixels.
    #[must_use]
    pub fn min_target_px(self) -> f32 {
        self.to_physical_px(self.min_target_dp)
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
        if !width_dp.is_finite() || width_dp < 600.0 {
            Self::Compact
        } else if width_dp < 840.0 {
            Self::Medium
        } else {
            Self::Expanded
        }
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
    /// The export panel (T244).
    Export,
    /// The menu on the name of the drawing (T248).
    Drawing,
    /// The insert menu (T259).
    Insert,
    /// The options of the pen (T262).
    Pen,
    /// The options of the eraser (T262).
    Eraser,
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
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent flags of the interface, none of them a state of another"
)]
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
    /// Height the soft keyboard covers in logical dp, rounded up (T236).
    pub ime_bottom_dp: u16,
    /// Whether the `αβ` popover of the TeX accessory bar is open (T236).
    pub tex_symbols_open: bool,
    /// The choices of the export panel (T244).
    pub export: ExportMenu,
    /// The shape tool used last, shown on the Shapes button (T244).
    pub last_shape: Option<Tool>,
    /// Whether the open drawing could not be written (T248).
    pub save_failed: bool,
    /// The clip as it was when Insert opened (T261).
    pub clip: Option<draw_sys::android::clipboard::ClipInfo>,
    /// The stamp of the clip at the last copy of shapes (T261).
    pub copied_stamp: Option<i64>,
    /// The stamp of the last clip that draw wrote from an open text (T279).
    pub text_stamp: Option<i64>,
    /// Whether rectangles and ellipses keep their proportions (T262).
    pub keep_proportions: bool,
    /// The handles and the bar of the open text (T282).
    pub text: TextTouch,
}

impl TabletUiState {
    /// What *Paste* of the insert menu gives, from the remembered clip (T261).
    fn paste_kind(&self, editor: &Editor) -> PasteKind {
        self.paste_kind_of(self.clip, editor)
    }

    /// What *Paste* gives when the clipboard holds `clip`.
    #[must_use]
    pub fn paste_kind_of(
        &self,
        clip: Option<draw_sys::android::clipboard::ClipInfo>,
        editor: &Editor,
    ) -> PasteKind {
        // Android labels every text of draw as its own, so the clip written
        // from an open text must not count as the copied shapes (ADR-T279-1).
        let clip = clip.map(|mut clip| {
            clip.own &= Some(clip.stamp) != self.text_stamp;
            clip
        });
        insert_menu::paste_kind(clip, editor.has_copied(), self.copied_stamp)
    }
}

/// The text drawn in the name button: `None` under [`NAME_MIN_DP`], else the
/// name cut to the width of the button (T248).
fn dock_name(name: &str, rect: Aabb) -> Option<String> {
    // 12 dp of room at each side of the text.
    (rect.width() >= NAME_MIN_DP)
        .then(|| drawings_screen::cut(name, NAME_TEXT_PX, rect.width() - 24.0))
}

/// The width of the name button on the top edge: what the chosen list leaves,
/// `spare`, up to the cap of the size class (T248).
fn name_width(size_class: SizeClass, spare: f32) -> f32 {
    let cap = if size_class == SizeClass::Expanded {
        NAME_MAX_LANDSCAPE_DP
    } else {
        NAME_MAX_PORTRAIT_DP
    };
    let wide = (MIN_TARGET_DP + spare).min(cap);
    if wide < NAME_MIN_DP {
        MIN_TARGET_DP
    } else {
        wide
    }
}

/// The controls of a dock that has `avail_span` along its edge, in the order
/// they are laid out, and the width of the name button.
fn dock_kinds(
    size_class: SizeClass,
    horizontal: bool,
    avail_span: f32,
    state: &TabletUiState,
    editor: &Editor,
) -> (Vec<DockControlKind>, f32) {
    let full_kinds = expanded_dock_kinds(shape_button_tool(state, editor));
    let med_kinds = medium_dock_kinds(editor);
    let cmp_kinds = compact_dock_kinds();

    let min_span_for = |count: usize| -> f32 {
        count as f32 * MIN_TARGET_DP + count.saturating_sub(1) as f32 * MIN_GAP_DP
    };

    let mut kinds = if size_class == SizeClass::Expanded
        && horizontal
        && avail_span >= min_span_for(full_kinds.len())
    {
        full_kinds
    } else if size_class != SizeClass::Compact && avail_span >= min_span_for(med_kinds.len()) {
        med_kinds
    } else {
        cmp_kinds
    };

    // The Compact list, the shortest one, shows only the icon of the name, as
    // does a side dock.
    let compact = kinds.len() == compact_dock_kinds().len();
    let name_width = if compact || !horizontal {
        MIN_TARGET_DP
    } else {
        name_width(size_class, avail_span - min_span_for(kinds.len()))
    };

    // If the safe area is extremely cramped, trim intermediate controls while
    // keeping at least the name and ToggleCollapse.
    while kinds.len() > 1 && (kinds.len() as f32 * MIN_TARGET_DP) > avail_span {
        // The `+` goes before the tools (T259).
        let other = kinds
            .iter()
            .position(|&kind| kind == INSERT_KIND)
            .or_else(|| kinds.iter().position(|&kind| kind != NAME_KIND));
        let index = if kinds.len() > 2 { other } else { None };
        kinds.remove(index.unwrap_or(0));
    }

    if state.handedness == Handedness::LeftHanded {
        kinds.reverse();
    }
    (kinds, name_width)
}

/// The `+`, which opens the insert menu (T259).
const INSERT_KIND: DockControlKind = DockControlKind::OpenPopover(ActivePopover::Insert);

/// The name button, which opens the drawing menu.
const NAME_KIND: DockControlKind = DockControlKind::OpenPopover(ActivePopover::Drawing);

/// The tool on the Shapes button: the one in use when it is a shape, else the
/// last shape used, else Line (T244).
#[must_use]
pub fn shape_button_tool(state: &TabletUiState, editor: &Editor) -> Tool {
    let tool = editor.tool();
    if is_shape_tool(tool) {
        tool
    } else {
        state.last_shape.unwrap_or(Tool::Line)
    }
}

/// Whether `tool` belongs to the Shapes button.
const fn is_shape_tool(tool: Tool) -> bool {
    matches!(
        tool,
        Tool::Line | Tool::Arrow | Tool::Rect | Tool::Ellipse | Tool::Grid | Tool::Bucket
    )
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
    /// Decrease stroke width (`Command::WidthDown`).
    WidthDown,
    /// Increase stroke width (`Command::WidthUp`).
    WidthUp,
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
    /// Collapse or expand the floating dock (`Command::ToggleToolbar`).
    ToggleCollapse,
    /// The one Shapes button of the landscape dock, with its shape (T244).
    Shape(Tool),
    /// A control of the export panel (T244).
    Export(ExportControl),
    /// A control of the drawing menu (T248).
    DrawingMenu(DrawingMenuAction),
    /// A row of the insert menu (T259).
    Insert(InsertItem),
    /// A shape or tool of the Shapes panel (T262).
    ShapeOption(Tool),
    /// An anti-tremor level of the Pen panel (T262).
    Smoothing(SmoothingLevel),
    /// The *Keep proportions* switch (T262).
    KeepProportions,
    /// *Clear the ink on this page* (T262).
    ClearInk,
}

/// One laid-out control inside the floating dock or a popover.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockControl {
    /// Semantic kind of this control.
    pub kind: DockControlKind,
    /// Hit and visual rectangle in logical dp.
    pub rect: Aabb,
}

/// Visual grouping of controls inside the floating dock island, used to place
/// hairline dividers between distinct functional groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockGroup {
    /// Drag grip handle.
    Grip,
    /// Drawing tools and grouped Shapes button.
    Tools,
    /// Colour dots and Style popover button.
    Style,
    /// Undo and Redo controls.
    History,
    /// Zoom and view controls.
    Navigation,
    /// Command palette overflow and dock collapse controls.
    Menu,
    /// The name of the drawing and its menu (T248).
    Drawing,
}

/// Visual chrome style for a dock button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlChrome {
    /// Transparent hit area with no resting border or fill.
    Borderless,
    /// Highlighted active pill (`TOOLBAR_ACTIVE_FILL` + `TOOLBAR_ACTIVE` ring).
    ActivePill,
    /// Subtle pill chrome for dynamic text indicators (`Pages`, `Zoom`).
    SubtlePill,
    /// Circular colour swatch with optional active outer ring.
    Swatch,
}

/// Maps a dock control kind to its visual [`DockGroup`].
#[must_use]
pub fn dock_control_group(kind: DockControlKind) -> DockGroup {
    match kind {
        DockControlKind::Grip => DockGroup::Grip,
        DockControlKind::Tool(_)
        | DockControlKind::Shape(_)
        | DockControlKind::OpenPopover(ActivePopover::Shapes) => DockGroup::Tools,
        DockControlKind::ColorDot(_)
        | DockControlKind::OpenPopover(ActivePopover::Style)
        | DockControlKind::WidthDown
        | DockControlKind::WidthUp
        | DockControlKind::Numbering
        | DockControlKind::GridCols(_)
        | DockControlKind::GridRows(_)
        | DockControlKind::Smoothing(_)
        | DockControlKind::KeepProportions => DockGroup::Style,
        DockControlKind::ShapeOption(_)
        | DockControlKind::ClearInk
        | DockControlKind::OpenPopover(ActivePopover::Pen | ActivePopover::Eraser) => {
            DockGroup::Tools
        }
        DockControlKind::Undo | DockControlKind::Redo => DockGroup::History,
        DockControlKind::OpenPopover(ActivePopover::Zoom)
        | DockControlKind::ResetView
        | DockControlKind::FitView
        | DockControlKind::ToggleMinimap => DockGroup::Navigation,
        DockControlKind::ToggleCollapse
        | DockControlKind::OpenPopover(
            ActivePopover::None | ActivePopover::Export | ActivePopover::Insert,
        )
        | DockControlKind::Insert(_)
        | DockControlKind::Export(_) => DockGroup::Menu,
        DockControlKind::OpenPopover(ActivePopover::Drawing) | DockControlKind::DrawingMenu(_) => {
            DockGroup::Drawing
        }
    }
}

/// Returns the visual [`ControlChrome`] for a dock control given its `active`
/// state.
#[must_use]
pub fn dock_control_chrome(kind: DockControlKind, active: bool) -> ControlChrome {
    match kind {
        DockControlKind::ColorDot(_) => ControlChrome::Swatch,
        DockControlKind::OpenPopover(ActivePopover::Zoom | ActivePopover::Drawing) => {
            if active {
                ControlChrome::ActivePill
            } else {
                ControlChrome::SubtlePill
            }
        }
        DockControlKind::Grip
        | DockControlKind::Tool(_)
        | DockControlKind::Shape(_)
        | DockControlKind::Export(_)
        | DockControlKind::Insert(_)
        | DockControlKind::OpenPopover(
            ActivePopover::None
            | ActivePopover::Style
            | ActivePopover::Shapes
            | ActivePopover::Insert
            | ActivePopover::Export
            | ActivePopover::Pen
            | ActivePopover::Eraser,
        )
        | DockControlKind::ShapeOption(_)
        | DockControlKind::Smoothing(_)
        | DockControlKind::KeepProportions
        | DockControlKind::ClearInk
        | DockControlKind::Undo
        | DockControlKind::Redo
        | DockControlKind::WidthDown
        | DockControlKind::WidthUp
        | DockControlKind::Numbering
        | DockControlKind::GridCols(_)
        | DockControlKind::GridRows(_)
        | DockControlKind::ResetView
        | DockControlKind::FitView
        | DockControlKind::ToggleMinimap
        | DockControlKind::DrawingMenu(_)
        | DockControlKind::ToggleCollapse => {
            if active {
                ControlChrome::ActivePill
            } else {
                ControlChrome::Borderless
            }
        }
    }
}

/// Maps a dock or dock-popover control kind to its vector [`Icon`], or `None`
/// for dynamic text pills (`Pages`, `Zoom`, page numbers, smoothing) and
/// circular colour swatches.
#[must_use]
pub fn dock_control_icon(kind: DockControlKind, edge: DockEdge, collapsed: bool) -> Option<Icon> {
    match kind {
        DockControlKind::Grip => Some(Icon::Grip),
        DockControlKind::Tool(tool)
        | DockControlKind::Shape(tool)
        | DockControlKind::ShapeOption(tool) => Some(Icon::from_tool(tool)),
        DockControlKind::ClearInk => Some(Icon::Delete),
        DockControlKind::OpenPopover(ActivePopover::Export) => Some(Icon::Export),
        DockControlKind::Insert(item) => Some(item.icon()),
        DockControlKind::OpenPopover(ActivePopover::Shapes) => Some(Icon::Shapes),
        DockControlKind::OpenPopover(ActivePopover::Style) => Some(Icon::Style),
        DockControlKind::Undo => Some(Icon::Undo),
        DockControlKind::Redo => Some(Icon::Redo),
        DockControlKind::OpenPopover(ActivePopover::Drawing) => Some(Icon::Drawing),
        DockControlKind::DrawingMenu(action) => Some(action.icon()),
        DockControlKind::ToggleCollapse => Some(match (edge, collapsed) {
            (DockEdge::Top, false) => Icon::ChevronUp,
            (DockEdge::Top, true) => Icon::ChevronDown,
            (DockEdge::Left, false) | (DockEdge::Right, true) => Icon::ChevronLeft,
            (DockEdge::Left, true) | (DockEdge::Right, false) => Icon::ChevronRight,
        }),
        DockControlKind::WidthDown => Some(Icon::Minus),
        DockControlKind::GridCols(d) | DockControlKind::GridRows(d) if d < 0 => Some(Icon::Minus),
        DockControlKind::OpenPopover(ActivePopover::Insert)
        | DockControlKind::WidthUp
        | DockControlKind::GridCols(_)
        | DockControlKind::GridRows(_) => Some(Icon::Plus),
        DockControlKind::Numbering => Some(Icon::Numbering),
        DockControlKind::ResetView => Some(Icon::ResetView),
        DockControlKind::FitView => Some(Icon::FitView),
        DockControlKind::ToggleMinimap => Some(Icon::Minimap),
        DockControlKind::ColorDot(_)
        | DockControlKind::OpenPopover(
            ActivePopover::None | ActivePopover::Zoom | ActivePopover::Pen | ActivePopover::Eraser,
        )
        | DockControlKind::Smoothing(_)
        | DockControlKind::KeepProportions
        | DockControlKind::Export(_) => None,
    }
}

/// Maps a contextual selection bar or overflow sub-popover control kind to its
/// vector [`Icon`], or `None` for colour swatches.
#[must_use]
pub fn selection_control_icon(kind: SelectionControlKind) -> Option<Icon> {
    match kind {
        SelectionControlKind::Duplicate => Some(Icon::Duplicate),
        SelectionControlKind::Copy => Some(Icon::Copy),
        SelectionControlKind::Cut => Some(Icon::Cut),
        SelectionControlKind::ToggleColor | SelectionControlKind::Color(_) => None,
        SelectionControlKind::Lock => Some(Icon::Lock),
        SelectionControlKind::Crop => Some(Icon::Crop),
        SelectionControlKind::DarkPaper => Some(Icon::DarkPaper),
        SelectionControlKind::Delete => Some(Icon::Delete),
        SelectionControlKind::ToggleOverflow => Some(Icon::Overflow),
        SelectionControlKind::Paste => Some(Icon::Paste),
        SelectionControlKind::CopyImage => Some(Icon::Photo),
        SelectionControlKind::SelectAll => Some(Icon::SelectAll),
        SelectionControlKind::Raise => Some(Icon::Raise),
        SelectionControlKind::Lower => Some(Icon::Lower),
        SelectionControlKind::ToTop => Some(Icon::ToTop),
        SelectionControlKind::ToBottom => Some(Icon::ToBottom),
        SelectionControlKind::Align(Side::Left) => Some(Icon::AlignLeft),
        SelectionControlKind::Align(Side::Right) => Some(Icon::AlignRight),
        SelectionControlKind::Align(Side::Top) => Some(Icon::AlignTop),
        SelectionControlKind::Align(Side::Bottom) => Some(Icon::AlignBottom),
        SelectionControlKind::Distribute(Axis::Horizontal) => Some(Icon::DistributeHorizontal),
        SelectionControlKind::Distribute(Axis::Vertical) => Some(Icon::DistributeVertical),
    }
}

/// Whether the selection bar draws the button of `kind` as on.
#[must_use]
pub fn selection_control_is_active(
    kind: SelectionControlKind,
    state: &TabletUiState,
    editor: &Editor,
) -> bool {
    match kind {
        SelectionControlKind::ToggleColor => state.selection_popover == SelectionSubPopover::Color,
        SelectionControlKind::ToggleOverflow => {
            state.selection_popover == SelectionSubPopover::Overflow
        }
        SelectionControlKind::DarkPaper => image_edit::selected_image(editor)
            .and_then(|id| editor.document().get(id))
            .is_some_and(|shape| matches!(shape, Shape::Image { dark: true, .. })),
        SelectionControlKind::Duplicate
        | SelectionControlKind::Copy
        | SelectionControlKind::Cut
        | SelectionControlKind::Lock
        | SelectionControlKind::Crop
        | SelectionControlKind::Delete
        | SelectionControlKind::Color(_)
        | SelectionControlKind::Paste
        | SelectionControlKind::CopyImage
        | SelectionControlKind::SelectAll
        | SelectionControlKind::Raise
        | SelectionControlKind::Lower
        | SelectionControlKind::ToTop
        | SelectionControlKind::ToBottom
        | SelectionControlKind::Align(_)
        | SelectionControlKind::Distribute(_) => false,
    }
}

/// Maps a stroke width in pixels to one of four visual thickness tiers
/// (`0..4`) for the Style popover stroke-width bar strip. Non-finite and
/// non-positive values sanitize to `0`.
#[must_use]
pub fn stroke_width_tier(width_px: f32) -> usize {
    if !width_px.is_finite() || width_px <= 2.0 {
        0
    } else if width_px <= 6.0 {
        1
    } else if width_px <= 16.0 {
        2
    } else {
        3
    }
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
    /// Hairline `1 dp` dividers centered between adjacent controls of different
    /// [`DockGroup`]s, strictly inside `frame` and disjoint from every control.
    pub dividers: Vec<Aabb>,
}

/// Laid-out dock popover surface (`Style`, `Shapes`, `Zoom`, or `Export`).
#[derive(Debug, Clone, PartialEq)]
pub struct PopoverLayout {
    /// Which popover this layout describes.
    pub kind: ActivePopover,
    /// Outer popover card rectangle in logical dp, clamped inside `safe`.
    pub frame: Aabb,
    /// Flat list of all interactive `>= 48 dp` controls in this popover.
    pub controls: Vec<DockControl>,
    /// Titles, labels and hints; empty outside the tool options (T262).
    pub labels: Vec<(String, Aabb)>,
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
    /// Open the crop of the selected image (T257).
    Crop,
    /// Switch the dark paper of the selected image (T257).
    DarkPaper,
    /// Delete the selection (`Command::DeleteSelection`).
    Delete,
    /// Toggle the overflow action sub-popover (`...`).
    ToggleOverflow,
    /// Apply a colour swatch to the selection (`Command::SetColor`).
    Color(ColorId),
    /// Paste the newest copy (`TabletRoute::PasteClipboard`, T261).
    Paste,
    /// Copy the selection as an image (T261).
    CopyImage,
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

/// One of the page controls in the bottom corner (T251).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageButton {
    /// `‹`: the page before.
    Previous,
    /// `n/m`: opens the panel of pages.
    Number,
    /// `›`: the page after.
    Next,
}

/// Where the page controls are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageButtonsLayout {
    /// The area of the three controls, which counts as UI.
    pub frame: Aabb,
    /// `‹`.
    pub previous: Aabb,
    /// `n/m`.
    pub number: Aabb,
    /// `›`.
    pub next: Aabb,
}

impl PageButtonsLayout {
    /// The control at `pos`.
    #[must_use]
    pub fn hit(&self, pos: Vec2) -> Option<PageButton> {
        [
            (PageButton::Previous, self.previous),
            (PageButton::Number, self.number),
            (PageButton::Next, self.next),
        ]
        .into_iter()
        .find(|(_, rect)| rect.contains(pos))
        .map(|(button, _)| button)
    }
}

/// The width of `‹` and `›`, and the height of the page controls.
const PAGE_BUTTON_DP: f32 = 48.0;
const PAGE_NUMBER_DP: f32 = 64.0;
/// How far the page controls stay from the side edges of the window, past
/// the gesture areas.
const PAGE_SIDE_DP: f32 = 32.0;

/// Where the page controls go; `None` while the TeX bar shows.
#[must_use]
pub fn layout_page_buttons(
    viewport: Vec2,
    insets: SafeInsets,
    state: &TabletUiState,
    editor: &Editor,
) -> Option<PageButtonsLayout> {
    if layout_tex_bar(viewport, insets, state, editor).is_some() {
        return None;
    }
    let safe = safe_rect(viewport, insets);
    let dock = layout_dock(viewport, insets, state, editor).frame;
    let width = PAGE_BUTTON_DP * 2.0 + PAGE_NUMBER_DP;
    // Opposite the writing hand.
    let left = state.handedness == Handedness::RightHanded;
    let mut x = if left {
        PAGE_SIDE_DP.max(safe.min.x + FLOAT_GAP_DP)
    } else {
        (viewport.x - PAGE_SIDE_DP).min(safe.max.x - FLOAT_GAP_DP) - width
    };
    let mut bottom = safe.max.y - FLOAT_GAP_DP;
    let frame_at = |x: f32, bottom: f32| {
        Aabb::from_corners(
            Vec2::new(x, bottom - PAGE_BUTTON_DP),
            Vec2::new(x + width, bottom),
        )
    };
    let beside_dock = |x: f32, bottom: f32| {
        if disjoint(frame_at(x, bottom), dock) {
            x
        } else if left {
            dock.max.x + FLOAT_GAP_DP
        } else {
            dock.min.x - FLOAT_GAP_DP - width
        }
    };
    x = beside_dock(x, bottom);
    if (state.minimap_pinned || editor.minimap().is_some())
        && let Some(map) = crate::core::minimap::panel_rect(viewport)
        && !disjoint(frame_at(x, bottom), map)
    {
        bottom = map.min.y - FLOAT_GAP_DP;
        x = beside_dock(x, bottom);
    }
    let frame = frame_at(x, bottom);
    let part = |from: f32, to: f32| {
        Aabb::from_corners(
            Vec2::new(x + from, frame.min.y),
            Vec2::new(x + to, frame.max.y),
        )
    };
    Some(PageButtonsLayout {
        frame,
        previous: part(0.0, PAGE_BUTTON_DP),
        number: part(PAGE_BUTTON_DP, PAGE_BUTTON_DP + PAGE_NUMBER_DP),
        next: part(PAGE_BUTTON_DP + PAGE_NUMBER_DP, width),
    })
}

/// Whether `button` does anything.
#[must_use]
pub fn page_button_enabled(button: PageButton, editor: &Editor) -> bool {
    match button {
        PageButton::Previous => editor.page() > 0,
        PageButton::Number => true,
        PageButton::Next => editor.page() + 1 < editor.page_count(),
    }
}

/// The text of the page number: the current page of how many.
#[must_use]
pub fn page_label(editor: &Editor) -> String {
    format!("{}/{}", editor.page() + 1, editor.page_count())
}

/// Outcome of routing one [`InputEvent`] through the tablet touch interface.
#[derive(Debug, Clone, PartialEq)]
pub enum TabletRoute {
    /// A choice of the insert menu (T259).
    Insert(InsertItem),
    /// An anti-tremor level of the Pen panel (T262).
    Smoothing(SmoothingLevel),
    /// Tablet chrome did not consume the event; forward it to the editor.
    Forward(InputEvent),
    /// Apply an editor [`Command`].
    Apply(Command),
    /// Open the panel of pages (T251).
    OpenPages,
    /// Open the crop of the selected image (T257).
    CropImage,
    /// Switch the dark paper of the selected image (T257).
    ToggleDarkPaper,
    /// Tablet UI state changed (popover toggled, grip dragged, minimap pinned);
    /// redraw overlay without changing document state.
    Redraw,
    /// Event was consumed by tablet chrome with no further action.
    Swallow,
    /// Export as the panel asked (T244).
    Export(ExportRequest),
    /// Insert `text` into the open text block, then move the caret `back`
    /// characters to the left (T236).
    TexInsert {
        /// Text to insert at the caret.
        text: &'static str,
        /// Characters to step back after the insert.
        back: u8,
    },
    /// Insert the platform clipboard's text into the open text block (T236).
    PasteClipboard,
    /// Do a row of the drawing menu (T248).
    DrawingMenu(DrawingMenuAction),
    /// Start a drag of one end of the selected text (T282).
    GrabText(TextEnd),
}

/// One key of the TeX accessory bar or its `αβ` popover (T236, ADR-T236-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TexKey {
    /// Inserts `$`.
    Dollar,
    /// Inserts `$$` with the caret between the two signs.
    DoubleDollar,
    /// Inserts `\`.
    Backslash,
    /// Inserts `{}` with the caret inside.
    Braces,
    /// Inserts `^`.
    Caret,
    /// Inserts `_`.
    Underscore,
    /// Inserts `\frac{}{}` with the caret in the numerator.
    Frac,
    /// Inserts `\sum `.
    Sum,
    /// Inserts `\int `.
    Int,
    /// Opens or closes the `αβ` popover.
    Symbols,
    /// Makes the text smaller.
    SizeDown,
    /// Makes the text larger.
    SizeUp,
    /// Pastes the clipboard's text.
    Paste,
    /// Cancels the edit.
    Cancel,
    /// Finishes the edit.
    Done,
    /// Inserts the popover symbol with this index.
    Symbol(u8),
}

/// One laid-out key of the TeX accessory bar or its popover.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TexControl {
    /// What the key does.
    pub key: TexKey,
    /// Hit and visual rectangle in logical dp (`>= 48 dp`).
    pub rect: Aabb,
}

/// Laid-out TeX accessory bar above the soft keyboard (T236, ADR-T236-1).
#[derive(Debug, Clone, PartialEq)]
pub struct TexBarLayout {
    /// Outer bar rectangle in logical dp.
    pub frame: Aabb,
    /// Keys in the row, from left to right.
    pub controls: Vec<TexControl>,
    /// Rectangle and keys of the open `αβ` popover: the keys that do not fit
    /// the row, then the symbols.
    pub popover: Option<(Aabb, Vec<TexControl>)>,
}

/// Laid-out result message at the bottom of the screen (T241).
#[derive(Debug, Clone, PartialEq)]
pub struct MessageLayout {
    /// Outer rectangle in logical dp.
    pub frame: Aabb,
    /// Where the lines go: inside `frame`, left of the button.
    pub text: Aabb,
    /// The lines of the text, drawn top to bottom in `text`.
    pub lines: Vec<String>,
    /// The button; `Some` exactly when the message has an action.
    pub button: Option<Aabb>,
}

/// Places `message` above the bottom inset, the keyboard and the TeX bar,
/// clear of the dock.
#[must_use]
pub fn layout_message(
    viewport: Vec2,
    insets: SafeInsets,
    state: &TabletUiState,
    editor: &Editor,
    message: &Message,
) -> MessageLayout {
    let safe = safe_rect(viewport, insets);
    let mut limit = safe
        .max
        .y
        .min(sanitize_non_neg(viewport.y) - f32::from(state.ime_bottom_dp));
    if let Some(bar) = layout_tex_bar(viewport, insets, state, editor) {
        limit = limit.min(bar.frame.min.y);
    }
    let mut bottom = limit - FLOAT_GAP_DP;
    let left = safe.min.x + FLOAT_GAP_DP;
    let right = safe.max.x - FLOAT_GAP_DP;

    let mut centred = place_message(message, (left, right), safe.center().x, bottom, safe);
    if let Some(pages) = layout_page_buttons(viewport, insets, state, editor)
        && !disjoint(centred.frame, pages.frame)
    {
        bottom = pages.frame.min.y - FLOAT_GAP_DP;
        centred = place_message(message, (left, right), safe.center().x, bottom, safe);
    }
    let dock = layout_dock(viewport, insets, state, editor).frame;
    let gap = Vec2::new(FLOAT_GAP_DP, FLOAT_GAP_DP);
    let kept_clear = Aabb::from_corners(dock.min - gap, dock.max + gap);
    if disjoint(centred.frame, kept_clear) {
        return centred;
    }
    let before = (left, kept_clear.min.x);
    let after = (kept_clear.max.x, right);
    let side = if before.1 - before.0 >= after.1 - after.0 {
        before
    } else {
        after
    };
    if side.1 - side.0 >= MESSAGE_SIDE_MIN_DP {
        let middle = f32::midpoint(side.0, side.1);
        place_message(message, side, middle, bottom, safe)
    } else {
        let above = bottom.min(kept_clear.min.y);
        place_message(message, (left, right), safe.center().x, above, safe)
    }
}

/// Lays `message` out at most as wide as `span`, centred on `middle`, with
/// its lower edge at `bottom`.
fn place_message(
    message: &Message,
    span: (f32, f32),
    middle: f32,
    bottom: f32,
    safe: Aabb,
) -> MessageLayout {
    let width = (span.1 - span.0).clamp(0.0, MESSAGE_MAX_WIDTH_DP);
    let button_width = message.action.map(|action| {
        let label = ui_text::measure(action.label(), LABEL_TEXT_PX).width;
        (label + 2.0 * MESSAGE_PAD_DP).max(MIN_TARGET_DP)
    });
    // What the frame holds besides the text.
    let around = MESSAGE_PAD_DP
        + button_width.map_or(MESSAGE_PAD_DP, |button| FLOAT_GAP_DP + button + DOCK_PAD_DP);
    let lines = wrap_message(&message.text, width - around);
    let text_width = lines
        .iter()
        .map(|line| ui_text::measure(line, LABEL_TEXT_PX).width)
        .fold(0.0, f32::max);
    #[allow(
        clippy::cast_precision_loss,
        reason = "a message has a handful of lines"
    )]
    let text_height = lines.len() as f32 * MESSAGE_LINE_DP;
    let size = Vec2::new(
        text_width + around,
        (text_height + 2.0 * MESSAGE_PAD_Y_DP).max(MESSAGE_MIN_HEIGHT_DP),
    );
    let origin = clamp_origin_in_safe(
        Vec2::new(middle - size.x * 0.5, bottom - size.y),
        size,
        safe,
    );
    let frame = Aabb::from_corners(origin, origin + size);
    let text_min = Vec2::new(
        frame.min.x + MESSAGE_PAD_DP,
        frame.center().y - text_height * 0.5,
    );
    let text = Aabb::from_corners(text_min, text_min + Vec2::new(text_width, text_height));
    let button = button_width.map(|button| {
        let min = Vec2::new(
            frame.max.x - DOCK_PAD_DP - button,
            frame.center().y - MIN_TARGET_DP * 0.5,
        );
        Aabb::from_corners(min, min + Vec2::new(button, MIN_TARGET_DP))
    });
    MessageLayout {
        frame,
        text,
        lines,
        button,
    }
}

/// Breaks `text` on spaces into lines at most `width` wide; a word longer
/// than a line is broken where it fills one.
fn wrap_message(text: &str, width: f32) -> Vec<String> {
    let fits = |line: &str| ui_text::measure(line, LABEL_TEXT_PX).width <= width;
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() {
            let joined = format!("{line} {word}");
            if fits(&joined) {
                line = joined;
                continue;
            }
            lines.push(std::mem::take(&mut line));
        }
        for ch in word.chars() {
            line.push(ch);
            // A line holds one character at least.
            if !fits(&line) && line.chars().count() > 1 {
                line.pop();
                lines.push(std::mem::replace(&mut line, ch.to_string()));
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// What a tap at `pos` hits; `None` outside the message.
#[must_use]
pub fn message_tap(layout: &MessageLayout, pos: Vec2) -> Option<MessageTap> {
    if layout.button.is_some_and(|button| button.contains(pos)) {
        Some(MessageTap::Action)
    } else {
        layout.frame.contains(pos).then_some(MessageTap::Body)
    }
}

/// Draws the message.
pub fn draw_message<G: Gpu>(ctx: &mut RenderCtx<G>, layout: &MessageLayout, message: &Message) {
    let (background, text, button) = match message.kind {
        MessageKind::Done => (theme::INK, MESSAGE_TEXT, MESSAGE_BUTTON_TEXT),
        MessageKind::Failed => (MESSAGE_FAILED_BG, MESSAGE_TEXT, MESSAGE_TEXT),
    };
    ui_shapes::fill(ctx, layout.frame, CARD_RADIUS_DP, hex_color(background));
    let offset = ui_text::measure("A", LABEL_TEXT_PX).offset_y;
    let mut middle = layout.text.min.y + MESSAGE_LINE_DP * 0.5;
    for line in &layout.lines {
        let y = middle + offset * 0.5;
        ctx.draw_menu_label(line, layout.text.min.x, y, LABEL_TEXT_PX, hex_color(text));
        middle += MESSAGE_LINE_DP;
    }
    if let Some((rect, action)) = layout.button.zip(message.action) {
        draw_centered_text(ctx, action.label(), rect, hex_color(button));
    }
}

/// Text `key` inserts and how many characters the caret then steps back;
/// `None` for keys that insert nothing and for unknown symbols.
#[must_use]
pub fn tex_insert(key: TexKey) -> Option<(&'static str, u8)> {
    Some(match key {
        TexKey::Dollar => ("$", 0),
        TexKey::DoubleDollar => ("$$", 1),
        TexKey::Backslash => ("\\", 0),
        TexKey::Braces => ("{}", 1),
        TexKey::Caret => ("^", 0),
        TexKey::Underscore => ("_", 0),
        TexKey::Frac => ("\\frac{}{}", 3),
        TexKey::Sum => ("\\sum ", 0),
        TexKey::Int => ("\\int ", 0),
        TexKey::Symbol(index) => (TEX_SYMBOLS.get(usize::from(index))?.1, 0),
        TexKey::Symbols
        | TexKey::SizeDown
        | TexKey::SizeUp
        | TexKey::Paste
        | TexKey::Cancel
        | TexKey::Done => return None,
    })
}

/// Label and inserted text of each symbol in the `αβ` popover.
const TEX_SYMBOLS: [(&str, &str); 26] = [
    ("α", "\\alpha "),
    ("β", "\\beta "),
    ("γ", "\\gamma "),
    ("δ", "\\delta "),
    ("ε", "\\epsilon "),
    ("θ", "\\theta "),
    ("λ", "\\lambda "),
    ("μ", "\\mu "),
    ("π", "\\pi "),
    ("σ", "\\sigma "),
    ("φ", "\\phi "),
    ("ω", "\\omega "),
    ("Δ", "\\Delta "),
    ("Θ", "\\Theta "),
    ("Σ", "\\Sigma "),
    ("Ω", "\\Omega "),
    ("≤", "\\leq "),
    ("≥", "\\geq "),
    ("≠", "\\neq "),
    ("≈", "\\approx "),
    ("×", "\\times "),
    ("·", "\\cdot "),
    ("±", "\\pm "),
    ("→", "\\to "),
    ("∈", "\\in "),
    ("∞", "\\infty "),
];

/// Keys of the TeX bar from left to right, when all of them fit.
const TEX_ROW: [TexKey; 15] = [
    TexKey::Dollar,
    TexKey::DoubleDollar,
    TexKey::Backslash,
    TexKey::Braces,
    TexKey::Caret,
    TexKey::Underscore,
    TexKey::Frac,
    TexKey::Sum,
    TexKey::Int,
    TexKey::Symbols,
    TexKey::SizeDown,
    TexKey::SizeUp,
    TexKey::Paste,
    TexKey::Cancel,
    TexKey::Done,
];

/// Keys in the order they leave a narrow bar for the popover.
const TEX_OVERFLOW_ORDER: [&[TexKey]; 10] = [
    &[TexKey::DoubleDollar],
    &[TexKey::Paste],
    &[TexKey::SizeDown, TexKey::SizeUp],
    &[TexKey::Int],
    &[TexKey::Sum],
    &[TexKey::Frac],
    &[TexKey::Underscore],
    &[TexKey::Caret],
    &[TexKey::Braces],
    &[TexKey::Backslash],
];

/// Preferred number of columns of the `αβ` popover.
const TEX_POPOVER_COLUMNS: usize = 10;

/// Distance between the starts of two neighbouring TeX keys in dp.
const TEX_STEP_DP: f32 = MIN_TARGET_DP + MIN_GAP_DP;

/// Length of `count` TeX keys with their gaps and `pad` at both ends in dp.
fn tex_span(count: usize, pad: f32) -> f32 {
    let count = f32::from(u16::try_from(count).unwrap_or(u16::MAX));
    (count * TEX_STEP_DP - MIN_GAP_DP).max(0.0) + 2.0 * pad
}

/// How many TeX keys fit in `length` dp with `pad` at both ends.
fn tex_fit(length: f32, pad: f32) -> usize {
    (1..=TEX_ROW.len() + TEX_SYMBOLS.len())
        .take_while(|&n| tex_span(n, pad) <= length)
        .count()
}

/// The `48 dp` key in column `col` and row `row` of a grid at `origin`.
fn tex_cell(key: TexKey, origin: Vec2, col: usize, row: usize) -> TexControl {
    let min = origin + Vec2::new(tex_span(col + 1, 0.0), tex_span(row + 1, 0.0))
        - Vec2::new(MIN_TARGET_DP, MIN_TARGET_DP);
    TexControl {
        key,
        rect: Aabb::from_corners(min, min + Vec2::new(MIN_TARGET_DP, MIN_TARGET_DP)),
    }
}

/// Lays out `keys` in a card between the top of `safe` and `bar`. Keys that
/// do not fit even at full width are left out, the last ones first.
fn layout_tex_popover(safe: Aabb, bar: Aabb, keys: &[TexKey]) -> Option<(Aabb, Vec<TexControl>)> {
    let max_cols = tex_fit(safe.width() - 2.0 * DOCK_MARGIN_DP, POPOVER_PAD_DP);
    let max_rows = tex_fit(bar.min.y - FLOAT_GAP_DP - safe.min.y, POPOVER_PAD_DP);
    if max_cols == 0 || max_rows == 0 {
        return None;
    }
    let cols = TEX_POPOVER_COLUMNS
        .max(keys.len().div_ceil(max_rows))
        .min(max_cols);
    let rows = keys.len().div_ceil(cols).min(max_rows);
    let size = Vec2::new(
        tex_span(cols, POPOVER_PAD_DP),
        tex_span(rows, POPOVER_PAD_DP),
    );
    let origin = Vec2::new(
        bar.center().x - size.x * 0.5,
        bar.min.y - FLOAT_GAP_DP - size.y,
    );
    let first = origin + Vec2::new(POPOVER_PAD_DP, POPOVER_PAD_DP);
    let controls = keys
        .iter()
        .take(cols * rows)
        .enumerate()
        .map(|(i, &key)| tex_cell(key, first, i % cols, i / cols))
        .collect();
    Some((Aabb::from_corners(origin, origin + size), controls))
}

/// Lays out the TeX accessory bar above the larger of the safe-area and
/// soft-keyboard insets; `None` while no text block is open.
#[must_use]
pub fn layout_tex_bar(
    viewport: Vec2,
    insets: SafeInsets,
    state: &TabletUiState,
    editor: &Editor,
) -> Option<TexBarLayout> {
    editor.text_edit()?;
    let safe = safe_rect(viewport, insets);
    let ime_top = sanitize_non_neg(viewport.y) - f32::from(state.ime_bottom_dp);
    let bottom = safe.max.y.min(ime_top) - DOCK_MARGIN_DP;

    let fits = tex_fit(safe.width() - 2.0 * DOCK_MARGIN_DP, DOCK_PAD_DP);
    let mut row = TEX_ROW.to_vec();
    let mut popover_keys = Vec::new();
    for group in TEX_OVERFLOW_ORDER {
        if row.len() <= fits {
            break;
        }
        row.retain(|key| !group.contains(key));
        popover_keys.extend_from_slice(group);
    }

    let size = Vec2::new(tex_span(row.len(), DOCK_PAD_DP), MIN_TARGET_DP);
    let origin = clamp_origin_in_safe(
        Vec2::new(safe.center().x - size.x * 0.5, bottom - size.y),
        size,
        safe,
    );
    let frame = Aabb::from_corners(origin, origin + size);
    let first = origin + Vec2::new(DOCK_PAD_DP, 0.0);
    let controls = row
        .iter()
        .enumerate()
        .map(|(col, &key)| tex_cell(key, first, col, 0))
        .collect();

    let popover = if state.tex_symbols_open {
        popover_keys.extend((0_u8..).take(TEX_SYMBOLS.len()).map(TexKey::Symbol));
        layout_tex_popover(safe, frame, &popover_keys)
    } else {
        None
    };
    Some(TexBarLayout {
        frame,
        controls,
        popover,
    })
}

/// Routes a press at `pos` to the TeX bar or its popover; `None` when it
/// lands on neither.
fn route_tex_bar(bar: &TexBarLayout, state: &mut TabletUiState, pos: Vec2) -> Option<TabletRoute> {
    let (popover_frame, popover) = match &bar.popover {
        Some((frame, controls)) => (Some(*frame), controls.as_slice()),
        None => (None, [].as_slice()),
    };
    let Some(ctrl) = bar
        .controls
        .iter()
        .chain(popover)
        .find(|c| c.rect.contains(pos))
    else {
        let on_bar = bar.frame.contains(pos) || popover_frame.is_some_and(|f| f.contains(pos));
        return on_bar.then_some(TabletRoute::Swallow);
    };
    if ctrl.key == TexKey::Symbols {
        state.tex_symbols_open = !state.tex_symbols_open;
        return Some(TabletRoute::Redraw);
    }
    // A pick closes the popover, which would hide the text being edited.
    state.tex_symbols_open = false;
    if let Some((text, back)) = tex_insert(ctrl.key) {
        return Some(TabletRoute::TexInsert { text, back });
    }
    let (key, ctrl_held) = match ctrl.key {
        TexKey::SizeDown => (Key::BracketLeft, true),
        TexKey::SizeUp => (Key::BracketRight, true),
        TexKey::Cancel => (Key::Z, true),
        TexKey::Done => (Key::Escape, false),
        TexKey::Paste => return Some(TabletRoute::PasteClipboard),
        // Handled above; a symbol index outside the table inserts nothing.
        TexKey::Dollar
        | TexKey::DoubleDollar
        | TexKey::Backslash
        | TexKey::Braces
        | TexKey::Caret
        | TexKey::Underscore
        | TexKey::Frac
        | TexKey::Sum
        | TexKey::Int
        | TexKey::Symbols
        | TexKey::Symbol(_) => return Some(TabletRoute::Swallow),
    };
    let mods = Modifiers {
        ctrl: ctrl_held,
        ..Modifiers::NONE
    };
    Some(TabletRoute::Forward(InputEvent::KeyDown { key, mods }))
}

/// Label of a TeX bar or popover key.
fn tex_label(key: TexKey) -> &'static str {
    match key {
        TexKey::Dollar => "$",
        TexKey::DoubleDollar => "$$",
        TexKey::Backslash => "\\",
        TexKey::Braces => "{ }",
        TexKey::Caret => "^",
        TexKey::Underscore => "_",
        TexKey::Frac => "\\frac",
        TexKey::Sum => "\\sum",
        TexKey::Int => "\\int",
        TexKey::Symbols => "αβ",
        TexKey::SizeDown => "A-",
        TexKey::SizeUp => "A+",
        TexKey::Paste => "Paste",
        TexKey::Cancel => "Cancel",
        TexKey::Done => "Done",
        TexKey::Symbol(index) => TEX_SYMBOLS
            .get(usize::from(index))
            .map_or("", |(label, _)| label),
    }
}

/// Draws the TeX accessory bar and its open popover.
fn draw_tex_bar<G: Gpu>(ctx: &mut RenderCtx<G>, bar: &TexBarLayout, state: &TabletUiState) {
    let panel_bg = hex_color_alpha(theme::MENU_ISLAND, theme::MENU_PANEL_ALPHA);
    let border = hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA);
    let active_fill = hex_color(theme::TOOLBAR_ACTIVE_FILL);
    let bright = hex_color(theme::MENU_ACTIVE_BRIGHT);
    let text = hex_color(theme::TOOLBAR_TEXT);

    let row = Some((bar.frame, &bar.controls));
    let popover = bar.popover.as_ref().map(|(frame, keys)| (*frame, keys));
    for (frame, controls) in row.into_iter().chain(popover) {
        ui_shapes::fill(ctx, frame, CARD_RADIUS_DP, panel_bg);
        ui_shapes::ring(ctx, frame, CARD_RADIUS_DP, 1.0, border);
        for ctrl in controls {
            let active =
                ctrl.key == TexKey::Done || (ctrl.key == TexKey::Symbols && state.tex_symbols_open);
            if active {
                ui_shapes::fill(ctx, ctrl.rect, BUTTON_RADIUS_DP, active_fill);
            }
            let color = if active { bright } else { text };
            draw_centered_text(ctx, tex_label(ctrl.key), ctrl.rect, color);
        }
    }
}

/// Outer margin from the safe-area edge to the floating dock in dp.
const DOCK_MARGIN_DP: f32 = 4.0;
/// Inner padding between the dock island border and its controls in dp.
pub(crate) const DOCK_PAD_DP: f32 = 6.0;
/// Corner radius of the floating dock island in dp.
const DOCK_RADIUS_DP: f32 = 16.0;
/// Corner radius of popover cards and the selection bar in dp.
const CARD_RADIUS_DP: f32 = 14.0;
/// Corner radius of individual buttons in dp.
const BUTTON_RADIUS_DP: f32 = 12.0;
/// Minimum control gap in dp required to place a hairline group divider.
const DIVIDER_MIN_GAP_DP: f32 = 3.0;
/// Cross-axis inset of a dock group divider inside the dock control span in dp.
const DIVIDER_INSET_DP: f32 = 8.0;
/// Visual width reserved between `WidthDown` and `WidthUp` in the Style popover
/// for the 4-tier stroke-thickness bar strip in dp.
pub(crate) const WIDTH_STRIP_DP: f32 = 88.0;
/// Standard icon bounding box size on dock and selection bar buttons in dp.
const ICON_SIZE_DP: f32 = 22.0;
/// Stroke width for standard `22 dp` vector icons in dp.
const ICON_STROKE_DP: f32 = 1.9;
/// Smaller icon bounding box size used alongside text in popover rows in dp.
const POPOVER_ICON_SIZE_DP: f32 = 18.0;
/// Stroke width for `18 dp` popover row icons in dp.
const POPOVER_ICON_STROKE_DP: f32 = 1.7;
/// Visual radius of circular colour swatch dots (`23 dp` diameter inside `48 dp`).
const SWATCH_RADIUS_DP: f32 = 11.5;
/// Outer radius of the circular active selection ring around a colour swatch.
const SWATCH_RING_RADIUS_DP: f32 = 15.5;
/// Padding inside popovers in dp.
pub(crate) const POPOVER_PAD_DP: f32 = 12.0;
/// Gap between a dock / selection bounds and its floating bar or popover in dp.
const FLOAT_GAP_DP: f32 = 8.0;
/// Widest the export panel gets.
const EXPORT_PANEL_DP: f32 = 520.0;
/// A column of the export panel narrower than this takes the short label.
const EXPORT_NARROW_DP: f32 = 140.0;
/// Vertical clearance between selection bounds and the floating selection bar.
pub(crate) const SELECTION_CLEARANCE_DP: f32 = 16.0;
/// Text size for dock and popover labels in logical pixels.
const LABEL_TEXT_PX: u16 = 13;
/// Widest a result message gets in dp (T241).
const MESSAGE_MAX_WIDTH_DP: f32 = 480.0;
/// Lowest a result message gets in dp.
const MESSAGE_MIN_HEIGHT_DP: f32 = 56.0;
/// A free side of the dock narrower than this takes no message.
const MESSAGE_SIDE_MIN_DP: f32 = 240.0;
/// Horizontal padding of a message in dp.
const MESSAGE_PAD_DP: f32 = 16.0;
/// Vertical padding of a message in dp.
const MESSAGE_PAD_Y_DP: f32 = 8.0;
/// Height of one line of a message in dp.
const MESSAGE_LINE_DP: f32 = 18.0;
/// Text of a done message.
const MESSAGE_TEXT: u32 = 0x0018_1616;
/// Button text of a done message.
const MESSAGE_BUTTON_TEXT: u32 = 0x001c_4a63;
/// Background of a failed message.
const MESSAGE_FAILED_BG: u32 = 0x00f0_b9b3;

/// Sanitizes a non-negative dimension or inset value; non-finite or negative
/// values become `0.0`.
fn sanitize_non_neg(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

/// Whether two rectangles do not overlap in interior area.
fn disjoint(a: Aabb, b: Aabb) -> bool {
    a.max.x <= b.min.x || b.max.x <= a.min.x || a.max.y <= b.min.y || b.max.y <= a.min.y
}

/// Translates `rect` by `delta`.
fn translate_rect(rect: Aabb, delta: Vec2) -> Aabb {
    Aabb::from_corners(rect.min + delta, rect.max + delta)
}

/// Clamps an origin `(x, y)` for a box of `(width, height)` strictly inside
/// `safe`.
fn clamp_origin_in_safe(origin: Vec2, size: Vec2, safe: Aabb) -> Vec2 {
    let max_x = (safe.max.x - size.x).max(safe.min.x);
    let max_y = (safe.max.y - size.y).max(safe.min.y);
    Vec2::new(
        origin.x.clamp(safe.min.x, max_x),
        origin.y.clamp(safe.min.y, max_y),
    )
}

/// Computes the usable safe rectangle inside `viewport` after applying
/// sanitized `insets` (T2, ADR-T231-1).
#[must_use]
pub fn safe_rect(viewport: Vec2, insets: SafeInsets) -> Aabb {
    let w = sanitize_non_neg(viewport.x);
    let h = sanitize_non_neg(viewport.y);
    let left = sanitize_non_neg(insets.left).min(w);
    let right = sanitize_non_neg(insets.right).min(w);
    let top = sanitize_non_neg(insets.top).min(h);
    let bottom = sanitize_non_neg(insets.bottom).min(h);

    let (min_x, max_x) = if left + right > w {
        let mid = w * 0.5;
        (mid, mid)
    } else {
        (left, (w - right).max(left))
    };
    let (min_y, max_y) = if top + bottom > h {
        let mid = h * 0.5;
        (mid, mid)
    } else {
        (top, (h - bottom).max(top))
    };
    Aabb::from_corners(Vec2::new(min_x, min_y), Vec2::new(max_x, max_y))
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
    if !pos.is_finite() {
        return None;
    }
    let half = metrics.handle_hit_dp * 0.5;
    let mut best: Option<(usize, Vec2, f32)> = None;
    for (idx, &center) in handles.iter().enumerate() {
        if !center.is_finite() {
            continue;
        }
        let dx = pos.x - center.x;
        let dy = pos.y - center.y;
        if dx.abs() <= half && dy.abs() <= half {
            let dist_sq = dx * dx + dy * dy;
            if best.is_none_or(|(_, _, best_d)| dist_sq < best_d) {
                best = Some((idx, center, dist_sq));
            }
        }
    }
    best.map(|(idx, center, _)| (idx, center))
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
    let metrics = TouchMetrics::for_dpi(dpi_scale);
    let safe = safe_rect(viewport, insets);
    let width_px = metrics.to_physical_px(sanitize_non_neg(viewport.x)).round() as i32;
    let height_px = metrics.to_physical_px(sanitize_non_neg(viewport.y)).round() as i32;
    if width_px <= 0 || height_px <= 0 || safe.height() <= 0.0 {
        return Vec::new();
    }
    let max_h_px = metrics
        .to_physical_px(MAX_EXCLUSION_HEIGHT_DP)
        .floor()
        .max(0.0) as i32;
    if max_h_px <= 0 {
        return Vec::new();
    }

    let make_edge = |is_left: bool, center_y_dp: f32, desired_h_dp: f32, strip_dp: f32| {
        let h_dp = desired_h_dp
            .clamp(0.0, MAX_EXCLUSION_HEIGHT_DP)
            .min(safe.height());
        let top_dp =
            (center_y_dp - h_dp * 0.5).clamp(safe.min.y, (safe.max.y - h_dp).max(safe.min.y));
        let top = (metrics.to_physical_px(top_dp).round() as i32).clamp(0, height_px);
        let h_px = (metrics.to_physical_px(h_dp).round() as i32)
            .min(max_h_px)
            .min(height_px - top);
        let bottom = top + h_px;
        let strip_px = (metrics.to_physical_px(strip_dp).round() as i32).clamp(1, width_px);
        let (left, right) = if is_left {
            (0, strip_px)
        } else {
            (width_px - strip_px, width_px)
        };
        (right > left && bottom > top).then_some(GestureExclusionRect {
            left,
            top,
            right,
            bottom,
        })
    };

    let mut out = Vec::new();
    let max_strip_dp = (sanitize_non_neg(viewport.x) * 0.25).max(MIN_TARGET_DP);

    if dock_edge == DockEdge::Left {
        let (cy, h_dp, strip_dp) = match dock_rect {
            Some(r) if r.min.is_finite() && r.max.is_finite() => (
                r.center().y,
                r.height().min(MAX_EXCLUSION_HEIGHT_DP),
                r.max.x.clamp(MIN_TARGET_DP, max_strip_dp),
            ),
            _ => (safe.center().y, MAX_EXCLUSION_HEIGHT_DP, MIN_TARGET_DP),
        };
        if let Some(rect) = make_edge(true, cy, h_dp, strip_dp) {
            out.push(rect);
        }
    } else if pen_active
        && let Some(rect) = make_edge(
            true,
            safe.center().y,
            MAX_EXCLUSION_HEIGHT_DP,
            MIN_TARGET_DP,
        )
    {
        out.push(rect);
    }

    if dock_edge == DockEdge::Right {
        let vp_w = sanitize_non_neg(viewport.x);
        let (cy, h_dp, strip_dp) = match dock_rect {
            Some(r) if r.min.is_finite() && r.max.is_finite() => (
                r.center().y,
                r.height().min(MAX_EXCLUSION_HEIGHT_DP),
                (vp_w - r.min.x).clamp(MIN_TARGET_DP, max_strip_dp),
            ),
            _ => (safe.center().y, MAX_EXCLUSION_HEIGHT_DP, MIN_TARGET_DP),
        };
        if let Some(rect) = make_edge(false, cy, h_dp, strip_dp) {
            out.push(rect);
        }
    } else if pen_active
        && let Some(rect) = make_edge(
            false,
            safe.center().y,
            MAX_EXCLUSION_HEIGHT_DP,
            MIN_TARGET_DP,
        )
    {
        out.push(rect);
    }

    out
}

/// Snaps a dragged grip handle position `pos` to the nearest allowed
/// [`DockEdge`] inside `safe` (L2, ADR-T231-1).
#[must_use]
pub fn snap_dock_edge(pos: Vec2, safe: Aabb) -> DockEdge {
    if !pos.is_finite() || !safe.min.is_finite() || !safe.max.is_finite() {
        return DockEdge::Top;
    }
    let d_top = (pos.y - safe.min.y).abs();
    let d_left = (pos.x - safe.min.x).abs();
    let d_right = (safe.max.x - pos.x).abs();
    if d_left < d_top && d_left <= d_right {
        DockEdge::Left
    } else if d_right < d_top && d_right < d_left {
        DockEdge::Right
    } else {
        DockEdge::Top
    }
}

/// Control sequence for the Expanded top dock (19 targets).
fn expanded_dock_kinds(shape: Tool) -> Vec<DockControlKind> {
    let c0 = ColorId::INK;
    let c1 = ColorId::new(1).unwrap_or(ColorId::INK);
    let c3 = ColorId::new(3).unwrap_or(ColorId::INK);
    vec![
        DockControlKind::Grip,
        NAME_KIND,
        DockControlKind::Tool(Tool::Pen),
        DockControlKind::Tool(Tool::Eraser),
        DockControlKind::Shape(shape),
        DockControlKind::Tool(Tool::Text),
        DockControlKind::Tool(Tool::Select),
        DockControlKind::ColorDot(c0),
        DockControlKind::ColorDot(c1),
        DockControlKind::ColorDot(c3),
        DockControlKind::OpenPopover(ActivePopover::Style),
        DockControlKind::Undo,
        DockControlKind::Redo,
        DockControlKind::OpenPopover(ActivePopover::Zoom),
        INSERT_KIND,
        DockControlKind::OpenPopover(ActivePopover::Export),
        DockControlKind::ToggleCollapse,
    ]
}

/// Control sequence for the Medium / side-docked bar (12 targets).
fn medium_dock_kinds(editor: &Editor) -> Vec<DockControlKind> {
    vec![
        DockControlKind::Grip,
        NAME_KIND,
        DockControlKind::Tool(Tool::Pen),
        DockControlKind::Tool(Tool::Eraser),
        DockControlKind::OpenPopover(ActivePopover::Shapes),
        DockControlKind::ColorDot(editor.style().color),
        DockControlKind::OpenPopover(ActivePopover::Style),
        DockControlKind::Undo,
        DockControlKind::Redo,
        INSERT_KIND,
        DockControlKind::OpenPopover(ActivePopover::Export),
        DockControlKind::ToggleCollapse,
    ]
}

/// Control sequence for the Compact split-screen bar (7 targets).
fn compact_dock_kinds() -> Vec<DockControlKind> {
    vec![
        NAME_KIND,
        DockControlKind::Tool(Tool::Pen),
        DockControlKind::Tool(Tool::Eraser),
        DockControlKind::OpenPopover(ActivePopover::Style),
        DockControlKind::Undo,
        INSERT_KIND,
        DockControlKind::OpenPopover(ActivePopover::Export),
        DockControlKind::ToggleCollapse,
    ]
}

/// Lays out the collapsed dock pill anchored inside `safe` according to
/// `state.handedness`.
fn layout_collapsed_dock(size_class: SizeClass, safe: Aabb, state: TabletUiState) -> DockLayout {
    let frame_side = MIN_TARGET_DP + 2.0 * DOCK_PAD_DP;
    let size = Vec2::new(frame_side.min(safe.width()), frame_side.min(safe.height()));
    let desired_x = match state.handedness {
        Handedness::RightHanded => safe.max.x - DOCK_MARGIN_DP - size.x,
        Handedness::LeftHanded => safe.min.x + DOCK_MARGIN_DP,
    };
    let origin = clamp_origin_in_safe(
        Vec2::new(desired_x, safe.min.y + DOCK_MARGIN_DP),
        size,
        safe,
    );
    let frame = Aabb::from_corners(origin, origin + size);
    let btn_min = Vec2::new(
        (frame.min.x + DOCK_PAD_DP).min(frame.max.x),
        (frame.min.y + DOCK_PAD_DP).min(frame.max.y),
    );
    let btn_max = Vec2::new(
        (btn_min.x + MIN_TARGET_DP).min(safe.max.x),
        (btn_min.y + MIN_TARGET_DP).min(safe.max.y),
    );
    DockLayout {
        size_class,
        edge: state.dock_edge,
        safe,
        frame,
        collapsed: true,
        controls: vec![DockControl {
            kind: DockControlKind::ToggleCollapse,
            rect: Aabb::from_corners(btn_min, btn_max),
        }],
        dividers: Vec::new(),
    }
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
    let safe = safe_rect(viewport, insets);
    let size_class = SizeClass::from_width_dp(viewport.x);
    let edge = state.dock_edge;

    if !editor.toolbar_visible() {
        return layout_collapsed_dock(size_class, safe, *state);
    }

    let horizontal = edge == DockEdge::Top;
    let side = if horizontal {
        safe.width()
    } else {
        safe.height()
    };
    let avail_span = (side - 2.0 * DOCK_MARGIN_DP - 2.0 * DOCK_PAD_DP).max(0.0);

    let (kinds, name_width) = dock_kinds(size_class, horizontal, avail_span, state, editor);

    let count = kinds.len();
    let extra_width = if kinds.contains(&NAME_KIND) {
        name_width - MIN_TARGET_DP
    } else {
        0.0
    };
    let gap = if count <= 1 {
        0.0
    } else if extra_width > 0.0 {
        MIN_GAP_DP
    } else {
        let extra = (avail_span - count as f32 * MIN_TARGET_DP).max(0.0);
        (extra / (count - 1) as f32).min(MIN_GAP_DP)
    };
    let inner_span =
        count as f32 * MIN_TARGET_DP + count.saturating_sub(1) as f32 * gap + extra_width;
    let frame_size = if horizontal {
        Vec2::new(
            (inner_span + 2.0 * DOCK_PAD_DP).min(safe.width()),
            (MIN_TARGET_DP + 2.0 * DOCK_PAD_DP).min(safe.height()),
        )
    } else {
        Vec2::new(
            (MIN_TARGET_DP + 2.0 * DOCK_PAD_DP).min(safe.width()),
            (inner_span + 2.0 * DOCK_PAD_DP).min(safe.height()),
        )
    };

    let desired_origin = match edge {
        DockEdge::Top => Vec2::new(
            safe.min.x + (safe.width() - frame_size.x) * 0.5,
            safe.min.y + DOCK_MARGIN_DP,
        ),
        DockEdge::Left => Vec2::new(
            safe.min.x + DOCK_MARGIN_DP,
            safe.min.y + (safe.height() - frame_size.y) * 0.5,
        ),
        DockEdge::Right => Vec2::new(
            safe.max.x - DOCK_MARGIN_DP - frame_size.x,
            safe.min.y + (safe.height() - frame_size.y) * 0.5,
        ),
    };
    let origin = clamp_origin_in_safe(desired_origin, frame_size, safe);
    let frame = Aabb::from_corners(origin, origin + frame_size);

    let mut controls = Vec::with_capacity(count);
    let mut offset = DOCK_PAD_DP;
    for kind in kinds {
        // Only a dock on the top edge has a name wider than a target.
        let width = if kind == NAME_KIND {
            name_width
        } else {
            MIN_TARGET_DP
        };
        let min = if horizontal {
            Vec2::new(frame.min.x + offset, frame.min.y + DOCK_PAD_DP)
        } else {
            Vec2::new(frame.min.x + DOCK_PAD_DP, frame.min.y + offset)
        };
        let rect = Aabb::from_corners(
            min,
            Vec2::new(
                (min.x + width).min(safe.max.x),
                (min.y + MIN_TARGET_DP).min(safe.max.y),
            ),
        );
        controls.push(DockControl { kind, rect });
        offset += width + gap;
    }

    let dividers = dock_group_dividers(&controls, frame, horizontal, gap);

    DockLayout {
        size_class,
        edge,
        safe,
        frame,
        collapsed: false,
        controls,
        dividers,
    }
}

/// Builds `1 dp` hairline group dividers centered in the gap between adjacent
/// controls of different [`DockGroup`]s.
fn dock_group_dividers(
    controls: &[DockControl],
    frame: Aabb,
    horizontal: bool,
    gap: f32,
) -> Vec<Aabb> {
    let mut dividers = Vec::new();
    if gap < DIVIDER_MIN_GAP_DP {
        return dividers;
    }
    for pair in controls.windows(2) {
        if dock_control_group(pair[0].kind) == dock_control_group(pair[1].kind) {
            continue;
        }
        if horizontal {
            let space = pair[1].rect.min.x - pair[0].rect.max.x;
            if space >= DIVIDER_MIN_GAP_DP {
                let mid_x = f32::midpoint(pair[0].rect.max.x, pair[1].rect.min.x);
                let y0 = (frame.min.y + DOCK_PAD_DP + DIVIDER_INSET_DP).min(frame.center().y);
                let y1 = (frame.max.y - DOCK_PAD_DP - DIVIDER_INSET_DP).max(frame.center().y);
                if y1 > y0 {
                    dividers.push(Aabb::from_corners(
                        Vec2::new(mid_x - 0.5, y0),
                        Vec2::new(mid_x + 0.5, y1),
                    ));
                }
            }
        } else {
            let space = pair[1].rect.min.y - pair[0].rect.max.y;
            if space >= DIVIDER_MIN_GAP_DP {
                let mid_y = f32::midpoint(pair[0].rect.max.y, pair[1].rect.min.y);
                let x0 = (frame.min.x + DOCK_PAD_DP + DIVIDER_INSET_DP).min(frame.center().x);
                let x1 = (frame.max.x - DOCK_PAD_DP - DIVIDER_INSET_DP).max(frame.center().x);
                if x1 > x0 {
                    dividers.push(Aabb::from_corners(
                        Vec2::new(x0, mid_y - 0.5),
                        Vec2::new(x1, mid_y + 0.5),
                    ));
                }
            }
        }
    }
    dividers
}

/// Computes the anchored origin for a floating popover of `size` attached to
/// `dock`, clamped strictly inside `dock.safe`.
fn anchor_popover_origin(dock: &DockLayout, kind: ActivePopover, size: Vec2) -> Vec2 {
    let anchor = dock
        .controls
        .iter()
        .find(|c| {
            c.kind == DockControlKind::OpenPopover(kind)
                || matches!(
                    (c.kind, kind),
                    (DockControlKind::Shape(_), ActivePopover::Shapes)
                        | (DockControlKind::Tool(Tool::Pen), ActivePopover::Pen)
                        | (DockControlKind::Tool(Tool::Eraser), ActivePopover::Eraser)
                )
        })
        .map_or_else(|| dock.frame.center(), |c| c.rect.center());
    let desired = match dock.edge {
        DockEdge::Top => Vec2::new(anchor.x - size.x * 0.5, dock.frame.max.y + FLOAT_GAP_DP),
        DockEdge::Left => Vec2::new(dock.frame.max.x + FLOAT_GAP_DP, anchor.y - size.y * 0.5),
        DockEdge::Right => Vec2::new(
            dock.frame.min.x - FLOAT_GAP_DP - size.x,
            anchor.y - size.y * 0.5,
        ),
    };
    clamp_origin_in_safe(desired, size, dock.safe)
}

/// Builds local controls and size for the Style dock popover.
fn layout_style_popover() -> (Vec2, Vec<DockControl>) {
    let pad = POPOVER_PAD_DP;
    let gap = MIN_GAP_DP;
    let btn = MIN_TARGET_DP;
    let content_w = PALETTE_LEN as f32 * btn + (PALETTE_LEN - 1) as f32 * gap;
    let mut controls = Vec::new();
    for idx in 0..PALETTE_LEN {
        if let Some(id) = ColorId::new(idx as u8) {
            let x = pad + idx as f32 * (btn + gap);
            controls.push(DockControl {
                kind: DockControlKind::ColorDot(id),
                rect: Aabb::from_corners(Vec2::new(x, pad), Vec2::new(x + btn, pad + btn)),
            });
        }
    }
    (Vec2::new(content_w + 2.0 * pad, btn + 2.0 * pad), controls)
}

/// Builds local controls and size for the Zoom dock popover.
fn layout_zoom_popover() -> (Vec2, Vec<DockControl>) {
    let pad = POPOVER_PAD_DP;
    let gap = MIN_GAP_DP;
    let btn = MIN_TARGET_DP;
    let item_w = 200.0_f32;
    let mut controls = Vec::new();
    let mut y = pad;
    for zoom_kind in [
        DockControlKind::ResetView,
        DockControlKind::FitView,
        DockControlKind::ToggleMinimap,
    ] {
        controls.push(DockControl {
            kind: zoom_kind,
            rect: Aabb::from_corners(Vec2::new(pad, y), Vec2::new(pad + item_w, y + btn)),
        });
        y += btn + gap;
    }
    (Vec2::new(item_w + 2.0 * pad, y - gap + pad), controls)
}

/// Builds local controls and size for the export panel: five rows in equal
/// columns. Every control is always there, so the panel does not jump (T244).
fn layout_export_popover(safe: Aabb) -> (Vec2, Vec<DockControl>) {
    let pad = POPOVER_PAD_DP;
    let gap = MIN_GAP_DP;
    let btn = MIN_TARGET_DP;
    let width = (safe.width() - 2.0 * FLOAT_GAP_DP).clamp(0.0, EXPORT_PANEL_DP);
    let content_w = (width - 2.0 * pad).max(0.0);
    let rows: [&[ExportControl]; 5] = [
        &[
            ExportControl::What(ExportWhat::Page),
            ExportControl::What(ExportWhat::Screen),
            ExportControl::What(ExportWhat::Selection),
        ],
        &[
            ExportControl::Format(ExportFormat::Png),
            ExportControl::Format(ExportFormat::Svg),
            ExportControl::Format(ExportFormat::Draw),
        ],
        &[ExportControl::Transparent],
        &[
            ExportControl::To(ExportDestination::Gallery),
            ExportControl::To(ExportDestination::Folder),
        ],
        &[
            ExportControl::To(ExportDestination::Share),
            ExportControl::To(ExportDestination::Clipboard),
        ],
    ];
    let mut controls = Vec::new();
    let mut y = pad;
    for row in rows {
        let count = row.len() as f32;
        let column = ((content_w - (count - 1.0) * gap) / count).max(0.0);
        let mut x = pad;
        for &control in row {
            controls.push(DockControl {
                kind: DockControlKind::Export(control),
                rect: Aabb::from_corners(Vec2::new(x, y), Vec2::new(x + column, y + btn)),
            });
            x += column + gap;
        }
        y += btn + gap;
    }
    (Vec2::new(width, y - gap + pad), controls)
}

/// Lays out the active dock popover (`Style`, `Shapes`, `Zoom`, or `Export`),
/// clamped strictly inside `dock.safe`, or returns `None` when no popover is
/// open or the dock is collapsed (M1, M4).
#[must_use]
pub fn layout_popover(
    dock: &DockLayout,
    state: &TabletUiState,
    editor: &Editor,
) -> Option<PopoverLayout> {
    if dock.collapsed || state.popover == ActivePopover::None {
        return None;
    }
    let kind = state.popover;
    let mut local_labels = Vec::new();
    let (size, local_controls) = match kind {
        ActivePopover::None => return None,
        ActivePopover::Drawing => drawing_menu::layout(dock.safe, state.save_failed),
        ActivePopover::Style => layout_style_popover(),
        ActivePopover::Zoom => layout_zoom_popover(),
        ActivePopover::Export => layout_export_popover(dock.safe),
        ActivePopover::Insert => crate::shell::insert_menu::layout(dock.safe),
        ActivePopover::Pen | ActivePopover::Eraser | ActivePopover::Shapes => {
            // Text and Select are in the panel only when the dock lacks them.
            let text = DockControlKind::Tool(Tool::Text);
            let extra = !dock.controls.iter().any(|control| control.kind == text);
            let options = tool_options::layout(kind, dock.safe, editor, extra)?;
            local_labels = options.labels;
            (options.size, options.controls)
        }
    };

    let origin = anchor_popover_origin(dock, kind, size);
    let frame = Aabb::from_corners(origin, origin + size);
    let controls = local_controls
        .into_iter()
        .map(|ctrl| DockControl {
            kind: ctrl.kind,
            rect: translate_rect(ctrl.rect, origin),
        })
        .collect();

    Some(PopoverLayout {
        kind,
        frame,
        controls,
        labels: local_labels
            .into_iter()
            .map(|(text, rect)| (text, translate_rect(rect, origin)))
            .collect(),
    })
}

/// Lays out the active selection-bar sub-popover (`Color` or `Overflow`),
/// clamped strictly inside `safe`.
fn layout_selection_sub_popover(
    popover: SelectionSubPopover,
    frame: Aabb,
    safe: Aabb,
) -> (Option<Aabb>, Vec<SelectionControl>) {
    let pad = DOCK_PAD_DP;
    let gap = MIN_GAP_DP;
    let btn = MIN_TARGET_DP;
    match popover {
        SelectionSubPopover::None => (None, Vec::new()),
        SelectionSubPopover::Color => {
            let sub_w = PALETTE_LEN as f32 * btn + (PALETTE_LEN - 1) as f32 * gap + 2.0 * pad;
            let sub_h = btn + 2.0 * pad;
            let sub_size = Vec2::new(sub_w, sub_h);
            let desired_y = if frame.max.y + FLOAT_GAP_DP + sub_h <= safe.max.y {
                frame.max.y + FLOAT_GAP_DP
            } else {
                frame.min.y - FLOAT_GAP_DP - sub_h
            };
            let sub_origin = clamp_origin_in_safe(
                Vec2::new(frame.center().x - sub_w * 0.5, desired_y),
                sub_size,
                safe,
            );
            let sub_rect = Aabb::from_corners(sub_origin, sub_origin + sub_size);
            let swatches = (0..PALETTE_LEN)
                .filter_map(|i| {
                    let id = ColorId::new(i as u8)?;
                    let sx = sub_rect.min.x + pad + i as f32 * (btn + gap);
                    let sy = sub_rect.min.y + pad;
                    Some(SelectionControl {
                        kind: SelectionControlKind::Color(id),
                        rect: Aabb::from_corners(Vec2::new(sx, sy), Vec2::new(sx + btn, sy + btn)),
                    })
                })
                .collect();
            (Some(sub_rect), swatches)
        }
        SelectionSubPopover::Overflow => {
            let items = [
                SelectionControlKind::Paste,
                SelectionControlKind::CopyImage,
                SelectionControlKind::SelectAll,
                SelectionControlKind::Raise,
                SelectionControlKind::Lower,
                SelectionControlKind::ToTop,
                SelectionControlKind::ToBottom,
                SelectionControlKind::Align(Side::Left),
                SelectionControlKind::Align(Side::Right),
                SelectionControlKind::Align(Side::Top),
                SelectionControlKind::Align(Side::Bottom),
                SelectionControlKind::Distribute(Axis::Horizontal),
                SelectionControlKind::Distribute(Axis::Vertical),
            ];
            let cols = 4_usize;
            let rows = items.len().div_ceil(cols);
            let cell_w = 84.0_f32;
            let sub_pad = 8.0_f32;
            let sub_w = cols as f32 * cell_w + (cols - 1) as f32 * gap + 2.0 * sub_pad;
            let sub_h = rows as f32 * btn + (rows - 1) as f32 * gap + 2.0 * sub_pad;
            let sub_size = Vec2::new(sub_w, sub_h);
            let desired_y = if frame.max.y + FLOAT_GAP_DP + sub_h <= safe.max.y {
                frame.max.y + FLOAT_GAP_DP
            } else {
                frame.min.y - FLOAT_GAP_DP - sub_h
            };
            let sub_origin =
                clamp_origin_in_safe(Vec2::new(frame.max.x - sub_w, desired_y), sub_size, safe);
            let sub_rect = Aabb::from_corners(sub_origin, sub_origin + sub_size);
            let buttons = items
                .into_iter()
                .enumerate()
                .map(|(idx, kind)| {
                    let col = idx % cols;
                    let row = idx / cols;
                    let bx = sub_rect.min.x + sub_pad + col as f32 * (cell_w + gap);
                    let by = sub_rect.min.y + sub_pad + row as f32 * (btn + gap);
                    SelectionControl {
                        kind,
                        rect: Aabb::from_corners(
                            Vec2::new(bx, by),
                            Vec2::new(bx + cell_w, by + btn),
                        ),
                    }
                })
                .collect();
            (Some(sub_rect), buttons)
        }
    }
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
    if editor.selection().is_empty()
        || editor.active_gesture().is_some()
        || editor.text_edit().is_some()
        || editor.palette().is_some()
        || editor.sheet().is_some()
    {
        return None;
    }
    let world_bounds = editor.selection_bounds()?;
    let screen_a = editor.camera().world_to_screen(world_bounds.min);
    let screen_b = editor.camera().world_to_screen(world_bounds.max);
    if !screen_a.is_finite() || !screen_b.is_finite() {
        return None;
    }
    let sel = Aabb::from_corners(screen_a, screen_b);
    let safe = safe_rect(viewport, insets);

    let [third, fourth] = if image_edit::selected_image(editor).is_some() {
        [SelectionControlKind::Crop, SelectionControlKind::DarkPaper]
    } else {
        [SelectionControlKind::Cut, SelectionControlKind::ToggleColor]
    };
    let primary_kinds = [
        SelectionControlKind::Duplicate,
        SelectionControlKind::Copy,
        third,
        fourth,
        SelectionControlKind::Lock,
        SelectionControlKind::Delete,
        SelectionControlKind::ToggleOverflow,
    ];
    let pad = DOCK_PAD_DP;
    let gap = MIN_GAP_DP;
    let btn = MIN_TARGET_DP;
    let bar_w =
        primary_kinds.len() as f32 * btn + (primary_kinds.len() - 1) as f32 * gap + 2.0 * pad;
    let bar_h = btn + 2.0 * pad;
    let clearance = SELECTION_CLEARANCE_DP;
    let bar_size = Vec2::new(bar_w, bar_h);
    let frame = place_bar(sel, clearance, clearance, bar_size, safe, dock);
    let controls: Vec<SelectionControl> = primary_kinds
        .into_iter()
        .enumerate()
        .map(|(i, kind)| {
            let cx = frame.min.x + pad + i as f32 * (btn + gap);
            let cy = frame.min.y + pad;
            SelectionControl {
                kind,
                rect: Aabb::from_corners(Vec2::new(cx, cy), Vec2::new(cx + btn, cy + btn)),
            }
        })
        .collect();

    let (sub_frame, sub_controls) =
        layout_selection_sub_popover(state.selection_popover, frame, safe);

    Some(SelectionBarLayout {
        frame,
        controls,
        sub_frame,
        sub_controls,
    })
}

/// The place of a bar of `size` for `target`: `above` it, or `below` it when
/// there is no room, inside `safe` and off the dock.
pub(crate) fn place_bar(
    target: Aabb,
    above: f32,
    below: f32,
    size: Vec2,
    safe: Aabb,
    dock: &DockLayout,
) -> Aabb {
    let (bar_w, bar_h) = (size.x, size.y);
    let mut min_x = safe.min.x;
    let mut max_x = (safe.max.x - bar_w).max(safe.min.x);
    if !dock.collapsed {
        match dock.edge {
            DockEdge::Left => {
                min_x = (dock.frame.max.x + FLOAT_GAP_DP).clamp(safe.min.x, max_x);
            }
            DockEdge::Right => {
                max_x = (dock.frame.min.x - FLOAT_GAP_DP - bar_w).clamp(safe.min.x, max_x);
            }
            DockEdge::Top => {}
        }
    }
    let x = (target.center().x - bar_w * 0.5).clamp(min_x, max_x.max(min_x));

    let above_y = target.min.y - above - bar_h;
    let below_y = target.max.y + below;
    let above_rect =
        Aabb::from_corners(Vec2::new(x, above_y), Vec2::new(x + bar_w, above_y + bar_h));
    let below_rect =
        Aabb::from_corners(Vec2::new(x, below_y), Vec2::new(x + bar_w, below_y + bar_h));
    let dock_clear = |r: Aabb| dock.collapsed || disjoint(r, dock.frame);

    let y = if above_rect.min.y >= safe.min.y
        && above_rect.max.y <= safe.max.y
        && dock_clear(above_rect)
    {
        above_y
    } else if below_rect.min.y >= safe.min.y
        && below_rect.max.y <= safe.max.y
        && dock_clear(below_rect)
    {
        below_y
    } else {
        let min_y = if !dock.collapsed && dock.edge == DockEdge::Top {
            (dock.frame.max.y + FLOAT_GAP_DP).min((safe.max.y - bar_h).max(safe.min.y))
        } else {
            safe.min.y
        };
        let max_y = (safe.max.y - bar_h).max(min_y);
        below_y.clamp(min_y, max_y)
    };

    let origin = clamp_origin_in_safe(Vec2::new(x, y), size, safe);
    Aabb::from_corners(origin, origin + size)
}

/// A tap on `tool` while it is in use: opens or closes its options.
fn toggle_tool_options(tool: Tool, state: &mut TabletUiState) -> TabletRoute {
    state.selection_popover = SelectionSubPopover::None;
    let open = state.popover;
    state.popover = match tool_options::panel_of(tool) {
        Some(panel) if panel != open => panel,
        _ => ActivePopover::None,
    };
    if open == state.popover {
        TabletRoute::Swallow
    } else {
        TabletRoute::Redraw
    }
}

/// A tap on `tool` in the Shapes panel, which only Text and Select close.
fn choose_shape_option(tool: Tool, state: &mut TabletUiState, editor: &Editor) -> TabletRoute {
    let closes = matches!(tool, Tool::Text | Tool::Select);
    if closes {
        state.popover = ActivePopover::None;
    }
    if editor.tool() != tool {
        TabletRoute::Apply(Command::SetTool(tool))
    } else if closes {
        TabletRoute::Redraw
    } else {
        TabletRoute::Swallow
    }
}

/// Converts a hit [`DockControlKind`] into a [`TabletRoute`] and updates
/// `state`.
fn route_dock_control(
    kind: DockControlKind,
    state: &mut TabletUiState,
    editor: &Editor,
) -> TabletRoute {
    match kind {
        DockControlKind::Shape(tool) => {
            state.selection_popover = SelectionSubPopover::None;
            if editor.tool() == tool {
                state.popover = if state.popover == ActivePopover::Shapes {
                    ActivePopover::None
                } else {
                    ActivePopover::Shapes
                };
                TabletRoute::Redraw
            } else {
                state.popover = ActivePopover::None;
                TabletRoute::Apply(Command::SetTool(tool))
            }
        }
        DockControlKind::Export(control) => route_export_control(control, state, editor),
        DockControlKind::DrawingMenu(action) => TabletRoute::DrawingMenu(action),
        DockControlKind::Insert(item) => {
            if item.is_enabled(state.paste_kind(editor)) {
                state.popover = ActivePopover::None;
                TabletRoute::Insert(item)
            } else {
                TabletRoute::Swallow
            }
        }
        DockControlKind::Grip => {
            state.popover = ActivePopover::None;
            state.selection_popover = SelectionSubPopover::None;
            state.dragging_grip = true;
            TabletRoute::Redraw
        }
        DockControlKind::Tool(tool) if editor.tool() == tool => toggle_tool_options(tool, state),
        DockControlKind::Tool(tool) => {
            state.popover = ActivePopover::None;
            TabletRoute::Apply(Command::SetTool(tool))
        }
        DockControlKind::ColorDot(id) => {
            state.popover = ActivePopover::None;
            TabletRoute::Apply(Command::SetColor(id))
        }
        DockControlKind::OpenPopover(pop) => {
            state.popover = if state.popover == pop {
                ActivePopover::None
            } else {
                pop
            };
            if state.popover == ActivePopover::Export {
                state.export = state.export.opened();
            }
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Redraw
        }
        DockControlKind::Undo => {
            state.popover = ActivePopover::None;
            TabletRoute::Apply(Command::Undo)
        }
        DockControlKind::Redo => {
            state.popover = ActivePopover::None;
            TabletRoute::Apply(Command::Redo)
        }
        DockControlKind::WidthDown => TabletRoute::Apply(Command::WidthDown),
        DockControlKind::WidthUp => TabletRoute::Apply(Command::WidthUp),
        DockControlKind::Numbering => TabletRoute::Apply(Command::ToggleNumbering),
        DockControlKind::GridCols(delta) => TabletRoute::Apply(Command::GridCols(delta)),
        DockControlKind::GridRows(delta) => TabletRoute::Apply(Command::GridRows(delta)),
        DockControlKind::ResetView => {
            state.popover = ActivePopover::None;
            TabletRoute::Apply(Command::ResetView)
        }
        DockControlKind::FitView => {
            state.popover = ActivePopover::None;
            TabletRoute::Apply(Command::FitView)
        }
        DockControlKind::ToggleMinimap => {
            state.minimap_pinned = !state.minimap_pinned;
            TabletRoute::Redraw
        }
        DockControlKind::ToggleCollapse => {
            state.popover = ActivePopover::None;
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Apply(Command::ToggleToolbar)
        }
        DockControlKind::ShapeOption(tool) => choose_shape_option(tool, state, editor),
        DockControlKind::Smoothing(level) => TabletRoute::Smoothing(level),
        DockControlKind::KeepProportions => {
            state.keep_proportions = !state.keep_proportions;
            TabletRoute::Redraw
        }
        DockControlKind::ClearInk => {
            if tool_options::can_clear(editor) {
                state.popover = ActivePopover::None;
                TabletRoute::Apply(Command::Page(PageAction::Clear, None))
            } else {
                TabletRoute::Swallow
            }
        }
    }
}

/// Converts a hit [`SelectionControlKind`] into a [`TabletRoute`] and updates
/// `state`.
fn route_selection_control(
    kind: SelectionControlKind,
    state: &mut TabletUiState,
    editor: &Editor,
) -> TabletRoute {
    match kind {
        SelectionControlKind::Duplicate => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Apply(Command::Duplicate)
        }
        SelectionControlKind::Copy => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Apply(Command::Copy)
        }
        SelectionControlKind::Cut => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Apply(Command::Cut)
        }
        SelectionControlKind::ToggleColor => {
            state.popover = ActivePopover::None;
            state.selection_popover = match state.selection_popover {
                SelectionSubPopover::Color => SelectionSubPopover::None,
                SelectionSubPopover::None | SelectionSubPopover::Overflow => {
                    SelectionSubPopover::Color
                }
            };
            TabletRoute::Redraw
        }
        SelectionControlKind::Lock => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Apply(Command::LockSelection)
        }
        SelectionControlKind::Delete => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Apply(Command::DeleteSelection)
        }
        SelectionControlKind::ToggleOverflow => {
            state.popover = ActivePopover::None;
            state.selection_popover = if state.selection_popover == SelectionSubPopover::Overflow {
                SelectionSubPopover::None
            } else {
                SelectionSubPopover::Overflow
            };
            TabletRoute::Redraw
        }
        SelectionControlKind::Crop => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::CropImage
        }
        SelectionControlKind::DarkPaper => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::ToggleDarkPaper
        }
        SelectionControlKind::Color(id) => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Apply(Command::SetColor(id))
        }
        SelectionControlKind::Paste => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::PasteClipboard
        }
        SelectionControlKind::CopyImage => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Export(ExportRequest {
                what: ExportWhat::Selection,
                format: ExportFormat::Png,
                transparent: state.export.transparent,
                to: ExportDestination::Clipboard,
                page: editor.page(),
            })
        }
        SelectionControlKind::SelectAll => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Apply(Command::SelectAll)
        }
        SelectionControlKind::Raise => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Apply(Command::RaiseSelection)
        }
        SelectionControlKind::Lower => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Apply(Command::LowerSelection)
        }
        SelectionControlKind::ToTop => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Apply(Command::SelectionToTop)
        }
        SelectionControlKind::ToBottom => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Apply(Command::SelectionToBottom)
        }
        SelectionControlKind::Align(side) => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Apply(Command::Align(side))
        }
        SelectionControlKind::Distribute(axis) => {
            state.selection_popover = SelectionSubPopover::None;
            TabletRoute::Apply(Command::Distribute(axis))
        }
    }
}

/// Returns whether logical dp point `pos` lands on any active tablet touch UI
/// surface (floating dock, collapsed pill, open popover, or selection bar), so
/// single-finger taps reach the UI even when `finger_draws` is `false`.
#[must_use]
pub fn hits_ui(
    viewport: Vec2,
    insets: SafeInsets,
    state: &TabletUiState,
    editor: &Editor,
    pos: Vec2,
) -> bool {
    if !pos.is_finite() {
        return false;
    }
    if state.dragging_grip
        || state.popover != ActivePopover::None
        || state.selection_popover != SelectionSubPopover::None
    {
        return true;
    }
    if layout_tex_bar(viewport, insets, state, editor).is_some_and(|bar| {
        bar.frame.contains(pos) || bar.popover.is_some_and(|(frame, _)| frame.contains(pos))
    }) {
        return true;
    }
    let dock = layout_dock(viewport, insets, state, editor);
    if dock.frame.contains(pos)
        || layout_page_buttons(viewport, insets, state, editor)
            .is_some_and(|pages| pages.frame.contains(pos))
    {
        return true;
    }
    let free = text_selection::free_area(viewport, insets, state, editor);
    layout_selection_bar(viewport, insets, &dock, state, editor)
        .or_else(|| text_selection::layout_text_bar(viewport, insets, &dock, state, editor))
        .is_some_and(|bar| bar.frame.contains(pos))
        || text_selection::handle_at(editor, free, pos).is_some()
}

/// A tap on one control of the export panel (T244).
fn route_export_control(
    control: ExportControl,
    state: &mut TabletUiState,
    editor: &Editor,
) -> TabletRoute {
    let has_selection = editor.selection_bounds().is_some();
    if !state.export.is_enabled(control, has_selection) {
        return TabletRoute::Swallow;
    }
    if let ExportControl::To(to) = control
        && let Some(request) = state.export.request(to, editor.page(), has_selection)
    {
        state.popover = ActivePopover::None;
        return TabletRoute::Export(request);
    }
    state.export = state.export.chosen(control, has_selection);
    TabletRoute::Redraw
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
    if is_shape_tool(editor.tool()) {
        state.last_shape = Some(editor.tool());
    }
    let dock = layout_dock(viewport, insets, state, editor);

    if state.dragging_grip {
        match event {
            InputEvent::PointerMove { pos, .. } => {
                state.dock_edge = snap_dock_edge(pos, dock.safe);
                return TabletRoute::Redraw;
            }
            InputEvent::PointerUp { pos, .. } => {
                state.dock_edge = snap_dock_edge(pos, dock.safe);
                state.dragging_grip = false;
                return TabletRoute::Redraw;
            }
            InputEvent::PointerDown { .. }
            | InputEvent::Scroll { .. }
            | InputEvent::KeyDown { .. }
            | InputEvent::KeyUp { .. }
            | InputEvent::Char { .. }
            | InputEvent::Pressure { .. }
            | InputEvent::Paste(_)
            | InputEvent::PasteGrid(_)
            | InputEvent::Resize { .. } => {}
        }
    }

    if let Some(routed) = text_selection::route_held(&mut state.text, editor, &event) {
        return routed;
    }
    let free = text_selection::free_area(viewport, insets, state, editor);

    let InputEvent::PointerDown {
        pos,
        button: PointerButton::Left,
        mods,
    } = event
    else {
        return text_selection::route_text(state, editor, free, event);
    };

    if !pos.is_finite() {
        return TabletRoute::Forward(event);
    }

    // 0. TeX accessory bar, drawn above everything else (T236).
    if let Some(bar) = layout_tex_bar(viewport, insets, state, editor)
        && let Some(routed) = route_tex_bar(&bar, state, pos)
    {
        return routed;
    }

    // 1. Active dock popover.
    if let Some(popover) = layout_popover(&dock, state, editor) {
        if let Some(ctrl) = popover.controls.iter().find(|c| c.rect.contains(pos)) {
            return route_dock_control(ctrl.kind, state, editor);
        }
        if popover.frame.contains(pos) {
            return TabletRoute::Swallow;
        }
    }

    if let Some(pages) = layout_page_buttons(viewport, insets, state, editor)
        && pages.frame.contains(pos)
    {
        return route_page_buttons(&pages, state, editor, pos);
    }

    // 2. Floating dock / collapsed pill.
    if let Some(ctrl) = dock.controls.iter().find(|c| c.rect.contains(pos)) {
        return route_dock_control(ctrl.kind, state, editor);
    }
    if dock.frame.contains(pos) {
        return TabletRoute::Swallow;
    }

    // 3. Contextual selection bar and its sub-popovers.
    if let Some(bar) = layout_selection_bar(viewport, insets, &dock, state, editor) {
        if let Some(ctrl) = bar.sub_controls.iter().find(|c| c.rect.contains(pos)) {
            return route_selection_control(ctrl.kind, state, editor);
        }
        if bar.sub_frame.is_some_and(|f| f.contains(pos)) {
            return TabletRoute::Swallow;
        }
        if let Some(ctrl) = bar.controls.iter().find(|c| c.rect.contains(pos)) {
            return route_selection_control(ctrl.kind, state, editor);
        }
        if bar.frame.contains(pos) {
            return TabletRoute::Swallow;
        }
    }

    if let Some(bar) = text_selection::layout_text_bar(viewport, insets, &dock, state, editor)
        && let Some(routed) = text_selection::route_text_bar(&bar, state, editor, pos)
    {
        return routed;
    }

    // 4. Dismiss any open popover on outside tap.
    if state.popover != ActivePopover::None || state.selection_popover != SelectionSubPopover::None
    {
        state.popover = ActivePopover::None;
        state.selection_popover = SelectionSubPopover::None;
        return TabletRoute::Redraw;
    }

    // 5. Enlarged 48 dp selection corner resize handles (T1).
    if let Some(handles) = editor.selection_handles()
        && let Some((_, center)) = hit_selection_handle(&handles, pos, metrics)
    {
        return TabletRoute::Forward(InputEvent::PointerDown {
            pos: center,
            button: PointerButton::Left,
            mods,
        });
    }

    // 6. The handles and the caret of an open text (T282).
    text_selection::route_text(state, editor, free, event)
}

/// Routes a tap on the page buttons at `pos`: the number opens the panel, an
/// enabled end turns the page, and anything else is swallowed.
fn route_page_buttons(
    pages: &PageButtonsLayout,
    state: &mut TabletUiState,
    editor: &Editor,
    pos: Vec2,
) -> TabletRoute {
    let page = editor.page();
    match pages.hit(pos) {
        Some(PageButton::Number) => {
            state.popover = ActivePopover::None;
            TabletRoute::OpenPages
        }
        Some(button @ PageButton::Previous) if page_button_enabled(button, editor) => {
            TabletRoute::Apply(Command::GoToPage(page - 1))
        }
        Some(button @ PageButton::Next) if page_button_enabled(button, editor) => {
            TabletRoute::Apply(Command::GoToPage(page + 1))
        }
        Some(PageButton::Previous | PageButton::Next) | None => TabletRoute::Swallow,
    }
}

/// Draws a centred ASCII label inside `rect`.
pub(crate) fn draw_centered_text<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    label: &str,
    rect: Aabb,
    color: Color,
) {
    let size = ui_text::measure(label, LABEL_TEXT_PX);
    let x = rect.center().x - size.width * 0.5;
    let y = rect.center().y + size.offset_y * 0.5;
    ctx.draw_menu_label(label, x, y, LABEL_TEXT_PX, color);
}

/// Returns a square bounding box of `size_dp` centred inside `rect`.
fn centered_icon_box(rect: Aabb, size_dp: f32) -> Aabb {
    let half = size_dp.min(rect.width().min(rect.height())) * 0.5;
    let center = rect.center();
    Aabb::from_corners(
        center - Vec2::new(half, half),
        center + Vec2::new(half, half),
    )
}

/// Draws a circular colour swatch dot inside `rect` with an outer selection
/// ring when `selected` is true.
fn draw_color_swatch<G: Gpu>(ctx: &mut RenderCtx<G>, rect: Aabb, id: ColorId, selected: bool) {
    let center = rect.center();
    let max_r = rect.width().min(rect.height()) * 0.5;
    let dot_r = SWATCH_RADIUS_DP.min((max_r - 2.0).max(1.0));
    if selected {
        let ring_r = SWATCH_RING_RADIUS_DP.min(max_r);
        ui_shapes::draw_circle_ring(ctx, center, ring_r, 2.0, hex_color(theme::TOOLBAR_ACTIVE));
    }
    ui_shapes::draw_circle(ctx, center, dot_r, rgba_color(palette(id)));
}

/// Draws a vector icon paired with a concise text label centred horizontally
/// inside a wide popover button. Falls back to a centred icon if `rect` is too
/// narrow.
fn draw_icon_and_label<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    icon: Icon,
    label: &str,
    rect: Aabb,
    color: Color,
) {
    let size = ui_text::measure(label, LABEL_TEXT_PX);
    let gap = 6.0_f32;
    let total_w = POPOVER_ICON_SIZE_DP + gap + size.width;
    if total_w + 8.0 > rect.width() {
        let box_rect = centered_icon_box(rect, ICON_SIZE_DP);
        ui_shapes::icon(ctx, icon, box_rect, ICON_STROKE_DP, color);
        return;
    }
    let start_x = rect.center().x - total_w * 0.5;
    let cy = rect.center().y;
    let half = POPOVER_ICON_SIZE_DP * 0.5;
    let icon_rect = Aabb::from_corners(
        Vec2::new(start_x, cy - half),
        Vec2::new(start_x + POPOVER_ICON_SIZE_DP, cy + half),
    );
    ui_shapes::icon(ctx, icon, icon_rect, POPOVER_ICON_STROKE_DP, color);
    ctx.draw_menu_label(
        label,
        start_x + POPOVER_ICON_SIZE_DP + gap,
        cy + size.offset_y * 0.5,
        LABEL_TEXT_PX,
        color,
    );
}

/// Whether a dock or popover control is currently highlighted as active.
fn dock_control_is_active(kind: DockControlKind, editor: &Editor, state: TabletUiState) -> bool {
    let helpers = editor.helpers();
    match kind {
        DockControlKind::Tool(t) => editor.tool() == t,
        DockControlKind::OpenPopover(pop) => state.popover == pop,
        DockControlKind::Numbering => helpers.numbering,
        DockControlKind::ToggleMinimap => state.minimap_pinned,
        DockControlKind::ShapeOption(tool) => editor.tool() == tool,
        DockControlKind::Smoothing(level) => editor.smoothing() == level,
        DockControlKind::KeepProportions => state.keep_proportions,
        DockControlKind::Shape(tool) => {
            editor.tool() == tool || state.popover == ActivePopover::Shapes
        }
        DockControlKind::Export(control) => state
            .export
            .is_active(control, editor.selection_bounds().is_some()),
        DockControlKind::Grip
        | DockControlKind::ColorDot(_)
        | DockControlKind::Undo
        | DockControlKind::Redo
        | DockControlKind::WidthDown
        | DockControlKind::WidthUp
        | DockControlKind::GridCols(_)
        | DockControlKind::GridRows(_)
        | DockControlKind::ResetView
        | DockControlKind::FitView
        | DockControlKind::DrawingMenu(_)
        | DockControlKind::Insert(_)
        | DockControlKind::ClearInk
        | DockControlKind::ToggleCollapse => false,
    }
}

/// Whether a dock or popover control is currently disabled.
fn dock_control_is_disabled(kind: DockControlKind, editor: &Editor, state: TabletUiState) -> bool {
    match kind {
        DockControlKind::Undo => !editor.can_undo(),
        DockControlKind::Redo => !editor.can_redo(),
        DockControlKind::Export(control) => !state
            .export
            .is_enabled(control, editor.selection_bounds().is_some()),
        DockControlKind::Insert(item) => !item.is_enabled(state.paste_kind(editor)),
        DockControlKind::ClearInk => !crate::shell::tool_options::can_clear(editor),
        DockControlKind::ShapeOption(_)
        | DockControlKind::Smoothing(_)
        | DockControlKind::KeepProportions
        | DockControlKind::Grip
        | DockControlKind::Shape(_)
        | DockControlKind::Tool(_)
        | DockControlKind::ColorDot(_)
        | DockControlKind::OpenPopover(_)
        | DockControlKind::WidthDown
        | DockControlKind::WidthUp
        | DockControlKind::Numbering
        | DockControlKind::GridCols(_)
        | DockControlKind::GridRows(_)
        | DockControlKind::ResetView
        | DockControlKind::FitView
        | DockControlKind::ToggleMinimap
        | DockControlKind::DrawingMenu(_)
        | DockControlKind::ToggleCollapse => false,
    }
}

/// Returns the ASCII display label for a dock or popover control.
/// Pure icon controls and colour swatches return `""`.
fn dock_control_label<'a>(
    kind: DockControlKind,
    editor: &Editor,
    state: TabletUiState,
    owned_label: &'a mut String,
) -> &'a str {
    match kind {
        DockControlKind::Grip
        | DockControlKind::Tool(_)
        | DockControlKind::ColorDot(_)
        | DockControlKind::Shape(_)
        | DockControlKind::Export(_)
        | DockControlKind::OpenPopover(
            ActivePopover::None
            | ActivePopover::Style
            | ActivePopover::Shapes
            | ActivePopover::Export
            | ActivePopover::Insert
            | ActivePopover::Drawing
            | ActivePopover::Pen
            | ActivePopover::Eraser,
        )
        | DockControlKind::Insert(_)
        | DockControlKind::Undo
        | DockControlKind::Redo
        | DockControlKind::WidthDown
        | DockControlKind::WidthUp
        | DockControlKind::DrawingMenu(_)
        | DockControlKind::GridCols(_)
        | DockControlKind::GridRows(_)
        | DockControlKind::ToggleCollapse => "",
        DockControlKind::OpenPopover(ActivePopover::Zoom) => {
            let pct = (editor.camera().zoom() * 100.0).round() as i32;
            *owned_label = format!("{pct}%");
            owned_label.as_str()
        }
        DockControlKind::Numbering => "Number the shapes",
        DockControlKind::ShapeOption(tool) => crate::shell::tool_options::tool_name(tool),
        DockControlKind::Smoothing(level) => match level {
            SmoothingLevel::Off => "Off",
            SmoothingLevel::Low => "Low",
            SmoothingLevel::Medium => "Medium",
            SmoothingLevel::High => "High",
        },
        DockControlKind::KeepProportions => "Keep proportions",
        DockControlKind::ClearInk => "Clear the ink on this page",
        DockControlKind::ResetView => "Reset 100%",
        DockControlKind::FitView => "Fit View",
        DockControlKind::ToggleMinimap => {
            if state.minimap_pinned {
                "Minimap On"
            } else {
                "Minimap"
            }
        }
    }
}

/// Draws the fill and the ring behind a button.
fn draw_chrome<G: Gpu>(ctx: &mut RenderCtx<G>, rect: Aabb, chrome: ControlChrome) {
    match chrome {
        ControlChrome::Borderless | ControlChrome::Swatch => {}
        ControlChrome::ActivePill => {
            let fill = hex_color(theme::TOOLBAR_ACTIVE_FILL);
            ui_shapes::fill(ctx, rect, BUTTON_RADIUS_DP, fill);
            let accent = hex_color(theme::TOOLBAR_ACTIVE);
            ui_shapes::ring(ctx, rect, BUTTON_RADIUS_DP, 1.5, accent);
        }
        ControlChrome::SubtlePill => {
            ui_shapes::fill(ctx, rect, BUTTON_RADIUS_DP, hex_color(theme::MENU_KEY_FILL));
            let border = hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA);
            ui_shapes::ring(ctx, rect, BUTTON_RADIUS_DP, 1.0, border);
        }
    }
}

/// Draws the name button of the dock with `text`, the cut name (T248).
fn draw_name_button<G: Gpu>(ctx: &mut RenderCtx<G>, rect: Aabb, text: &str, open: bool) {
    draw_chrome(ctx, rect, dock_control_chrome(NAME_KIND, open));
    let color = if open {
        hex_color(theme::MENU_ACTIVE_BRIGHT)
    } else {
        hex_color(theme::TOOLBAR_TEXT)
    };
    let size = ui_text::measure(text, NAME_TEXT_PX);
    ctx.draw_menu_label(
        text,
        rect.center().x - size.width * 0.5,
        rect.center().y + size.offset_y * 0.5,
        NAME_TEXT_PX,
        color,
    );
}

/// Draws one row of the drawing menu, or its *Try again* button (T248).
fn draw_menu_row<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    action: DrawingMenuAction,
    rect: Aabb,
    drawing: &OpenDrawing,
) {
    let text = hex_color(theme::TOOLBAR_TEXT);
    if action == DrawingMenuAction::TryAgain {
        draw_chrome(ctx, rect, ControlChrome::SubtlePill);
        draw_icon_and_label(ctx, action.icon(), action.label(), rect, text);
        return;
    }
    let disabled = action == DrawingMenuAction::Duplicate && drawing.path.is_none();
    let color = if disabled {
        hex_color_alpha(theme::TOOLBAR_TEXT, theme::TOOLBAR_DISABLED_ALPHA)
    } else {
        text
    };
    let icon_left = rect.min.x + MENU_ROW_INSET_DP;
    let half = POPOVER_ICON_SIZE_DP * 0.5;
    let icon_box = Aabb::from_corners(
        Vec2::new(icon_left, rect.center().y - half),
        Vec2::new(icon_left + POPOVER_ICON_SIZE_DP, rect.center().y + half),
    );
    ui_shapes::icon(ctx, action.icon(), icon_box, POPOVER_ICON_STROKE_DP, color);

    let x = icon_box.max.x + MENU_ROW_INSET_DP;
    let width = rect.max.x - x;
    let mut line = |label: &str, px: u16, center_y: f32, color: Color| {
        let label = drawings_screen::cut(label, px, width);
        let size = ui_text::measure(&label, px);
        ctx.draw_menu_label(&label, x, center_y + size.offset_y * 0.5, px, color);
    };
    if action == DrawingMenuAction::Rename {
        let state_color = match drawing.save {
            SaveState::Saved => hex_color(theme::MENU_DIM_TEXT),
            SaveState::NotSaved(_) => hex_color(theme::RED),
        };
        let cy = rect.center().y;
        line(&drawing.name, NAME_TEXT_PX, cy - 10.0, color);
        line(&drawing.save.label(), LABEL_TEXT_PX, cy + 12.0, state_color);
    } else {
        line(action.label(), LABEL_TEXT_PX, rect.center().y, color);
    }
}

/// Draws one dock or popover button.
fn draw_dock_control<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    ctrl: &DockControl,
    editor: &Editor,
    state: TabletUiState,
    edge: DockEdge,
    collapsed: bool,
    in_popover: bool,
) {
    let bright = hex_color(theme::MENU_ACTIVE_BRIGHT);
    let text = hex_color(theme::TOOLBAR_TEXT);
    let muted = hex_color(theme::MENU_DIM_TEXT);

    if let DockControlKind::ColorDot(id) = ctrl.kind {
        draw_color_swatch(ctx, ctrl.rect, id, editor.style().color == id);
        return;
    }

    let is_disabled = dock_control_is_disabled(ctrl.kind, editor, state);
    // A choice that cannot be made is only dimmed (the page of a `.draw`).
    let is_active = !is_disabled && dock_control_is_active(ctrl.kind, editor, state);
    let chrome = if in_popover {
        if is_active {
            ControlChrome::ActivePill
        } else {
            ControlChrome::SubtlePill
        }
    } else {
        dock_control_chrome(ctrl.kind, is_active)
    };

    draw_chrome(ctx, ctrl.rect, chrome);

    let fg = if is_active {
        bright
    } else if is_disabled {
        hex_color_alpha(theme::TOOLBAR_TEXT, theme::TOOLBAR_DISABLED_ALPHA)
    } else if matches!(
        ctrl.kind,
        DockControlKind::Grip
            | DockControlKind::ToggleCollapse
            | DockControlKind::OpenPopover(ActivePopover::Zoom)
    ) {
        muted
    } else {
        text
    };

    let mut owned_label = String::new();
    let label = if let DockControlKind::Export(control) = ctrl.kind {
        control_label(control, ctrl.rect.width() < EXPORT_NARROW_DP)
    } else {
        dock_control_label(ctrl.kind, editor, state, &mut owned_label)
    };

    if let Some(icon) = dock_control_icon(ctrl.kind, edge, collapsed) {
        if label.is_empty() {
            let icon_box = centered_icon_box(ctrl.rect, ICON_SIZE_DP);
            ui_shapes::icon(ctx, icon, icon_box, ICON_STROKE_DP, fg);
        } else {
            draw_icon_and_label(ctx, icon, label, ctrl.rect, fg);
        }
        return;
    }

    draw_centered_text(ctx, label, ctrl.rect, fg);
}

/// Draws a row of the insert menu as those of the drawing menu, with the note
/// under the label (T259).
fn draw_insert_row<G: Gpu>(ctx: &mut RenderCtx<G>, item: InsertItem, rect: Aabb, paste: PasteKind) {
    let enabled = item.is_enabled(paste);
    let (icon, label, note) = (item.icon(), item.label(), item.note(paste));
    draw_icon_row(ctx, icon, label, note, enabled, rect);
}

/// Draws the panel of a menu, as that of a popover.
pub(crate) fn draw_menu_panel<G: Gpu>(ctx: &mut RenderCtx<G>, frame: Aabb) {
    let panel_bg = hex_color_alpha(theme::MENU_ISLAND, theme::MENU_PANEL_ALPHA);
    let border = hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA);
    ui_shapes::fill(ctx, frame, CARD_RADIUS_DP, panel_bg);
    ui_shapes::ring(ctx, frame, CARD_RADIUS_DP, 1.0, border);
}

/// Draws one menu row: an icon, the words and, under them, `note` when it is
/// not empty. A row that is not `enabled` is dim.
pub(crate) fn draw_icon_row<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    icon: ui_shapes::Icon,
    label: &str,
    note: &str,
    enabled: bool,
    rect: Aabb,
) {
    let (color, note_color) = if enabled {
        (
            hex_color(theme::TOOLBAR_TEXT),
            hex_color(theme::MENU_DIM_TEXT),
        )
    } else {
        let dim = hex_color_alpha(theme::TOOLBAR_TEXT, theme::TOOLBAR_DISABLED_ALPHA);
        (dim, dim)
    };
    let icon_left = rect.min.x + MENU_ROW_INSET_DP;
    let half = POPOVER_ICON_SIZE_DP * 0.5;
    let icon_box = Aabb::from_corners(
        Vec2::new(icon_left, rect.center().y - half),
        Vec2::new(icon_left + POPOVER_ICON_SIZE_DP, rect.center().y + half),
    );
    ui_shapes::icon(ctx, icon, icon_box, POPOVER_ICON_STROKE_DP, color);

    let x = icon_box.max.x + MENU_ROW_INSET_DP;
    let width = rect.max.x - x;
    let mut line = |label: &str, center_y: f32, color: Color| {
        let label = drawings_screen::cut(label, LABEL_TEXT_PX, width);
        let size = ui_text::measure(&label, LABEL_TEXT_PX);
        let baseline = center_y + size.offset_y * 0.5;
        ctx.draw_menu_label(&label, x, baseline, LABEL_TEXT_PX, color);
    };
    let cy = rect.center().y;
    if note.is_empty() {
        line(label, cy, color);
    } else {
        line(label, cy - 10.0, color);
        line(note, cy + 12.0, note_color);
    }
}

/// Draws the 4-tier visual stroke-thickness bar strip between `WidthDown` and
/// `WidthUp` inside the Style popover.
fn draw_stroke_width_strip<G: Gpu>(ctx: &mut RenderCtx<G>, popover: &PopoverLayout, width_px: f32) {
    let down = popover
        .controls
        .iter()
        .find(|c| c.kind == DockControlKind::WidthDown);
    let up = popover
        .controls
        .iter()
        .find(|c| c.kind == DockControlKind::WidthUp);
    let (Some(down), Some(up)) = (down, up) else {
        return;
    };
    let left = down.rect.max.x + MIN_GAP_DP;
    let right = up.rect.min.x - MIN_GAP_DP;
    if right <= left + 16.0 {
        return;
    }
    let strip_rect = Aabb::from_corners(
        Vec2::new(left, down.rect.min.y),
        Vec2::new(right, down.rect.max.y),
    );
    ui_shapes::fill(
        ctx,
        strip_rect,
        BUTTON_RADIUS_DP,
        hex_color(theme::MENU_KEY_FILL),
    );
    ui_shapes::ring(
        ctx,
        strip_rect,
        BUTTON_RADIUS_DP,
        1.0,
        hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA),
    );

    let active_tier = stroke_width_tier(width_px);
    let bar_widths = [2.0_f32, 4.0, 6.0, 8.5];
    let cell_w = strip_rect.width() / 4.0;
    let cy = strip_rect.center().y;
    let bar_h = 22.0_f32;
    let active_color = hex_color(theme::MENU_ACTIVE_BRIGHT);
    let filled_color = hex_color(theme::TOOLBAR_ACTIVE);
    let idle_color = hex_color(theme::MENU_MUTED);

    for (tier, &thickness) in bar_widths.iter().enumerate() {
        let cx = strip_rect.min.x + (tier as f32 + 0.5) * cell_w;
        let color = match tier.cmp(&active_tier) {
            std::cmp::Ordering::Equal => active_color,
            std::cmp::Ordering::Less => filled_color,
            std::cmp::Ordering::Greater => idle_color,
        };
        let bar = Aabb::from_corners(
            Vec2::new(cx - thickness * 0.5, cy - bar_h * 0.5),
            Vec2::new(cx + thickness * 0.5, cy + bar_h * 0.5),
        );
        ui_shapes::fill(ctx, bar, thickness * 0.5, color);
    }
}

/// Concise label shown alongside the vector icon inside wide overflow
/// sub-popover cells of the contextual selection bar.
fn selection_overflow_label(kind: SelectionControlKind) -> &'static str {
    match kind {
        SelectionControlKind::Paste => "Paste",
        SelectionControlKind::CopyImage => "Image",
        SelectionControlKind::SelectAll => "All",
        SelectionControlKind::Raise => "Raise",
        SelectionControlKind::Lower => "Lower",
        SelectionControlKind::ToTop | SelectionControlKind::Align(Side::Top) => "Top",
        SelectionControlKind::ToBottom | SelectionControlKind::Align(Side::Bottom) => "Bot",
        SelectionControlKind::Align(Side::Left) => "Left",
        SelectionControlKind::Align(Side::Right) => "Right",
        SelectionControlKind::Distribute(Axis::Horizontal) => "Dist H",
        SelectionControlKind::Distribute(Axis::Vertical) => "Dist V",
        SelectionControlKind::Duplicate
        | SelectionControlKind::Copy
        | SelectionControlKind::Cut
        | SelectionControlKind::ToggleColor
        | SelectionControlKind::Lock
        | SelectionControlKind::Crop
        | SelectionControlKind::DarkPaper
        | SelectionControlKind::Delete
        | SelectionControlKind::ToggleOverflow
        | SelectionControlKind::Color(_) => "",
    }
}

/// Draws enlarged `18 dp` tablet corner resize handles over active selection
/// corners (T1).
fn draw_enlarged_handles<G: Gpu>(ctx: &mut RenderCtx<G>, editor: &Editor, metrics: TouchMetrics) {
    if editor.active_gesture().is_some() || editor.palette().is_some() {
        return;
    }
    let Some(handles) = editor.selection_handles() else {
        return;
    };
    let half = metrics.handle_visual_dp * 0.5;
    let handle_fill = hex_color(theme::MENU_ISLAND);
    let handle_ring = hex_color(theme::SELECTION_OUTLINE);
    for center in handles {
        if !center.is_finite() {
            continue;
        }
        let rect = Aabb::from_corners(
            center - Vec2::new(half, half),
            center + Vec2::new(half, half),
        );
        ui_shapes::fill(ctx, rect, 4.0, handle_fill);
        ui_shapes::ring(ctx, rect, 4.0, 2.0, handle_ring);
    }
}

/// Draws the active dock popover (`Style`, `Shapes`, `Zoom`, `Pages` or the
/// drawing menu).
fn draw_popover_overlay<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    popover: &PopoverLayout,
    editor: &Editor,
    state: TabletUiState,
    dock: &DockLayout,
    drawing: &OpenDrawing,
) {
    let panel_bg = hex_color_alpha(theme::MENU_ISLAND, theme::MENU_PANEL_ALPHA);
    let border = hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA);

    ui_shapes::fill(ctx, popover.frame, CARD_RADIUS_DP, panel_bg);
    ui_shapes::ring(ctx, popover.frame, CARD_RADIUS_DP, 1.0, border);
    if matches!(popover.kind, ActivePopover::Pen | ActivePopover::Shapes) {
        draw_stroke_width_strip(ctx, popover, editor.style().width_px);
    }
    for (text, rect) in &popover.labels {
        // A value of the grid, as high as its steppers, is in the middle.
        if rect.height() >= MIN_TARGET_DP {
            draw_centered_text(ctx, text, *rect, hex_color(theme::TOOLBAR_TEXT));
        } else {
            let size = ui_text::measure(text, LABEL_TEXT_PX);
            let y = rect.center().y + size.offset_y * 0.5;
            let color = hex_color(theme::MENU_DIM_TEXT);
            ctx.draw_menu_label(text, rect.min.x, y, LABEL_TEXT_PX, color);
        }
    }
    for ctrl in &popover.controls {
        if let DockControlKind::DrawingMenu(action) = ctrl.kind {
            draw_menu_row(ctx, action, ctrl.rect, drawing);
        } else if let DockControlKind::Insert(item) = ctrl.kind {
            draw_insert_row(ctx, item, ctrl.rect, state.paste_kind(editor));
        } else {
            draw_dock_control(ctx, ctrl, editor, state, dock.edge, dock.collapsed, true);
        }
    }
}

/// Draws the contextual selection bar and its optional Color/Overflow sub-popover.
fn draw_selection_bar_overlay<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    bar: &SelectionBarLayout,
    editor: &Editor,
    state: TabletUiState,
) {
    let panel_bg = hex_color_alpha(theme::MENU_ISLAND, theme::MENU_PANEL_ALPHA);
    let border = hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA);
    let key_fill = hex_color(theme::MENU_KEY_FILL);
    let accent = hex_color(theme::TOOLBAR_ACTIVE);
    let active_fill = hex_color(theme::TOOLBAR_ACTIVE_FILL);
    let bright = hex_color(theme::MENU_ACTIVE_BRIGHT);
    let text = hex_color(theme::TOOLBAR_TEXT);
    let danger = hex_color(theme::RED);

    ui_shapes::fill(ctx, bar.frame, CARD_RADIUS_DP, panel_bg);
    ui_shapes::ring(ctx, bar.frame, CARD_RADIUS_DP, 1.5, accent);
    for ctrl in &bar.controls {
        let active = selection_control_is_active(ctrl.kind, &state, editor);
        if active {
            ui_shapes::fill(ctx, ctrl.rect, BUTTON_RADIUS_DP, active_fill);
            ui_shapes::ring(ctx, ctrl.rect, BUTTON_RADIUS_DP, 1.5, accent);
        }
        if ctrl.kind == SelectionControlKind::ToggleColor {
            let center = ctrl.rect.center();
            let ring_color = if active { accent } else { border };
            ui_shapes::draw_circle_ring(ctx, center, 14.5, 1.8, ring_color);
            ui_shapes::draw_circle(ctx, center, 10.5, rgba_color(palette(editor.style().color)));
            continue;
        }
        let fg = if ctrl.kind == SelectionControlKind::Delete {
            danger
        } else if active {
            bright
        } else {
            text
        };
        if let Some(icon) = selection_control_icon(ctrl.kind) {
            let icon_box = centered_icon_box(ctrl.rect, ICON_SIZE_DP);
            ui_shapes::icon(ctx, icon, icon_box, ICON_STROKE_DP, fg);
        }
    }
    if let Some(sub_frame) = bar.sub_frame {
        ui_shapes::fill(ctx, sub_frame, CARD_RADIUS_DP, panel_bg);
        ui_shapes::ring(ctx, sub_frame, CARD_RADIUS_DP, 1.0, border);
        for ctrl in &bar.sub_controls {
            if let SelectionControlKind::Color(id) = ctrl.kind {
                draw_color_swatch(ctx, ctrl.rect, id, editor.style().color == id);
            } else {
                ui_shapes::fill(ctx, ctrl.rect, BUTTON_RADIUS_DP, key_fill);
                ui_shapes::ring(ctx, ctrl.rect, BUTTON_RADIUS_DP, 1.0, border);
                let label = selection_overflow_label(ctrl.kind);
                if let Some(icon) = selection_control_icon(ctrl.kind) {
                    if label.is_empty() {
                        let icon_box = centered_icon_box(ctrl.rect, ICON_SIZE_DP);
                        ui_shapes::icon(ctx, icon, icon_box, ICON_STROKE_DP, text);
                    } else {
                        draw_icon_and_label(ctx, icon, label, ctrl.rect, text);
                    }
                } else {
                    draw_centered_text(ctx, label, ctrl.rect, text);
                }
            }
        }
    }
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
    drawing: &OpenDrawing,
) {
    let island_bg = hex_color_alpha(theme::MENU_ISLAND, theme::MENU_ISLAND_ALPHA);
    let border = hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA);

    draw_enlarged_handles(ctx, editor, metrics);
    // A press that only places the caret has no handle.
    let selected = editor.text_edit().is_some_and(|e| e.selection().is_some());
    if selected || state.text.is_holding() {
        let free = text_selection::free_area(viewport, insets, state, editor);
        text_selection::draw_handles(ctx, editor, free);
    }

    let dock = layout_dock(viewport, insets, state, editor);
    let dock_radius = if dock.collapsed {
        dock.frame.width().min(dock.frame.height()) * 0.5
    } else {
        DOCK_RADIUS_DP
    };
    ui_shapes::fill(ctx, dock.frame, dock_radius, island_bg);
    ui_shapes::ring(ctx, dock.frame, dock_radius, 1.0, border);
    for &div in &dock.dividers {
        ui_shapes::rect_xywh(ctx, div.min.x, div.min.y, div.width(), div.height(), border);
    }
    for ctrl in &dock.controls {
        let name = (ctrl.kind == NAME_KIND)
            .then(|| dock_name(&drawing.name, ctrl.rect))
            .flatten();
        if let Some(name) = name {
            let open = state.popover == ActivePopover::Drawing;
            draw_name_button(ctx, ctrl.rect, &name, open);
        } else {
            draw_dock_control(ctx, ctrl, editor, *state, dock.edge, dock.collapsed, false);
        }
    }

    // Below the popover, which gets a tap on the corner first.
    if let Some(pages) = layout_page_buttons(viewport, insets, state, editor) {
        draw_page_buttons(ctx, &pages, editor);
    }

    if let Some(popover) = layout_popover(&dock, state, editor) {
        draw_popover_overlay(ctx, &popover, editor, *state, &dock, drawing);
    }

    if let Some(bar) = layout_selection_bar(viewport, insets, &dock, state, editor)
        .or_else(|| text_selection::layout_text_bar(viewport, insets, &dock, state, editor))
    {
        draw_selection_bar_overlay(ctx, &bar, editor, *state);
    }

    if let Some(bar) = layout_tex_bar(viewport, insets, state, editor) {
        draw_tex_bar(ctx, &bar, state);
    }
}

/// `‹ n/m ›` in the bottom corner (T251).
fn draw_page_buttons<G: Gpu>(ctx: &mut RenderCtx<G>, pages: &PageButtonsLayout, editor: &Editor) {
    let island = hex_color_alpha(theme::MENU_ISLAND, theme::MENU_ISLAND_ALPHA);
    let border = hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA);
    let radius = pages.frame.height() * 0.5;
    ui_shapes::fill(ctx, pages.frame, radius, island);
    ui_shapes::ring(ctx, pages.frame, radius, 1.0, border);
    for (button, rect, shape) in [
        (PageButton::Previous, pages.previous, Icon::ChevronLeft),
        (PageButton::Next, pages.next, Icon::ChevronRight),
    ] {
        let color = if page_button_enabled(button, editor) {
            theme::TOOLBAR_TEXT
        } else {
            theme::MENU_DIM_TEXT
        };
        let half = Vec2::new(10.0, 10.0);
        let at = Aabb {
            min: rect.center() - half,
            max: rect.center() + half,
        };
        ui_shapes::icon(ctx, shape, at, 2.0, crate::shell::render::hex_color(color));
    }
    let label = page_label(editor);
    let size = crate::shell::ui_text::measure(&label, 16);
    ctx.draw_menu_label(
        &label,
        pages.number.center().x - size.width * 0.5,
        pages.number.center().y + crate::shell::ui_text::measure("A", 16).offset_y * 0.5,
        16,
        crate::shell::render::hex_color(theme::TOOLBAR_TEXT),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::time::{Duration, Instant};

    use draw_sys::android::lifecycle::SafeInsets;

    use crate::core::command::{Axis, Command, Side, Tool};
    use crate::core::editor::Editor;
    use crate::core::geom::{Aabb, Vec2, approx_eq};
    use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
    use crate::core::palette::{ColorId, PALETTE_LEN};
    use crate::shell::export_menu::{
        ExportControl, ExportDestination, ExportFormat, ExportMenu, ExportRequest, ExportWhat,
    };
    use crate::shell::message::{Message, MessageAction, MessageBoard, MessageTap};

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
        assert!(
            !editor.selection().is_empty(),
            "expected selection after SelectAll"
        );
    }

    fn must<T>(opt: Option<T>, msg: &str) -> T {
        let Some(value) = opt else {
            panic!("{msg}");
        };
        value
    }

    fn must_ok<T, E: std::fmt::Debug>(res: Result<T, E>, msg: &str) -> T {
        match res {
            Ok(value) => value,
            Err(err) => panic!("{msg}: {err:?}"),
        }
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

    // ---- T251 page buttons ---------------------------------------------------

    const EDGES: [DockEdge; 3] = [DockEdge::Top, DockEdge::Left, DockEdge::Right];
    const HANDS: [Handedness; 2] = [Handedness::RightHanded, Handedness::LeftHanded];

    /// `count` blank pages, showing `page`.
    fn editor_with_pages(viewport: Vec2, count: usize, page: usize) -> Editor {
        let mut editor = editor_with_viewport(viewport);
        editor.apply(Command::GoToPage(count - 1));
        editor.apply(Command::GoToPage(page));
        assert_eq!((editor.page_count(), editor.page()), (count, page));
        editor
    }

    /// The page buttons with no insets, which must show.
    fn page_corner(viewport: Vec2, state: &TabletUiState, editor: &Editor) -> PageButtonsLayout {
        let found = layout_page_buttons(viewport, SafeInsets::default(), state, editor);
        must(found, "page buttons")
    }

    /// A press at `pos`, with no insets.
    fn press_at(
        viewport: Vec2,
        state: &mut TabletUiState,
        editor: &Editor,
        pos: Vec2,
    ) -> TabletRoute {
        let metrics = TouchMetrics::for_dpi(1.0);
        let insets = SafeInsets::default();
        route(viewport, insets, metrics, state, editor, left_down(pos))
    }

    #[test]
    fn page_buttons_sit_opposite_the_hand() {
        let edged = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 12.0,
            right: 48.0,
        };
        for (w, h) in [(1280.0, 800.0), (800.0, 1280.0), (540.0, 900.0)] {
            let viewport = Vec2::new(w, h);
            for insets in [SafeInsets::default(), edged] {
                for dock_edge in EDGES {
                    for handedness in HANDS {
                        for collapsed in [false, true] {
                            // Arrange
                            let label = format!(
                                "{w}x{h} {insets:?} {dock_edge:?} {handedness:?} {collapsed}"
                            );
                            let mut editor = editor_with_pages(viewport, 3, 1);
                            if collapsed {
                                editor.apply(Command::ToggleToolbar);
                            }
                            let state = TabletUiState {
                                dock_edge,
                                handedness,
                                ..TabletUiState::default()
                            };
                            let dock = layout_dock(viewport, insets, &state, &editor);
                            assert_eq!(dock.collapsed, collapsed);

                            // Act
                            let found = layout_page_buttons(viewport, insets, &state, &editor);

                            // Assert
                            let found = must(found, &label);
                            let frame = found.frame;
                            let safe = safe_rect(viewport, insets);
                            assert_inside(frame, safe, &label);
                            assert!(safe.max.y - frame.max.y <= 16.0, "{label}: {frame:?}");
                            assert!(frame.min.x >= 32.0 - 1e-3, "{label}: {frame:?}");
                            assert!(frame.max.x <= w - 32.0 + 1e-3, "{label}: {frame:?}");
                            assert!(rects_disjoint(frame, dock.frame), "{label}: dock");
                            let on_left = frame.center().x < w * 0.5;
                            assert_eq!(on_left, handedness == Handedness::RightHanded, "{label}");

                            // Always `‹ n/m ›`, whatever the hand.
                            assert!(found.previous.max.x <= found.number.min.x + 1e-3);
                            assert!(found.number.max.x <= found.next.min.x + 1e-3);
                            for (button, rect) in [
                                (PageButton::Previous, found.previous),
                                (PageButton::Number, found.number),
                                (PageButton::Next, found.next),
                            ] {
                                assert_inside(rect, frame, &label);
                                assert!(rect.width() >= MIN_TARGET_DP - 1e-3, "{label}");
                                assert!(rect.height() >= MIN_TARGET_DP - 1e-3, "{label}");
                                assert_eq!(found.hit(rect.center()), Some(button), "{label}");
                            }
                            assert_eq!(found.hit(frame.min - Vec2::new(4.0, 4.0)), None);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn dock_has_no_page_controls() {
        const ZOOM: DockControlKind = DockControlKind::OpenPopover(ActivePopover::Zoom);
        for (w, h) in [(1440.0, 900.0), (800.0, 1280.0), (540.0, 900.0)] {
            let viewport = Vec2::new(w, h);
            let editor = editor_with_pages(viewport, 3, 1);
            for dock_edge in EDGES {
                let state = TabletUiState {
                    dock_edge,
                    ..TabletUiState::default()
                };
                let dock = layout_dock(viewport, SafeInsets::default(), &state, &editor);
                for control in &dock.controls {
                    let moves = dock_control_group(control.kind) == DockGroup::Navigation;
                    assert!(!moves || control.kind == ZOOM, "{w}x{h}: {control:?}");
                }
            }
        }
    }

    #[test]
    fn message_clears_the_page_buttons() {
        let message = Message::page_cleared(1, true, 7);
        let insets = SafeInsets::default();
        for handedness in HANDS {
            let state = TabletUiState {
                handedness,
                ..TabletUiState::default()
            };

            // A narrow window: they would meet, so the message goes above.
            let narrow = Vec2::new(400.0, 900.0);
            let editor = editor_with_pages(narrow, 3, 1);
            let buttons = page_corner(narrow, &state, &editor).frame;
            let frame = layout_message(narrow, insets, &state, &editor, &message).frame;
            let gap = buttons.min.y - frame.max.y;
            assert!((gap - FLOAT_GAP_DP).abs() < 1e-2, "{frame:?} {buttons:?}");

            // A wide one: both at the bottom.
            let wide = Vec2::new(1280.0, 800.0);
            let editor = editor_with_pages(wide, 3, 1);
            let buttons = page_corner(wide, &state, &editor).frame;
            let frame = layout_message(wide, insets, &state, &editor, &message).frame;
            assert!(rects_disjoint(frame, buttons));
            let gap = wide.y - frame.max.y;
            assert!((gap - FLOAT_GAP_DP).abs() < 1e-2, "{frame:?}");
        }
    }

    #[test]
    fn page_buttons_hide_while_the_tex_bar_shows() {
        let viewport = Vec2::new(1280.0, 800.0);
        let insets = SafeInsets::default();
        for ime in [0, 300] {
            let state = tex_state(ime, false);
            let writing = editor_with_open_text(viewport);
            assert!(layout_tex_bar(viewport, insets, &state, &writing).is_some());
            assert_eq!(
                layout_page_buttons(viewport, insets, &state, &writing),
                None
            );

            let drawing = editor_with_viewport(viewport);
            assert!(layout_page_buttons(viewport, insets, &state, &drawing).is_some());
        }
    }

    /// The minimap is in the bottom right corner, where the buttons of a
    /// left-handed person are.
    #[test]
    fn page_buttons_clear_the_minimap() {
        let viewport = Vec2::new(1280.0, 800.0);
        let map = must(crate::core::minimap::panel_rect(viewport), "minimap");
        let editor = editor_with_pages(viewport, 3, 1);
        for dock_edge in EDGES {
            for handedness in HANDS {
                let hidden = TabletUiState {
                    dock_edge,
                    handedness,
                    ..TabletUiState::default()
                };
                let pinned = TabletUiState {
                    minimap_pinned: true,
                    ..hidden
                };
                let before = page_corner(viewport, &hidden, &editor).frame;
                let after = page_corner(viewport, &pinned, &editor).frame;
                let dock = layout_dock(viewport, SafeInsets::default(), &pinned, &editor);

                assert!(rects_disjoint(after, map), "{dock_edge:?} {after:?}");
                assert!(rects_disjoint(after, dock.frame), "{dock_edge:?} {after:?}");
                if rects_disjoint(before, map) {
                    assert_eq!(after, before);
                } else {
                    let gap = map.min.y - after.max.y;
                    assert!((gap - FLOAT_GAP_DP).abs() < 1e-2, "{after:?}");
                }
                if dock_edge == DockEdge::Top {
                    let meets = handedness == Handedness::LeftHanded;
                    assert_eq!(!rects_disjoint(before, map), meets, "{before:?}");
                }
            }
        }
    }

    #[test]
    fn page_buttons_stop_at_the_ends() {
        let viewport = Vec2::new(1280.0, 800.0);
        let go = |page| TabletRoute::Apply(Command::GoToPage(page));
        for (count, page, label, previous, next) in [
            (1, 0, "1/1", None, None),
            (3, 0, "1/3", None, Some(1)),
            (3, 1, "2/3", Some(0), Some(2)),
            (3, 2, "3/3", Some(1), None),
            (12, 7, "8/12", Some(6), Some(8)),
        ] {
            let editor = editor_with_pages(viewport, count, page);
            let mut state = TabletUiState::default();
            let found = page_corner(viewport, &state, &editor);

            assert_eq!(page_label(&editor), label);
            assert!(page_button_enabled(PageButton::Number, &editor), "{label}");
            for (button, rect, to) in [
                (PageButton::Previous, found.previous, previous),
                (PageButton::Next, found.next, next),
            ] {
                let pos = rect.center();
                assert_eq!(
                    page_button_enabled(button, &editor),
                    to.is_some(),
                    "{label}"
                );
                let insets = SafeInsets::default();
                assert!(hits_ui(viewport, insets, &state, &editor, pos), "{label}");
                let routed = press_at(viewport, &mut state, &editor, pos);
                assert_eq!(routed, to.map_or(TabletRoute::Swallow, go), "{label}");
                assert_eq!(state, TabletUiState::default(), "{label}");
            }
        }
    }

    #[test]
    fn page_number_opens_the_panel() {
        // Arrange
        let viewport = Vec2::new(1280.0, 800.0);
        let editor = editor_with_pages(viewport, 3, 1);

        // Act, Assert: with or without an open popover, which closes.
        for popover in [ActivePopover::None, ActivePopover::Zoom] {
            let mut state = TabletUiState {
                popover,
                ..TabletUiState::default()
            };
            let pos = page_corner(viewport, &state, &editor).number.center();
            let routed = press_at(viewport, &mut state, &editor, pos);
            assert_eq!(routed, TabletRoute::OpenPages, "{popover:?}");
            assert_eq!(state.popover, ActivePopover::None);
        }

        // Act, Assert: a popover over the corner gets the tap first.
        let low = Vec2::new(540.0, 360.0);
        let editor = editor_with_pages(low, 3, 1);
        let mut covered = 0;
        for (dock_edge, handedness, popover) in [
            (
                DockEdge::Left,
                Handedness::RightHanded,
                ActivePopover::Export,
            ),
            (
                DockEdge::Right,
                Handedness::RightHanded,
                ActivePopover::Export,
            ),
            (
                DockEdge::Right,
                Handedness::LeftHanded,
                ActivePopover::Drawing,
            ),
        ] {
            let mut state = TabletUiState {
                dock_edge,
                handedness,
                popover,
                ..TabletUiState::default()
            };
            let pos = page_corner(low, &state, &editor).number.center();
            let dock = layout_dock(low, SafeInsets::default(), &state, &editor);
            let over = must(layout_popover(&dock, &state, &editor), "popover");
            if over.frame.contains(pos) {
                covered += 1;
                let routed = press_at(low, &mut state, &editor, pos);
                assert_ne!(routed, TabletRoute::OpenPages, "{dock_edge:?}");
            }
        }
        assert!(covered > 0, "no popover is over the corner");
    }

    // ---- T244 export menu ----------------------------------------------------

    /// Presses the control `kind` of the open popover or, if it has none, of
    /// the dock, with no insets.
    fn press_kind(
        state: &mut TabletUiState,
        editor: &Editor,
        viewport: Vec2,
        kind: DockControlKind,
    ) -> TabletRoute {
        let insets = SafeInsets::default();
        let dock = layout_dock(viewport, insets, state, editor);
        let popover = layout_popover(&dock, state, editor);
        let in_popover = popover.iter().flat_map(|popover| &popover.controls);
        let control = in_popover
            .chain(&dock.controls)
            .find(|control| control.kind == kind)
            .unwrap_or_else(|| panic!("no control {kind:?} at {viewport:?}"));
        let metrics = TouchMetrics::for_dpi(1.0);
        let down = left_down(control.rect.center());
        route(viewport, insets, metrics, state, editor, down)
    }

    #[test]
    fn dock_has_export_and_one_shapes_button() {
        use crate::shell::insert_menu::InsertItem;
        use crate::shell::ui_shapes::Icon;

        // Arrange: a fresh editor, so the Shapes button shows Line.
        const NAME: DockControlKind = DockControlKind::OpenPopover(ActivePopover::Drawing);
        const EXPORT: DockControlKind = DockControlKind::OpenPopover(ActivePopover::Export);
        const INSERT: DockControlKind = DockControlKind::OpenPopover(ActivePopover::Insert);
        let [red, blue] = [1, 3].map(|id| must(ColorId::new(id), "colour"));
        let ink = Editor::new().style().color;
        let expanded = vec![
            DockControlKind::Grip,
            NAME,
            DockControlKind::Tool(Tool::Pen),
            DockControlKind::Tool(Tool::Eraser),
            DockControlKind::Shape(Tool::Line),
            DockControlKind::Tool(Tool::Text),
            DockControlKind::Tool(Tool::Select),
            DockControlKind::ColorDot(ColorId::INK),
            DockControlKind::ColorDot(red),
            DockControlKind::ColorDot(blue),
            DockControlKind::OpenPopover(ActivePopover::Style),
            DockControlKind::Undo,
            DockControlKind::Redo,
            DockControlKind::OpenPopover(ActivePopover::Zoom),
            INSERT,
            EXPORT,
            DockControlKind::ToggleCollapse,
        ];
        let medium = vec![
            DockControlKind::Grip,
            NAME,
            DockControlKind::Tool(Tool::Pen),
            DockControlKind::Tool(Tool::Eraser),
            DockControlKind::OpenPopover(ActivePopover::Shapes),
            DockControlKind::ColorDot(ink),
            DockControlKind::OpenPopover(ActivePopover::Style),
            DockControlKind::Undo,
            DockControlKind::Redo,
            INSERT,
            EXPORT,
            DockControlKind::ToggleCollapse,
        ];
        let compact = vec![
            NAME,
            DockControlKind::Tool(Tool::Pen),
            DockControlKind::Tool(Tool::Eraser),
            DockControlKind::OpenPopover(ActivePopover::Style),
            DockControlKind::Undo,
            INSERT,
            EXPORT,
            DockControlKind::ToggleCollapse,
        ];

        for (viewport, dock_edge, expected) in [
            (Vec2::new(1440.0, 900.0), DockEdge::Top, &expanded),
            (Vec2::new(1280.0, 800.0), DockEdge::Top, &expanded),
            (Vec2::new(1440.0, 900.0), DockEdge::Left, &medium),
            (Vec2::new(1440.0, 900.0), DockEdge::Right, &medium),
            (Vec2::new(800.0, 1280.0), DockEdge::Top, &medium),
            (Vec2::new(540.0, 900.0), DockEdge::Top, &compact),
        ] {
            for handedness in [Handedness::RightHanded, Handedness::LeftHanded] {
                // Act
                let state = TabletUiState {
                    dock_edge,
                    handedness,
                    ..TabletUiState::default()
                };
                let editor = editor_with_viewport(viewport);
                let dock = layout_dock(viewport, SafeInsets::default(), &state, &editor);

                // Assert
                let kinds: Vec<_> = dock.controls.iter().map(|c| c.kind).collect();
                let mut expected = expected.clone();
                if handedness == Handedness::LeftHanded {
                    expected.reverse();
                }
                assert_eq!(kinds, expected, "{viewport:?} {dock_edge:?} {handedness:?}");
            }
        }

        // Look and group of the new buttons.
        let shape = DockControlKind::Shape(Tool::Rect);
        let icon = |kind| dock_control_icon(kind, DockEdge::Top, false);
        assert_eq!(icon(EXPORT), Some(Icon::Export));
        assert_eq!(icon(shape), Some(Icon::from_tool(Tool::Rect)));
        assert_eq!(
            icon(DockControlKind::Export(ExportControl::Transparent)),
            None
        );
        assert_eq!(icon(INSERT), Some(Icon::Plus));
        assert_eq!(dock_control_group(EXPORT), DockGroup::Menu);
        assert_eq!(dock_control_group(INSERT), DockGroup::Menu);
        assert_eq!(dock_control_group(shape), DockGroup::Tools);
        for item in InsertItem::ALL {
            let row = DockControlKind::Insert(item);
            assert_eq!(icon(row), Some(item.icon()));
            assert_eq!(dock_control_group(row), DockGroup::Menu);
        }
        for kind in [EXPORT, INSERT, shape] {
            assert_eq!(dock_control_chrome(kind, false), ControlChrome::Borderless);
            assert_eq!(dock_control_chrome(kind, true), ControlChrome::ActivePill);
        }
    }

    #[test]
    fn shape_button_selects_then_opens_the_shapes() {
        // Arrange
        let viewport = Vec2::new(1280.0, 800.0);
        let mut editor = editor_with_viewport(viewport);
        editor.apply(Command::SetTool(Tool::Pen));
        let mut state = TabletUiState::default();
        let line = DockControlKind::Shape(Tool::Line);
        assert_eq!(shape_button_tool(&state, &editor), Tool::Line);
        assert!(!dock_control_is_active(line, &editor, state));

        // Act, Assert: the first tap selects, and closes another popover.
        state.popover = ActivePopover::Style;
        assert_eq!(
            press_kind(&mut state, &editor, viewport, line),
            TabletRoute::Apply(Command::SetTool(Tool::Line))
        );
        assert_eq!(state.popover, ActivePopover::None);
        editor.apply(Command::SetTool(Tool::Line));
        assert!(dock_control_is_active(line, &editor, state));

        // Act, Assert: the next ones open and close the shapes.
        for popover in [ActivePopover::Shapes, ActivePopover::None] {
            assert_eq!(
                press_kind(&mut state, &editor, viewport, line),
                TabletRoute::Redraw
            );
            assert_eq!(state.popover, popover);
        }

        // Act, Assert: each shape stays on the button after another tool.
        for shape in [
            Tool::Arrow,
            Tool::Rect,
            Tool::Ellipse,
            Tool::Grid,
            Tool::Bucket,
            Tool::Line,
        ] {
            editor.apply(Command::SetTool(shape));
            assert_eq!(shape_button_tool(&state, &editor), shape);
            let _ = route(
                viewport,
                SafeInsets::default(),
                TouchMetrics::for_dpi(1.0),
                &mut state,
                &editor,
                left_move(Vec2::new(640.0, 500.0)),
            );
            assert_eq!(state.last_shape, Some(shape));
            for other in [Tool::Pen, Tool::Text, Tool::Select] {
                editor.apply(Command::SetTool(other));
                assert_eq!(shape_button_tool(&state, &editor), shape);
                assert_eq!(
                    press_kind(&mut state, &editor, viewport, DockControlKind::Shape(shape)),
                    TabletRoute::Apply(Command::SetTool(shape))
                );
                assert_eq!(state.last_shape, Some(shape));
            }
        }
    }

    #[test]
    fn export_panel_routes_every_choice() {
        for viewport in [
            Vec2::new(1280.0, 800.0),
            Vec2::new(800.0, 1280.0),
            Vec2::new(540.0, 900.0),
        ] {
            // Arrange: page 2, with a selection, far from the panel.
            let mut editor = editor_with_viewport(viewport);
            editor.apply(Command::GoToPage(1));
            draw_selected_rect(
                &mut editor,
                Vec2::new(200.0, 600.0),
                Vec2::new(360.0, 700.0),
            );
            let mut state = TabletUiState {
                export: ExportMenu {
                    what: ExportWhat::Screen,
                    format: ExportFormat::Png,
                    transparent: false,
                },
                ..TabletUiState::default()
            };

            // Act, Assert: it opens on this page.
            let open = DockControlKind::OpenPopover(ActivePopover::Export);
            assert_eq!(
                press_kind(&mut state, &editor, viewport, open),
                TabletRoute::Redraw
            );
            assert_eq!(state.popover, ActivePopover::Export);
            assert_eq!(state.export, ExportMenu::default());

            // Act, Assert: each choice changes the menu, and the panel stays.
            let mut menu = state.export;
            for (control, enabled) in [
                (ExportControl::What(ExportWhat::Screen), true),
                (ExportControl::Transparent, false),
                (ExportControl::What(ExportWhat::Selection), true),
                (ExportControl::Transparent, true),
                (ExportControl::Format(ExportFormat::Svg), true),
                (ExportControl::What(ExportWhat::Screen), false),
                (ExportControl::To(ExportDestination::Gallery), false),
                (ExportControl::To(ExportDestination::Clipboard), false),
                (ExportControl::Format(ExportFormat::Draw), true),
                (ExportControl::What(ExportWhat::Page), false),
                (ExportControl::Format(ExportFormat::Png), true),
            ] {
                let answer = press_kind(
                    &mut state,
                    &editor,
                    viewport,
                    DockControlKind::Export(control),
                );
                let expected = if enabled {
                    TabletRoute::Redraw
                } else {
                    TabletRoute::Swallow
                };
                assert_eq!(answer, expected, "{control:?}");
                assert_eq!(state.popover, ActivePopover::Export, "{control:?}");
                menu = menu.chosen(control, true);
                assert_eq!(state.export, menu, "{control:?}");
            }
            assert_eq!(menu.what, ExportWhat::Selection);
            assert!(menu.transparent);

            // Act, Assert: a destination asks for the export and closes it.
            for to in [
                ExportDestination::Gallery,
                ExportDestination::Folder,
                ExportDestination::Share,
                ExportDestination::Clipboard,
            ] {
                state.popover = ActivePopover::Export;
                let control = DockControlKind::Export(ExportControl::To(to));
                assert_eq!(
                    press_kind(&mut state, &editor, viewport, control),
                    TabletRoute::Export(ExportRequest {
                        what: ExportWhat::Selection,
                        format: ExportFormat::Png,
                        transparent: true,
                        to,
                        page: 1,
                    })
                );
                assert_eq!(state.popover, ActivePopover::None);
                assert_eq!(state.export, menu);
            }

            // Act, Assert: no selection, no choice of it.
            let editor = editor_with_viewport(viewport);
            state.popover = ActivePopover::Export;
            let control = DockControlKind::Export(ExportControl::What(ExportWhat::Selection));
            assert_eq!(
                press_kind(&mut state, &editor, viewport, control),
                TabletRoute::Swallow
            );
        }
    }

    #[test]
    fn export_panel_fits_every_window() {
        let some = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 8.0,
            right: 8.0,
        };
        for (width, height) in [
            (1440.0, 900.0),
            (1280.0, 800.0),
            (800.0, 1280.0),
            (540.0, 900.0),
            (400.0, 800.0),
            (1280.0, 400.0),
        ] {
            for insets in [SafeInsets::default(), some] {
                for dock_edge in [DockEdge::Top, DockEdge::Left, DockEdge::Right] {
                    // Arrange
                    let label = format!("{width}x{height} {dock_edge:?} {insets:?}");
                    let viewport = Vec2::new(width, height);
                    let editor = editor_with_viewport(viewport);
                    let mut state = TabletUiState {
                        dock_edge,
                        popover: ActivePopover::Export,
                        ..TabletUiState::default()
                    };

                    // Act
                    let dock = layout_dock(viewport, insets, &state, &editor);
                    let panel = must(layout_popover(&dock, &state, &editor), &label);

                    // Assert
                    let safe = safe_rect(viewport, insets);
                    assert_inside(panel.frame, safe, &label);
                    let panel_width = (safe.width() - 2.0 * FLOAT_GAP_DP).min(520.0);
                    assert!(
                        approx_eq(panel.frame.width(), panel_width, 1e-2),
                        "{label}: {:?}",
                        panel.frame
                    );
                    assert_eq!(panel.controls.len(), 11, "{label}");
                    for (i, control) in panel.controls.iter().enumerate() {
                        assert_inside(control.rect, panel.frame, &label);
                        assert!(
                            control.rect.width() >= MIN_TARGET_DP - 1e-3
                                && control.rect.height() >= MIN_TARGET_DP - 1e-3,
                            "{label}: {control:?}"
                        );
                        for other in &panel.controls[i + 1..] {
                            assert!(
                                rects_disjoint(control.rect, other.rect),
                                "{label}: {control:?} {other:?}"
                            );
                        }
                    }

                    // The panel does not jump when the format changes.
                    state.export.format = ExportFormat::Draw;
                    let other = must(layout_popover(&dock, &state, &editor), &label);
                    assert_eq!(other.frame, panel.frame, "{label}");
                    assert_eq!(other.controls, panel.controls, "{label}");
                }
            }
        }
    }

    /// The insets and docks of the tests of the insert menu (T259).
    fn insert_cases() -> impl Iterator<Item = (SafeInsets, DockEdge)> {
        let some = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 8.0,
            right: 8.0,
        };
        [SafeInsets::default(), some]
            .into_iter()
            .flat_map(|insets| {
                [DockEdge::Top, DockEdge::Left, DockEdge::Right].map(|edge| (insets, edge))
            })
    }

    #[track_caller]
    fn assert_targets_fit(controls: &[DockControl], frame: Aabb, label: &str) {
        for (index, control) in controls.iter().enumerate() {
            assert_inside(control.rect, frame, label);
            let (width, height) = (control.rect.width(), control.rect.height());
            assert!(
                width >= MIN_TARGET_DP - 1e-3 && height >= MIN_TARGET_DP - 1e-3,
                "{label}: {control:?}"
            );
            for other in &controls[index + 1..] {
                assert!(rects_disjoint(control.rect, other.rect), "{label}");
            }
        }
    }

    /// T259 AC-6.
    #[test]
    fn dock_with_insert_fits_every_window() {
        const INSERT: DockControlKind = DockControlKind::OpenPopover(ActivePopover::Insert);
        for (width, height) in [
            (1440.0, 900.0),
            (1280.0, 800.0),
            (800.0, 1280.0),
            (640.0, 800.0),
            (540.0, 900.0),
        ] {
            for (insets, dock_edge) in insert_cases() {
                for handedness in [Handedness::RightHanded, Handedness::LeftHanded] {
                    let label = format!("{width}x{height} {dock_edge:?} {insets:?}");
                    let viewport = Vec2::new(width, height);
                    let editor = editor_with_viewport(viewport);
                    let state = TabletUiState {
                        dock_edge,
                        handedness,
                        ..TabletUiState::default()
                    };
                    let dock = layout_dock(viewport, insets, &state, &editor);
                    assert_inside(dock.frame, safe_rect(viewport, insets), &label);
                    assert_targets_fit(&dock.controls, dock.frame, &label);
                    let count = dock.controls.iter().filter(|c| c.kind == INSERT).count();
                    assert_eq!(count, 1, "{label}");
                }
            }
        }

        // Too narrow for eight buttons: only the `+` goes, then the tools.
        for (width, expected) in [(404.0, 8), (403.0, 7), (400.0, 7), (356.0, 7), (355.0, 6)] {
            let viewport = Vec2::new(width, 800.0);
            let editor = editor_with_viewport(viewport);
            let state = TabletUiState::default();
            let dock = layout_dock(viewport, SafeInsets::default(), &state, &editor);
            let kinds: Vec<_> = dock.controls.iter().map(|c| c.kind).collect();
            assert_eq!(kinds.len(), expected, "{width}: {kinds:?}");
            assert_eq!(kinds.contains(&INSERT), expected == 8, "{width}: {kinds:?}");
            let pen = DockControlKind::Tool(Tool::Pen);
            assert_eq!(kinds.contains(&pen), expected >= 7, "{width}: {kinds:?}");
        }
    }

    /// T259 AC-6.
    #[test]
    fn insert_menu_fits_every_window() {
        use crate::shell::insert_menu::InsertItem;

        for (width, height) in [
            (1440.0, 900.0),
            (1280.0, 800.0),
            (800.0, 1280.0),
            (540.0, 900.0),
            (420.0, 800.0),
            (320.0, 800.0),
            (1280.0, 400.0),
        ] {
            for (insets, dock_edge) in insert_cases() {
                // Arrange
                let label = format!("{width}x{height} {dock_edge:?} {insets:?}");
                let viewport = Vec2::new(width, height);
                let editor = editor_with_viewport(viewport);
                let state = TabletUiState {
                    dock_edge,
                    popover: ActivePopover::Insert,
                    ..TabletUiState::default()
                };

                // Act
                let dock = layout_dock(viewport, insets, &state, &editor);
                let menu = must(layout_popover(&dock, &state, &editor), &label);

                // Assert
                let safe = safe_rect(viewport, insets);
                assert_inside(menu.frame, safe, &label);
                let expected = safe.width().min(350.0);
                assert!(approx_eq(menu.frame.width(), expected, 1e-2), "{label}");
                let kinds: Vec<_> = menu.controls.iter().map(|c| c.kind).collect();
                assert_eq!(kinds, InsertItem::ALL.map(DockControlKind::Insert));
                assert_targets_fit(&menu.controls, menu.frame, &label);
            }
        }

        // A tap on a row closes the menu, but for *Paste* with nothing copied.
        let viewport = Vec2::new(1280.0, 800.0);
        let editor = editor_with_viewport(viewport);
        for item in InsertItem::ALL {
            let mut state = TabletUiState {
                popover: ActivePopover::Insert,
                ..TabletUiState::default()
            };
            let dock = layout_dock(viewport, SafeInsets::default(), &state, &editor);
            let menu = must(layout_popover(&dock, &state, &editor), "menu");
            let row = DockControlKind::Insert(item);
            let row = must(menu.controls.iter().find(|c| c.kind == row), "row").rect;
            let found = route(
                viewport,
                SafeInsets::default(),
                TouchMetrics::for_dpi(1.0),
                &mut state,
                &editor,
                left_down(row.center()),
            );
            let (expected, popover) = if item == InsertItem::Paste {
                (TabletRoute::Swallow, ActivePopover::Insert)
            } else {
                (TabletRoute::Insert(item), ActivePopover::None)
            };
            assert_eq!((found, state.popover), (expected, popover), "{item:?}");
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
            assert!(!dock.controls.is_empty(), "dock has controls: {dock:?}");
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
            ] {
                state.popover = pop;
                let popover = layout_popover(&dock, &state, &editor)
                    .unwrap_or_else(|| panic!("popover {pop:?} missing at {viewport:?}"));
                assert!(
                    !popover.controls.is_empty(),
                    "popover {pop:?} has controls: {popover:?}"
                );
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
                let bar = must(
                    layout_selection_bar(viewport, insets, &dock, &state, &editor),
                    "selection bar visible",
                );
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
                ] {
                    state.popover = pop;
                    let popover = must(layout_popover(&dock, &state, &editor), "popover");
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
                    let bar = must(
                        layout_selection_bar(viewport, insets, &dock, &state, &editor),
                        "selection bar",
                    );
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
        assert!(idle_top.is_empty(), "expected no idle rects: {idle_top:?}");
        assert!(!pen_top.is_empty(), "expected pen rects");
        check_edge_caps(&pen_top);
        assert!(!left_and_pen.is_empty(), "expected left+pen rects");
        check_edge_caps(&left_and_pen);
        assert!(!right_only.is_empty(), "expected right-dock rects");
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
                left_down(find(DockControlKind::OpenPopover(ActivePopover::Drawing)))
            ),
            TabletRoute::Redraw
        );
        assert_eq!(state.popover, ActivePopover::Drawing);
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
    fn style_popover_routes_six_colours() {
        // Arrange
        let viewport = Vec2::new(1440.0, 900.0);
        let insets = SafeInsets::default();
        let metrics = TouchMetrics::for_dpi(1.0);
        let mut editor = editor_with_viewport(viewport);
        editor.apply(Command::SetTool(Tool::Grid));
        let mut state = TabletUiState::default();
        let dock = layout_dock(viewport, insets, &state, &editor);

        let style_trigger = must(
            dock.controls
                .iter()
                .find(|c| c.kind == DockControlKind::OpenPopover(ActivePopover::Style)),
            "Style popover trigger",
        )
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

        let pop = must(layout_popover(&dock, &state, &editor), "Style popover");
        let color_controls: Vec<ColorId> = pop
            .controls
            .iter()
            .filter_map(|c| match c.kind {
                DockControlKind::ColorDot(id) => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(color_controls.len(), PALETTE_LEN);

        // Act 2: route two of the colours
        let c0 = ColorId::INK;
        let c2 = must(ColorId::new(2), "color 2");
        let cases = [
            (DockControlKind::ColorDot(c0), Command::SetColor(c0)),
            (DockControlKind::ColorDot(c2), Command::SetColor(c2)),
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

        let zoom_btn = must(
            dock.controls
                .iter()
                .find(|c| c.kind == DockControlKind::OpenPopover(ActivePopover::Zoom)),
            "Zoom popover button",
        )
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

        let pop = must(layout_popover(&dock, &state, &editor), "Zoom popover");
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
        let mid_bar = must(
            layout_selection_bar(viewport, insets, &mid_dock, &state, &mid_editor),
            "mid selection bar",
        );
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
        let top_bar = must(
            layout_selection_bar(viewport, insets, &top_dock, &state, &top_editor),
            "top selection bar",
        );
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
        let edge_bar = must(
            layout_selection_bar(viewport, insets, &edge_dock, &state, &edge_editor),
            "edge selection bar",
        );
        assert_inside(edge_bar.frame, safe, "edge selection bar");
    }

    fn assert_selection_overflow_routes(
        viewport: Vec2,
        insets: SafeInsets,
        metrics: TouchMetrics,
        state: &mut TabletUiState,
        editor: &Editor,
        overflow_bar: &SelectionBarLayout,
    ) {
        // The image of the selection, with the options of the export panel (T261).
        let copy_image = ExportRequest {
            what: ExportWhat::Selection,
            format: ExportFormat::Png,
            transparent: state.export.transparent,
            to: ExportDestination::Clipboard,
            page: editor.page(),
        };
        let cases = [
            (SelectionControlKind::Paste, TabletRoute::PasteClipboard),
            (
                SelectionControlKind::CopyImage,
                TabletRoute::Export(copy_image),
            ),
            (
                SelectionControlKind::SelectAll,
                TabletRoute::Apply(Command::SelectAll),
            ),
            (
                SelectionControlKind::Raise,
                TabletRoute::Apply(Command::RaiseSelection),
            ),
            (
                SelectionControlKind::Lower,
                TabletRoute::Apply(Command::LowerSelection),
            ),
            (
                SelectionControlKind::ToTop,
                TabletRoute::Apply(Command::SelectionToTop),
            ),
            (
                SelectionControlKind::ToBottom,
                TabletRoute::Apply(Command::SelectionToBottom),
            ),
            (
                SelectionControlKind::Align(Side::Left),
                TabletRoute::Apply(Command::Align(Side::Left)),
            ),
            (
                SelectionControlKind::Align(Side::Right),
                TabletRoute::Apply(Command::Align(Side::Right)),
            ),
            (
                SelectionControlKind::Align(Side::Top),
                TabletRoute::Apply(Command::Align(Side::Top)),
            ),
            (
                SelectionControlKind::Align(Side::Bottom),
                TabletRoute::Apply(Command::Align(Side::Bottom)),
            ),
            (
                SelectionControlKind::Distribute(Axis::Horizontal),
                TabletRoute::Apply(Command::Distribute(Axis::Horizontal)),
            ),
            (
                SelectionControlKind::Distribute(Axis::Vertical),
                TabletRoute::Apply(Command::Distribute(Axis::Vertical)),
            ),
        ];
        for (kind, expected) in cases {
            state.selection_popover = SelectionSubPopover::Overflow;
            let pos = overflow_bar
                .sub_controls
                .iter()
                .find(|c| c.kind == kind)
                .unwrap_or_else(|| panic!("missing overflow control {kind:?}"))
                .rect
                .center();
            assert_eq!(
                route(viewport, insets, metrics, state, editor, left_down(pos)),
                expected,
                "{kind:?}"
            );
        }
    }

    fn assert_selection_color_popover_routes(
        viewport: Vec2,
        insets: SafeInsets,
        metrics: TouchMetrics,
        dock: &DockLayout,
        state: &mut TabletUiState,
        editor: &Editor,
        color_pos: Vec2,
    ) {
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                state,
                editor,
                left_down(color_pos)
            ),
            TabletRoute::Redraw
        );
        assert_eq!(state.selection_popover, SelectionSubPopover::Color);
        let color_bar = must(
            layout_selection_bar(viewport, insets, dock, state, editor),
            "selection bar with color popover",
        );
        let swatches: Vec<_> = color_bar
            .sub_controls
            .iter()
            .filter(|c| matches!(c.kind, SelectionControlKind::Color(_)))
            .collect();
        assert_eq!(swatches.len(), PALETTE_LEN);
        let c3 = must(ColorId::new(3), "color 3");
        let swatch_pos = must(
            color_bar
                .sub_controls
                .iter()
                .find(|c| c.kind == SelectionControlKind::Color(c3)),
            "color 3 swatch",
        )
        .rect
        .center();
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                state,
                editor,
                left_down(swatch_pos)
            ),
            TabletRoute::Apply(Command::SetColor(c3))
        );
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
        let bar = must(
            layout_selection_bar(viewport, insets, &dock, &state, &editor),
            "selection bar",
        );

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
            let pos = find_primary(kind);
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

        // Act / Assert: Colour sub-popover
        assert_selection_color_popover_routes(
            viewport,
            insets,
            metrics,
            &dock,
            &mut state,
            &editor,
            find_primary(SelectionControlKind::ToggleColor),
        );

        // Act / Assert: Overflow sub-popover
        let overflow_pos = find_primary(SelectionControlKind::ToggleOverflow);
        assert_eq!(
            route(
                viewport,
                insets,
                metrics,
                &mut state,
                &editor,
                left_down(overflow_pos)
            ),
            TabletRoute::Redraw
        );
        assert_eq!(state.selection_popover, SelectionSubPopover::Overflow);
        let overflow_bar = must(
            layout_selection_bar(viewport, insets, &dock, &state, &editor),
            "selection bar with overflow",
        );
        assert_selection_overflow_routes(
            viewport,
            insets,
            metrics,
            &mut state,
            &editor,
            &overflow_bar,
        );
    }

    /// T257 AC-4.
    #[test]
    #[expect(clippy::too_many_lines, reason = "one table of the bar and its routes")]
    fn image_selection_bar_has_its_own_actions() {
        use crate::shell::image_edit::testkit::{add_image, editor_with_image};

        // Arrange
        let viewport = Vec2::new(1280.0, 800.0);
        let insets = SafeInsets::default();
        let controls = |editor: &Editor, state: &TabletUiState| {
            let dock = layout_dock(viewport, insets, state, editor);
            let bar = layout_selection_bar(viewport, insets, &dock, state, editor);
            must(bar, "selection bar").controls
        };
        let kinds = |editor: &Editor| -> Vec<SelectionControlKind> {
            let controls = controls(editor, &TabletUiState::default());
            controls.iter().map(|control| control.kind).collect()
        };
        let (mut editor, id) = editor_with_image();

        // Assert: the bar of one image.
        assert_eq!(
            kinds(&editor),
            [
                SelectionControlKind::Duplicate,
                SelectionControlKind::Copy,
                SelectionControlKind::Crop,
                SelectionControlKind::DarkPaper,
                SelectionControlKind::Lock,
                SelectionControlKind::Delete,
                SelectionControlKind::ToggleOverflow,
            ]
        );
        for kind in kinds(&editor) {
            assert!(selection_control_icon(kind).is_some(), "{kind:?}");
        }
        for (kind, icon) in [
            (SelectionControlKind::Crop, Icon::Crop),
            (SelectionControlKind::DarkPaper, Icon::DarkPaper),
        ] {
            assert_eq!(selection_control_icon(kind), Some(icon));
        }

        // Act, Assert: what each button does, with the overflow open.
        for (kind, expected) in [
            (
                SelectionControlKind::Duplicate,
                TabletRoute::Apply(Command::Duplicate),
            ),
            (
                SelectionControlKind::Copy,
                TabletRoute::Apply(Command::Copy),
            ),
            (SelectionControlKind::Crop, TabletRoute::CropImage),
            (
                SelectionControlKind::DarkPaper,
                TabletRoute::ToggleDarkPaper,
            ),
            (
                SelectionControlKind::Lock,
                TabletRoute::Apply(Command::LockSelection),
            ),
            (
                SelectionControlKind::Delete,
                TabletRoute::Apply(Command::DeleteSelection),
            ),
            (SelectionControlKind::ToggleOverflow, TabletRoute::Redraw),
        ] {
            let mut state = TabletUiState {
                selection_popover: SelectionSubPopover::Overflow,
                ..TabletUiState::default()
            };
            let controls = controls(&editor, &state);
            let control = must(controls.iter().find(|c| c.kind == kind), "button");
            let press = left_down(control.rect.center());
            let metrics = TouchMetrics::for_dpi(1.0);
            let found = route(viewport, insets, metrics, &mut state, &editor, press);
            assert_eq!(found, expected, "{kind:?}");
            assert_eq!(
                state.selection_popover,
                SelectionSubPopover::None,
                "{kind:?}"
            );
        }

        // Assert: which buttons are drawn as on.
        for (popover, kind) in [
            (
                SelectionSubPopover::Overflow,
                SelectionControlKind::ToggleOverflow,
            ),
            (
                SelectionSubPopover::Color,
                SelectionControlKind::ToggleColor,
            ),
        ] {
            let mut state = TabletUiState::default();
            assert!(!selection_control_is_active(kind, &state, &editor));
            state.selection_popover = popover;
            assert!(selection_control_is_active(kind, &state, &editor));
        }
        let state = TabletUiState::default();
        for dark in [true, false] {
            assert!(editor.set_image_dark(id, dark));
            for (kind, on) in [
                (SelectionControlKind::DarkPaper, dark),
                (SelectionControlKind::Crop, false),
            ] {
                assert_eq!(selection_control_is_active(kind, &state, &editor), on);
            }
        }

        // Assert: the ordinary bar for anything else.
        let rect = (Vec2::new(900.0, 560.0), Vec2::new(1000.0, 640.0));
        let mut only_rect = editor_with_viewport(viewport);
        draw_selected_rect(&mut only_rect, rect.0, rect.1);
        let (mut two_images, _) = editor_with_image();
        add_image(&mut two_images, Vec2::new(440.0, 540.0));
        two_images.apply(Command::SelectAll);
        let (mut mixed, _) = editor_with_image();
        draw_selected_rect(&mut mixed, rect.0, rect.1);
        for (editor, selected) in [(only_rect, 1), (two_images, 2), (mixed, 2)] {
            assert_eq!(editor.selection().len(), selected);
            assert_eq!(
                kinds(&editor),
                [
                    SelectionControlKind::Duplicate,
                    SelectionControlKind::Copy,
                    SelectionControlKind::Cut,
                    SelectionControlKind::ToggleColor,
                    SelectionControlKind::Lock,
                    SelectionControlKind::Delete,
                    SelectionControlKind::ToggleOverflow,
                ]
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

    /// The rect of the name button, which must be in the dock.
    fn name_rect(dock: &DockLayout) -> Aabb {
        let name = DockControlKind::OpenPopover(ActivePopover::Drawing);
        must(dock.controls.iter().find(|c| c.kind == name), "name").rect
    }

    #[test]
    fn dock_shows_the_drawing_name() {
        let insets = SafeInsets {
            top: 24.0,
            ..SafeInsets::default()
        };
        for (size, edge, width) in [
            ((1440.0, 900.0), DockEdge::Top, 220.0),
            ((1280.0, 800.0), DockEdge::Top, 220.0),
            ((800.0, 1280.0), DockEdge::Top, 160.0),
            ((540.0, 900.0), DockEdge::Top, 48.0),
            ((1440.0, 900.0), DockEdge::Left, 48.0),
            ((1440.0, 900.0), DockEdge::Right, 48.0),
        ] {
            for handedness in [Handedness::RightHanded, Handedness::LeftHanded] {
                let viewport = Vec2::new(size.0, size.1);
                let state = TabletUiState {
                    dock_edge: edge,
                    handedness,
                    ..TabletUiState::default()
                };
                let editor = editor_with_viewport(viewport);
                let dock = layout_dock(viewport, insets, &state, &editor);
                let name = name_rect(&dock);
                assert!((name.width() - width).abs() < 0.1, "{size:?}: {name:?}");
                assert!((name.height() - 48.0).abs() < 0.1, "{size:?}: {name:?}");
                assert_inside(dock.frame, safe_rect(viewport, insets), "dock");
                for (index, control) in dock.controls.iter().enumerate() {
                    assert_inside(control.rect, dock.frame, "control");
                    for other in &dock.controls[index + 1..] {
                        assert!(rects_disjoint(control.rect, other.rect), "{control:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn dock_name_is_cut_to_its_button() {
        let button = |width| Aabb::from_corners(Vec2::ZERO, Vec2::new(width, 48.0));
        assert_eq!(dock_name("A", button(160.0)).as_deref(), Some("A"));
        assert_eq!(dock_name("A", button(48.0)), None);
        for width in [NAME_MIN_DP, NAME_MAX_PORTRAIT_DP, NAME_MAX_LANDSCAPE_DP] {
            let text = must(dock_name(&"Graph ".repeat(12), button(width)), "text");
            assert!(text.starts_with('G') && text.ends_with('…'), "{text}");
            let drawn = crate::shell::ui_text::measure(&text, NAME_TEXT_PX).width;
            assert!(drawn <= width, "{text} is {drawn} wide");
        }
    }

    #[test]
    fn a_cramped_dock_keeps_the_drawing_button() {
        let name = DockControlKind::OpenPopover(ActivePopover::Drawing);
        for (width, count) in [(300.0, 5), (120.0, 2), (90.0, 1)] {
            let viewport = Vec2::new(width, 600.0);
            let editor = editor_with_viewport(viewport);
            let state = TabletUiState::default();
            let dock = layout_dock(viewport, SafeInsets::default(), &state, &editor);
            let kinds: Vec<_> = dock.controls.iter().map(|c| c.kind).collect();
            assert_eq!(kinds.len(), count, "{width}: {kinds:?}");
            assert_eq!(kinds.last(), Some(&DockControlKind::ToggleCollapse));
            assert_eq!(kinds[0] == name, count > 1, "{width}: {kinds:?}");
        }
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

        // Expanded folds the geometric tools into one Shapes button (T244).
        assert!(
            exp.controls
                .iter()
                .any(|c| matches!(c.kind, DockControlKind::Shape(_)))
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
        // Compact keeps a minimal floating bar (7 primary targets + collapse pill).
        assert!(
            cmp.controls.len() <= 8,
            "compact controls: {:?}",
            cmp.controls
        );
        assert!(
            cmp.controls
                .iter()
                .any(|c| c.kind == DockControlKind::OpenPopover(ActivePopover::Drawing))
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
        let grip = must(
            top_dock
                .controls
                .iter()
                .find(|c| c.kind == DockControlKind::Grip),
            "Grip control",
        )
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
            must(
                d.controls
                    .iter()
                    .find(|c| c.kind == DockControlKind::Tool(Tool::Pen)),
                "Pen",
            )
            .rect
            .center()
            .x
        };
        let palette_x = |d: &DockLayout| {
            must(
                d.controls
                    .iter()
                    .find(|c| c.kind == DockControlKind::OpenPopover(ActivePopover::Drawing)),
                "name of the drawing",
            )
            .rect
            .center()
            .x
        };

        // Assert 1: Pen and the name, which comes before it, swap sides
        assert!(pen_x(&right_dock) > palette_x(&right_dock));
        assert!(pen_x(&left_dock) < palette_x(&left_dock));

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

    #[test]
    fn tablet_ui_reflows_expanded_and_medium_within_android_safe_insets_across_rotations() {
        use draw_sys::android::AndroidPlatform;
        use draw_sys::android::lifecycle::{
            ANDROID_MIN_BOTTOM_INSET_DP, ANDROID_MIN_TOP_INSET_DP, AppCmd, ContentRect,
        };
        use draw_sys::platform::Platform;

        // Arrange: Lenovo Tab M11 (1920x1200 <-> 1200x1920 @ 240 dpi = 1.5x)
        // with Android 15 edge-to-edge inset floor enabled.
        let mut platform = AndroidPlatform::new();
        platform.set_edge_to_edge_insets(true);
        let _ = platform.push_cmd(AppCmd::Create);
        let _ = platform.push_cmd(AppCmd::Start);
        let _ = platform.push_cmd(AppCmd::Resume);
        let _ = platform.push_cmd(AppCmd::InitWindow {
            width_px: 1920,
            height_px: 1200,
            density_dpi: 240,
        });
        let _ = platform.push_cmd(AppCmd::ContentRectChanged(ContentRect {
            left: 0,
            top: 36,
            right: 1920,
            bottom: 1152,
        }));

        let mut editor = editor_with_viewport(Vec2::new(1280.0, 800.0));
        draw_selected_rect(
            &mut editor,
            Vec2::new(320.0, 260.0),
            Vec2::new(480.0, 380.0),
        );

        let sequence = [
            (1920_u32, 1200_u32, SizeClass::Expanded),
            (1200, 1920, SizeClass::Medium),
            (1920, 1200, SizeClass::Expanded),
            (1200, 1920, SizeClass::Medium),
            (1920, 1200, SizeClass::Expanded),
            (1200, 1920, SizeClass::Medium),
        ];

        // Act / Assert: every rotation reflows cleanly inside safe_rect even when
        // stale transposed ContentRect callbacks arrive from the prior orientation.
        for (idx, &(w_px, h_px, expected_class)) in sequence.iter().enumerate() {
            let _ = platform.push_cmd(AppCmd::WindowResized {
                width_px: w_px,
                height_px: h_px,
            });
            // Stale transposed ContentRect from the opposite orientation must be ignored.
            let _ = platform.push_cmd(AppCmd::ContentRectChanged(ContentRect {
                left: 0,
                top: 42,
                right: h_px.cast_signed(),
                bottom: w_px.cast_signed().saturating_sub(24),
            }));

            let metrics = platform.window();
            let viewport = Vec2::new(metrics.width, metrics.height);
            let insets = Platform::safe_insets(&platform);
            assert!(
                insets.top >= ANDROID_MIN_TOP_INSET_DP - 1e-4,
                "step {idx}: top inset {insets:?}"
            );
            assert!(
                insets.bottom >= ANDROID_MIN_BOTTOM_INSET_DP - 1e-4,
                "step {idx}: bottom inset {insets:?}"
            );
            assert!(
                approx_eq(insets.left, 0.0, 1e-4) && approx_eq(insets.right, 0.0, 1e-4),
                "step {idx}: unexpected horizontal inset {insets:?}"
            );

            editor.handle(InputEvent::Resize { size: viewport });
            let safe = safe_rect(viewport, insets);

            let mut state = TabletUiState::default();
            let dock = layout_dock(viewport, insets, &state, &editor);
            assert_eq!(dock.size_class, expected_class, "step {idx}");
            assert!(
                dock.frame.min.y >= ANDROID_MIN_TOP_INSET_DP - 1e-3,
                "step {idx}: dock overlaps status bar: {:?}",
                dock.frame
            );
            assert_inside(dock.frame, safe, "dock frame after rotation");
            for ctrl in &dock.controls {
                assert_inside(ctrl.rect, safe, "dock control after rotation");
            }

            for pop in [ActivePopover::Style, ActivePopover::Zoom] {
                state.popover = pop;
                let popover = must(layout_popover(&dock, &state, &editor), "popover");
                assert_inside(popover.frame, safe, "popover frame after rotation");
                for ctrl in &popover.controls {
                    assert_inside(ctrl.rect, safe, "popover control after rotation");
                }
            }

            state.popover = ActivePopover::None;
            let bar = must(
                layout_selection_bar(viewport, insets, &dock, &state, &editor),
                "selection bar",
            );
            assert_inside(bar.frame, safe, "selection bar frame after rotation");
            for ctrl in &bar.controls {
                assert_inside(ctrl.rect, safe, "selection bar control after rotation");
            }
        }
    }

    #[test]
    fn dock_controls_dispatch_vector_icons_without_ascii_abbreviations() {
        use crate::shell::ui_shapes::Icon;

        // Arrange
        let editor = editor_with_viewport(Vec2::new(1280.0, 800.0));
        let state = TabletUiState::default();

        // Act / Assert: every tool maps to its vector icon.
        for tool in Tool::ALL {
            assert_eq!(
                dock_control_icon(DockControlKind::Tool(tool), DockEdge::Top, false),
                Some(Icon::from_tool(tool)),
                "missing vector icon for tool {tool:?}"
            );
        }

        // Dock chrome maps to crisp icons.
        assert_eq!(
            dock_control_icon(DockControlKind::Grip, DockEdge::Top, false),
            Some(Icon::Grip)
        );
        assert_eq!(
            dock_control_icon(
                DockControlKind::OpenPopover(ActivePopover::Shapes),
                DockEdge::Top,
                false
            ),
            Some(Icon::Shapes)
        );
        assert_eq!(
            dock_control_icon(
                DockControlKind::OpenPopover(ActivePopover::Style),
                DockEdge::Top,
                false
            ),
            Some(Icon::Style)
        );
        assert_eq!(
            dock_control_icon(DockControlKind::Undo, DockEdge::Top, false),
            Some(Icon::Undo)
        );
        assert_eq!(
            dock_control_icon(DockControlKind::Redo, DockEdge::Top, false),
            Some(Icon::Redo)
        );
        assert_eq!(
            dock_control_icon(
                DockControlKind::OpenPopover(ActivePopover::Drawing),
                DockEdge::Top,
                false
            ),
            Some(Icon::Drawing)
        );

        assert_collapse_chevrons_and_non_icon_controls(state, &editor);
    }

    /// Second half of the dock icon dispatch test: collapse chevrons, controls
    /// without a static icon and a sweep over every size class.
    fn assert_collapse_chevrons_and_non_icon_controls(state: TabletUiState, editor: &Editor) {
        use crate::shell::ui_shapes::Icon;

        // Collapse chevron adapts to edge and collapsed state.
        assert_eq!(
            dock_control_icon(DockControlKind::ToggleCollapse, DockEdge::Top, false),
            Some(Icon::ChevronUp)
        );
        assert_eq!(
            dock_control_icon(DockControlKind::ToggleCollapse, DockEdge::Top, true),
            Some(Icon::ChevronDown)
        );
        assert_eq!(
            dock_control_icon(DockControlKind::ToggleCollapse, DockEdge::Left, false),
            Some(Icon::ChevronLeft)
        );
        assert_eq!(
            dock_control_icon(DockControlKind::ToggleCollapse, DockEdge::Left, true),
            Some(Icon::ChevronRight)
        );
        assert_eq!(
            dock_control_icon(DockControlKind::ToggleCollapse, DockEdge::Right, false),
            Some(Icon::ChevronRight)
        );
        assert_eq!(
            dock_control_icon(DockControlKind::ToggleCollapse, DockEdge::Right, true),
            Some(Icon::ChevronLeft)
        );

        // Colour swatches and dynamic Pages/Zoom pills do not use static icons.
        assert_eq!(
            dock_control_icon(
                DockControlKind::ColorDot(ColorId::INK),
                DockEdge::Top,
                false
            ),
            None
        );
        assert_eq!(
            dock_control_icon(
                DockControlKind::OpenPopover(ActivePopover::Zoom),
                DockEdge::Top,
                false
            ),
            None
        );
        assert_eq!(
            dock_control_icon(
                DockControlKind::OpenPopover(ActivePopover::None),
                DockEdge::Top,
                false
            ),
            None
        );

        // Every control across Expanded, Medium, and Compact docks is either an
        // icon, a colour dot, or a Pages/Zoom pill — never an ASCII abbreviation.
        let insets = SafeInsets::default();
        for viewport in [
            Vec2::new(1280.0, 800.0),
            Vec2::new(800.0, 1280.0),
            Vec2::new(540.0, 900.0),
        ] {
            let dock = layout_dock(viewport, insets, &state, editor);
            for ctrl in &dock.controls {
                let has_icon = dock_control_icon(ctrl.kind, dock.edge, dock.collapsed).is_some();
                let is_swatch_or_pill = matches!(
                    ctrl.kind,
                    DockControlKind::ColorDot(_)
                        | DockControlKind::OpenPopover(ActivePopover::Zoom)
                );
                assert!(
                    has_icon || is_swatch_or_pill,
                    "dock control {:?} at {viewport:?} has neither vector icon nor swatch/pill",
                    ctrl.kind
                );
                if has_icon {
                    let mut owned = String::new();
                    let label = dock_control_label(ctrl.kind, editor, state, &mut owned);
                    assert!(
                        label.is_empty(),
                        "icon dock control {:?} should not emit ASCII label {label:?}",
                        ctrl.kind
                    );
                }
            }
        }
    }

    #[test]
    fn selection_bar_and_overflow_dispatch_vector_icons_for_all_actions() {
        use crate::shell::ui_shapes::Icon;

        // Arrange
        let expected = [
            (SelectionControlKind::Duplicate, Some(Icon::Duplicate)),
            (SelectionControlKind::Copy, Some(Icon::Copy)),
            (SelectionControlKind::Cut, Some(Icon::Cut)),
            (SelectionControlKind::ToggleColor, None),
            (SelectionControlKind::Lock, Some(Icon::Lock)),
            (SelectionControlKind::Delete, Some(Icon::Delete)),
            (SelectionControlKind::ToggleOverflow, Some(Icon::Overflow)),
            (SelectionControlKind::Color(ColorId::INK), None),
            (SelectionControlKind::Paste, Some(Icon::Paste)),
            (SelectionControlKind::SelectAll, Some(Icon::SelectAll)),
            (SelectionControlKind::Raise, Some(Icon::Raise)),
            (SelectionControlKind::Lower, Some(Icon::Lower)),
            (SelectionControlKind::ToTop, Some(Icon::ToTop)),
            (SelectionControlKind::ToBottom, Some(Icon::ToBottom)),
            (
                SelectionControlKind::Align(Side::Left),
                Some(Icon::AlignLeft),
            ),
            (
                SelectionControlKind::Align(Side::Right),
                Some(Icon::AlignRight),
            ),
            (SelectionControlKind::Align(Side::Top), Some(Icon::AlignTop)),
            (
                SelectionControlKind::Align(Side::Bottom),
                Some(Icon::AlignBottom),
            ),
            (
                SelectionControlKind::Distribute(Axis::Horizontal),
                Some(Icon::DistributeHorizontal),
            ),
            (
                SelectionControlKind::Distribute(Axis::Vertical),
                Some(Icon::DistributeVertical),
            ),
        ];

        // Act / Assert: every variant maps to its icon or colour swatch.
        for (kind, icon) in expected {
            assert_eq!(selection_control_icon(kind), icon, "mismatch for {kind:?}");
        }

        // Also check a live selection bar + overflow sub-popover layout.
        let viewport = Vec2::new(1280.0, 800.0);
        let insets = SafeInsets::default();
        let mut editor = editor_with_viewport(viewport);
        draw_selected_rect(
            &mut editor,
            Vec2::new(300.0, 260.0),
            Vec2::new(500.0, 420.0),
        );
        let state = TabletUiState {
            selection_popover: SelectionSubPopover::Overflow,
            ..TabletUiState::default()
        };
        let dock = layout_dock(viewport, insets, &state, &editor);
        let bar = must(
            layout_selection_bar(viewport, insets, &dock, &state, &editor),
            "selection bar",
        );
        assert_ne!(bar.controls, []);
        assert_ne!(bar.sub_controls, []);
        for ctrl in bar.controls.iter().chain(&bar.sub_controls) {
            let has_icon = selection_control_icon(ctrl.kind).is_some();
            let is_color = matches!(
                ctrl.kind,
                SelectionControlKind::ToggleColor | SelectionControlKind::Color(_)
            );
            assert!(
                has_icon || is_color,
                "selection control {:?} missing icon or swatch",
                ctrl.kind
            );
        }
    }

    /// T262: the look of the controls of the tool options.
    #[test]
    fn tool_option_controls_show_their_state() {
        use crate::core::smoothing::SmoothingLevel;

        // Arrange: Rectangle in use on an empty page.
        let mut editor = editor_with_viewport(Vec2::new(1280.0, 800.0));
        editor.apply(Command::SetTool(Tool::Rect));
        let mut state = TabletUiState::default();
        let level = editor.smoothing();

        // Assert: the tool, the level and the switches that are on.
        for tool in [Tool::Line, Tool::Rect, Tool::Select] {
            let kind = DockControlKind::ShapeOption(tool);
            let active = dock_control_is_active(kind, &editor, state);
            assert_eq!(active, tool == Tool::Rect, "{tool:?}");
        }
        for other in [
            SmoothingLevel::Off,
            SmoothingLevel::Low,
            SmoothingLevel::Medium,
            SmoothingLevel::High,
        ] {
            let kind = DockControlKind::Smoothing(other);
            let active = dock_control_is_active(kind, &editor, state);
            assert_eq!(active, other == level, "{other:?}");
        }
        for keep in [true, false] {
            state.keep_proportions = keep;
            let kind = DockControlKind::KeepProportions;
            assert_eq!(dock_control_is_active(kind, &editor, state), keep);
        }

        // Assert: *Clear* needs something to clear.
        let clear = DockControlKind::ClearInk;
        assert!(dock_control_is_disabled(clear, &editor, state));
        draw_selected_rect(
            &mut editor,
            Vec2::new(200.0, 320.0),
            Vec2::new(360.0, 440.0),
        );
        assert!(!dock_control_is_disabled(clear, &editor, state));
        assert!(!dock_control_is_active(clear, &editor, state));

        // Assert: groups and chrome, as the other buttons of a popover.
        for (kind, group) in [
            (DockControlKind::ShapeOption(Tool::Line), DockGroup::Tools),
            (clear, DockGroup::Tools),
            (DockControlKind::Smoothing(level), DockGroup::Style),
            (DockControlKind::KeepProportions, DockGroup::Style),
        ] {
            assert_eq!(dock_control_group(kind), group, "{kind:?}");
            assert_eq!(dock_control_chrome(kind, false), ControlChrome::Borderless);
            assert_eq!(dock_control_chrome(kind, true), ControlChrome::ActivePill);
        }
    }

    #[test]
    fn popover_controls_dispatch_icons_and_stroke_width_tiers() {
        use crate::core::editor::WIDTH_LADDER_PX;
        use crate::shell::ui_shapes::Icon;

        // Arrange / Act / Assert: popover action icons.
        let expected = [
            (DockControlKind::WidthDown, Some(Icon::Minus)),
            (DockControlKind::WidthUp, Some(Icon::Plus)),
            (DockControlKind::Numbering, Some(Icon::Numbering)),
            (DockControlKind::GridCols(-1), Some(Icon::Minus)),
            (DockControlKind::GridCols(1), Some(Icon::Plus)),
            (DockControlKind::GridRows(-1), Some(Icon::Minus)),
            (DockControlKind::GridRows(1), Some(Icon::Plus)),
            (DockControlKind::ShapeOption(Tool::Rect), Some(Icon::Rect)),
            (
                DockControlKind::ShapeOption(Tool::Bucket),
                Some(Icon::Bucket),
            ),
            (DockControlKind::ClearInk, Some(Icon::Delete)),
            (DockControlKind::KeepProportions, None),
            (DockControlKind::ResetView, Some(Icon::ResetView)),
            (DockControlKind::FitView, Some(Icon::FitView)),
            (DockControlKind::ToggleMinimap, Some(Icon::Minimap)),
            (
                DockControlKind::Smoothing(crate::core::smoothing::SmoothingLevel::Low),
                None,
            ),
        ];
        for (kind, icon) in expected {
            assert_eq!(
                dock_control_icon(kind, DockEdge::Top, false),
                icon,
                "popover icon mismatch for {kind:?}"
            );
        }

        // Non-finite and non-positive widths sanitize to tier 0.
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -4.0] {
            assert_eq!(stroke_width_tier(bad), 0, "bad width {bad:?}");
        }

        // Width ladder maps monotonically into 0..4 and covers all four tiers.
        let tiers: Vec<usize> = WIDTH_LADDER_PX.into_iter().map(stroke_width_tier).collect();
        assert_eq!(tiers[0], 0);
        assert_eq!(tiers[tiers.len() - 1], 3);
        for pair in tiers.windows(2) {
            assert!(
                pair[0] <= pair[1] && pair[1] < 4,
                "non-monotonic or out-of-range tiers: {tiers:?}"
            );
        }
        for tier in 0..4 {
            assert!(
                tiers.contains(&tier),
                "tier {tier} unreachable from WIDTH_LADDER_PX: {tiers:?}"
            );
        }
    }

    #[test]
    fn dock_layout_emits_disjoint_group_dividers_between_control_groups() {
        // Arrange
        assert_dock_control_groups();

        // Act / Assert
        assert_dock_dividers_between_groups();
    }

    /// Every dock control kind belongs to its expected [`DockGroup`].
    fn assert_dock_control_groups() {
        assert_eq!(dock_control_group(DockControlKind::Grip), DockGroup::Grip);
        assert_eq!(
            dock_control_group(DockControlKind::Tool(Tool::Pen)),
            DockGroup::Tools
        );
        assert_eq!(
            dock_control_group(DockControlKind::OpenPopover(ActivePopover::Shapes)),
            DockGroup::Tools
        );
        assert_eq!(
            dock_control_group(DockControlKind::ColorDot(ColorId::INK)),
            DockGroup::Style
        );
        assert_eq!(
            dock_control_group(DockControlKind::OpenPopover(ActivePopover::Style)),
            DockGroup::Style
        );
        assert_eq!(
            dock_control_group(DockControlKind::Undo),
            DockGroup::History
        );
        assert_eq!(
            dock_control_group(DockControlKind::Redo),
            DockGroup::History
        );
        assert_eq!(
            dock_control_group(DockControlKind::OpenPopover(ActivePopover::Zoom)),
            DockGroup::Navigation
        );
        assert_eq!(
            dock_control_group(DockControlKind::OpenPopover(ActivePopover::Drawing)),
            DockGroup::Drawing
        );
        assert_eq!(
            dock_control_group(DockControlKind::ToggleCollapse),
            DockGroup::Menu
        );
    }

    /// Dividers sit between groups for every edge, handedness and size class,
    /// and are omitted when the dock is collapsed or too tight.
    fn assert_dock_dividers_between_groups() {
        let insets = SafeInsets::default();
        let cases = [
            (
                Vec2::new(1280.0, 800.0),
                DockEdge::Top,
                Handedness::RightHanded,
            ),
            (
                Vec2::new(1280.0, 800.0),
                DockEdge::Top,
                Handedness::LeftHanded,
            ),
            (
                Vec2::new(800.0, 1280.0),
                DockEdge::Top,
                Handedness::RightHanded,
            ),
            (
                Vec2::new(1280.0, 800.0),
                DockEdge::Left,
                Handedness::RightHanded,
            ),
            (
                Vec2::new(540.0, 900.0),
                DockEdge::Top,
                Handedness::RightHanded,
            ),
        ];

        // Act / Assert
        for (viewport, edge, handedness) in cases {
            let editor = editor_with_viewport(viewport);
            let state = TabletUiState {
                dock_edge: edge,
                handedness,
                ..TabletUiState::default()
            };
            let dock = layout_dock(viewport, insets, &state, &editor);
            let expected_boundaries = dock
                .controls
                .windows(2)
                .filter(|pair| dock_control_group(pair[0].kind) != dock_control_group(pair[1].kind))
                .count();
            assert!(expected_boundaries > 0);
            assert_eq!(
                dock.dividers.len(),
                expected_boundaries,
                "divider count mismatch for {viewport:?} {edge:?} {handedness:?}"
            );
            for &div in &dock.dividers {
                assert_inside(div, dock.frame, "dock divider inside frame");
                if edge == DockEdge::Top {
                    assert!(approx_eq(div.width(), 1.0, 1e-3), "width: {div:?}");
                    assert!(div.height() > 0.0, "height: {div:?}");
                } else {
                    assert!(approx_eq(div.height(), 1.0, 1e-3), "height: {div:?}");
                    assert!(div.width() > 0.0, "width: {div:?}");
                }
                for ctrl in &dock.controls {
                    assert!(
                        rects_disjoint(div, ctrl.rect),
                        "divider {div:?} overlaps control {:?}",
                        ctrl.rect
                    );
                }
            }
        }

        // Collapsed dock emits no dividers.
        let mut collapsed_editor = editor_with_viewport(Vec2::new(1280.0, 800.0));
        collapsed_editor.apply(Command::ToggleToolbar);
        let collapsed_dock = layout_dock(
            Vec2::new(1280.0, 800.0),
            insets,
            &TabletUiState::default(),
            &collapsed_editor,
        );
        assert!(collapsed_dock.collapsed);
        assert_eq!(collapsed_dock.dividers, []);

        // Tight viewport where control gap < 3 dp omits dividers.
        let tight_viewport = Vec2::new(310.0, 600.0);
        let tight_editor = editor_with_viewport(tight_viewport);
        let tight_dock = layout_dock(
            tight_viewport,
            insets,
            &TabletUiState::default(),
            &tight_editor,
        );
        assert_eq!(tight_dock.dividers, []);
    }

    #[test]
    fn dock_button_chrome_uses_borderless_inactive_icons_and_pill_indicators() {
        // Arrange / Act / Assert: swatches are always circular Swatch chrome.
        assert_eq!(
            dock_control_chrome(DockControlKind::ColorDot(ColorId::INK), false),
            ControlChrome::Swatch
        );
        assert_eq!(
            dock_control_chrome(DockControlKind::ColorDot(ColorId::INK), true),
            ControlChrome::Swatch
        );

        // The Zoom pill uses SubtlePill when inactive and ActivePill when open.
        let pill = DockControlKind::OpenPopover(ActivePopover::Zoom);
        assert_eq!(dock_control_chrome(pill, false), ControlChrome::SubtlePill);
        assert_eq!(dock_control_chrome(pill, true), ControlChrome::ActivePill);

        // Icon buttons are Borderless when inactive and ActivePill when active.
        for icon_ctrl in [
            DockControlKind::Grip,
            DockControlKind::Tool(Tool::Pen),
            DockControlKind::OpenPopover(ActivePopover::Shapes),
            DockControlKind::OpenPopover(ActivePopover::Style),
            DockControlKind::Undo,
            DockControlKind::Redo,
            DockControlKind::ToggleCollapse,
        ] {
            assert_eq!(
                dock_control_chrome(icon_ctrl, false),
                ControlChrome::Borderless,
                "expected Borderless for inactive {icon_ctrl:?}"
            );
            assert_eq!(
                dock_control_chrome(icon_ctrl, true),
                ControlChrome::ActivePill,
                "expected ActivePill for active {icon_ctrl:?}"
            );
        }
    }

    // T236: TeX accessory bar.

    const NO_INSETS: SafeInsets = SafeInsets {
        top: 0.0,
        bottom: 0.0,
        left: 0.0,
        right: 0.0,
    };

    /// Keys in the order they leave a narrow bar; `A−` and `A+` go together.
    const TEX_OVERFLOW: [&[TexKey]; 10] = [
        &[TexKey::DoubleDollar],
        &[TexKey::Paste],
        &[TexKey::SizeDown, TexKey::SizeUp],
        &[TexKey::Int],
        &[TexKey::Sum],
        &[TexKey::Frac],
        &[TexKey::Underscore],
        &[TexKey::Caret],
        &[TexKey::Braces],
        &[TexKey::Backslash],
    ];

    fn editor_with_open_text(viewport: Vec2) -> Editor {
        let mut editor = editor_with_viewport(viewport);
        editor.apply(Command::SetTool(Tool::Text));
        let pos = viewport * 0.5;
        editor.handle(left_down(pos));
        editor.handle(left_up(pos));
        assert!(editor.text_edit().is_some());
        editor
    }

    /// T280 AC-6.
    #[test]
    fn dock_undo_and_redo_are_enabled_by_the_open_text() {
        // Arrange: a document with a step to undo and none to redo.
        let state = TabletUiState::default();
        let enabled = |editor: &Editor| {
            [DockControlKind::Undo, DockControlKind::Redo]
                .map(|kind| !dock_control_is_disabled(kind, editor, state))
        };
        let mut editor = editor_with_viewport(Vec2::new(1280.0, 800.0));
        draw_selected_rect(
            &mut editor,
            Vec2::new(200.0, 320.0),
            Vec2::new(360.0, 440.0),
        );
        assert_eq!(enabled(&editor), [true, false]);

        // Act, Assert: only the steps of the open text count.
        editor.apply(Command::SetTool(Tool::Text));
        let pos = Vec2::new(700.0, 600.0);
        editor.handle(left_down(pos));
        editor.handle(left_up(pos));
        assert!(editor.text_edit().is_some());
        assert_eq!(enabled(&editor), [false, false], "nothing typed");
        editor.handle(InputEvent::Char {
            ch: 'a',
            mods: Modifiers::NONE,
        });
        assert_eq!(enabled(&editor), [true, false], "typed");
        editor.apply(Command::Undo);
        assert_eq!(enabled(&editor), [false, true], "taken back");
    }

    fn tex_state(ime_bottom_dp: u16, tex_symbols_open: bool) -> TabletUiState {
        TabletUiState {
            ime_bottom_dp,
            tex_symbols_open,
            ..TabletUiState::default()
        }
    }

    fn tex_bar(viewport: Vec2, state: &TabletUiState, editor: &Editor) -> TexBarLayout {
        must(
            layout_tex_bar(viewport, NO_INSETS, state, editor),
            "TeX bar",
        )
    }

    /// Presses `key`, in the row or the popover, and returns its route.
    fn press_tex(state: &mut TabletUiState, editor: &Editor, key: TexKey) -> TabletRoute {
        let viewport = editor.viewport();
        let bar = tex_bar(viewport, state, editor);
        let popover = bar.popover.map_or_else(Vec::new, |(_, c)| c);
        let ctrl = must(
            bar.controls.iter().chain(&popover).find(|c| c.key == key),
            "TeX key",
        );
        let event = left_down(ctrl.rect.center());
        let metrics = TouchMetrics::for_dpi(1.0);
        route(viewport, NO_INSETS, metrics, state, editor, event)
    }

    #[test]
    fn tex_bar_hidden_without_open_text() {
        let viewport = Vec2::new(1280.0, 800.0);
        let mut editor = editor_with_viewport(viewport);
        let state = tex_state(300, true);
        assert_eq!(layout_tex_bar(viewport, NO_INSETS, &state, &editor), None);

        editor = editor_with_open_text(viewport);
        assert!(layout_tex_bar(viewport, NO_INSETS, &state, &editor).is_some());

        editor.handle(InputEvent::KeyDown {
            key: Key::Escape,
            mods: Modifiers::NONE,
        });
        assert_eq!(layout_tex_bar(viewport, NO_INSETS, &state, &editor), None);
    }

    #[test]
    fn tex_bar_sits_above_the_larger_of_safe_and_ime_inset() {
        let viewport = Vec2::new(1280.0, 800.0);
        let editor = editor_with_open_text(viewport);
        let insets = SafeInsets {
            bottom: 24.0,
            ..NO_INSETS
        };
        for (ime, covered) in [(0, 24.0), (10, 24.0), (300, 300.0)] {
            let bar = must(
                layout_tex_bar(viewport, insets, &tex_state(ime, false), &editor),
                "TeX bar",
            );
            let gap = viewport.y - covered - bar.frame.max.y;
            assert!(
                (-1e-3..=FLOAT_GAP_DP).contains(&gap),
                "ime {ime}: gap {gap}"
            );
        }
    }

    #[test]
    fn tex_bar_controls_meet_48dp_and_stay_inside_safe_insets() {
        let insets = SafeInsets {
            top: 24.0,
            bottom: 24.0,
            left: 12.0,
            right: 12.0,
        };
        for (w, h) in [(1280.0, 800.0), (800.0, 1280.0), (540.0, 900.0)] {
            let viewport = Vec2::new(w, h);
            let safe = safe_rect(viewport, insets);
            let editor = editor_with_open_text(viewport);
            for ime in [0, 300] {
                let bar = must(
                    layout_tex_bar(viewport, insets, &tex_state(ime, true), &editor),
                    "TeX bar",
                );
                let (popover, symbols) = must(bar.popover.clone(), "popover");
                assert_inside(bar.frame, safe, "bar");
                assert_inside(popover, safe, "popover");
                assert!(popover.max.y <= bar.frame.min.y + 1e-3);
                for (frame, controls) in [(bar.frame, &bar.controls), (popover, &symbols)] {
                    for (i, ctrl) in controls.iter().enumerate() {
                        assert_inside(ctrl.rect, frame, "TeX control");
                        assert!(ctrl.rect.width() >= MIN_TARGET_DP - 1e-3);
                        assert!(ctrl.rect.height() >= MIN_TARGET_DP - 1e-3);
                        for other in &controls[i + 1..] {
                            assert!(rects_disjoint(ctrl.rect, other.rect));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn tex_bar_overflow_moves_keys_to_popover_and_keeps_done() {
        for (width, moved) in [(1280.0, Some(0)), (800.0, Some(1)), (540.0, None)] {
            let viewport = Vec2::new(width, 900.0);
            let editor = editor_with_open_text(viewport);
            let bar = tex_bar(viewport, &tex_state(300, true), &editor);
            let (_, popover) = must(bar.popover, "popover");
            let in_row = |key| bar.controls.iter().filter(|c| c.key == key).count();
            let in_popover = |key| popover.iter().filter(|c| c.key == key).count();

            for key in [
                TexKey::Dollar,
                TexKey::Symbols,
                TexKey::Cancel,
                TexKey::Done,
            ] {
                assert_eq!((in_row(key), in_popover(key)), (1, 0), "{key:?}");
            }
            let split = TEX_OVERFLOW
                .iter()
                .take_while(|group| in_row(group[0]) == 0)
                .count();
            for (i, group) in TEX_OVERFLOW.iter().enumerate() {
                let expected = if i < split { (0, 1) } else { (1, 0) };
                for &key in *group {
                    assert_eq!((in_row(key), in_popover(key)), expected, "{key:?}");
                }
            }
            assert!(moved.is_none_or(|n| n == split), "{width}: {split} moved");
            assert!(moved.is_some() || split > 1);
        }
    }

    #[test]
    fn tex_bar_keys_route_inserts_with_caret_steps() {
        let editor = editor_with_open_text(Vec2::new(1280.0, 800.0));
        for (key, text, back) in [
            (TexKey::Dollar, "$", 0),
            (TexKey::DoubleDollar, "$$", 1),
            (TexKey::Backslash, "\\", 0),
            (TexKey::Braces, "{}", 1),
            (TexKey::Caret, "^", 0),
            (TexKey::Underscore, "_", 0),
            (TexKey::Frac, "\\frac{}{}", 3),
            (TexKey::Sum, "\\sum ", 0),
            (TexKey::Int, "\\int ", 0),
        ] {
            assert_eq!(tex_insert(key), Some((text, back)));
            let routed = press_tex(&mut tex_state(300, false), &editor, key);
            assert_eq!(routed, TabletRoute::TexInsert { text, back });
        }
        assert_eq!(tex_insert(TexKey::Done), None);
        assert_eq!(tex_insert(TexKey::Symbol(u8::MAX)), None);
    }

    #[test]
    fn tex_bar_size_cancel_done_forward_edit_keys() {
        let editor = editor_with_open_text(Vec2::new(1280.0, 800.0));
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        for (tex, key, mods) in [
            (TexKey::SizeDown, Key::BracketLeft, ctrl),
            (TexKey::SizeUp, Key::BracketRight, ctrl),
            (TexKey::Cancel, Key::Z, ctrl),
            (TexKey::Done, Key::Escape, Modifiers::NONE),
        ] {
            let routed = press_tex(&mut tex_state(0, false), &editor, tex);
            assert_eq!(
                routed,
                TabletRoute::Forward(InputEvent::KeyDown { key, mods })
            );
        }
        let paste = press_tex(&mut tex_state(0, false), &editor, TexKey::Paste);
        assert_eq!(paste, TabletRoute::PasteClipboard);
    }

    #[test]
    fn tex_bar_symbols_popover_inserts_known_tex_commands() {
        let viewport = Vec2::new(1280.0, 800.0);
        let editor = editor_with_open_text(viewport);
        let mut state = tex_state(300, false);
        assert_eq!(tex_bar(viewport, &state, &editor).popover, None);

        let opened = press_tex(&mut state, &editor, TexKey::Symbols);
        assert_eq!(opened, TabletRoute::Redraw);
        assert!(state.tex_symbols_open);

        let (_, symbols) = must(tex_bar(viewport, &state, &editor).popover, "popover");
        let mut texts = Vec::new();
        for ctrl in symbols {
            let (text, back) = must(tex_insert(ctrl.key), "symbol insert");
            assert!(text.starts_with('\\') && text.ends_with(' '), "{text:?}");
            let routed = press_tex(&mut state.clone(), &editor, ctrl.key);
            assert_eq!(routed, TabletRoute::TexInsert { text, back });
            texts.push(text);
        }
        for wanted in ["\\alpha ", "\\beta ", "\\pi "] {
            assert!(texts.contains(&wanted), "missing {wanted}");
        }

        assert_eq!(
            press_tex(&mut state, &editor, TexKey::Symbols),
            TabletRoute::Redraw
        );
        assert!(!state.tex_symbols_open);
    }

    /// Every symbol the bar shows is in the bundled menu font.
    #[test]
    fn tex_bar_labels_have_glyphs_in_the_menu_font() {
        let face = must_ok(
            ttf_parser::Face::parse(crate::shell::app::TEXT_FONT, 0),
            "text font",
        );
        let labels = TEX_SYMBOLS.iter().map(|(label, _)| *label);
        let missing: String = labels
            .chain(TEX_ROW.map(tex_label))
            .flat_map(str::chars)
            .filter(|&ch| face.glyph_index(ch).is_none())
            .collect();
        assert_eq!(missing, "");
    }

    #[test]
    fn tex_bar_press_never_reaches_the_canvas() {
        let viewport = Vec2::new(1280.0, 800.0);
        let editor = editor_with_open_text(viewport);
        let mut state = tex_state(300, false);
        let frame = tex_bar(viewport, &state, &editor).frame;
        let metrics = TouchMetrics::for_dpi(1.0);
        for i in 1..200_u16 {
            let x = frame.min.x + frame.width() * f32::from(i) / 200.0;
            let pos = Vec2::new(x, frame.center().y);
            assert!(hits_ui(viewport, NO_INSETS, &state, &editor, pos));
            let event = left_down(pos);
            let routed = route(viewport, NO_INSETS, metrics, &mut state, &editor, event);
            assert!(!matches!(
                routed,
                TabletRoute::Forward(InputEvent::PointerDown { .. })
            ));
            state.tex_symbols_open = false;
        }
        assert!(!hits_ui(
            viewport,
            NO_INSETS,
            &state,
            &editor,
            viewport * 0.5
        ));
    }

    // ---- result messages (T241) ---------------------------------------------

    /// Checks what holds for every message layout, wherever it lands.
    fn assert_message_fits(layout: &MessageLayout, message: &Message, safe: Aabb, label: &str) {
        assert_inside(layout.frame, safe, label);
        assert_inside(layout.text, layout.frame, label);
        assert!(layout.frame.height() >= 56.0 - 1e-3, "{label}: too low");
        assert!(!layout.lines.is_empty(), "{label}: no text");
        for line in &layout.lines {
            let width = ui_text::measure(line, LABEL_TEXT_PX).width;
            assert!(
                width <= layout.text.width() + 1e-2,
                "{label}: {line:?} is {width} wide in {:?}",
                layout.text
            );
        }
        let lines_height = layout.lines.len() as f32 * f32::from(LABEL_TEXT_PX);
        assert!(
            layout.text.height() >= lines_height - 1e-2,
            "{label}: {} lines in {:?}",
            layout.lines.len(),
            layout.text
        );
        assert_eq!(layout.button.is_some(), message.action.is_some(), "{label}");
        if let Some(button) = layout.button {
            assert!(
                button.width() >= MIN_TARGET_DP - 1e-3 && button.height() >= MIN_TARGET_DP - 1e-3,
                "{label}: button {button:?}"
            );
            assert_inside(button, layout.frame, label);
            assert!(rects_disjoint(button, layout.text), "{label}: button");
            assert!(button.min.x >= layout.text.max.x - 1e-3, "{label}: order");
        }
    }

    #[test]
    fn message_layout_clears_the_dock_and_insets() {
        let messages = [
            Message::done("Saved"),
            Message::page_cleared(1, true, 7),
            Message::save_failed("(os error 28)"),
        ];
        let insets = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 0.0,
            right: 48.0,
        };
        // Landscape, portrait and two split screens.
        for (w, h) in [
            (1280.0, 800.0),
            (800.0, 1280.0),
            (640.0, 800.0),
            (540.0, 900.0),
        ] {
            let viewport = Vec2::new(w, h);
            let safe = safe_rect(viewport, insets);
            for edge in [DockEdge::Top, DockEdge::Left, DockEdge::Right] {
                for (ime, text_open) in [(0, false), (0, true), (300, true), (300, false)] {
                    for collapsed in [false, true] {
                        // Arrange
                        let mut editor = if text_open {
                            editor_with_open_text(viewport)
                        } else {
                            editor_with_viewport(viewport)
                        };
                        if collapsed && !text_open {
                            editor.apply(Command::ToggleToolbar);
                        }
                        let state = TabletUiState {
                            dock_edge: edge,
                            ..tex_state(ime, false)
                        };
                        let dock = layout_dock(viewport, insets, &state, &editor);
                        let bar = layout_tex_bar(viewport, insets, &state, &editor);
                        assert_eq!(bar.is_some(), text_open);
                        let mut limit = safe.max.y.min(h - f32::from(ime));
                        if let Some(bar) = &bar {
                            limit = limit.min(bar.frame.min.y);
                        }
                        for message in &messages {
                            let label = format!("{w}x{h} {edge:?} {ime} {text_open} {message:?}");

                            // Act
                            let layout = layout_message(viewport, insets, &state, &editor, message);

                            // Assert
                            assert_message_fits(&layout, message, safe, &label);
                            assert!(rects_disjoint(layout.frame, dock.frame), "{label}: dock");
                            // Over the lower edge, or over the page buttons (T251).
                            let buttons = layout_page_buttons(viewport, insets, &state, &editor);
                            let rests_on =
                                |y: f32| (y - layout.frame.max.y - FLOAT_GAP_DP).abs() < 1e-2;
                            let over_buttons = buttons.is_some_and(|b| rests_on(b.frame.min.y));
                            assert!(rests_on(limit) || over_buttons, "{label}: {layout:?}");
                            assert!(
                                buttons.is_none_or(|b| rects_disjoint(layout.frame, b.frame)),
                                "{label}: page buttons"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn message_is_centred_or_beside_or_above_the_dock() {
        let message = Message::page_cleared(1, true, 7);
        let place = |viewport: Vec2, edge, ime| {
            let editor = editor_with_viewport(viewport);
            let state = TabletUiState {
                dock_edge: edge,
                ..tex_state(ime, false)
            };
            let dock = layout_dock(viewport, NO_INSETS, &state, &editor);
            let layout = layout_message(viewport, NO_INSETS, &state, &editor, &message);
            assert_message_fits(&layout, &message, safe_rect(viewport, NO_INSETS), "place");
            assert!(rects_disjoint(layout.frame, dock.frame));
            (layout.frame, dock.frame)
        };

        // Nothing in the way: the middle of the screen.
        let (frame, _) = place(Vec2::new(1280.0, 800.0), DockEdge::Top, 0);
        assert!((frame.center().x - 640.0).abs() < 1.0, "{frame:?}");

        // A side with less than 240 dp: above the dock.
        let (frame, dock) = place(Vec2::new(300.0, 800.0), DockEdge::Left, 300);
        let gap = dock.min.y - frame.max.y;
        assert!((gap - FLOAT_GAP_DP).abs() < 1e-2, "{frame:?} {dock:?}");
    }

    #[test]
    fn message_text_wraps_without_losing_words() {
        let viewport = Vec2::new(540.0, 900.0);
        let editor = editor_with_viewport(viewport);
        let state = TabletUiState::default();
        let safe = safe_rect(viewport, NO_INSETS);
        let long_word = "x".repeat(200);
        let sentence = "Saved to a folder with a rather long name ".repeat(4);
        let mixed = format!("Saved to {long_word}: a.png");
        for (text, wraps) in [
            ("Saved", false),
            (sentence.trim(), true),
            (long_word.as_str(), true),
            (mixed.as_str(), true),
        ] {
            for message in [
                Message::done(text),
                Message::failed(text).with_action(MessageAction::SaveAgain),
            ] {
                // Act
                let layout = layout_message(viewport, NO_INSETS, &state, &editor, &message);

                // Assert
                assert_message_fits(&layout, &message, safe, text);
                assert_eq!(layout.lines.len() > 1, wraps, "{:?}", layout.lines);
                let letters = |text: &str| text.split_whitespace().collect::<String>();
                assert_eq!(letters(&layout.lines.concat()), letters(text));
            }
        }

        // Words that fit in a line are never broken.
        let message = Message::done(sentence.trim());
        let layout = layout_message(viewport, NO_INSETS, &state, &editor, &message);
        assert_eq!(layout.lines.join(" "), sentence.trim());
    }

    #[test]
    fn message_action_routes_once() {
        // Arrange
        let viewport = Vec2::new(1280.0, 800.0);
        let editor = editor_with_viewport(viewport);
        let state = TabletUiState::default();
        let message = Message::page_cleared(0, false, 7);
        let layout = layout_message(viewport, NO_INSETS, &state, &editor, &message);
        let button = must(layout.button, "Undo button").center();
        let mut board = MessageBoard::default();
        board.show(message, Instant::now());

        // Act, Assert: the button, the rest of the message, the canvas.
        assert_eq!(message_tap(&layout, button), Some(MessageTap::Action));
        assert_eq!(
            message_tap(&layout, layout.text.center()),
            Some(MessageTap::Body)
        );
        let above = Vec2::new(button.x, layout.frame.min.y - 2.0);
        assert_eq!(message_tap(&layout, above), None);
        assert_eq!(message_tap(&layout, Vec2::ZERO), None);

        // Act, Assert: a double tap runs the action once.
        let undo = MessageAction::Undo {
            revision: 7,
            page: 0,
        };
        assert_eq!(board.tap(MessageTap::Action), Some(undo));
        assert_eq!(board.tap(MessageTap::Action), None);
    }

    #[test]
    fn t235_dock_dividers_and_style_popover_preserve_48dp_targets_and_safe_insets() {
        // Arrange
        let insets = SafeInsets {
            top: 24.0,
            bottom: 24.0,
            left: 12.0,
            right: 12.0,
        };
        let viewports = [
            Vec2::new(1280.0, 800.0),
            Vec2::new(1440.0, 900.0),
            Vec2::new(800.0, 1280.0),
            Vec2::new(540.0, 900.0),
        ];

        // Act / Assert
        for viewport in viewports {
            let safe = safe_rect(viewport, insets);
            for edge in [DockEdge::Top, DockEdge::Left, DockEdge::Right] {
                for handedness in [Handedness::RightHanded, Handedness::LeftHanded] {
                    let mut editor = editor_with_viewport(viewport);
                    let mut state = TabletUiState {
                        dock_edge: edge,
                        handedness,
                        popover: ActivePopover::Style,
                        ..TabletUiState::default()
                    };

                    let dock = layout_dock(viewport, insets, &state, &editor);
                    assert_inside(dock.frame, safe, "dock frame");
                    for (i, ctrl) in dock.controls.iter().enumerate() {
                        assert!(
                            ctrl.rect.width() >= MIN_TARGET_DP - 1e-3
                                && ctrl.rect.height() >= MIN_TARGET_DP - 1e-3,
                            "dock target < 48 dp: {:?}",
                            ctrl.rect
                        );
                        assert_inside(ctrl.rect, safe, "dock control");
                        for other in &dock.controls[i + 1..] {
                            assert!(rects_disjoint(ctrl.rect, other.rect));
                        }
                    }
                    for (i, &div) in dock.dividers.iter().enumerate() {
                        assert_inside(div, dock.frame, "divider in dock frame");
                        assert_inside(div, safe, "divider in safe");
                        for ctrl in &dock.controls {
                            assert!(rects_disjoint(div, ctrl.rect));
                        }
                        for &other in &dock.dividers[i + 1..] {
                            assert!(rects_disjoint(div, other));
                        }
                    }

                    // Style popover under both Pen and Grid tools stays valid.
                    for tool in [Tool::Pen, Tool::Grid] {
                        editor.apply(Command::SetTool(tool));
                        let popover = must(layout_popover(&dock, &state, &editor), "style popover");
                        assert_inside(popover.frame, safe, "style popover frame");
                        for (i, ctrl) in popover.controls.iter().enumerate() {
                            assert!(
                                ctrl.rect.width() >= MIN_TARGET_DP - 1e-3
                                    && ctrl.rect.height() >= MIN_TARGET_DP - 1e-3,
                                "style popover target < 48 dp: {:?}",
                                ctrl.rect
                            );
                            assert_inside(ctrl.rect, safe, "style popover control");
                            for other in &popover.controls[i + 1..] {
                                assert!(rects_disjoint(ctrl.rect, other.rect));
                            }
                        }
                    }

                    // Collapsed dock has no dividers and preserves safe insets + 48 dp target.
                    state.popover = ActivePopover::None;
                    editor.apply(Command::ToggleToolbar);
                    let collapsed = layout_dock(viewport, insets, &state, &editor);
                    assert_eq!(collapsed.dividers, []);
                    assert_inside(collapsed.frame, safe, "collapsed dock frame");
                    assert_eq!(collapsed.controls.len(), 1);
                    let btn = collapsed.controls[0].rect;
                    assert!(
                        btn.width() >= MIN_TARGET_DP - 1e-3 && btn.height() >= MIN_TARGET_DP - 1e-3
                    );
                    assert_inside(btn, safe, "collapsed dock button");
                }
            }
        }
    }
}
