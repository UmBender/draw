//! The command palette overlay: layout and drawing (ADR-T111-1).
//!
//! A panel near the top of the window with the query line and up to
//! [`VISIBLE_ROWS`] rows, each a description and its key. It is drawn on
//! top of everything, only while the editor holds an open palette, and it
//! never asks for a frame of its own.

use crate::shell::{ui_shapes, ui_text};

use crate::core::command::{Command, PageAction};
use crate::core::command_palette::{CommandPalette, VISIBLE_ROWS, chord_label, visible_window};
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::{InputEvent, Key, PointerButton};
use crate::core::keymap::{KeyChord, Topic, topic_of};
use crate::shell::render::{hex_color, hex_color_alpha};
use crate::shell::render_ctx::RenderCtx;
use crate::shell::tablet_ui::{DockEdge, Handedness, MIN_GAP_DP, MIN_TARGET_DP, safe_rect};
use crate::theme;
use draw_gfx::gpu::{Color, Gpu};
use draw_sys::android::lifecycle::SafeInsets;

/// Widest the panel gets, in pixels.
const PANEL_WIDTH_PX: f32 = 520.0;
/// Space kept at the left and right of the window, in pixels.
const MARGIN_PX: f32 = 20.0;
/// Distance of the panel from the top of the window, in pixels.
const TOP_PX: f32 = 60.0;
/// Height of the query line and of each row, in pixels.
const ROW_PX: f32 = 30.0;
/// Space around the content inside the panel, in pixels.
const PAD_PX: f32 = 10.0;
/// Text size in pixels.
const TEXT_PX: u16 = 18;
/// Alpha of the dimming layer under the panel.
const DIM_ALPHA: u8 = 90;

/// The panel's rectangle for `rows` rows plus the query line, in a window
/// of `viewport` pixels: centred, as wide as fits.
#[must_use]
pub fn panel(viewport: Vec2, rows: usize) -> Aabb {
    let width = PANEL_WIDTH_PX.min((viewport.x - 2.0 * MARGIN_PX).max(0.0));
    let height = ROW_PX * (rows as f32 + 1.0) + 2.0 * PAD_PX;
    let left = (viewport.x - width) * 0.5;
    Aabb {
        min: Vec2::new(left, TOP_PX),
        max: Vec2::new(left + width, TOP_PX + height),
    }
}

/// Corner radius of the panel, in pixels.
const PANEL_RADIUS_PX: f32 = 8.0;
/// Corner radius of the selected row and of a key cap, in pixels.
const ROW_RADIUS_PX: f32 = 6.0;
/// Text size inside a key cap, in pixels.
const CAP_TEXT_PX: u16 = 14;
/// Space left and right of the text inside a key cap, in pixels.
const CAP_PAD_PX: f32 = 6.0;
/// Space between two key caps, in pixels.
const CAP_GAP_PX: f32 = 4.0;
/// Space above and below a key cap inside its row, in pixels.
const CAP_MARGIN_PX: f32 = 5.0;

/// The keys of a chord label (`Ctrl+Shift+[`), one per key cap.
#[must_use]
pub fn chord_keys(label: &str) -> Vec<&str> {
    label.split('+').filter(|key| !key.is_empty()).collect()
}

/// The key caps for keys of the given text `widths`, in a row whose content
/// ends at `right`, laid right to left: each as `(left, width)`.
#[must_use]
pub fn key_caps(widths: &[f32], right: f32) -> Vec<(f32, f32)> {
    let mut caps = Vec::with_capacity(widths.len());
    let mut edge = right;
    for text in widths.iter().rev() {
        let width = text + 2.0 * CAP_PAD_PX;
        edge -= width;
        caps.push((edge, width));
        edge -= CAP_GAP_PX;
    }
    caps.reverse();
    caps
}

/// Draws the palette over the canvas of `viewport` pixels.
pub fn draw<G: Gpu>(ctx: &mut RenderCtx<G>, palette: &CommandPalette, viewport: Vec2) {
    let text = hex_color(theme::TOOLBAR_TEXT);
    let accent = hex_color(theme::TOOLBAR_ACTIVE);
    ui_shapes::rect_xywh(
        ctx,
        0.0,
        0.0,
        viewport.x,
        viewport.y,
        hex_color_alpha(theme::CANVAS, DIM_ALPHA),
    );
    let window = visible_window(palette.selected(), palette.len(), VISIBLE_ROWS);
    let rect = panel(viewport, window.len().max(1));
    ui_shapes::fill(
        ctx,
        rect,
        PANEL_RADIUS_PX,
        hex_color_alpha(theme::MENU_ISLAND, theme::MENU_PANEL_ALPHA),
    );
    let edge = hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA);
    ui_shapes::ring(ctx, rect, PANEL_RADIUS_PX, 1.0, edge);

    let x = rect.min.x + PAD_PX;
    let right = rect.max.x - PAD_PX;
    let mut y = rect.min.y + PAD_PX;
    let query = format!("> {}_", palette.query());
    draw_row_text(ctx, &query, x, y, accent);
    y += ROW_PX;
    // A thin line under the query.
    ui_shapes::rect_xywh(ctx, x, y - 1.0, right - x, 1.0, edge);
    if palette.is_empty() {
        draw_row_text(
            ctx,
            "No matching command",
            x,
            y,
            hex_color(theme::MENU_DIM_TEXT),
        );
        return;
    }
    for (offset, (chord, _, description)) in palette.rows().skip(window.start).enumerate() {
        if offset >= window.len() {
            break;
        }
        let selected = window.start + offset == palette.selected();
        if selected {
            let band = Aabb {
                min: Vec2::new(rect.min.x + 4.0, y),
                max: Vec2::new(rect.max.x - 4.0, y + ROW_PX),
            };
            ui_shapes::fill(
                ctx,
                band,
                ROW_RADIUS_PX,
                hex_color(theme::TOOLBAR_ACTIVE_FILL),
            );
        }
        let color = if selected {
            hex_color(theme::MENU_ACTIVE_BRIGHT)
        } else {
            text
        };
        draw_row_text(ctx, description, x, y, color);
        draw_key_caps(ctx, &chord_label(chord), right, y);
        y += ROW_PX;
    }
}

/// Draws the keys of `label` as key caps ending at `right`, in the row
/// starting at `y`.
fn draw_key_caps<G: Gpu>(ctx: &mut RenderCtx<G>, label: &str, right: f32, y: f32) {
    let keys = chord_keys(label);
    let widths: Vec<f32> = keys
        .iter()
        .map(|key| ui_text::measure(key, CAP_TEXT_PX).width)
        .collect();
    for (key, (left, width)) in keys.iter().zip(key_caps(&widths, right)) {
        let cap = Aabb {
            min: Vec2::new(left, y + CAP_MARGIN_PX),
            max: Vec2::new(left + width, y + ROW_PX - CAP_MARGIN_PX),
        };
        ui_shapes::fill(
            ctx,
            cap,
            ROW_RADIUS_PX - 2.0,
            hex_color(theme::MENU_KEY_FILL),
        );
        ui_shapes::ring(
            ctx,
            cap,
            ROW_RADIUS_PX - 2.0,
            1.0,
            hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA),
        );
        let size = ui_text::measure(key, CAP_TEXT_PX);
        ctx.draw_menu_label(
            key,
            left + CAP_PAD_PX,
            cap.center().y + size.offset_y * 0.5,
            CAP_TEXT_PX,
            hex_color(theme::MENU_DIM_TEXT),
        );
    }
}

/// Draws `label` vertically centred in the row starting at `y`.
fn draw_row_text<G: Gpu>(ctx: &mut RenderCtx<G>, label: &str, x: f32, y: f32, color: Color) {
    let size = ui_text::measure(label, TEXT_PX);
    ctx.draw_menu_label(
        label,
        x,
        y + ROW_PX * 0.5 + size.offset_y * 0.5,
        TEXT_PX,
        color,
    );
}

// ---- Touch-friendly command palette & document menu (T231, M3) -------------

/// Minimum height of one tappable command row in the touch palette, in dp (M3).
pub const TOUCH_ROW_DP: f32 = 48.0;

/// Corner radius of the floating touch command palette panel in dp, matching
/// the visual prototype.
pub const TOUCH_PANEL_RADIUS_DP: f32 = 18.0;

/// Vertical drag distance in dp before a finger touch turns into a list scroll
/// instead of a row tap (M3).
pub const TOUCH_DRAG_THRESHOLD_DP: f32 = 8.0;

/// Returns the stadium pill corner radius (`rect.height() * 0.5`) for a touch
/// category filter chip, or `0.0` for degenerate or non-finite rectangles.
#[must_use]
pub fn touch_chip_radius(rect: Aabb) -> f32 {
    if !rect.min.is_finite() || !rect.max.is_finite() || rect.width() <= 0.0 || rect.height() <= 0.0
    {
        0.0
    } else {
        rect.height() * 0.5
    }
}

/// Returns whether a [`Command`] row in the touch palette is destructive and
/// should render with `theme::RED` warning tint.
#[must_use]
pub fn command_is_destructive(command: Command) -> bool {
    matches!(
        command,
        Command::ClearAll | Command::Page(PageAction::Clear | PageAction::Delete, _)
    )
}

/// The page commands on the current page, rows of the touch palette after
/// those of the keymap; they have no key (ADR-T250-1).
pub const PAGE_COMMANDS: [(Command, &str); 6] = [
    (
        Command::Page(PageAction::Add, None),
        "Add a page after this one",
    ),
    (
        Command::Page(PageAction::Duplicate, None),
        "Duplicate this page",
    ),
    (
        Command::Page(PageAction::MoveEarlier, None),
        "Move this page earlier",
    ),
    (
        Command::Page(PageAction::MoveLater, None),
        "Move this page later",
    ),
    (Command::Page(PageAction::Clear, None), "Clear this page"),
    (Command::Page(PageAction::Delete, None), "Delete this page"),
];

/// Category filter chips displayed in the touch command palette (M3, ADR-T231-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaletteCategory {
    /// Every command in the palette (default).
    #[default]
    All,
    /// Drawing and editing tools.
    Tools,
    /// Colours, stroke width, and smoothing.
    Style,
    /// Selection, clipboard, undo/redo, z-order, align, and distribute.
    Edit,
    /// Camera zoom/reset/fit, pages, and toolbar visibility.
    View,
    /// Smart snap, grid snap, numbering, grid size, and shape recognition.
    Helpers,
}

impl PaletteCategory {
    /// All categories in display order.
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Tools,
        Self::Style,
        Self::Edit,
        Self::View,
        Self::Helpers,
    ];

    /// Short ASCII chip label for this category.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Tools => "Tools",
            Self::Style => "Style",
            Self::Edit => "Edit",
            Self::View => "View",
            Self::Helpers => "Helpers",
        }
    }

    /// Returns whether `command` belongs to this category.
    #[must_use]
    pub fn matches(self, command: Command) -> bool {
        match self {
            Self::All => true,
            Self::Tools => topic_of(command) == Topic::Tools,
            Self::Style => topic_of(command) == Topic::Style,
            Self::Edit => topic_of(command) == Topic::Edit,
            Self::View => topic_of(command) == Topic::View,
            Self::Helpers => topic_of(command) == Topic::Helpers,
        }
    }
}

/// Top-level quick document and tablet layout actions in the touch command
/// palette (M3, L2, ADR-T231-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickAction {
    /// Toggle finger-draws mode (`P2`).
    ToggleFingerDraws,
    /// Move the floating tablet dock to a chosen edge (`L2`).
    SetDockEdge(DockEdge),
    /// Toggle right-handed / left-handed dock mirroring (`L2`).
    ToggleHandedness,
}

/// Which part of the touch palette panel is shown (T248).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaletteView {
    /// The command list.
    #[default]
    Commands,
    /// The settings.
    Settings,
}

/// Interactive scroll, drag, and filter state for the touch command palette
/// (M3, ADR-T231-1).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TouchPaletteState {
    /// Active category filter chip.
    pub category: PaletteCategory,
    /// Which part of the panel is shown, kept by [`Self::reset`] (T248).
    pub view: PaletteView,
    /// Vertical scroll offset of the command list in logical dp (`0.0..=max_scroll`).
    pub scroll_px: f32,
    /// Whether an active finger gesture has crossed [`TOUCH_DRAG_THRESHOLD_DP`]
    /// and is scrolling the command list.
    pub dragging: bool,
    /// Pointer-down origin inside the command list, if a touch gesture is active.
    pub(crate) pointer_down: Option<Vec2>,
    /// Scroll offset at the start of the current pointer gesture.
    pub(crate) scroll_at_down: f32,
    /// Command row under `pointer_down` before dragging began.
    pub(crate) pressed_command: Option<Command>,
}

impl TouchPaletteState {
    /// Resets scroll offset and active drag tracking when reopening the palette.
    pub fn reset(&mut self) {
        self.scroll_px = 0.0;
        self.dragging = false;
        self.pointer_down = None;
        self.scroll_at_down = 0.0;
        self.pressed_command = None;
    }
}

/// One laid-out category filter chip in [`TouchPaletteLayout`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CategoryChip {
    /// Category represented by this chip.
    pub category: PaletteCategory,
    /// Hit and visual rectangle in logical dp (`>= 48 dp`).
    pub rect: Aabb,
}

/// One laid-out quick action button in [`TouchPaletteLayout`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuickActionButton {
    /// Quick action triggered on tap.
    pub action: QuickAction,
    /// Short ASCII label drawn inside the button.
    pub label: &'static str,
    /// Hit and visual rectangle in logical dp (`>= 48 dp`).
    pub rect: Aabb,
}

/// One visible, tappable command row in [`TouchPaletteLayout`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchPaletteRow {
    /// Editor command executed when tapped.
    pub command: Command,
    /// Human-readable command description.
    pub description: &'static str,
    /// Keymap shortcut chord for this command, `None` for a command that
    /// has no key.
    pub chord: Option<KeyChord>,
    /// Hit and visual rectangle in logical dp (`height >= TOUCH_ROW_DP`).
    pub rect: Aabb,
}

/// Complete layout of the touch command palette modal (M3, ADR-T231-1).
#[derive(Debug, Clone, PartialEq)]
pub struct TouchPaletteLayout {
    /// Outer modal panel clamped strictly inside safe insets.
    pub panel: Aabb,
    /// Category filter chips (`PaletteCategory::ALL`).
    pub chips: Vec<CategoryChip>,
    /// Quick document and tablet layout action buttons.
    pub quick_actions: Vec<QuickActionButton>,
    /// Scrollable command list viewport inside `panel`.
    pub list_clip: Aabb,
    /// Visible rows overlapping `list_clip`.
    pub rows: Vec<TouchPaletteRow>,
    /// Total number of filtered command rows matching query + category.
    pub total_rows: usize,
    /// Maximum vertical scroll offset in dp (`>= 0.0`).
    pub max_scroll: f32,
}

/// Outcome of routing one [`InputEvent`] against the open touch command palette
/// (M3, ADR-T231-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPaletteRoute {
    /// Non-pointer event (e.g. keyboard): leave untouched for `Editor`.
    Ignored,
    /// Pointer event consumed with no visual change yet.
    Swallow,
    /// Palette state changed (category switched or list scrolled): redraw.
    Redraw,
    /// Outside tap dismissed the palette (`Command::Cancel`).
    Dismiss,
    /// Row tap selected an editor [`Command`].
    Apply(Command),
    /// Quick action button was tapped.
    QuickAction(QuickAction),
}

/// Maximum width of the touch command palette modal in logical dp.
const TOUCH_PANEL_MAX_WIDTH_DP: f32 = 640.0;
/// Maximum height of the touch command palette modal in logical dp.
const TOUCH_PANEL_MAX_HEIGHT_DP: f32 = 680.0;
/// Outer margin between the touch command palette and safe insets in dp.
const TOUCH_PANEL_MARGIN_DP: f32 = 8.0;
/// Inner padding of the touch command palette in dp.
const TOUCH_PANEL_PAD_DP: f32 = 12.0;
/// Height of the query header inside the touch command palette in dp.
const TOUCH_HEADER_DP: f32 = 36.0;
/// Text size for quick action and category chip labels in logical pixels.
const TOUCH_CHIP_TEXT_PX: u16 = 14;

/// The quick layout actions of the settings view, in display order.
const TOUCH_QUICK_ACTIONS: [(QuickAction, &str); 5] = [
    (QuickAction::ToggleFingerDraws, "Finger"),
    (QuickAction::SetDockEdge(DockEdge::Top), "Top"),
    (QuickAction::SetDockEdge(DockEdge::Left), "Left"),
    (QuickAction::SetDockEdge(DockEdge::Right), "Right"),
    (QuickAction::ToggleHandedness, "Hand"),
];

/// Lays out `count` touch cells of height `MIN_TARGET_DP` into responsive rows
/// across `inner_x..inner_right` starting at `y`, returning the cell rects and
/// the next `y` below the grid.
fn layout_touch_grid(
    count: usize,
    max_cols: usize,
    inner_x: f32,
    inner_right: f32,
    y: f32,
    inner_bottom: f32,
) -> (Vec<Aabb>, f32) {
    let inner_w = (inner_right - inner_x).max(0.0);
    let cols = (((inner_w + MIN_GAP_DP) / (MIN_TARGET_DP + MIN_GAP_DP))
        .floor()
        .max(1.0) as usize)
        .min(max_cols);
    let cell_w = if cols > 0 {
        ((inner_w - MIN_GAP_DP * (cols.saturating_sub(1) as f32)) / cols as f32).max(MIN_TARGET_DP)
    } else {
        MIN_TARGET_DP
    };
    let mut rects = Vec::with_capacity(count);
    for idx in 0..count {
        let col = idx % cols;
        let row = idx / cols;
        let x0 = inner_x + col as f32 * (cell_w + MIN_GAP_DP);
        let y0 = y + row as f32 * (MIN_TARGET_DP + MIN_GAP_DP);
        rects.push(Aabb::from_corners(
            Vec2::new(x0, y0),
            Vec2::new(
                (x0 + cell_w).min(inner_right),
                (y0 + MIN_TARGET_DP).min(inner_bottom),
            ),
        ));
    }
    let rows = count.div_ceil(cols);
    let next_y =
        (y + rows as f32 * MIN_TARGET_DP + rows.saturating_sub(1) as f32 * MIN_GAP_DP + MIN_GAP_DP)
            .min(inner_bottom);
    (rects, next_y)
}

/// Computes the touch command palette layout clamped strictly inside
/// `safe_rect(viewport, insets)` (M3, ADR-T231-1).
#[must_use]
pub fn touch_layout(
    viewport: Vec2,
    insets: SafeInsets,
    palette: &CommandPalette,
    state: &TouchPaletteState,
) -> TouchPaletteLayout {
    let safe = safe_rect(viewport, insets);
    let max_w = (safe.width() - 2.0 * TOUCH_PANEL_MARGIN_DP).max(0.0);
    let max_h = (safe.height() - 2.0 * TOUCH_PANEL_MARGIN_DP).max(0.0);
    let width = TOUCH_PANEL_MAX_WIDTH_DP.min(max_w);
    let height = TOUCH_PANEL_MAX_HEIGHT_DP.min(max_h);
    let left = (safe.min.x + (safe.width() - width) * 0.5).clamp(safe.min.x, safe.max.x);
    let top = (safe.min.y + (safe.height() - height) * 0.5).clamp(safe.min.y, safe.max.y);
    let panel = Aabb::from_corners(
        Vec2::new(left, top),
        Vec2::new(
            (left + width).min(safe.max.x),
            (top + height).min(safe.max.y),
        ),
    );

    let inner_x = (panel.min.x + TOUCH_PANEL_PAD_DP).min(panel.max.x);
    let inner_right = (panel.max.x - TOUCH_PANEL_PAD_DP).max(inner_x);
    let inner_bottom = (panel.max.y - TOUCH_PANEL_PAD_DP).max(panel.min.y);
    let y = (panel.min.y + TOUCH_PANEL_PAD_DP + TOUCH_HEADER_DP + MIN_GAP_DP).min(inner_bottom);

    let settings = state.view == PaletteView::Settings;
    let (shown_actions, shown_chips) = if settings {
        (TOUCH_QUICK_ACTIONS.len(), 0)
    } else {
        (0, PaletteCategory::ALL.len())
    };
    // An empty grid takes no row.
    let (qa_rects, y) = if settings {
        layout_touch_grid(shown_actions, 5, inner_x, inner_right, y, inner_bottom)
    } else {
        (Vec::new(), y)
    };
    let quick_actions = TOUCH_QUICK_ACTIONS
        .iter()
        .zip(qa_rects)
        .map(|(&(action, label), rect)| QuickActionButton {
            action,
            label,
            rect,
        })
        .collect();

    let (chip_rects, y) = layout_touch_grid(
        shown_chips,
        PaletteCategory::ALL.len(),
        inner_x,
        inner_right,
        y,
        inner_bottom,
    );
    let chips = PaletteCategory::ALL
        .iter()
        .zip(chip_rects)
        .map(|(&category, rect)| CategoryChip { category, rect })
        .collect();

    let list_clip = Aabb::from_corners(Vec2::new(inner_x, y), Vec2::new(inner_right, inner_bottom));
    let keymap = palette
        .rows()
        .map(|(chord, command, description)| (Some(chord), command, description));
    let pages = PAGE_COMMANDS
        .iter()
        .filter(|(_, description)| palette.finds(description))
        .map(|&(command, description)| (None, command, description));
    let filtered: Vec<_> = keymap
        .chain(pages)
        .filter(|(_, cmd, _)| !settings && state.category.matches(*cmd))
        .collect();
    let total_rows = filtered.len();
    let content_height = total_rows as f32 * TOUCH_ROW_DP;
    let max_scroll = (content_height - list_clip.height()).max(0.0);
    let scroll = if state.scroll_px.is_finite() {
        state.scroll_px.clamp(0.0, max_scroll)
    } else {
        0.0
    };

    let mut rows = Vec::new();
    for (idx, (chord, command, description)) in filtered.into_iter().enumerate() {
        let row_top = list_clip.min.y + idx as f32 * TOUCH_ROW_DP - scroll;
        let row_bottom = row_top + TOUCH_ROW_DP;
        if row_bottom <= list_clip.min.y || row_top >= list_clip.max.y {
            continue;
        }
        let rect = Aabb::from_corners(
            Vec2::new(list_clip.min.x, row_top),
            Vec2::new(list_clip.max.x, row_bottom),
        );
        rows.push(TouchPaletteRow {
            command,
            description,
            chord,
            rect,
        });
    }

    TouchPaletteLayout {
        panel,
        chips,
        quick_actions,
        list_clip,
        rows,
        total_rows,
        max_scroll,
    }
}

/// Handles a left `PointerDown` inside or outside the touch command palette.
fn route_touch_palette_down(
    viewport: Vec2,
    insets: SafeInsets,
    palette: &CommandPalette,
    state: &mut TouchPaletteState,
    pos: Vec2,
) -> TouchPaletteRoute {
    if !pos.is_finite() {
        return TouchPaletteRoute::Swallow;
    }
    let layout = touch_layout(viewport, insets, palette, state);
    if !layout.panel.contains(pos) {
        state.pointer_down = None;
        state.dragging = false;
        state.pressed_command = None;
        return TouchPaletteRoute::Dismiss;
    }
    if let Some(chip) = layout.chips.iter().find(|c| c.rect.contains(pos)) {
        state.category = chip.category;
        state.scroll_px = 0.0;
        state.dragging = false;
        state.pointer_down = None;
        state.pressed_command = None;
        return TouchPaletteRoute::Redraw;
    }
    if let Some(btn) = layout.quick_actions.iter().find(|b| b.rect.contains(pos)) {
        state.dragging = false;
        state.pointer_down = None;
        state.pressed_command = None;
        return TouchPaletteRoute::QuickAction(btn.action);
    }
    if layout.list_clip.contains(pos) {
        let hit_cmd = layout
            .rows
            .iter()
            .find(|row| row.rect.contains(pos))
            .map(|row| row.command);
        state.pointer_down = Some(pos);
        state.scroll_at_down = if state.scroll_px.is_finite() {
            state.scroll_px.clamp(0.0, layout.max_scroll)
        } else {
            0.0
        };
        state.dragging = false;
        state.pressed_command = hit_cmd;
    }
    TouchPaletteRoute::Swallow
}

/// Routes one [`InputEvent`] against the open touch command palette; returns
/// [`TouchPaletteRoute::Ignored`] for all non-pointer events so desktop and
/// hardware-keyboard navigation stays unchanged (M3, ADR-T231-1).
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn route_touch_palette(
    viewport: Vec2,
    insets: SafeInsets,
    palette: &CommandPalette,
    state: &mut TouchPaletteState,
    event: InputEvent,
) -> TouchPaletteRoute {
    // The settings have no query to type in.
    let typed = match event {
        InputEvent::KeyDown { key, .. } => key != Key::Escape,
        InputEvent::Char { .. } | InputEvent::Paste(_) | InputEvent::PasteGrid(_) => true,
        InputEvent::PointerDown { .. }
        | InputEvent::PointerMove { .. }
        | InputEvent::PointerUp { .. }
        | InputEvent::Scroll { .. }
        | InputEvent::KeyUp { .. }
        | InputEvent::Pressure { .. }
        | InputEvent::Resize { .. } => false,
    };
    if typed && state.view == PaletteView::Settings {
        return TouchPaletteRoute::Swallow;
    }
    match event {
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            ..
        } => route_touch_palette_down(viewport, insets, palette, state, pos),
        InputEvent::PointerMove { pos, .. } => {
            let Some(origin) = state.pointer_down else {
                return TouchPaletteRoute::Swallow;
            };
            if !pos.is_finite() {
                return TouchPaletteRoute::Swallow;
            }
            let dy = origin.y - pos.y;
            if state.dragging || dy.abs() > TOUCH_DRAG_THRESHOLD_DP {
                let layout = touch_layout(viewport, insets, palette, state);
                state.dragging = true;
                state.pressed_command = None;
                state.scroll_px = (state.scroll_at_down + dy).clamp(0.0, layout.max_scroll);
                return TouchPaletteRoute::Redraw;
            }
            TouchPaletteRoute::Swallow
        }
        InputEvent::PointerUp {
            pos,
            button: PointerButton::Left,
            ..
        } => {
            let was_dragging = state.dragging;
            let pressed = state.pressed_command.take();
            let had_down = state.pointer_down.take().is_some();
            state.dragging = false;
            if had_down && !was_dragging && pos.is_finite() {
                let layout = touch_layout(viewport, insets, palette, state);
                if layout.list_clip.contains(pos)
                    && let Some(cmd) = pressed
                {
                    return TouchPaletteRoute::Apply(cmd);
                }
            }
            TouchPaletteRoute::Swallow
        }
        InputEvent::PointerDown { .. } | InputEvent::PointerUp { .. } => TouchPaletteRoute::Swallow,
        InputEvent::Scroll { delta, .. } => {
            if delta.is_finite() {
                let layout = touch_layout(viewport, insets, palette, state);
                state.scroll_px =
                    (state.scroll_px - delta * TOUCH_ROW_DP).clamp(0.0, layout.max_scroll);
                TouchPaletteRoute::Redraw
            } else {
                TouchPaletteRoute::Swallow
            }
        }
        InputEvent::KeyDown { .. }
        | InputEvent::KeyUp { .. }
        | InputEvent::Char { .. }
        | InputEvent::Paste(_)
        | InputEvent::PasteGrid(_)
        | InputEvent::Pressure { .. }
        | InputEvent::Resize { .. } => TouchPaletteRoute::Ignored,
    }
}

/// Draws a centred ASCII label inside `rect`.
fn draw_centered_label<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    label: &str,
    rect: Aabb,
    size_px: u16,
    color: Color,
) {
    let size = ui_text::measure(label, size_px);
    let x = rect.center().x - size.width * 0.5;
    let y = rect.center().y + size.offset_y * 0.5;
    ctx.draw_menu_label(label, x, y, size_px, color);
}

/// Corner radius of quick action buttons and the search pill in the touch
/// command palette, in dp.
const TOUCH_CONTROL_RADIUS_DP: f32 = 10.0;

/// Draws the quick-action buttons row of the touch command palette.
fn draw_touch_quick_actions<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    actions: &[QuickActionButton],
    finger_draws: bool,
    dock_edge: DockEdge,
    handedness: Handedness,
) {
    let edge = hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA);
    let text = hex_color(theme::TOOLBAR_TEXT);
    let accent = hex_color(theme::TOOLBAR_ACTIVE);
    let active_fill = hex_color(theme::TOOLBAR_ACTIVE_FILL);
    let bright = hex_color(theme::MENU_ACTIVE_BRIGHT);
    let key_fill = hex_color(theme::MENU_KEY_FILL);

    for btn in actions {
        let active = match btn.action {
            QuickAction::ToggleFingerDraws => finger_draws,
            QuickAction::SetDockEdge(e) => e == dock_edge,
            QuickAction::ToggleHandedness => handedness == Handedness::LeftHanded,
        };
        let fill = if active { active_fill } else { key_fill };
        let ring_color = if active { accent } else { edge };
        let label_color = if active { bright } else { text };
        ui_shapes::fill(ctx, btn.rect, TOUCH_CONTROL_RADIUS_DP, fill);
        ui_shapes::ring(ctx, btn.rect, TOUCH_CONTROL_RADIUS_DP, 1.0, ring_color);
        let label = match btn.action {
            QuickAction::ToggleHandedness => match handedness {
                Handedness::RightHanded => "R-Hand",
                Handedness::LeftHanded => "L-Hand",
            },
            QuickAction::ToggleFingerDraws | QuickAction::SetDockEdge(_) => btn.label,
        };
        draw_centered_label(ctx, label, btn.rect, TOUCH_CHIP_TEXT_PX, label_color);
    }
}

/// Draws the category filter chips of the touch command palette as stadium pills.
fn draw_touch_chips<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    chips: &[CategoryChip],
    active_category: PaletteCategory,
) {
    let dim = hex_color(theme::MENU_DIM_TEXT);
    let accent = hex_color(theme::TOOLBAR_ACTIVE);
    let active_fill = hex_color(theme::TOOLBAR_ACTIVE_FILL);
    let bright = hex_color(theme::MENU_ACTIVE_BRIGHT);
    let key_fill = hex_color(theme::MENU_KEY_FILL);

    for chip in chips {
        let active = chip.category == active_category;
        let radius = touch_chip_radius(chip.rect);
        ui_shapes::fill(
            ctx,
            chip.rect,
            radius,
            if active { active_fill } else { key_fill },
        );
        if active {
            ui_shapes::ring(ctx, chip.rect, radius, 1.2, accent);
        }
        draw_centered_label(
            ctx,
            chip.category.label(),
            chip.rect,
            TOUCH_CHIP_TEXT_PX,
            if active { bright } else { dim },
        );
    }
}

/// Draws the scrolled borderless command rows clipped vertically to `list_clip`,
/// separated by subtle hairlines with active-row highlight and destructive tint.
fn draw_touch_rows<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    rows: &[TouchPaletteRow],
    list_clip: Aabb,
    selected_command: Option<Command>,
) {
    let edge = hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA);
    let text = hex_color(theme::TOOLBAR_TEXT);
    let accent = hex_color(theme::TOOLBAR_ACTIVE);
    let active_fill = hex_color(theme::TOOLBAR_ACTIVE_FILL);
    let bright = hex_color(theme::MENU_ACTIVE_BRIGHT);
    let danger = hex_color(theme::RED);
    if rows.is_empty() {
        draw_row_text(
            ctx,
            "No matching command",
            list_clip.min.x,
            list_clip.min.y,
            hex_color(theme::MENU_DIM_TEXT),
        );
        return;
    }
    for (idx, row) in rows.iter().enumerate() {
        let center_y = row.rect.center().y;
        if center_y < list_clip.min.y || center_y > list_clip.max.y {
            continue;
        }
        let clipped = Aabb::from_corners(
            Vec2::new(row.rect.min.x, row.rect.min.y.max(list_clip.min.y)),
            Vec2::new(row.rect.max.x, row.rect.max.y.min(list_clip.max.y)),
        );
        let selected = selected_command == Some(row.command);
        let destructive = command_is_destructive(row.command);
        if selected {
            ui_shapes::fill(ctx, clipped, TOUCH_CONTROL_RADIUS_DP, active_fill);
            ui_shapes::ring(ctx, clipped, TOUCH_CONTROL_RADIUS_DP, 1.2, accent);
        } else if idx > 0 && row.rect.min.y > list_clip.min.y + 1.0 {
            ui_shapes::rect_xywh(
                ctx,
                clipped.min.x + PAD_PX,
                row.rect.min.y,
                (clipped.width() - 2.0 * PAD_PX).max(0.0),
                1.0,
                edge,
            );
        }
        let label_color = if destructive {
            danger
        } else if selected {
            bright
        } else {
            text
        };
        let size = ui_text::measure(row.description, TEXT_PX);
        ctx.draw_menu_label(
            row.description,
            clipped.min.x + PAD_PX,
            center_y + size.offset_y * 0.5,
            TEXT_PX,
            label_color,
        );
        let chord_y = center_y - ROW_PX * 0.5;
        if let Some(chord) = row.chord
            && chord_y >= list_clip.min.y
            && chord_y + ROW_PX <= list_clip.max.y
        {
            draw_key_caps(ctx, &chord_label(chord), clipped.max.x - PAD_PX, chord_y);
        }
    }
}

/// Draws the touch-friendly command palette and document menu over `viewport`
/// (M3, ADR-T231-1).
#[allow(clippy::too_many_arguments)]
pub fn draw_touch<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    palette: &CommandPalette,
    viewport: Vec2,
    insets: SafeInsets,
    state: &TouchPaletteState,
    finger_draws: bool,
    dock_edge: DockEdge,
    handedness: Handedness,
) {
    ui_shapes::rect_xywh(
        ctx,
        0.0,
        0.0,
        viewport.x,
        viewport.y,
        hex_color_alpha(theme::CANVAS, DIM_ALPHA),
    );
    let layout = touch_layout(viewport, insets, palette, state);
    let edge = hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA);
    let accent = hex_color(theme::TOOLBAR_ACTIVE);
    let bright = hex_color(theme::MENU_ACTIVE_BRIGHT);
    let dim = hex_color(theme::MENU_DIM_TEXT);
    let key_fill = hex_color(theme::MENU_KEY_FILL);

    ui_shapes::fill(
        ctx,
        layout.panel,
        TOUCH_PANEL_RADIUS_DP,
        hex_color_alpha(theme::MENU_ISLAND, theme::MENU_PANEL_ALPHA),
    );
    ui_shapes::ring(ctx, layout.panel, TOUCH_PANEL_RADIUS_DP, 1.5, accent);

    let header_x = layout.panel.min.x + TOUCH_PANEL_PAD_DP;
    let header_y = layout.panel.min.y + TOUCH_PANEL_PAD_DP;
    let header_w = (layout.panel.width() - 2.0 * TOUCH_PANEL_PAD_DP).max(0.0);
    let search_rect = Aabb::from_corners(
        Vec2::new(header_x, header_y),
        Vec2::new(header_x + header_w, header_y + TOUCH_HEADER_DP),
    );
    ui_shapes::fill(ctx, search_rect, TOUCH_CONTROL_RADIUS_DP, key_fill);
    ui_shapes::ring(ctx, search_rect, TOUCH_CONTROL_RADIUS_DP, 1.0, edge);

    let (query_label, query_color) = if palette.query().is_empty() {
        ("Filter commands...".to_owned(), dim)
    } else {
        (format!("> {}_", palette.query()), bright)
    };
    let query_size = ui_text::measure(&query_label, TEXT_PX);
    ctx.draw_menu_label(
        &query_label,
        search_rect.min.x + PAD_PX,
        search_rect.center().y + query_size.offset_y * 0.5,
        TEXT_PX,
        query_color,
    );

    draw_touch_quick_actions(
        ctx,
        &layout.quick_actions,
        finger_draws,
        dock_edge,
        handedness,
    );
    draw_touch_chips(ctx, &layout.chips, state.category);
    let selected_command = palette
        .rows()
        .nth(palette.selected())
        .map(|(_, cmd, _)| cmd);
    draw_touch_rows(ctx, &layout.rows, layout.list_clip, selected_command);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::geom::approx_eq;

    #[test]
    fn panel_is_centred_and_capped_in_width() {
        // Arrange / Act
        let rect = panel(Vec2::new(1280.0, 720.0), VISIBLE_ROWS);

        // Assert
        assert!(approx_eq(rect.width(), PANEL_WIDTH_PX, 1e-3));
        assert!(approx_eq(rect.center().x, 640.0, 1e-3));
        assert!(rect.max.y < 720.0);
    }

    #[test]
    fn panel_shrinks_in_a_narrow_window() {
        // Arrange / Act
        let rect = panel(Vec2::new(300.0, 400.0), 3);

        // Assert
        assert!(approx_eq(rect.width(), 300.0 - 2.0 * MARGIN_PX, 1e-3));
        assert!(rect.min.x >= 0.0 && rect.max.x <= 300.0);
    }

    #[test]
    fn key_caps_split_a_chord() {
        assert_eq!(chord_keys("Ctrl+Shift+["), ["Ctrl", "Shift", "["]);
        assert_eq!(chord_keys("D"), ["D"]);
        assert_eq!(chord_keys("Alt+Left"), ["Alt", "Left"]);
        assert_eq!(chord_keys("").len(), 0);
    }

    #[test]
    fn key_caps_fit_inside_the_row() {
        // Arrange: three keys ending at the right edge of the content.
        let right = 500.0;
        let widths = [30.0, 40.0, 8.0];

        // Act
        let caps = key_caps(&widths, right);

        // Assert: in order, apart, the last ending exactly at `right`.
        assert_eq!(caps.len(), 3);
        let (last_left, last_width) = caps[2];
        assert!(approx_eq(last_left + last_width, right, 1e-3));
        for pair in caps.windows(2) {
            let (left, width) = pair[0];
            assert!(left + width + CAP_GAP_PX <= pair[1].0 + 1e-3, "{pair:?}");
        }
        for (&(_, width), text) in caps.iter().zip(widths) {
            assert!(approx_eq(width, text + 2.0 * CAP_PAD_PX, 1e-3));
        }
        assert_eq!(key_caps(&[], right).len(), 0);
    }

    #[test]
    fn panel_never_has_negative_width() {
        let rect = panel(Vec2::new(5.0, 5.0), 1);
        assert!(rect.width() >= 0.0);
    }

    // T231 (M3): touch-friendly command palette & document menu.

    fn assert_inside(inner: Aabb, outer: Aabb, label: &str) {
        assert!(
            inner.min.x >= outer.min.x - 1e-3
                && inner.min.y >= outer.min.y - 1e-3
                && inner.max.x <= outer.max.x + 1e-3
                && inner.max.y <= outer.max.y + 1e-3,
            "{label}: {inner:?} not inside {outer:?}"
        );
    }

    #[test]
    fn touch_palette_layout_fits_safe_insets_with_48dp_rows_chips_and_quick_actions() {
        // Arrange
        use crate::shell::tablet_ui::{MIN_TARGET_DP, safe_rect};
        use draw_sys::android::lifecycle::SafeInsets;

        let viewport = Vec2::new(1024.0, 768.0);
        let insets = SafeInsets {
            top: 32.0,
            bottom: 24.0,
            left: 16.0,
            right: 16.0,
        };
        let safe = safe_rect(viewport, insets);
        let palette = CommandPalette::new();
        let state = TouchPaletteState::default();

        // Act
        let layout = touch_layout(viewport, insets, &palette, &state);

        // Assert
        assert_inside(layout.panel, safe, "touch palette panel");
        assert_eq!(layout.chips.len(), PaletteCategory::ALL.len());
        for chip in &layout.chips {
            assert_inside(chip.rect, layout.panel, "category chip");
            assert!(chip.rect.height() >= MIN_TARGET_DP - 1e-3, "{chip:?}");
            assert!(chip.rect.width() >= MIN_TARGET_DP - 1e-3, "{chip:?}");
        }
        let settings = touch_layout(viewport, insets, &palette, &settings_state());
        for required in SETTINGS {
            let btn = settings
                .quick_actions
                .iter()
                .find(|btn| btn.action == required)
                .unwrap_or_else(|| panic!("missing quick action {required:?}"));
            assert_inside(btn.rect, layout.panel, "quick action");
            assert!(btn.rect.height() >= MIN_TARGET_DP - 1e-3, "{btn:?}");
            assert!(btn.rect.width() >= MIN_TARGET_DP - 1e-3, "{btn:?}");
        }
        assert!(!layout.rows.is_empty(), "expected palette rows: {layout:?}");
        for row in &layout.rows {
            assert!(row.rect.height() >= TOUCH_ROW_DP - 1e-3, "{row:?}");
            assert!(row.rect.width() >= MIN_TARGET_DP - 1e-3, "{row:?}");
        }
        assert!(layout.max_scroll > 0.0);
    }

    fn must<T>(opt: Option<T>, msg: &str) -> T {
        let Some(value) = opt else {
            panic!("{msg}");
        };
        value
    }

    fn left_down(pos: Vec2) -> crate::core::input::InputEvent {
        crate::core::input::InputEvent::PointerDown {
            pos,
            button: crate::core::input::PointerButton::Left,
            mods: crate::core::input::Modifiers::NONE,
        }
    }

    fn left_up(pos: Vec2) -> crate::core::input::InputEvent {
        crate::core::input::InputEvent::PointerUp {
            pos,
            button: crate::core::input::PointerButton::Left,
            mods: crate::core::input::Modifiers::NONE,
        }
    }

    #[test]
    fn touch_palette_routes_category_filter_row_tap_quick_actions_and_outside_dismiss() {
        // Arrange
        use draw_sys::android::lifecycle::SafeInsets;

        let viewport = Vec2::new(1024.0, 768.0);
        let insets = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 12.0,
            right: 12.0,
        };
        let palette = CommandPalette::new();
        let mut state = TouchPaletteState::default();
        let initial = touch_layout(viewport, insets, &palette, &state);
        let all_count = initial.total_rows;

        // Act 1: tap Tools category chip
        let tools_chip = must(
            initial
                .chips
                .iter()
                .find(|c| c.category == PaletteCategory::Tools),
            "Tools chip",
        );
        let chip_route = route_touch_palette(
            viewport,
            insets,
            &palette,
            &mut state,
            left_down(tools_chip.rect.center()),
        );
        let filtered = touch_layout(viewport, insets, &palette, &state);

        // Assert 1
        assert_eq!(chip_route, TouchPaletteRoute::Redraw);
        assert_eq!(state.category, PaletteCategory::Tools);
        assert!(filtered.total_rows > 0 && filtered.total_rows < all_count);
        for row in &filtered.rows {
            assert!(
                PaletteCategory::Tools.matches(row.command),
                "non-Tools command {:?} leaked into Tools category",
                row.command
            );
        }

        // Act 2: tap first visible row (PointerDown + PointerUp without drag)
        let first_row = must(filtered.rows.first(), "first filtered row");
        let down = route_touch_palette(
            viewport,
            insets,
            &palette,
            &mut state,
            left_down(first_row.rect.center()),
        );
        let up = route_touch_palette(
            viewport,
            insets,
            &palette,
            &mut state,
            left_up(first_row.rect.center()),
        );

        // Assert 2
        assert_eq!(down, TouchPaletteRoute::Swallow);
        assert_eq!(up, TouchPaletteRoute::Apply(first_row.command));

        // Act 3: tap QuickAction::ToggleFingerDraws in the settings view
        state.view = PaletteView::Settings;
        let settings = touch_layout(viewport, insets, &palette, &state);
        let finger_btn = must(
            settings
                .quick_actions
                .iter()
                .find(|b| b.action == QuickAction::ToggleFingerDraws),
            "ToggleFingerDraws quick action",
        );
        assert_eq!(
            route_touch_palette(
                viewport,
                insets,
                &palette,
                &mut state,
                left_down(finger_btn.rect.center()),
            ),
            TouchPaletteRoute::QuickAction(QuickAction::ToggleFingerDraws)
        );

        // Act 4: tap outside panel dismisses
        let outside = route_touch_palette(
            viewport,
            insets,
            &palette,
            &mut state,
            left_down(Vec2::new(2.0, 2.0)),
        );
        assert_eq!(outside, TouchPaletteRoute::Dismiss);
    }

    #[test]
    fn touch_palette_finger_drag_scrolls_clamped_without_firing_row_tap() {
        // Arrange
        use crate::core::input::{InputEvent, Modifiers, PointerButton};
        use draw_sys::android::lifecycle::SafeInsets;

        let viewport = Vec2::new(900.0, 640.0);
        let insets = SafeInsets::default();
        let palette = CommandPalette::new();
        let mut state = TouchPaletteState::default();
        let layout = touch_layout(viewport, insets, &palette, &state);
        assert!(layout.max_scroll > 50.0);
        let start = layout.list_clip.center();

        // Act 1: finger drags upward (> 8 dp) to scroll list down, then lifts
        let down = route_touch_palette(
            viewport,
            insets,
            &palette,
            &mut state,
            InputEvent::PointerDown {
                pos: start,
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            },
        );
        let dragged = route_touch_palette(
            viewport,
            insets,
            &palette,
            &mut state,
            InputEvent::PointerMove {
                pos: Vec2::new(start.x, start.y - 120.0),
                mods: Modifiers::NONE,
            },
        );
        let scrolled_after_drag = state.scroll_px;
        let up = route_touch_palette(
            viewport,
            insets,
            &palette,
            &mut state,
            InputEvent::PointerUp {
                pos: Vec2::new(start.x, start.y - 120.0),
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            },
        );

        // Assert 1
        assert_eq!(down, TouchPaletteRoute::Swallow);
        assert_eq!(dragged, TouchPaletteRoute::Redraw);
        assert!(scrolled_after_drag > 0.0 && scrolled_after_drag <= layout.max_scroll);
        assert_eq!(up, TouchPaletteRoute::Swallow);
        assert!(!state.dragging);

        // Act 2: extreme upward and downward drags stay clamped to 0..=max_scroll
        let _ = route_touch_palette(
            viewport,
            insets,
            &palette,
            &mut state,
            InputEvent::PointerDown {
                pos: start,
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            },
        );
        let _ = route_touch_palette(
            viewport,
            insets,
            &palette,
            &mut state,
            InputEvent::PointerMove {
                pos: Vec2::new(start.x, start.y - 100_000.0),
                mods: Modifiers::NONE,
            },
        );
        assert!(approx_eq(state.scroll_px, layout.max_scroll, 1e-2));

        let _ = route_touch_palette(
            viewport,
            insets,
            &palette,
            &mut state,
            InputEvent::PointerMove {
                pos: Vec2::new(start.x, start.y + 100_000.0),
                mods: Modifiers::NONE,
            },
        );
        assert!(approx_eq(state.scroll_px, 0.0, 1e-2));
    }

    #[test]
    fn touch_palette_ignores_keyboard_events_leaving_desktop_navigation_unchanged() {
        // Arrange
        use crate::core::input::{InputEvent, Key, Modifiers};
        use draw_sys::android::lifecycle::SafeInsets;

        let viewport = Vec2::new(1024.0, 768.0);
        let insets = SafeInsets::default();
        let palette = CommandPalette::new();
        let mut state = TouchPaletteState::default();
        let snapshot = state.clone();

        let keyboard_events = [
            InputEvent::KeyDown {
                key: Key::ArrowDown,
                mods: Modifiers::NONE,
            },
            InputEvent::KeyDown {
                key: Key::ArrowUp,
                mods: Modifiers::NONE,
            },
            InputEvent::KeyDown {
                key: Key::Enter,
                mods: Modifiers::NONE,
            },
            InputEvent::KeyDown {
                key: Key::Escape,
                mods: Modifiers::NONE,
            },
            InputEvent::KeyDown {
                key: Key::Backspace,
                mods: Modifiers::NONE,
            },
            InputEvent::Char {
                ch: 'r',
                mods: Modifiers::NONE,
            },
        ];

        // Act / Assert
        for event in keyboard_events {
            assert_eq!(
                route_touch_palette(viewport, insets, &palette, &mut state, event),
                TouchPaletteRoute::Ignored
            );
            assert_eq!(state, snapshot);
        }
    }

    #[test]
    fn touch_palette_visual_style_uses_pill_chips_and_clean_rows() {
        use crate::core::command::Tool;
        use draw_sys::android::lifecycle::SafeInsets;

        // Arrange
        let viewport = Vec2::new(1280.0, 800.0);
        let insets = SafeInsets {
            top: 24.0,
            bottom: 24.0,
            left: 0.0,
            right: 0.0,
        };
        let palette = CommandPalette::new();
        let state = TouchPaletteState::default();

        // Act
        let layout = touch_layout(viewport, insets, &palette, &state);

        // Assert: prototype 18 dp panel radius and stadium pill category chips.
        assert!(approx_eq(TOUCH_PANEL_RADIUS_DP, 18.0, 1e-4));
        assert_ne!(layout.chips, []);
        for chip in &layout.chips {
            let radius = touch_chip_radius(chip.rect);
            assert!(
                approx_eq(radius, chip.rect.height() * 0.5, 1e-3),
                "chip radius {radius} != half height of {:?}",
                chip.rect
            );
            assert!(radius >= 24.0 - 1e-3);
        }

        // Degenerate or non-finite rects sanitize to 0 radius.
        let flat = Aabb::from_corners(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0));
        let nan_rect = Aabb::from_corners(Vec2::new(f32::NAN, 0.0), Vec2::new(10.0, 48.0));
        assert!(approx_eq(touch_chip_radius(flat), 0.0, 1e-4));
        assert!(approx_eq(touch_chip_radius(nan_rect), 0.0, 1e-4));

        // Destructive styling flags ClearAll only.
        assert!(command_is_destructive(Command::ClearAll));
        for safe_cmd in [
            Command::SaveFile,
            Command::Undo,
            Command::FitView,
            Command::UnlockAll,
            Command::SetTool(Tool::Pen),
        ] {
            assert!(
                !command_is_destructive(safe_cmd),
                "non-destructive command flagged destructive: {safe_cmd:?}"
            );
        }

        // Clean borderless rows preserve >= 48 dp touch height.
        assert_ne!(layout.rows, []);
        for row in &layout.rows {
            assert!(row.rect.height() >= TOUCH_ROW_DP - 1e-3);
        }
    }

    // T248: the two views of the panel.

    /// The five actions of the settings view, in the order they are drawn.
    const SETTINGS: [QuickAction; 5] = [
        QuickAction::ToggleFingerDraws,
        QuickAction::SetDockEdge(crate::shell::tablet_ui::DockEdge::Top),
        QuickAction::SetDockEdge(crate::shell::tablet_ui::DockEdge::Left),
        QuickAction::SetDockEdge(crate::shell::tablet_ui::DockEdge::Right),
        QuickAction::ToggleHandedness,
    ];

    /// Landscape, portrait and split screen.
    const WINDOWS: [Vec2; 3] = [
        Vec2::new(1280.0, 800.0),
        Vec2::new(800.0, 1280.0),
        Vec2::new(540.0, 900.0),
    ];

    fn settings_state() -> TouchPaletteState {
        TouchPaletteState {
            view: PaletteView::Settings,
            ..TouchPaletteState::default()
        }
    }

    #[test]
    fn settings_view_has_only_the_settings() {
        use crate::core::input::{InputEvent, Key, Modifiers};
        use draw_sys::android::lifecycle::SafeInsets;

        let insets = SafeInsets::default();
        let palette = CommandPalette::new();
        for viewport in WINDOWS {
            let mut state = settings_state();
            let layout = touch_layout(viewport, insets, &palette, &state);

            let actions: Vec<_> = layout.quick_actions.iter().map(|b| b.action).collect();
            assert_eq!(actions, SETTINGS, "{viewport:?}");
            assert_eq!(layout.chips, []);
            assert_eq!(layout.rows, []);
            assert_eq!(layout.total_rows, 0);
            assert!(approx_eq(layout.max_scroll, 0.0, 1e-4));

            for button in &layout.quick_actions {
                assert_inside(button.rect, layout.panel, "setting");
                assert!(button.rect.width() >= 48.0 - 1e-3, "{button:?}");
                assert!(button.rect.height() >= 48.0 - 1e-3, "{button:?}");
                assert_eq!(
                    route_touch_palette(
                        viewport,
                        insets,
                        &palette,
                        &mut state,
                        left_down(button.rect.center()),
                    ),
                    TouchPaletteRoute::QuickAction(button.action)
                );
            }
        }

        // There is no list to search: only Escape leaves the panel.
        let viewport = WINDOWS[0];
        let mut state = settings_state();
        for event in [
            InputEvent::Char {
                ch: 'r',
                mods: Modifiers::NONE,
            },
            InputEvent::KeyDown {
                key: Key::Enter,
                mods: Modifiers::NONE,
            },
            InputEvent::KeyDown {
                key: Key::Backspace,
                mods: Modifiers::NONE,
            },
        ] {
            assert_eq!(
                route_touch_palette(viewport, insets, &palette, &mut state, event),
                TouchPaletteRoute::Swallow
            );
        }
        assert_eq!(
            route_touch_palette(
                viewport,
                insets,
                &palette,
                &mut state,
                InputEvent::KeyDown {
                    key: Key::Escape,
                    mods: Modifiers::NONE,
                },
            ),
            TouchPaletteRoute::Ignored
        );

        // Opening the panel again resets the scroll, not the view.
        state.reset();
        assert_eq!(state.view, PaletteView::Settings);
    }

    /// The commands of the rows at the end of the list, which must be the
    /// `count` last ones and have no chord, and the number of all rows.
    fn last_rows(
        palette: &CommandPalette,
        category: PaletteCategory,
        count: usize,
    ) -> (Vec<(Command, &'static str)>, usize) {
        use draw_sys::android::lifecycle::SafeInsets;

        let state = TouchPaletteState {
            category,
            scroll_px: f32::MAX,
            ..TouchPaletteState::default()
        };
        let layout = touch_layout(WINDOWS[0], SafeInsets::default(), palette, &state);
        let start = layout.rows.len().saturating_sub(count);
        for (index, row) in layout.rows.iter().enumerate() {
            assert_eq!(row.chord.is_none(), index >= start, "{row:?}");
        }
        let rows = layout.rows[start..].iter();
        let rows = rows.map(|row| (row.command, row.description));
        (rows.collect(), layout.total_rows)
    }

    #[test]
    fn touch_palette_lists_the_page_commands() {
        use crate::core::command::PageAction;
        use draw_sys::android::lifecycle::SafeInsets;

        let labels = [
            "Add a page after this one",
            "Duplicate this page",
            "Move this page earlier",
            "Move this page later",
            "Clear this page",
            "Delete this page",
        ];
        let expected: Vec<_> = PageAction::ALL
            .iter()
            .zip(labels)
            .map(|(&action, label)| (Command::Page(action, None), label))
            .collect();
        assert_eq!(PAGE_COMMANDS.to_vec(), expected);

        // After the rows of the keymap, in the two categories that fit.
        let palette = CommandPalette::new();
        for category in PaletteCategory::ALL {
            let keymap = palette.rows().filter(|row| category.matches(row.1)).count();
            let listed = matches!(category, PaletteCategory::All | PaletteCategory::View);
            let expected = if listed { expected.as_slice() } else { &[] };
            let (rows, total) = last_rows(&palette, category, expected.len());
            assert_eq!(rows, expected, "{category:?}");
            assert_eq!(total, keymap + expected.len(), "{category:?}");
        }

        // The query filters them.
        let mut palette = CommandPalette::new();
        for ch in "duplicate this page".chars() {
            palette.insert(ch);
        }
        let (rows, total) = last_rows(&palette, PaletteCategory::All, 1);
        assert_eq!(rows, expected[1..2]);
        assert_eq!(total, palette.rows().count() + 1);

        // The settings have no commands, whatever the query.
        let insets = SafeInsets::default();
        let layout = touch_layout(WINDOWS[0], insets, &palette, &settings_state());
        assert_eq!((layout.rows.len(), layout.total_rows), (0, 0));

        for (command, _) in PAGE_COMMANDS {
            let destructive = matches!(
                command,
                Command::Page(PageAction::Clear | PageAction::Delete, _)
            );
            assert_eq!(command_is_destructive(command), destructive);
        }
    }

    #[test]
    fn commands_view_has_no_quick_actions() {
        use draw_sys::android::lifecycle::SafeInsets;

        let insets = SafeInsets::default();
        let palette = CommandPalette::new();
        let state = TouchPaletteState::default();
        assert_eq!(state.view, PaletteView::Commands);
        for viewport in WINDOWS {
            let layout = touch_layout(viewport, insets, &palette, &state);
            let settings = touch_layout(viewport, insets, &palette, &settings_state());

            assert_eq!(layout.quick_actions, []);
            assert_eq!(layout.chips.len(), PaletteCategory::ALL.len());
            assert_ne!(layout.rows, []);
            assert_eq!(
                layout.total_rows,
                palette.rows().count() + PAGE_COMMANDS.len()
            );

            // The chips start where the quick actions did.
            assert_eq!(layout.panel, settings.panel);
            assert!(approx_eq(
                layout.chips[0].rect.min.y,
                settings.quick_actions[0].rect.min.y,
                1e-3
            ));
        }
    }
}
