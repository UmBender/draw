//! Window configuration and the main loop.
//!
//! The loop follows ADR-T12-1: the platform's blocking event loop sleeps until
//! input arrives, raw events are replayed into a [`Collector`],
//! routed past the toolbar into the [`Editor`]. The document is cached in a
//! render target that is re-rendered (or appended to) only when its
//! [`LayerKey`] changes (ADR-T24-1, ADR-T24-3); every woken frame blits it
//! and draws the overlay on top (ADR-T24-2). While only the camera moves,
//! the cached layer is blitted moved and scaled and re-rendered once the
//! camera settles (ADR-T26-1). The embedded font is loaded at start-up
//! (ADR-T29-1); an open text block's caret is part of the overlay.

use draw_gfx::gpu::{Color, Command, Filter, Geometry, Gpu, GpuError, TargetDesc, View};
use draw_sys::android::input::{
    MotionBatch, ToolType, TouchPhase, TouchSample, decode_motion_batch,
};
use draw_sys::android::lifecycle::SafeInsets;
use draw_sys::android::session::SessionMessage;
use draw_sys::platform::{Platform, RawEvent, WindowMetrics};
#[cfg(target_os = "linux")]
use draw_sys::signal::{FatalSignal, QuitSignal};

use std::collections::HashSet;
#[cfg(target_os = "linux")]
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use draw_core::machine::{self, ClipboardOp, Effect, Input, Machine};

use crate::core::camera::Camera;
use crate::core::command::Tool;
use crate::core::document::ShapeId;
use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
use crate::core::keymap::KeyChord;
use crate::core::laser::{self, EditorState, Laser, Routed, Segment};
use crate::core::minimap::{Fit, Minimap};
use crate::core::palette::{Rgba, palette};
use crate::core::recognize;
use crate::core::shape::Shape;
use crate::core::snapshot::Snapshot;
use crate::core::snapshot_image::{self, ImagePlan};
use crate::core::svg::document_to_svg;
use crate::core::tools::Overlay;
use crate::core::tools::eraser::{ERASER_TOLERANCE_PX, EraserArea};
use crate::core::tools::select::HIT_TOLERANCE_PX;
use crate::core::tools::text::TextEdit;
use crate::shell::autosave::{self, Autosaver, Launch};
use crate::shell::back;
use crate::shell::backend::{self, Backend};
use crate::shell::canvas_menu::{self, CanvasMenu};
use crate::shell::clicks::{ClickRow, ROW_SLOP_PX};
use crate::shell::command_palette::{self, TouchPaletteRoute, TouchPaletteState};
use crate::shell::diag::event::{Event, FrameKind};
use crate::shell::diag::segment::{Context, FrameSample};
use crate::shell::diag::{self, Level, e2e};
use crate::shell::drawing_menu::{self, OpenDrawing};
use crate::shell::drawing_store::{DrawingStore, LOOP_WAIT, open_last, starts_from_last};
use crate::shell::drawings::{self, Trashed};
use crate::shell::drawings_screen::{self, DrawingsScreen, Previews, RenameField, ScreenRequest};
use crate::shell::eraser_pace::{self, EraserPace};
use crate::shell::export::{self, ExportError};
use crate::shell::export_menu::{self, ExportFormat, ExportRequest, ExportWhat};
use crate::shell::file::{self, Opened};
use crate::shell::gesture_guide::{self, GestureGuide, GuideFacts};
use crate::shell::glyphs::{FontOutlines, GlyphAtlas};
use crate::shell::hold::HoldSnap;
use crate::shell::image_edit::{self, CropEdit};
use crate::shell::incoming::IncomingDesk;
use crate::shell::input_map::{
    Collector, PEN_BOUNCE_WINDOW, paste_event, paste_grid_event, wants_clipboard,
    wants_grid_clipboard,
};
use crate::shell::insert_menu::{ImageDesk, PasteKind, free_view};
use crate::shell::message::{Message, MessageAction, MessageBoard, MessageTap, SaveWatch};
use crate::shell::minimap::{self, OverviewKey};
use crate::shell::options::{Options, Renderer};
use crate::shell::page_image::{self, Backdrop, Content};
use crate::shell::page_images::PageImages;
use crate::shell::pages_panel::{self, PageMenuAction, PagePreviews, PagesPanel, PagesRequest};
#[cfg(target_os = "android")]
use crate::shell::paths::{android_dirs, set_android_dirs};
use crate::shell::pdf_chooser::{self, ChooserRequest, PdfDesk, PdfEntry, PdfFlow};
use crate::shell::render::{
    self, Batch, CtxSink, TextStats, hex_color, hex_color_alpha, rgba_color,
};
use crate::shell::render_ctx::RenderCtx;
use crate::shell::retained::RetainedScene;
use crate::shell::session::SessionDesk;
use crate::shell::settings::{self, SettingsFile};
use crate::shell::sheet;
use crate::shell::tablet;
use crate::shell::tablet_ui::{self, ActivePopover, TabletRoute, TabletUiState, TouchMetrics};
use crate::shell::toolbar::{self, Route};
use crate::shell::touch::{
    DEFAULT_TAP_SLOP_DP, GestureNotice, HoverCursor, TouchAction, TouchConfig, TouchRouter,
};
use crate::shell::{ui_shapes, ui_text};
use crate::theme;
use draw_sys::android::pdf::PdfId;
use draw_sys::android::storage::{FileOutcome, FileRequest, FileRequestError, FileRequestId};

/// Width of the text caret in pixels.
const CARET_WIDTH_PX: f32 = 2.0;

/// Viewport sizes closer than this many pixels count as unchanged.
const RESIZE_EPS_PX: f32 = 0.5;

/// MSAA samples per pixel for the cached frame unless `--msaa` says
/// otherwise (ADR-T15-1).
pub const DEFAULT_MSAA_SAMPLES: i32 = 4;

/// The embedded monospaced font for text blocks and labels (ADR-T29-1).
pub const TEXT_FONT: &[u8] = include_bytes!("../../assets/fonts/AdwaitaMono-Regular-subset.ttf");

/// The bold face of the text font, for `**bold**` runs (ADR-T221-1).
pub const TEXT_BOLD_FONT: &[u8] = include_bytes!("../../assets/fonts/AdwaitaMono-Bold-subset.ttf");

/// The italic face of the text font, for `*italic*` runs (ADR-T221-1).
pub const TEXT_ITALIC_FONT: &[u8] =
    include_bytes!("../../assets/fonts/AdwaitaMono-Italic-subset.ttf");

/// The bold italic face of the text font, for `***both***` runs
/// (ADR-T221-1).
pub const TEXT_BOLD_ITALIC_FONT: &[u8] =
    include_bytes!("../../assets/fonts/AdwaitaMono-BoldItalic-subset.ttf");

/// The embedded formula font: a Latin Modern Math subset (ADR-T33-1).
pub const MATH_FONT: &[u8] = include_bytes!("../../assets/fonts/LatinModernMath-draw-subset.otf");

/// Filter of the resolved frame texture: the blit is 1:1 in physical pixels,
/// so nearest keeps it sharp.
const FRAME_FILTER: Filter = Filter::Nearest;

/// The frame timer's line for one re-render: which layers, CPU time in
/// milliseconds, the frame's text work if given (T32 AC-1) and the number
/// of shapes in the document.
#[must_use]
pub fn frame_log_line(
    redraw: Redraw,
    elapsed: Duration,
    text: Option<TextStats>,
    shapes: usize,
) -> String {
    let text = text.map_or_else(String::new, |text| {
        let ms = text.time.as_secs_f64() * 1000.0;
        format!(" (text {ms:.3} ms, {} rasterized)", text.rasterized)
    });
    let layers = match redraw {
        Redraw::None => "no",
        Redraw::Overlay => "overlay",
        Redraw::Append { .. } => "append",
        Redraw::Moved => "moved",
        Redraw::Full => "full",
    };
    let ms = elapsed.as_secs_f64() * 1000.0;
    format!("draw: {layers} re-render {ms:.3} ms{text}, {shapes} shapes")
}

/// What the document layer shows (ADR-T24-1); it is re-rendered when this
/// changes.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerKey {
    /// [`Editor::document_revision`].
    pub revision: u64,
    /// Number of shapes in the document.
    pub len: usize,
    /// The view.
    pub camera: Camera,
    /// Framebuffer size in physical pixels.
    pub size: (u32, u32),
    /// Shapes the gesture in progress hides (`Overlay::hidden`).
    pub hidden: Vec<ShapeId>,
    /// Whether the underlay dot grid is drawn (grid snap on).
    pub underlay: bool,
}

/// What a frame re-renders before the blit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Redraw {
    /// Nothing: blit the cached frame.
    None,
    /// The frame only: cached document layer plus the overlay.
    Overlay,
    /// Only the shapes from index `from` on, drawn onto the cached document
    /// layer (ADR-T24-3).
    Append {
        /// First new shape, in z-order.
        from: usize,
    },
    /// Only the camera changed: the cached document layer is drawn moved
    /// and scaled to the new view, then the overlay (ADR-T26-1).
    Moved,
    /// Both layers.
    Full,
}

/// Picks the work for a frame from the `cached` document layer's key, the
/// `next` key, [`Editor::document_base_revision`] (`base`) and whether
/// input changed editor state (`dirty`). A change of the camera alone is
/// [`Redraw::Moved`]; together with any other change it is [`Redraw::Full`].
#[must_use]
pub fn plan_redraw(cached: Option<&LayerKey>, next: &LayerKey, base: u64, dirty: bool) -> Redraw {
    let Some(cached) = cached else {
        return Redraw::Full;
    };
    if cached == next {
        return if dirty { Redraw::Overlay } else { Redraw::None };
    }
    let same_layer = cached.revision == next.revision
        && cached.len == next.len
        && cached.size == next.size
        && cached.hidden == next.hidden
        && cached.underlay == next.underlay;
    if same_layer {
        // Only the camera differs (ADR-T26-1).
        return Redraw::Moved;
    }
    let same_view = cached.camera == next.camera
        && cached.size == next.size
        && cached.hidden == next.hidden
        && cached.underlay == next.underlay;
    let appended = next.revision > cached.revision && next.len > cached.len;
    if same_view && appended && base <= cached.revision {
        Redraw::Append { from: cached.len }
    } else {
        Redraw::Full
    }
}

/// Whether the document layer must be re-rendered in full next frame
/// because the glyph atlas `overflowed` while drawing it: only if the atlas
/// was not `cleared` at the start of this frame, so an atlas too small for
/// one frame does not re-render forever (ADR-T32-1).
#[must_use]
pub fn rerender_after_overflow(overflowed: bool, cleared: bool) -> bool {
    overflowed && !cleared
}

/// How long the camera must stay still before a [`Redraw::Moved`] layer is
/// re-rendered at full quality (ADR-T26-1).
pub const SETTLE: Duration = Duration::from_millis(100);

/// Longest side, in physical pixels, that the margin may grow the document
/// layer to (ADR-T26-1).
pub const MAX_LAYER_SIDE: u32 = 8192;

/// Shortest full re-render, in CPU time, for which a camera change blits
/// the cached layer instead of re-rendering it (ADR-T26-3).
pub const REUSE_ABOVE: Duration = Duration::from_millis(8);

/// Frame duration at or above which live preview drops feathered
/// anti-aliasing to protect responsiveness.
pub const PREVIEW_AA_DISABLE_ABOVE: Duration = Duration::from_millis(16);

/// Frame duration below which live preview re-enables feathered
/// anti-aliasing after a slow frame.
pub const PREVIEW_AA_ENABLE_BELOW: Duration = Duration::from_millis(8);

/// Live preview anti-aliasing mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewAa {
    /// Feathered per-fragment anti-aliasing (`Blend::AlphaFeathered`).
    Feathered,
    /// Non-feathered fallback used when frame times exceed budget.
    Fast,
}

/// Updates whether live preview uses feathered anti-aliasing from the most
/// recent measured frame duration, using hysteresis so it does not flicker
/// around the threshold.
#[must_use]
pub fn next_preview_aa(current: PreviewAa, last_frame: Option<Duration>) -> PreviewAa {
    match last_frame {
        None => PreviewAa::Feathered,
        Some(elapsed) if elapsed >= PREVIEW_AA_DISABLE_ABOVE => PreviewAa::Fast,
        Some(elapsed) if elapsed < PREVIEW_AA_ENABLE_BELOW => PreviewAa::Feathered,
        Some(_) => current,
    }
}

/// Turns [`Redraw::Moved`] into [`Redraw::Full`] while re-rendering is cheap:
/// the `last_full` re-render took less than [`REUSE_ABOVE`] or was never
/// measured. Any other plan is returned unchanged.
#[must_use]
pub fn reuse_if_slow(redraw: Redraw, last_full: Option<Duration>) -> Redraw {
    let slow = last_full.is_some_and(|last| last >= REUSE_ABOVE);
    if redraw == Redraw::Moved && !slow {
        Redraw::Full
    } else {
        redraw
    }
}

/// Turns [`Redraw::Moved`] into [`Redraw::Full`] once the camera has been
/// still for `quiet` ≥ [`SETTLE`]; any other plan is returned unchanged.
#[must_use]
pub fn settle(redraw: Redraw, quiet: Duration) -> Redraw {
    if redraw == Redraw::Moved && quiet >= SETTLE {
        Redraw::Full
    } else {
        redraw
    }
}

/// Where the cached layer goes on screen now: `layer` is its rectangle in
/// window pixels at the `cached` camera, mapped through the `current` one.
/// `None` if the result is not finite.
#[must_use]
pub fn blit_rect(cached: &Camera, current: &Camera, layer: Aabb) -> Option<Aabb> {
    let map = |p: Vec2| current.world_to_screen(cached.screen_to_world(p));
    let (min, max) = (map(layer.min), map(layer.max));
    (min.is_finite() && max.is_finite()).then(|| Aabb::from_corners(min, max))
}

/// Texture filter for blitting the layer under `redraw`: linear while it is
/// scaled during a gesture, nearest when it lands 1:1.
#[must_use]
pub fn blit_filter(redraw: Redraw) -> Filter {
    if redraw == Redraw::Moved {
        Filter::Linear
    } else {
        FRAME_FILTER
    }
}

/// Margin in physical pixels around a window of `size` physical pixels: ⅛
/// of the longer side, reduced so no layer side exceeds [`MAX_LAYER_SIDE`]
/// (0 if the window is already wider).
#[must_use]
pub fn layer_margin(size: (u32, u32)) -> u32 {
    let longest = size.0.max(size.1);
    let room = MAX_LAYER_SIDE.saturating_sub(longest) / 2;
    (longest / 8).min(room)
}

/// Size of the document layer: `size` plus `margin` on every side,
/// saturating.
#[must_use]
pub fn layer_size(size: (u32, u32), margin: u32) -> (u32, u32) {
    let grow = |side: u32| side.saturating_add(margin.saturating_mul(2));
    (grow(size.0), grow(size.1))
}

/// The camera the layer is rendered with: `camera` shifted so its window
/// origin lands `margin` logical pixels into the layer, same zoom.
#[must_use]
pub fn layer_camera(camera: &Camera, margin: f32) -> Camera {
    let mut shifted = *camera;
    shifted.pan_by_screen(Vec2::new(margin, margin));
    shifted
}

/// The render target of the cached frame: `size` pixels, `samples` per
/// pixel (clamped to 1..=255) and the frame filter.
fn frame_target_desc(size: (u32, u32), samples: i32) -> TargetDesc {
    TargetDesc {
        width: size.0,
        height: size.1,
        samples: u8::try_from(samples.max(1)).unwrap_or(u8::MAX),
        filter: FRAME_FILTER,
    }
}

/// The chord that writes a diagnostics dump, caught before the editor so
/// it works in every mode (ADR-T47-1).
pub const DUMP_CHORD: KeyChord = KeyChord::ctrl_shift(Key::L);

/// Whether `event` is a press of [`DUMP_CHORD`].
#[must_use]
pub fn is_dump_chord(event: &InputEvent) -> bool {
    matches!(event, InputEvent::KeyDown { key, mods } if *key == DUMP_CHORD.key && *mods == DUMP_CHORD.mods)
}

/// The chord that drops a numbered diagnostics mark, caught before the
/// editor like [`DUMP_CHORD`] so it works in every mode (ADR-T200-1).
pub const MARK_CHORD: KeyChord = KeyChord::ctrl_shift(Key::M);

/// Whether `event` is a press of [`MARK_CHORD`].
#[must_use]
pub fn is_mark_chord(event: &InputEvent) -> bool {
    matches!(event, InputEvent::KeyDown { key, mods } if *key == MARK_CHORD.key && *mods == MARK_CHORD.mods)
}

/// How long a mark's badge stays at least; it goes at the first frame
/// after, so it wakes no frame of its own (ADR-T200-1).
pub const MARK_BADGE_TIME: Duration = Duration::from_millis(1500);

/// The `mark N` badge at the top of the window.
#[derive(Debug, Default)]
struct MarkBadge {
    /// The text and when it was shown.
    shown: Option<(String, Instant)>,
}

impl MarkBadge {
    /// Shows mark `number` from `now`.
    fn show(&mut self, number: u32, now: Instant) {
        self.shown = Some((format!("mark {number}"), now));
    }

    /// The text to draw, if the badge is shown.
    fn label(&self) -> Option<&str> {
        self.shown.as_ref().map(|(label, _)| label.as_str())
    }

    /// Hides the badge once [`MARK_BADGE_TIME`] has passed at `now`;
    /// whether it just went, so the overlay is drawn again.
    fn expire(&mut self, now: Instant) -> bool {
        let over = self
            .shown
            .as_ref()
            .is_some_and(|(_, since)| now.saturating_duration_since(*since) >= MARK_BADGE_TIME);
        if over {
            self.shown = None;
        }
        over
    }
}

/// The chord that saves an editor snapshot, caught before the editor like
/// [`DUMP_CHORD`] (ADR-T74-1).
pub const SNAPSHOT_CHORD: KeyChord = KeyChord::ctrl_shift(Key::S);

/// Whether `event` is a press of [`SNAPSHOT_CHORD`].
#[must_use]
pub fn is_snapshot_chord(event: &InputEvent) -> bool {
    matches!(event, InputEvent::KeyDown { key, mods } if *key == SNAPSHOT_CHORD.key && *mods == SNAPSHOT_CHORD.mods)
}

/// Where a snapshot taken at `unix_secs` goes:
/// `<state dir>/snapshots/snapshot-<UTC stamp>.snap`.
#[must_use]
pub fn snapshot_path(state_dir: &Path, unix_secs: u64) -> PathBuf {
    state_dir.join("snapshots").join(format!(
        "snapshot-{}.snap",
        diag::file::utc_stamp(unix_secs)
    ))
}

/// The snapshot to start from, given the `--snapshot` path and a way to
/// read files: the snapshot, or an error line for the log. No path starts
/// empty without an error.
pub fn startup_snapshot(
    path: Option<&Path>,
    read: impl FnOnce(&Path) -> std::io::Result<String>,
) -> (Option<Snapshot>, Option<String>) {
    let Some(path) = path else {
        return (None, None);
    };
    let shown = path.display();
    match read(path).map(|text| Snapshot::parse(&text)) {
        Ok(Ok(snapshot)) => (Some(snapshot), None),
        Ok(Err(err)) => (
            None,
            Some(format!("--snapshot {shown}: {err}; starting empty")),
        ),
        Err(err) => (
            None,
            Some(format!("--snapshot {shown}: {err}; starting empty")),
        ),
    }
}

/// Writes `editor` to a new snapshot file in the state directory; the
/// path, or why it was not written.
fn save_snapshot(editor: &Editor) -> Result<PathBuf, String> {
    let dir = crate::shell::paths::state_dir().ok_or_else(|| "no state directory".to_owned())?;
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let path = snapshot_path(&dir, unix);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))?;
    }
    std::fs::write(&path, editor.snapshot().to_text())
        .map_err(|err| format!("{}: {err}", path.display()))?;
    Ok(path)
}

/// The flight recorder's kind of a frame that re-rendered something.
fn frame_kind(redraw: Redraw) -> Option<FrameKind> {
    match redraw {
        Redraw::None => None,
        Redraw::Overlay => Some(FrameKind::Overlay),
        Redraw::Append { .. } => Some(FrameKind::Append),
        Redraw::Moved => Some(FrameKind::Moved),
        Redraw::Full => Some(FrameKind::Full),
    }
}

/// X11 `WM_CLASS` of the window; the desktop entry's `StartupWMClass`
/// matches it so launchers show the app's icon (ADR-T27-2).
pub const WM_CLASS: &str = "draw";

/// The exit line's reason: the quit signal's name, or `window closed`
/// (ADR-T48-1).
#[cfg(target_os = "linux")]
#[must_use]
pub fn exit_reason(received: Option<QuitSignal>) -> &'static str {
    received.map_or("window closed", QuitSignal::name)
}

/// The session-log line for a quit signal that closed the window.
#[cfg(target_os = "linux")]
#[must_use]
pub fn signal_line(signal: QuitSignal) -> String {
    format!("signal: {}, window closed in order", signal.name())
}

/// The dump name's reason for a fatal signal: its lowercase name.
#[cfg(target_os = "linux")]
#[must_use]
pub fn fatal_dump_reason(signal: FatalSignal) -> &'static str {
    match signal {
        FatalSignal::Segv => "sigsegv",
        FatalSignal::Bus => "sigbus",
        FatalSignal::Ill => "sigill",
        FatalSignal::Fpe => "sigfpe",
        FatalSignal::Abrt => "sigabrt",
    }
}

/// The session-log line for a fatal signal.
#[cfg(target_os = "linux")]
#[must_use]
pub fn fatal_line(signal: FatalSignal) -> String {
    format!("fatal signal: {}", signal.name())
}

/// The fatal-signal hook (ADR-T48-1): an `ERROR` line and a dump, unless
/// a panic is in progress (the panic hook has already dumped) or the
/// recorder is locked.
#[cfg(target_os = "linux")]
pub fn on_fatal_signal(signal: FatalSignal) {
    if std::thread::panicking() {
        return;
    }
    let path = diag::try_with(|diag| {
        diag.log(Level::Error, &fatal_line(signal));
        diag.dump(fatal_dump_reason(signal))
    })
    .flatten();
    if let Some(path) = path {
        // Runs inside a signal handler: a failed write is ignored.
        let _ = writeln!(
            std::io::stderr(),
            "draw: {}, diagnostics dump written to {}",
            signal.name(),
            path.display()
        );
    }
}

/// The input state at startup.
fn input_state(e2e_files: &crate::shell::options::E2eFiles, tablet_ui: bool) -> InputState {
    InputState {
        hooks: e2e::Hooks::from_files(e2e_files),
        tablet_shell: TabletShell::new(tablet_ui),
        ..InputState::default()
    }
}

/// A render context over `gpu`, with the fonts loaded.
fn render_ctx<G: Gpu>(gpu: G) -> RenderCtx<G> {
    let mut ctx = RenderCtx::new(gpu);
    load_fonts(&mut ctx);
    ctx
}

/// Loads the embedded fonts into the renderer's glyph atlas.
fn load_fonts<G: Gpu>(ctx: &mut RenderCtx<G>) {
    match GlyphAtlas::new(TEXT_FONT) {
        // Unit tests prove the embedded fonts parse (ADR-T32-1, ADR-T33-1).
        Ok(atlas) => match atlas.with_math(MATH_FONT) {
            Ok(atlas) => set_text_atlas(ctx, atlas),
            Err(err) => {
                eprintln!("draw: math font not loaded, formulas in the text font: {err}");
                diag::log(Level::Error, &format!("math font not loaded: {err}"));
                if let Ok(atlas) = GlyphAtlas::new(TEXT_FONT) {
                    set_text_atlas(ctx, atlas);
                }
            }
        },
        Err(err) => {
            eprintln!("draw: embedded font not loaded, text hidden: {err}");
            diag::log(Level::Error, &format!("embedded font not loaded: {err}"));
        }
    }
}

/// Gives `atlas` the styled text faces (ADR-T221-1) and hands it to the
/// renderer.
fn set_text_atlas<G: Gpu>(ctx: &mut RenderCtx<G>, mut atlas: GlyphAtlas) {
    if let Err(err) = atlas.add_styles(TEXT_BOLD_FONT, TEXT_ITALIC_FONT, TEXT_BOLD_ITALIC_FONT) {
        eprintln!("draw: styled fonts not loaded, styles in the regular face: {err}");
        diag::log(Level::Error, &format!("styled fonts not loaded: {err}"));
    }
    ctx.set_glyph_atlas(atlas);
}

/// The editor to start with: `editor`, unless `launch` or `--snapshot`
/// names a snapshot that loads (ADR-T94-1).
fn restored_editor(
    editor: Editor,
    launch: &Launch,
    snapshot: Option<&Path>,
    state_dir: Option<&Path>,
) -> Editor {
    // A snapshot replaces the whole state, its switches included (T74).
    let (snapshot, error) = if *launch == Launch::Normal {
        startup_snapshot(snapshot, |path| std::fs::read_to_string(path))
    } else {
        autosave::recover(launch, state_dir)
    };
    if let Some(error) = error {
        eprintln!("draw: {error}");
        diag::log(Level::Error, &error);
    }
    if let Some(snapshot) = snapshot {
        let restored = Editor::from_snapshot(snapshot);
        let source = if *launch == Launch::Normal {
            "--snapshot"
        } else {
            "autosave"
        };
        diag::log(Level::Info, &format!("started from {source} snapshot"));
        return restored;
    }
    editor
}

/// The input collector for `backend` and the pen mode of `tablet`: wheel
/// units per notch, and pen tip bounces joined into the stroke
/// (ADR-T34-1, ADR-T42-1).
fn input_collector(backend: Backend, tablet: &tablet::Choice) -> Collector {
    let mut collector = Collector::new();
    collector.set_wheel_units_per_notch(backend::wheel_units_per_notch(
        backend,
        std::env::var_os(backend::WAYLAND_DISPLAY_ENV).as_deref(),
    ));
    if let Some(line) = &tablet.notice {
        eprintln!("{line}");
    }
    if tablet.pen {
        collector.set_bounce_window(PEN_BOUNCE_WINDOW);
    }
    collector
}

/// What one frame's input phase found.
#[derive(Debug, Clone)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent flags of one frame, each read once by the loop"
)]
struct Gathered {
    /// What the platform reported for the window.
    metrics: WindowMetrics,
    /// The window size in logical pixels.
    viewport: Vec2,
    /// Physical pixels per logical pixel.
    dpi: f32,
    /// The editor changed.
    dirty: bool,
    /// The platform explicitly asked for a full redraw (ADR-T234-1).
    redraw_needed: bool,
    /// The dump chord was pressed.
    dump_asked: bool,
    /// The mark chord was pressed.
    mark_asked: bool,
    /// Input reached the editor (the idle frames have none).
    had_input: bool,
    /// Back was pressed on the bare canvas (T245).
    leave: bool,
    /// Back was pressed on the bare canvas: open the drawings (T247).
    open_drawings: bool,
    /// Effects queued by the control automaton during this frame's input.
    effects: Vec<Effect>,
}

/// What the input phase keeps between frames.
#[derive(Debug)]
struct InputState {
    /// The events of the frame, reused so a frame does not allocate.
    raw: Vec<RawEvent>,
    /// Multi-pointer touch/pen batches drained from Android `AInputQueue`.
    motion_batches: Vec<MotionBatch>,
    /// Decoded per-pointer touch/pen samples reused across frames.
    touch_samples: Vec<TouchSample>,
    /// Actions produced by [`TouchRouter`] reused across frames.
    touch_actions: Vec<TouchAction>,
    /// Touch/pen arbitration state machine (`P1`–`P4`, `G1`, `G2`, `G4`).
    touch_router: TouchRouter,
    /// Finger pointer id currently captured by the tablet touch UI.
    ui_finger_id: Option<i32>,
    /// The time of the last touch sample and when it was read (T263).
    touch_clock: Option<(u64, Instant)>,
    /// Times a mouse or pen that rests at the end of a stroke (T275).
    hold: HoldSnap,
    /// Counts the clicks of a mouse or of a desktop pen (T281).
    clicks: ClickRow,
    /// Counts the taps of a pen or a finger on the tablet (T281).
    touch_clicks: ClickRow,
    /// The origin of the milliseconds of `clicks`.
    started: Instant,
    /// Whether the last gesture command changed the drawing (T241).
    command_changed: bool,
    /// [`Editor::text_walks`] at the last frame: a step of an open text
    /// restarts the soft keyboard (ADR-T280-1).
    text_walks: u32,
    /// Whether the open text had a selection at the last frame (T282).
    text_selecting: bool,
    /// Pending hold-at-end shape recognition pulse positions.
    pending_pulses: Vec<Vec2>,
    /// Effects accumulated while stepping the automaton during `gather_input`.
    effects: Vec<Effect>,
    /// The end-to-end hooks; inert unless the suite gives its files
    /// (ADR-T75-1).
    hooks: Option<e2e::Hooks>,
    /// Adaptive tablet touch UI state (`--tablet-ui` or Android, T231).
    tablet_shell: TabletShell,
    /// What the store said so far, so each failed save speaks once (T241).
    save_watch: SaveWatch,
    /// Makes the eraser follow the speed of the hand (T267).
    eraser_pace: EraserPace,
    /// Whether the soft keyboard follows an open text block (T236).
    ime_sync: ImeSync,
    /// World caret and bar top of the last view lift (T236).
    lift_key: Option<(Vec2, f32)>,
    /// draw is being paused: the session writes its page (T232).
    pause_asked: bool,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            raw: Vec::new(),
            motion_batches: Vec::new(),
            touch_samples: Vec::new(),
            touch_actions: Vec::new(),
            touch_router: TouchRouter::new(TouchConfig::default()),
            ui_finger_id: None,
            touch_clock: None,
            hold: HoldSnap::default(),
            clicks: ClickRow::default(),
            touch_clicks: ClickRow::default(),
            started: Instant::now(),
            command_changed: false,
            text_walks: 0,
            text_selecting: false,
            pending_pulses: Vec::new(),
            eraser_pace: EraserPace::default(),
            effects: Vec::new(),
            hooks: None,
            tablet_shell: TabletShell::default(),
            save_watch: SaveWatch::default(),
            ime_sync: ImeSync::default(),
            lift_key: None,
            pause_asked: false,
        }
    }
}

/// Turns the stroke of a mouse or pen that rested until `now` into the shape
/// it looks like (T275, ADR-T275-1). Returns whether it did.
fn snap_held_stroke(editor: &mut Editor, state: &mut InputState, now: Instant) -> bool {
    let Some(pos) = state.hold.take_due(now, || is_preview_recognizable(editor)) else {
        return false;
    };
    let lift = InputEvent::PointerUp {
        pos,
        button: PointerButton::Left,
        mods: Modifiers::NONE,
    };
    for action in [
        TouchAction::Input(lift),
        TouchAction::Command(crate::core::command::Command::RecognizeShape),
        TouchAction::ShapeRecognizedFeedback { pos },
    ] {
        apply_touch_action(editor, state, action);
    }
    true
}

/// The sooner of two waits for the sleeping loop, or the one there is.
fn earliest_wake(a: Option<Duration>, b: Option<Duration>) -> Option<Duration> {
    a.into_iter().chain(b).min()
}

/// How long the sleeping loop may wait before the canvas menu is due; zero
/// when it is, `None` with no finger that can open it (T263).
fn menu_wake_in(state: &InputState, now: Instant) -> Option<Duration> {
    let deadline = state.touch_router.menu_hold_deadline_ms()?;
    let present = touch_now_ms(state, now)?;
    Some(Duration::from_millis(deadline.saturating_sub(present)))
}

/// The present time of the touch samples: that of the last one plus what
/// passed since it was read. `None` before the first.
fn touch_now_ms(state: &InputState, now: Instant) -> Option<u64> {
    let (time_ms, read) = state.touch_clock?;
    let passed = u64::try_from(now.saturating_duration_since(read).as_millis());
    Some(time_ms.saturating_add(passed.unwrap_or(u64::MAX)))
}

/// Opens the canvas menu of a finger that rested until `now` (T263). Returns
/// whether it did.
fn open_held_menu(editor: &mut Editor, state: &mut InputState, now: Instant) -> bool {
    let Some(now_ms) = touch_now_ms(state, now) else {
        return false;
    };
    let shell = &state.tablet_shell;
    let touching = state.ui_finger_id.is_some();
    state.touch_actions.clear();
    let opened = state.touch_router.tick_menu_hold(
        now_ms,
        |pos| canvas_menu::may_open(editor, shell, pos, touching),
        &mut state.touch_actions,
    );
    let actions = std::mem::take(&mut state.touch_actions);
    for action in actions {
        apply_touch_action(editor, state, action);
    }
    opened
}

/// Routes a single-finger [`TouchSample`] directly to the adaptive tablet UI
/// when it lands on (or is already captured by) a UI surface. Returns
/// `Some(dirty)` when the sample was consumed by the UI.
/// Whether a finger at `pos` is for an image: the open crop, or else a corner
/// handle of the selected image, also when fingers do not draw (T257).
fn hits_image_ui(editor: &Editor, shell: &TabletShell, dpi: f32, pos: Vec2) -> bool {
    let metrics = TouchMetrics::for_dpi(dpi);
    if let Some(edit) = &shell.crop {
        return image_edit::hits(edit, editor, shell.insets, metrics, pos);
    }
    image_edit::selected_image(editor).is_some()
        && editor.selection_handles().is_some_and(|handles| {
            tablet_ui::hit_selection_handle(&handles, pos, metrics).is_some()
        })
}

fn try_route_finger_to_tablet_ui(
    editor: &mut Editor,
    state: &mut InputState,
    sample: TouchSample,
    safe_dpi: f32,
) -> Option<bool> {
    // The drawings screen covers the canvas: every tool is the interface's.
    // So is the rename field of the canvas, and a pointer the interface holds
    // stays with it until it goes up.
    let screen = state.tablet_shell.drawings.is_some()
        || state.tablet_shell.renaming.is_some()
        || state.tablet_shell.settings_open
        || state.tablet_shell.gesture_guide.is_some();
    let held = state.ui_finger_id == Some(sample.pointer_id);
    if !state.tablet_shell.enabled || (sample.tool != ToolType::Finger && !screen && !held) {
        return None;
    }
    let pos = Vec2::new(sample.x / safe_dpi, sample.y / safe_dpi);
    if screen {
        let first = state.ui_finger_id;
        match sample.phase {
            TouchPhase::Down if first.is_none() => {}
            TouchPhase::Move | TouchPhase::Up if first == Some(sample.pointer_id) => {}
            TouchPhase::Cancel if first == Some(sample.pointer_id) => {
                state.ui_finger_id = None;
                if let Some(screen) = &mut state.tablet_shell.drawings {
                    screen.cancel_press();
                }
                return Some(false);
            }
            // The router saw it go down, so it has to see it end.
            TouchPhase::Up | TouchPhase::Cancel => return None,
            TouchPhase::Down
            | TouchPhase::Move
            | TouchPhase::HoverEnter
            | TouchPhase::HoverMove
            | TouchPhase::HoverExit => return Some(false),
        }
    }
    // Another finger while a handle of the open text is held (T282). The
    // router has to see it end; a pen that holds one goes through the router.
    let holding = state.tablet_shell.ui.text.is_holding() && editor.active_gesture().is_some();
    if holding && !held {
        let ends = matches!(sample.phase, TouchPhase::Up | TouchPhase::Cancel);
        return (state.ui_finger_id.is_some() && !ends).then_some(false);
    }
    let captured = match sample.phase {
        TouchPhase::Down => {
            let on_ui = screen
                || state.tablet_shell.canvas_menu.is_some()
                || editor.palette().is_some()
                || tablet_ui::hits_ui(
                    editor.viewport(),
                    state.tablet_shell.insets,
                    &state.tablet_shell.ui,
                    editor,
                    pos,
                )
                || state.tablet_shell.message_at(editor, pos).is_some()
                || hits_image_ui(editor, &state.tablet_shell, safe_dpi, pos);
            if on_ui && state.ui_finger_id.is_none() {
                state.ui_finger_id = Some(sample.pointer_id);
                true
            } else {
                false
            }
        }
        TouchPhase::Move | TouchPhase::Up | TouchPhase::Cancel => {
            state.ui_finger_id == Some(sample.pointer_id)
        }
        TouchPhase::HoverEnter | TouchPhase::HoverMove | TouchPhase::HoverExit => false,
    };
    if !captured {
        return None;
    }
    let ui_event = match sample.phase {
        TouchPhase::Down => Some(InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        }),
        TouchPhase::Move => Some(InputEvent::PointerMove {
            pos,
            mods: Modifiers::NONE,
        }),
        TouchPhase::Up | TouchPhase::Cancel => {
            state.ui_finger_id = None;
            Some(InputEvent::PointerUp {
                pos,
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            })
        }
        TouchPhase::HoverEnter | TouchPhase::HoverMove | TouchPhase::HoverExit => None,
    };
    let dirty = ui_event.is_some_and(|ev| {
        dispatch_with_shell(editor, &mut state.tablet_shell, ev, &mut state.effects)
    });
    Some(dirty)
}

/// Routes Android multi-pointer touch and pen [`MotionBatch`]es through the
/// tablet touch UI (for finger taps on chrome) and [`TouchRouter`] (for canvas
/// drawing, pan/zoom, palm rejection, and gestures).
fn process_android_motion_batches<P: Platform>(
    platform: &mut P,
    editor: &mut Editor,
    state: &mut InputState,
    dpi: f32,
) -> (bool, bool) {
    let mut dirty = false;
    let mut had_input = false;
    state.motion_batches.clear();
    platform.drain_motion_batches(&mut state.motion_batches);
    if state.motion_batches.is_empty()
        && state.touch_router.pending_hold_deadline_ms().is_none()
        && state.touch_router.menu_hold_deadline_ms().is_none()
    {
        return (false, false);
    }

    let safe_dpi = if dpi.is_finite() && dpi > 0.0 {
        dpi
    } else {
        1.0
    };
    state.touch_router.set_dpi(safe_dpi);
    state
        .touch_router
        .set_finger_draws(state.tablet_shell.finger_acts(editor));

    state.touch_samples.clear();
    for batch in &state.motion_batches {
        decode_motion_batch(batch, &mut state.touch_samples);
    }

    let mut latest_time_ms: Option<u64> = None;
    let samples = std::mem::take(&mut state.touch_samples);
    for sample in samples {
        latest_time_ms = Some(sample.time_ms);
        had_input = true;

        if let Some(ui_dirty) = try_route_finger_to_tablet_ui(editor, state, sample, safe_dpi) {
            dirty |= ui_dirty;
            continue;
        }

        state.touch_actions.clear();
        state
            .touch_router
            .handle_sample(sample, editor.tool(), &mut state.touch_actions);
        let actions = std::mem::take(&mut state.touch_actions);
        for action in actions {
            if let TouchAction::Input(event) = &action {
                let slop = DEFAULT_TAP_SLOP_DP * safe_dpi;
                if let Some(count) = state.touch_clicks.observe(event, sample.time_ms, slop) {
                    editor.set_clicks(count);
                }
            }
            dirty |= apply_touch_action(editor, state, action);
        }
    }

    if let Some(now_ms) = latest_time_ms {
        state.touch_actions.clear();
        state.touch_router.tick_hold(
            now_ms,
            || is_preview_recognizable(editor),
            &mut state.touch_actions,
        );
        let actions = std::mem::take(&mut state.touch_actions);
        for action in actions {
            dirty |= apply_touch_action(editor, state, action);
        }
    }

    if state.touch_router.pending_hold_deadline_ms().is_some() {
        platform.schedule_update();
    }

    // A still finger sends no samples; `tick_store` wakes the loop for it.
    let now = Instant::now();
    if let Some(time_ms) = latest_time_ms {
        state.touch_clock = Some((time_ms, now));
    }
    if open_held_menu(editor, state, now) {
        dirty = true;
        had_input = true;
    }

    (dirty, had_input)
}

/// Applies one [`TouchAction`] through the tablet shell / editor and records
/// overlay feedback notices or pulses.
fn apply_touch_action(editor: &mut Editor, state: &mut InputState, action: TouchAction) -> bool {
    match action {
        TouchAction::Input(ev) => {
            dispatch_with_shell(editor, &mut state.tablet_shell, ev, &mut state.effects)
        }
        TouchAction::Command(cmd) => {
            let before = editor.document_revision();
            let dirty = apply_editor(editor, cmd, &mut state.effects);
            state.command_changed = editor.document_revision() != before;
            dirty
        }
        TouchAction::Notice(notice) => {
            if !state.command_changed {
                return false;
            }
            let text = match notice {
                GestureNotice::Undo => "Undone",
                GestureNotice::Redo => "Redone",
            };
            state.tablet_shell.say(Message::done(text), Instant::now());
            true
        }
        TouchAction::ShapeRecognizedFeedback { pos } => {
            state.pending_pulses.push(pos);
            true
        }
        TouchAction::OpenCanvasMenu { pos } => {
            state.tablet_shell.canvas_menu = Some(CanvasMenu::open(editor, pos));
            true
        }
    }
}

/// Takes the safe insets and the keyboard's height into `shell`. True when
/// one of them changed.
fn sync_insets<P: Platform>(platform: &mut P, shell: &mut TabletShell) -> bool {
    let prev = shell.insets;
    let insets = platform.safe_insets();
    let mut changed = (prev.top - insets.top).abs() > f32::EPSILON
        || (prev.bottom - insets.bottom).abs() > f32::EPSILON
        || (prev.left - insets.left).abs() > f32::EPSILON
        || (prev.right - insets.right).abs() > f32::EPSILON;
    shell.insets = insets;
    if shell.enabled {
        let ime_bottom = ime_bottom_dp(platform.ime_inset_bottom_dp());
        changed |= shell.ui.ime_bottom_dp != ime_bottom;
        shell.ui.ime_bottom_dp = ime_bottom;
        let attached = platform.has_hardware_keyboard();
        changed |= shell.palette.keyboard_attached != attached;
        shell.palette.keyboard_attached = attached;
    }
    changed
}

/// What watches each event of the mouse before the editor gets it: the hold
/// that snaps a stroke, and the row of clicks (T281).
fn observe_pointer(editor: &mut Editor, state: &mut InputState, event: &InputEvent, now: Instant) {
    state.hold.observe(event, editor.tool(), now);
    let since_start = now.saturating_duration_since(state.started).as_millis();
    let at_ms = u64::try_from(since_start).unwrap_or(u64::MAX);
    if let Some(count) = state.clicks.observe(event, at_ms, ROW_SLOP_PX) {
        editor.set_clicks(count);
    }
}

/// Tells the editor the size of the window when it changed. Returns whether
/// the frame is stale.
fn sync_viewport(editor: &mut Editor, size: Vec2, effects: &mut Vec<Effect>) -> bool {
    !size.approx_eq(editor.viewport(), RESIZE_EPS_PX)
        && step_editor(editor, InputEvent::Resize { size }, effects)
}

/// The input phase of a frame: the window metrics, the events of
/// `platform` through the collector and the editor (ADR-T12-1,
/// ADR-T162-1).
fn gather_input<P: Platform>(
    platform: &mut P,
    collector: &mut Collector,
    editor: &mut Editor,
    state: &mut InputState,
    laser: &mut LaserLayer,
) -> Gathered {
    let mut dirty = false;
    state.effects.clear();
    state.raw.clear();
    // Poll platform events before reading `window()` and `safe_insets()` so
    // any rotation or resize drained during `poll()` takes effect in this very
    // frame (ADR-T234-1).
    platform.poll(&mut state.raw);
    while let Some(line) = platform.take_debug_log() {
        diag::log(Level::Debug, &line);
    }
    let redraw_needed = platform.take_redraw_needed();
    dirty |= redraw_needed;
    let metrics = platform.window();
    let viewport = Vec2::new(metrics.width, metrics.height);
    let dpi = metrics.scale;
    collector.set_dpi(dpi);
    state.tablet_shell.dpi = dpi;
    dirty |= sync_insets(platform, &mut state.tablet_shell);
    dirty |= sync_viewport(editor, viewport, &mut state.effects);
    collector.set_now(Instant::now());
    for event in state.raw.drain(..) {
        collector.handle(event);
    }
    if collector.flush_bounce() {
        // Wake again to hand the held release on (ADR-T42-1).
        platform.schedule_update();
    }
    // Test-only: the harness's text, where `wl-copy` is missing (ADR-T83-1).
    if let Some(text) = state.hooks.as_ref().and_then(e2e::Hooks::take_clipboard) {
        platform.set_clipboard_text(&text);
    }
    let mut dump_asked = false;
    let mut mark_asked = false;
    let mut had_input = false;
    for event in collector.drain() {
        if state
            .hooks
            .as_mut()
            .is_some_and(|hooks| hooks.intercept(&event))
        {
            continue;
        }
        if laser.consumes(&event, editor) {
            continue;
        }
        had_input = true;
        observe_pointer(editor, state, &event, Instant::now());
        let editing = editor.text_edit().is_some();
        if wants_clipboard(&event, editing) {
            dirty |= if state.tablet_shell.enabled {
                paste_newest(platform, editor, state)
            } else {
                paste_clipboard(platform, editor, paste_event, &mut state.effects)
            };
        } else if wants_grid_clipboard(&event, editing) {
            dirty |= paste_clipboard(platform, editor, paste_grid_event, &mut state.effects);
        } else if is_dump_chord(&event) {
            dump_asked = true;
        } else if is_mark_chord(&event) {
            mark_asked = true;
        } else if is_snapshot_chord(&event) {
            report_snapshot(editor);
        } else {
            dirty |=
                dispatch_with_shell(editor, &mut state.tablet_shell, event, &mut state.effects);
        }
        // Before the next event, so that a paste of this frame reads it (T279).
        write_copied_text(platform, state);
    }
    if snap_held_stroke(editor, state, Instant::now()) {
        dirty = true;
        had_input = true;
    }
    let (touch_dirty, touch_had_input) =
        process_android_motion_batches(platform, editor, state, dpi);
    // A tap on the bar of an open text copies too (T282).
    write_copied_text(platform, state);
    dirty |= touch_dirty;
    had_input |= touch_had_input;
    // After the touches: a Back gesture cancels its touch first (T245).
    let backs = back::serve(
        platform,
        editor,
        &mut state.tablet_shell,
        state.ui_finger_id.is_some(),
        &mut state.effects,
    );
    dirty |= backs.dirty;
    had_input |= backs.dirty;
    dirty |= sync_ime(platform, editor, state);
    Gathered {
        metrics,
        viewport,
        dpi,
        dirty,
        redraw_needed,
        dump_asked,
        mark_asked,
        had_input,
        leave: backs.leave,
        open_drawings: backs.open_drawings,
        effects: std::mem::take(&mut state.effects),
    }
}

/// The desks that bring files into the drawing.
struct Desks {
    /// PDF pages (T254).
    pdf: PdfDesk,
    /// Photos and image files (T259).
    image: ImageDesk,
    /// Files of other apps (T264).
    incoming: IncomingDesk,
    /// The session with a study tool (T232).
    session: SessionDesk,
}

impl Desks {
    /// They keep their files under the folder of the app. `asked` is the
    /// session of the command line.
    fn new(state_dir: Option<&Path>, asked: Option<SessionMessage>) -> Self {
        let files = crate::shell::paths::files_dir();
        let mut desks = Self {
            pdf: PdfDesk::new(files.as_deref()),
            image: ImageDesk::new(files.as_deref()),
            incoming: IncomingDesk::new(),
            session: SessionDesk::new(state_dir),
        };
        if let Some(message) = asked {
            desks.session.push(message);
        }
        desks
    }

    /// Gives `editor` the time while a session runs in the open drawing.
    fn set_clock(&self, store: Option<&DrawingStore>, editor: &mut Editor) {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0));
        editor.set_wall_clock(self.session.clock(store, now_ms));
    }
}

/// Serves the drawings screen, then moves the PDF flow one turn on: the
/// desk, the previews of an open chooser and the next turn it needs (T254).
/// Places the images that were asked for (T259) and takes the files of other
/// apps (T264). Returns whether to draw again.
fn serve_drawings_and_pdf<P: Platform, G: Gpu>(
    platform: &mut P,
    ctx: &mut RenderCtx<G>,
    desks: &mut Desks,
    input: &mut InputState,
    store: &mut Option<DrawingStore>,
    editor: &mut Editor,
    frame: &mut CachedFrame<G>,
) -> bool {
    if std::mem::take(&mut input.pause_asked) {
        desks.session.pause();
    }
    let shell = &mut input.tablet_shell;
    let mut dirty = serve_drawings(shell, store, editor);
    dirty |= desks.pdf.step(
        platform,
        shell,
        store.as_mut(),
        editor,
        crate::shell::paths::files_dir().as_deref(),
        Instant::now(),
    );
    if let PdfFlow::Choosing(chooser) = &shell.pdf {
        dirty |= frame
            .previews
            .pdf
            .step(ctx, chooser.doc, &mut desks.pdf.ready);
    }
    dirty |= desks.image.step(platform, shell, editor, Instant::now());
    dirty |= desks.incoming.step(
        platform,
        &mut desks.pdf,
        &mut desks.image,
        shell,
        store.as_mut(),
        editor,
        crate::shell::paths::files_dir().as_deref(),
        Instant::now(),
    );
    dirty |= desks.session.step(
        platform,
        ctx,
        &mut desks.pdf,
        shell,
        store.as_mut(),
        editor,
        crate::shell::paths::files_dir().as_deref(),
        u8::try_from(frame.samples.max(1)).unwrap_or(u8::MAX),
        Instant::now(),
    );
    if desks.pdf.is_working() || desks.image.is_working() || desks.session.is_working() {
        platform.schedule_update();
    }
    dirty
}

/// The folder of the snapshot autosave. Nothing on Android opens one, and the
/// store saves the drawing there (ADR-T274-1).
fn snapshots_dir(state_dir: Option<PathBuf>) -> Option<PathBuf> {
    state_dir.filter(|_| cfg!(not(target_os = "android")))
}

/// Restores the drawing, then applies the kept settings over it and its
/// snapshot.
fn start_session(
    editor: &mut Editor,
    options: &Options,
    tablet_ui: bool,
    state_dir: Option<&Path>,
) -> (
    Option<PathBuf>,
    Option<DrawingStore>,
    InputState,
    Option<SettingsFile>,
) {
    let inputs = StartupInputs::of(options);
    let (save_path, store) = open_drawing(editor, inputs, tablet_ui, state_dir);
    let mut input = input_state(&options.e2e, tablet_ui);
    let kept = settings::start(tablet_ui, state_dir, editor, &mut input.tablet_shell);
    (save_path, store, input, kept)
}

/// The desks of a new window. The PDF of `draw file.pdf` is asked for here,
/// or the reason it does not open is said (T233).
fn open_desks(state_dir: Option<&Path>, options: &Options, shell: &mut TabletShell) -> Desks {
    let mut desks = Desks::new(state_dir, options.session.clone());
    if let Some(path) = options.pdf.as_deref() {
        match crate::shell::file::check_pdf(path) {
            Ok(()) => desks.pdf.open_path(shell, path, Instant::now()),
            Err(problem) => report_to_terminal_and_log(Level::Error, &problem),
        }
    }
    desks
}

/// Runs the application until the window is closed, over `platform` and
/// `gpu`, as `options` say, on `backend` and with the pen mode of `tablet`
/// (ADR-T94-1, ADR-T154-1). `main` picks the two interpreters.
pub async fn run<P: Platform, G: Gpu>(
    mut platform: P,
    gpu: G,
    options: Options,
    backend: Backend,
    tablet: tablet::Choice,
) {
    let mut ctx = render_ctx(gpu);
    let mut collector = input_collector(backend, &tablet);
    let mut editor = Editor::new().with_tap_slop(tablet.tap_slop_px());
    let state_dir = crate::shell::paths::state_dir();
    let tablet_ui = tablet_ui_enabled(options.tablet_ui);
    let (mut save_path, mut store, mut input, mut kept) =
        start_session(&mut editor, &options, tablet_ui, state_dir.as_deref());
    let mut autosaver = Autosaver::new(snapshots_dir(state_dir.clone()), &editor, Instant::now());
    let mut frame = init_cached_frame(options.msaa_samples, options.frame_times, options.renderer);
    decode_ahead(&mut ctx, &mut frame, tablet_ui);
    let mut recorder = FrameRecorder::new(&editor);
    let mut desks = open_desks(state_dir.as_deref(), &options, &mut input.tablet_shell);
    let mut export_pending = ViewWanted::default();
    let mut svg_writes: Vec<mpsc::Receiver<Result<PathBuf, ExportError>>> = Vec::new();
    let mut laser = LaserLayer::new();
    let mut output = Presenter::default();
    output.pace(&mut platform, ctx.gpu());
    loop {
        desks.set_clock(store.as_ref(), &mut editor);
        let mut gathered = turn_input(
            &mut platform,
            &mut collector,
            &mut editor,
            &mut input,
            &mut laser,
            &mut recorder,
            &mut frame,
            &mut autosaver,
            &mut store,
        );
        export_pending = arm_export(export_pending, &gathered.effects, &editor, &mut frame);
        ctx.sync_window(gathered.metrics);
        output.resize(ctx.gpu_mut(), gathered.metrics);
        serve_effects(
            &mut platform,
            &mut ctx,
            &gathered.effects,
            &mut editor,
            &mut frame,
            &mut svg_writes,
            &mut save_path,
            &mut store,
            &mut input.tablet_shell,
        );
        poll_exports(&mut platform, &mut input.tablet_shell);
        gathered.dirty |= serve_drawings_and_pdf(
            &mut platform,
            &mut ctx,
            &mut desks,
            &mut input,
            &mut store,
            &mut editor,
            &mut frame,
        );
        let image_wake = turn_page_images(&platform, &mut ctx, &mut frame, &input, &editor);
        gathered.dirty |= tick_store(&mut platform, &mut store, &editor, &mut input, image_wake);
        let _ = settings::turn(&mut kept, &editor, &input.tablet_shell);
        if gathered.leave {
            back::leave(&mut platform, &mut store, &editor);
        }
        gathered.dirty |= refresh_drawing_menu(&mut input.tablet_shell, &mut store, &editor);
        gathered.dirty |= show_drawings(
            &mut platform,
            &mut ctx,
            &mut input,
            &mut store,
            &editor,
            &mut frame,
            gathered.open_drawings,
            options.msaa_samples,
        );
        let _ = present_turn(
            &mut platform,
            &mut ctx,
            &mut output,
            &editor,
            &mut frame,
            &mut export_pending,
            &svg_writes,
            gathered.viewport,
            gathered.dpi,
            gathered.dirty,
            &laser,
            &mut collector,
            &mut recorder,
            gathered.had_input,
            &mut autosaver,
            gathered.dump_asked,
            input.hooks.as_mut(),
            &mut input.tablet_shell,
            &open_drawing_name(store.as_ref(), save_path.as_deref()),
        )
        .await;
        if should_exit(platform.close_state(), &mut autosaver, &mut store, &editor) {
            return;
        }
        ctx = output.recover(&mut platform, ctx, &mut frame);
    }
}

/// Mirrors touch/pen hover cursor and hold-at-end pulses
/// into `frame.touch_overlay`, and flushes autosave if the platform paused.
fn sync_touch_overlay<P: Platform, G: Gpu>(
    platform: &mut P,
    input: &mut InputState,
    frame: &mut CachedFrame<G>,
    autosaver: &mut Autosaver,
    store: &mut Option<DrawingStore>,
    editor: &Editor,
) -> bool {
    if platform.take_flush_autosave() {
        input.pause_asked = true;
        autosaver.flush(editor);
        if let Some(store) = store {
            store.flush(editor);
        }
    }
    let now = Instant::now();
    let mut dirty = false;
    let next_hover = input.touch_router.hover_cursor();
    if frame.touch_overlay.hover() != next_hover {
        frame.touch_overlay.set_hover(next_hover);
        dirty = true;
    }
    for pos in input.pending_pulses.drain(..) {
        frame.touch_overlay.trigger_pulse(pos, now);
        dirty = true;
    }
    if frame.touch_overlay.is_animating(now) {
        platform.schedule_update();
        dirty = true;
    }
    dirty
}

/// Entry point called by `draw-sys`'s `ANativeActivity_onCreate` thread once
/// the first `ANativeWindow` EGL surface is active (T229–T231).
#[cfg(target_os = "android")]
pub fn run_android(platform: draw_sys::android::AndroidPlatform) {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    let Some(shared_gl) = platform.shared_gl() else {
        return;
    };
    let Ok(gpu) = crate::shell::gpu_native::AndroidGpu::new(shared_gl) else {
        return;
    };

    // Before `run`, which asks where the drawings and the autosave go.
    if let Some(paths) = platform.paths() {
        set_android_dirs(android_dirs(paths));
    }

    let mut options = Options::default();
    options.tablet_ui = true;
    let choice = tablet::on_screen();

    let mut future = std::pin::pin!(run(platform, gpu, options, Backend::Android, choice));
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(()) = future.as_mut().poll(&mut cx) {
            return;
        }
        std::thread::yield_now();
    }
}

/// Builds the initial [`CachedFrame`], enabling the retained scene when
/// `--renderer retained` is selected.
/// Does what the drawings screen asked for. True when it did something.
fn serve_drawings(
    shell: &mut TabletShell,
    store: &mut Option<DrawingStore>,
    editor: &mut Editor,
) -> bool {
    let Some(request) = shell.drawing_asked.take() else {
        return false;
    };
    let (Some(store), Some(dir)) = (store.as_mut(), crate::shell::paths::files_dir()) else {
        return false;
    };
    let unix_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let now = Instant::now();
    drawings_screen::serve(request, shell, store, editor, &dir, unix_secs, now);
    true
}

/// Gives the dock and its menu the open drawing. True when what they show
/// changed.
fn refresh_drawing_menu(
    shell: &mut TabletShell,
    store: &mut Option<DrawingStore>,
    editor: &Editor,
) -> bool {
    if !shell.enabled {
        return false;
    }
    let path = store.as_ref().and_then(DrawingStore::path);
    let name = path.map_or_else(
        || {
            let unix_secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_secs());
            drawings::default_name(unix_secs)
        },
        drawings::name_of,
    );
    drawing_menu::refresh(shell, store.as_mut(), editor, name)
}

/// Opens the drawings screen when Back asked for it, and makes its next
/// preview. Returns whether what is shown changed.
#[allow(clippy::too_many_arguments)]
fn show_drawings<P: Platform, G: Gpu>(
    platform: &mut P,
    ctx: &mut RenderCtx<G>,
    input: &mut InputState,
    store: &mut Option<DrawingStore>,
    editor: &Editor,
    frame: &mut CachedFrame<G>,
    asked: bool,
    samples: i32,
) -> bool {
    let shell = &mut input.tablet_shell;
    let mut dirty = false;
    if std::mem::take(&mut shell.drawings_asked) {
        // Asked from the menu: the app stays, folder or not.
        if !open_drawings(shell, store, editor, &frame.previews) {
            let message = Message::failed("There is no folder for drawings".to_owned());
            shell.messages.show(message, Instant::now());
        }
        dirty = true;
    }
    if asked {
        if open_drawings(shell, store, editor, &frame.previews) {
            dirty = true;
        } else {
            // With no folder there is no screen, and Back still leaves.
            back::leave(platform, store, editor);
        }
    }
    if let (Some(store), Some(dir)) = (store.as_ref(), crate::shell::paths::files_dir()) {
        dirty |= read_list_again(shell, store, &dir);
    }
    let open = store.as_ref().and_then(DrawingStore::path);
    let made = step_previews(ctx, &mut frame.previews, shell, editor, open, samples);
    if made || shell.list_stale || (shell.drawings.is_some() && frame.previews.is_reading()) {
        platform.schedule_update();
    }
    if made {
        dirty = true;
    }
    if step_page_previews(ctx, &mut frame.page_previews, shell, editor, samples) {
        platform.schedule_update();
        dirty = true;
    }
    dirty
}

/// Saves the open drawing and shows the drawings screen. False with no
/// folder for drawings.
fn open_drawings<G: Gpu>(
    shell: &mut TabletShell,
    store: &mut Option<DrawingStore>,
    editor: &Editor,
    previews: &Previews<G>,
) -> bool {
    let (Some(store), Some(dir)) = (store.as_mut(), crate::shell::paths::files_dir()) else {
        return false;
    };
    // A long save goes on in its thread, and the list is read again when it
    // ends (ADR-T274-1).
    shell.list_stale = !store.save_within(editor, LOOP_WAIT);
    let screen = DrawingsScreen::new(&dir, store.path());
    previews.prune(&screen.entries);
    shell.drawings = Some(screen);
    true
}

/// Reads the list of the drawings screen again once the save it did not wait
/// for has ended. True when it did.
fn read_list_again(shell: &mut TabletShell, store: &DrawingStore, dir: &Path) -> bool {
    let Some(screen) = shell.drawings.as_mut() else {
        shell.list_stale = false;
        return false;
    };
    let read = shell.list_stale && !store.is_writing() && screen.read_again(dir, store.path());
    shell.list_stale &= !read;
    read
}

/// Makes one missing preview of the cards in view. True when one was
/// missing.
fn step_previews<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    previews: &mut Previews<G>,
    shell: &TabletShell,
    editor: &Editor,
    open: Option<&Path>,
    samples: i32,
) -> bool {
    let Some(screen) = &shell.drawings else {
        return false;
    };
    let found = drawings_screen::layout(screen, editor.viewport(), shell.insets);
    let cards: Vec<_> = found
        .cards
        .iter()
        .filter_map(|card| screen.entries.get(card.index))
        .collect();
    let open = open.map(|path| (path, editor));
    previews.step_with(ctx, &cards, u8::try_from(samples).unwrap_or(1), open)
}

/// Makes one missing preview of the pages in view. True when one was made.
fn step_page_previews<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    previews: &mut PagePreviews<G>,
    shell: &TabletShell,
    editor: &Editor,
    samples: i32,
) -> bool {
    let pages = panel_pages(shell, editor);
    !pages.is_empty() && previews.step(ctx, editor, &pages, u8::try_from(samples).unwrap_or(1))
}

/// The pages in view in the pages panel; none while it is closed.
fn panel_pages(shell: &TabletShell, editor: &Editor) -> Vec<usize> {
    let Some(panel) = &shell.pages else {
        return Vec::new();
    };
    let hand = shell.ui.handedness;
    let found = pages_panel::layout(panel, editor, editor.viewport(), shell.insets, hand);
    found.cards.iter().map(|card| card.page).collect()
}

/// Turns on or off the decoding of page images on a worker thread
/// (ADR-T252-1).
fn decode_ahead<G: Gpu>(ctx: &mut RenderCtx<G>, frame: &mut CachedFrame<G>, on: bool) {
    ctx.set_decode_ahead(on);
    frame.images = on.then(PageImages::new);
}

/// [`step_page_images`], but not while the window is paused.
fn turn_page_images<P: Platform, G: Gpu>(
    platform: &P,
    ctx: &mut RenderCtx<G>,
    frame: &mut CachedFrame<G>,
    input: &InputState,
    editor: &Editor,
) -> Option<Duration> {
    if platform.paused() {
        return None;
    }
    step_page_images(ctx, frame, &input.tablet_shell, editor)
}

/// One turn of the page images, before the previews and the frame that use
/// them. Returns when the loop must wake for the next one.
fn step_page_images<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    frame: &mut CachedFrame<G>,
    shell: &TabletShell,
    editor: &Editor,
) -> Option<Duration> {
    let images = frame.images.as_mut()?;
    let pages = panel_pages(shell, editor);
    let extra = frame.page_previews.wants_image(ctx, editor, &pages);
    let turn = images.step(ctx, editor, extra);
    frame.rerender |= turn.changed;
    turn.wake
}

fn init_cached_frame<G: Gpu>(
    msaa_samples: i32,
    frame_times: bool,
    renderer: Renderer,
) -> CachedFrame<G> {
    let mut frame = CachedFrame::new(msaa_samples, frame_times);
    if renderer == Renderer::Retained {
        frame.retained = Some(RetainedScene::new());
    }
    frame
}

/// Reads the input of one turn and advances the overlays it moves.
#[allow(clippy::too_many_arguments)]
fn turn_input<P: Platform, G: Gpu>(
    platform: &mut P,
    collector: &mut Collector,
    editor: &mut Editor,
    input: &mut InputState,
    laser: &mut LaserLayer,
    recorder: &mut FrameRecorder,
    frame: &mut CachedFrame<G>,
    autosaver: &mut Autosaver,
    store: &mut Option<DrawingStore>,
) -> Gathered {
    let mut gathered = gather_input(platform, collector, editor, input, laser);
    frame.rerender |= gathered.redraw_needed;
    if input.eraser_pace.step(editor, Instant::now()) {
        platform.schedule_update();
    }
    let mouse = !input.tablet_shell.enabled;
    gathered.dirty |= frame
        .touch_overlay
        .set_eraser(eraser_pace::ring(editor, mouse));
    gathered.dirty |= tick_turn_overlays(
        platform,
        gathered.mark_asked,
        collector,
        editor,
        recorder,
        frame,
        laser,
        input,
        autosaver,
        store,
    );
    gathered
}

/// Advances per-turn mark badge and laser trail timers, scheduling a wake
/// while the laser is still fading.
#[allow(clippy::too_many_arguments)]
fn tick_turn_overlays<P: Platform, G: Gpu>(
    platform: &mut P,
    mark_asked: bool,
    collector: &mut Collector,
    editor: &Editor,
    recorder: &mut FrameRecorder,
    frame: &mut CachedFrame<G>,
    laser: &mut LaserLayer,
    input: &mut InputState,
    autosaver: &mut Autosaver,
    store: &mut Option<DrawingStore>,
) -> bool {
    let mut dirty = sync_touch_overlay(platform, input, frame, autosaver, store, editor);
    if mark_asked && let Some(number) = recorder.mark(collector, editor) {
        frame.badge.show(number, Instant::now());
        dirty = true;
    }
    // The badge goes at the first frame after its time; it wakes none.
    dirty |= frame.badge.expire(Instant::now());
    dirty |= laser.tick();
    if laser.fading() {
        platform.schedule_update();
    }
    dirty
}

/// What the command line asks to start with.
struct StartupInputs {
    launch: Launch,
    snapshot: Option<PathBuf>,
    file: Option<PathBuf>,
    pdf: Option<PathBuf>,
    background: Option<PathBuf>,
}

impl StartupInputs {
    fn of(options: &Options) -> Self {
        Self {
            launch: options.launch.clone(),
            snapshot: options.snapshot.clone(),
            file: options.file.clone(),
            pdf: options.pdf.clone(),
            background: options.background.clone(),
        }
    }
}

/// Loads what `inputs` name into `editor` and answers the `Ctrl+S` target
/// and, with the tablet interface, the drawing store (ADR-T240-1), which
/// opens the last drawing when nothing else was asked for.
fn open_drawing(
    editor: &mut Editor,
    inputs: StartupInputs,
    tablet_ui: bool,
    state_dir: Option<&Path>,
) -> (Option<PathBuf>, Option<DrawingStore>) {
    let StartupInputs {
        launch,
        snapshot,
        file,
        pdf,
        background,
    } = inputs;
    let start = std::mem::take(editor);
    *editor = restored_editor(start, &launch, snapshot.as_deref(), state_dir);
    let from_last = starts_from_last(
        &launch,
        snapshot.as_deref(),
        // A PDF was asked for, so the last drawing stays closed (T233).
        file.as_deref().or(pdf.as_deref()),
        background.as_deref(),
    );
    // What was recovered or loaded is in no drawing file yet.
    let unsaved = launch != Launch::Normal || snapshot.is_some() || background.is_some();
    let save_path = open_startup_inputs(editor, file, background);
    let store = tablet_ui.then(|| {
        let last = if from_last {
            open_last(editor, state_dir, &mut report_to_terminal_and_log)
        } else {
            None
        };
        let mut store = DrawingStore::new(
            crate::shell::paths::files_dir(),
            state_dir.map(Path::to_path_buf),
            last.or_else(|| save_path.clone()),
            editor,
        );
        if unsaved {
            store.mark_unsaved();
        }
        store
    });
    (save_path, store)
}

/// One turn of the drawing store and of the result message: starts a due
/// save, says how saving went, hides a message whose time is over and says
/// when the loop must wake for the next of both, or for the page images
/// (`image_wake`). Returns whether what is shown changed.
fn tick_store<P: Platform>(
    platform: &mut P,
    store: &mut Option<DrawingStore>,
    editor: &Editor,
    input: &mut InputState,
    image_wake: Option<Duration>,
) -> bool {
    let now = Instant::now();
    let menu_wake = menu_wake_in(input, now);
    let shell = &mut input.tablet_shell;
    let mut wake = earliest_wake(image_wake, input.hold.wake_in(now));
    wake = earliest_wake(wake, menu_wake);
    if let Some(store) = store {
        wake = earliest_wake(wake, store.tick(editor, now));
        let news = input
            .save_watch
            .turn(store.failed_writes(), store.failure());
        if let Some(message) = news {
            shell.say(message, now);
        }
    }
    shell
        .messages
        .drop_stale(editor.document_revision(), editor.page());
    let changed = shell.messages.tick(now);
    platform.wake_within(earliest_wake(wake, shell.messages.wake_in(now)));
    changed
}

/// Opens the startup file and optional `--background` PNG arguments, returning
/// the active `.draw` save target when a document file was opened.
fn open_startup_inputs(
    editor: &mut Editor,
    file_arg: Option<PathBuf>,
    background_arg: Option<PathBuf>,
) -> Option<PathBuf> {
    let save_path = file_arg.and_then(|path| {
        if file::is_png_path(&path) {
            load_background_argument(editor, &path, &mut report_to_terminal_and_log);
            None
        } else {
            open_file_argument(editor, &path, &mut report_to_terminal_and_log)
        }
    });
    if let Some(bg_path) = background_arg {
        load_background_argument(editor, &bg_path, &mut report_to_terminal_and_log);
    }
    save_path
}

/// Handles a close or log-off request from the platform (ADR-T203-2);
/// returns `true` when [`run`] should leave its loop.
fn should_exit(
    state: draw_sys::platform::CloseState,
    autosaver: &mut Autosaver,
    store: &mut Option<DrawingStore>,
    editor: &Editor,
) -> bool {
    if state != draw_sys::platform::CloseState::Open
        && let Some(store) = store
    {
        store.flush(editor);
    }
    match state {
        draw_sys::platform::CloseState::Open => false,
        draw_sys::platform::CloseState::Requested => {
            if let Some(failure) = autosaver.wait() {
                diag::log(Level::Error, &failure);
            }
            true
        }
        draw_sys::platform::CloseState::SessionEnding => {
            autosaver.flush(editor);
            true
        }
    }
}

/// Drops every GPU resource kept from before a device loss (glyph pages,
/// pipelines, menu glyphs, the document layer, the minimap overview and
/// the retained buffers), keeping the settings, and makes the next frame
/// draw in full from the document (ADR-T189-2).
fn rebuild_after_device_loss<G: Gpu>(
    ctx: RenderCtx<G>,
    frame: &mut CachedFrame<G>,
) -> RenderCtx<G> {
    diag::log(
        Level::Error,
        "gpu device lost: rebuilding the layers from the document",
    );
    let (window, dpi) = (ctx.window(), ctx.dpi());
    let RenderCtx { gpu, .. } = ctx;
    let mut ctx = RenderCtx::new(gpu);
    ctx.set_window(window, dpi);
    load_fonts(&mut ctx);
    let mut fresh = CachedFrame::new(frame.samples, frame.timed);
    fresh.preview_aa = frame.preview_aa;
    fresh.badge = std::mem::take(&mut frame.badge);
    if frame.retained.is_some() {
        fresh.retained = Some(RetainedScene::new());
    }
    // A new worker, as an upload that failed is not tried again.
    decode_ahead(&mut ctx, &mut fresh, frame.images.is_some());
    fresh.rerender = true;
    *frame = fresh;
    ctx
}

/// Shows the drawn frames in the window and sets their pace through the
/// interpreter (ADR-T218-1).
#[derive(Default)]
struct Presenter {
    /// The latency handle the platform has.
    handle: Option<usize>,
    /// Whether a frame was presented in this session.
    shown: bool,
    /// The device was lost since the last [`Presenter::recover`].
    lost: bool,
    /// The last failure of `resize_window`, logged once while it repeats.
    resize_failure: Option<GpuError>,
    /// The same for `present`.
    present_failure: Option<GpuError>,
}

impl Presenter {
    /// Gives the platform the latency handle of a new device. Always, as a
    /// new handle can have the value of the old one.
    fn pace<P: Platform, G: Gpu>(&mut self, platform: &mut P, gpu: &G) {
        self.handle = gpu.frame_latency_handle();
        platform.pace_frames(self.handle);
    }

    /// Makes the window's image as large as the window; nothing for the
    /// zero size of a minimized one.
    fn resize<G: Gpu>(&mut self, gpu: &mut G, metrics: WindowMetrics) {
        let scale = sanitize_dpi(metrics.scale);
        // Saturating float-to-int casts; NaN becomes 0.
        let side = |logical: f32| (logical * scale).round() as u32;
        let (width, height) = (side(metrics.width), side(metrics.height));
        if width == 0 || height == 0 {
            return;
        }
        let result = gpu.resize_window((width, height));
        if matches!(result, Err(GpuError::DeviceLost)) {
            self.lost = true;
        }
        went_well(result, &mut self.resize_failure, "window resize");
    }

    /// Presents the frame if the turn has `drawn` one, and makes the
    /// platform wait on the swap chain only after a present: without one
    /// its latency handle may never be signalled.
    fn present<P: Platform, G: Gpu>(&mut self, platform: &mut P, gpu: &mut G, drawn: bool) {
        // What was drawn went with a lost device; the new one has no image.
        self.lost |= gpu.take_device_lost();
        let presented = if drawn && !self.lost {
            let result = gpu.present();
            if matches!(result, Err(GpuError::DeviceLost)) {
                self.lost = true;
            }
            went_well(result, &mut self.present_failure, "window present")
        } else {
            false
        };
        if presented && !self.shown {
            self.shown = true;
            diag::log(Level::Info, "first frame presented");
        }
        let wanted = if presented {
            gpu.frame_latency_handle()
        } else {
            None
        };
        if wanted != self.handle {
            self.handle = wanted;
            platform.pace_frames(wanted);
        }
    }

    /// After a device loss since the last call, rebuilds the GPU resources,
    /// paces the platform by the new device and asks for a frame. Otherwise
    /// returns `ctx` as it is.
    fn recover<P: Platform, G: Gpu>(
        &mut self,
        platform: &mut P,
        mut ctx: RenderCtx<G>,
        frame: &mut CachedFrame<G>,
    ) -> RenderCtx<G> {
        let lost = ctx.gpu_mut().take_device_lost();
        if !std::mem::take(&mut self.lost) && !lost {
            return ctx;
        }
        let ctx = rebuild_after_device_loss(ctx, frame);
        self.pace(platform, ctx.gpu());
        platform.schedule_update();
        ctx
    }
}

/// Whether `result` is `Ok`. Logs a failure of `what` unless it is the one
/// in `last`, so one that comes back every frame is a single line.
fn went_well(result: Result<(), GpuError>, last: &mut Option<GpuError>, what: &str) -> bool {
    let failure = result.err();
    if let Some(error) = &failure
        && failure != *last
    {
        diag::log(Level::Error, &format!("{what} failed: {error}"));
    }
    *last = failure;
    last.is_none()
}

#[allow(clippy::too_many_arguments)]
async fn present_turn<P: Platform, G: Gpu, T>(
    platform: &mut P,
    ctx: &mut RenderCtx<G>,
    output: &mut Presenter,
    editor: &Editor,
    frame: &mut CachedFrame<G>,
    export_pending: &mut ViewWanted,
    svg_writes: &[T],
    viewport: Vec2,
    dpi: f32,
    dirty: bool,
    laser: &LaserLayer,
    collector: &mut Collector,
    recorder: &mut FrameRecorder,
    had_input: bool,
    autosaver: &mut Autosaver,
    dump_asked: bool,
    hooks: Option<&mut e2e::Hooks>,
    tablet_shell: &mut TabletShell,
    drawing: &str,
) -> Option<(Redraw, Duration)> {
    let skip_idle = platform.skips_idle_swap()
        && !export_pending.any()
        && tablet_shell.export_asked.is_none()
        && hooks.is_none()
        && svg_writes.is_empty();
    frame.idle = if skip_idle {
        IdlePolicy::Skip
    } else {
        IdlePolicy::Draw
    };
    let paused = platform.paused();
    let presented = if paused {
        frame.rerender |= dirty;
        None
    } else {
        let presented = frame.present(
            ctx,
            editor,
            viewport,
            dpi,
            dirty,
            &laser.trail,
            tablet_shell,
        );
        if frame.wake {
            platform.schedule_update();
        }
        // A layer that lost glyphs is drawn again first (ADR-T92-2).
        if export_pending.any() && !frame.rerender {
            let wanted = std::mem::take(export_pending);
            serve_view(platform, ctx, frame, wanted, tablet_shell);
        }
        if !frame.rerender
            && let Some(request) = tablet_shell.export_asked.take()
        {
            let name = export_menu::file_name(drawing, request);
            let bytes = export_bytes(ctx, frame, editor, request);
            let files_dir = crate::shell::paths::files_dir();
            send_export(
                platform,
                tablet_shell,
                request,
                name,
                bytes,
                files_dir.as_deref(),
            );
            // The frame is drawn already: the next turn shows the message.
            platform.schedule_update();
        }
        presented
    };
    recorder.end(collector, editor, dump_asked);
    // On input only, so idle stays at 0 % (ADR-T94-1).
    if had_input {
        autosaver.on_input(editor, Instant::now());
    }
    let idle = paused || (skip_idle && presented.is_none() && !frame.wake && !laser.fading());
    let swap = Instant::now();
    let drawn = std::mem::take(&mut frame.drawn);
    output.present(platform, ctx.gpu_mut(), drawn);
    finish_frame(platform, ctx, frame, presented, editor, hooks, idle).await;
    // After the swap, so the record has its present time (ADR-T200-1).
    record_frame(editor, presented, swap, swap.elapsed());
    presented
}

async fn finish_frame<P: Platform, G: Gpu>(
    platform: &mut P,
    ctx: &mut RenderCtx<G>,
    frame: &CachedFrame<G>,
    presented: Option<(Redraw, Duration)>,
    editor: &Editor,
    hooks: Option<&mut e2e::Hooks>,
    idle: bool,
) {
    if let Some(hooks) = hooks {
        if answer_sync(hooks, ctx, frame, presented, editor) {
            platform.schedule_update();
        }
        platform.next_frame().await;
        hooks.after_swap();
        return;
    }
    if idle {
        platform.next_idle().await;
    } else {
        platform.next_frame().await;
    }
}

/// What waits for a fresh view layer: a PNG file (`Ctrl+E`) and a copy
/// to the clipboard (`Ctrl+Shift+C` without a selection), read back once
/// (ADR-T92-2, ADR-T207-1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ViewWanted {
    /// Write the view to a new PNG file.
    file: bool,
    /// Put the view on the clipboard as a PNG.
    clipboard: bool,
}

impl ViewWanted {
    /// Whether anything waits.
    const fn any(self) -> bool {
        self.file || self.clipboard
    }
}

/// What waits for the view after this frame's `effects`: asked now or
/// before, and kept only while the editor `may_export` (ADR-T207-1).
fn view_wanted(previous: ViewWanted, effects: &[Effect], may_export: bool) -> ViewWanted {
    if !may_export {
        return ViewWanted::default();
    }
    ViewWanted {
        file: previous.file || effects.contains(&Effect::ExportPng),
        clipboard: previous.clipboard || effects.contains(&Effect::CopyView),
    }
}

/// What waits for the view after this frame's `effects` ([`view_wanted`]).
/// A waiting request forces a fresh layer, never one left from an older
/// camera (ADR-T92-2, ADR-T207-1).
fn arm_export<G: Gpu>(
    pending: ViewWanted,
    effects: &[Effect],
    editor: &Editor,
    frame: &mut CachedFrame<G>,
) -> ViewWanted {
    let waiting = view_wanted(pending, effects, editor.can_export());
    if waiting.any() {
        frame.rerender = true;
    }
    waiting
}

/// Answers the effects the editor queued this frame: an SVG export, a copy
/// of the selection as an image and a save (ADR-T114-2, ADR-T115-1,
/// ADR-T108-1, ADR-T137-1). The PNG export is answered by the frame loop,
/// which waits for a fresh layer; the other effects are not the editor's to
/// queue. With a `store`, a save goes to the drawing's own file.
#[allow(clippy::too_many_arguments)]
fn serve_effects<P: Platform, G: Gpu>(
    platform: &mut P,
    ctx: &mut RenderCtx<G>,
    effects: &[Effect],
    editor: &mut Editor,
    frame: &mut CachedFrame<G>,
    svg_writes: &mut Vec<mpsc::Receiver<Result<PathBuf, ExportError>>>,
    save_path: &mut Option<PathBuf>,
    store: &mut Option<DrawingStore>,
    shell: &mut TabletShell,
) {
    // Fixed order, as before: SVG, copy, save.
    if effects.contains(&Effect::ExportSvg) {
        svg_writes.push(export_svg(editor));
    }
    log_finished_svg_writes(platform, svg_writes, shell);
    for effect in effects {
        if let Effect::CopyImage(bounds) = effect {
            copy_selection_image(platform, ctx, editor, frame, *bounds);
        }
    }
    if effects.contains(&Effect::Save) {
        match store {
            Some(store) => store.save_now(editor),
            None => save_file(editor, save_path),
        }
    }
}

/// Opens the file named on the command line into `editor` and returns the
/// file `Ctrl+S` should write: the argument, unless it was refused, which
/// leaves the canvas empty and the file untouched (ADR-T108-1).
fn open_file_argument(
    editor: &mut Editor,
    path: &Path,
    report: &mut impl FnMut(Level, &str),
) -> Option<PathBuf> {
    let opened = file::open(path);
    let target = file::save_target(&opened, Some(path.to_path_buf()));
    match opened {
        Opened::Loaded(loaded) => {
            editor.apply_file(*loaded);
            report(Level::Info, &format!("opened {}", path.display()));
        }
        Opened::Missing => {
            report(
                Level::Info,
                &format!(
                    "{} does not exist yet: the first Ctrl+S creates it",
                    path.display()
                ),
            );
            if let Some(message) = file::missing_folder(path) {
                report(Level::Error, &message);
            }
        }
        Opened::Empty => {
            report(
                Level::Info,
                &format!("{} is empty: the first Ctrl+S writes it", path.display()),
            );
        }
        Opened::Refused(message) => report(Level::Error, &message),
    }
    target
}

/// Loads a PNG background image named on the command line onto the active
/// page without adding an undo entry (T228, ADR-T228-1).
fn load_background_argument(
    editor: &mut Editor,
    path: &Path,
    report: &mut impl FnMut(Level, &str),
) {
    match file::open_background(path) {
        Ok(bg) => {
            editor.load_background(bg);
            report(
                Level::Info,
                &format!("loaded background {}", path.display()),
            );
        }
        Err(message) => report(Level::Error, &message),
    }
}

/// Prints errors on stderr and writes every line to the log.
fn report_to_terminal_and_log(level: Level, message: &str) {
    if level == Level::Error {
        eprintln!("draw: {message}");
    }
    diag::log(level, message);
}

/// Writes the document to `target`, or to a new `<files folder>/draw-<date>-<time>.draw`
/// that later saves reuse. The text is built here, the write runs on its
/// own thread so the frame never waits for the disk (ADR-T108-1).
fn save_file(editor: &Editor, target: &mut Option<PathBuf>) {
    if target.is_none() {
        let unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let Some(home) = crate::shell::paths::files_dir() else {
            let (level, line) =
                file::save_log_line(&Err(crate::shell::paths::NO_FILES_DIR.to_owned()));
            eprintln!("draw: {line}");
            diag::log(level, &line);
            return;
        };
        *target = (0..100)
            .map(|attempt| file::default_path(&home, unix, attempt))
            .find(|path| !path.exists());
    }
    let Some(path) = target.clone() else { return };
    let text = editor.file().to_text();
    let spawned = std::thread::Builder::new()
        .name("draw-save".to_owned())
        .spawn(move || {
            let result = file::write_atomic(&path, &text)
                .map(|()| path.clone())
                .map_err(|err| format!("{}: {err}", path.display()));
            let (level, line) = file::save_log_line(&result);
            eprintln!("draw: {line}");
            diag::log(level, &line);
        });
    if let Err(err) = spawned {
        diag::log(
            Level::Error,
            &format!("drawing not saved: no thread: {err}"),
        );
    }
}

/// Saves a snapshot of `editor` and says where, or why it failed.
fn report_snapshot(editor: &Editor) {
    let line = match save_snapshot(editor) {
        Ok(path) => format!("snapshot written to {}", path.display()),
        Err(err) => format!("snapshot not written: {err}"),
    };
    eprintln!("draw: {line}");
    diag::log(Level::Info, &line);
}

/// Hands the system clipboard to the editor as the event `paste` makes of
/// it. Returns whether the view needs a redraw (ADR-T83-1, ADR-T84-1).
fn paste_clipboard<P: Platform>(
    platform: &mut P,
    editor: &mut Editor,
    paste: fn(Option<String>) -> Option<InputEvent>,
    effects: &mut Vec<Effect>,
) -> bool {
    let changed =
        paste(platform.clipboard_text()).is_some_and(|paste| dispatch(editor, paste, effects));
    // The read may have queued input the loop would sleep on.
    platform.schedule_update();
    changed
}

/// Reads the view back once and serves what `wanted` asks: a new PNG file
/// in the files folder, the PNG on the clipboard, or both. Each outcome
/// is logged; a failure never panics (ADR-T92-2, ADR-T207-1).
fn serve_view<P: Platform, G: Gpu>(
    platform: &mut P,
    ctx: &mut RenderCtx<G>,
    frame: &CachedFrame<G>,
    wanted: ViewWanted,
    shell: &mut TabletShell,
) {
    let view = frame.read_view(ctx);
    if wanted.file {
        let unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let home = crate::shell::paths::files_dir();
        let home = home.as_deref().map(std::path::Path::as_os_str);
        // A failed read is always `Pixels`, so each request can say it.
        let result = match &view {
            Ok((rgba, size)) => export::save(rgba, *size, home, unix),
            Err(_) => Err(ExportError::Pixels),
        };
        let (level, line) = export::log_line(&result);
        eprintln!("draw: {line}");
        diag::log(level, &line);
        // The frame is drawn already: the next turn shows the message.
        shell.say(Message::png_exported(&result), Instant::now());
        platform.schedule_update();
    }
    if wanted.clipboard {
        let result = match &view {
            Ok((rgba, size)) => export::encode_png(size.0, size.1, rgba).map(|png| {
                platform.set_clipboard_png(&png);
                *size
            }),
            Err(_) => Err(ExportError::Pixels),
        };
        let (level, line) = export::view_copy_log_line(&result);
        eprintln!("draw: {line}");
        diag::log(level, &line);
    }
}

/// The name of the drawing kept at `path`, without the extension.
fn drawing_name(path: Option<&Path>) -> String {
    path.and_then(Path::file_stem).map_or_else(
        || "drawing".to_owned(),
        |stem| stem.to_string_lossy().into_owned(),
    )
}

/// The name of the open drawing: of the file the store keeps, else of the
/// save path.
fn open_drawing_name(store: Option<&DrawingStore>, save_path: Option<&Path>) -> String {
    drawing_name(store.and_then(DrawingStore::path).or(save_path))
}

/// The fonts an SVG export outlines its text with.
fn svg_outlines() -> Result<FontOutlines<'static>, String> {
    FontOutlines::new(TEXT_FONT, MATH_FONT).and_then(|outlines| {
        outlines.with_styles(TEXT_BOLD_FONT, TEXT_ITALIC_FONT, TEXT_BOLD_ITALIC_FONT)
    })
}

/// Builds the SVG of the whole drawing now and writes it to a new file in
/// the files folder on a thread, so the frame never waits for the disk
/// (ADR-T114-2). The receiver gets the outcome.
fn export_svg(editor: &Editor) -> mpsc::Receiver<Result<PathBuf, ExportError>> {
    let (sender, receiver) = mpsc::channel();
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let home = crate::shell::paths::files_dir().map(PathBuf::into_os_string);
    let svg = svg_outlines().map(|outlines| {
        document_to_svg(editor.document(), Rgba::from_hex(theme::CANVAS), &outlines)
    });
    let spawned = std::thread::Builder::new()
        .name("svg-export".to_owned())
        .spawn({
            let sender = sender.clone();
            move || {
                let result = match svg {
                    Ok(svg) => export::save_svg(&svg, home.as_deref(), unix),
                    Err(message) => Err(ExportError::Fonts(message)),
                };
                // The loop may be gone: nobody to tell.
                let _ = sender.send(result);
            }
        });
    if let Err(err) = spawned {
        let _ = sender.send(Err(ExportError::Fonts(format!("no thread: {err}"))));
    }
    receiver
}

/// Logs the outcome of every SVG write that has finished, and keeps the
/// loop awake while one is still running.
fn log_finished_svg_writes<P: Platform>(
    platform: &mut P,
    writes: &mut Vec<mpsc::Receiver<Result<PathBuf, ExportError>>>,
    shell: &mut TabletShell,
) {
    writes.retain(|receiver| match receiver.try_recv() {
        Ok(result) => {
            let (level, line) = export::svg_log_line(&result);
            eprintln!("draw: {line}");
            diag::log(level, &line);
            shell.say(Message::svg_exported(&result), Instant::now());
            false
        }
        Err(mpsc::TryRecvError::Empty) => true,
        Err(mpsc::TryRecvError::Disconnected) => false,
    });
    if !writes.is_empty() {
        platform.schedule_update();
    }
}

/// Renders the selected shapes alone and offers them on the clipboard as a
/// PNG; a failure is logged and never panics (ADR-T115-1).
fn copy_selection_image<P: Platform, G: Gpu>(
    platform: &mut P,
    ctx: &mut RenderCtx<G>,
    editor: &Editor,
    frame: &mut CachedFrame<G>,
    bounds: Aabb,
) {
    let Some(plan) = snapshot_image::plan(bounds, editor.camera().zoom()) else {
        return;
    };
    let result = render_selection(ctx, editor, frame, &plan).and_then(|rgba| {
        let png = export::encode_png(plan.size.0, plan.size.1, &rgba)?;
        platform.set_clipboard_png(&png);
        Ok(())
    });
    let (level, line) = export::copy_log_line(&result, plan.size, plan.scaled_down);
    eprintln!("draw: {line}");
    diag::log(level, &line);
}

/// The selection of `editor` as RGBA rows from the top, `plan.size` pixels.
fn render_selection<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    editor: &Editor,
    frame: &CachedFrame<G>,
    plan: &ImagePlan,
) -> Result<Vec<u8>, ExportError> {
    let camera = Camera::new(plan.world.min, plan.scale);
    let extent = Vec2::new(plan.size.0 as f32, plan.size.1 as f32);
    let target = frame
        .new_target(ctx, plan.size)
        .ok_or(ExportError::Pixels)?;
    // Start from an atlas with room, so no glyph is dropped.
    let _ = render::begin_text_frame();
    let selected: HashSet<ShapeId> = editor.selection().iter().copied().collect();
    render_into(
        ctx,
        &target,
        extent,
        Some(hex_color(theme::CANVAS)),
        |ctx| {
            let shapes = editor
                .document()
                .shapes()
                .filter(|(id, _)| selected.contains(id))
                .map(|(_, shape)| shape);
            ctx.draw_shapes_now(shapes, &camera, extent);
        },
    );
    if render::text_overflowed() {
        return Err(ExportError::Pixels);
    }
    let texture = ctx.gpu_mut().target_texture(&target);
    let bytes = ctx
        .gpu_mut()
        .read_texture(&texture)
        .map_err(|_| ExportError::Pixels)?;
    export::view_pixels(&bytes, plan.size, plan.size, 0)
}

/// Lets the end-to-end hooks answer a pending sync once the frame is
/// settled. Returns whether the loop must wake again, so the answer comes
/// after the swap (ADR-T75-1).
fn answer_sync<G: Gpu>(
    hooks: &mut e2e::Hooks,
    ctx: &mut RenderCtx<G>,
    frame: &CachedFrame<G>,
    presented: Option<(Redraw, Duration)>,
    editor: &Editor,
) -> bool {
    let moved = matches!(presented, Some((Redraw::Moved, _)));
    let settled = !moved && !frame.rerender;
    hooks.frame_presented(
        settled,
        || editor.snapshot().to_text(),
        || {
            let (rgba, (width, height)) = frame.read_view(ctx).ok()?;
            let mut rgb = Vec::with_capacity((rgba.len() / 4) * 3);
            for px in rgba.as_chunks::<4>().0 {
                rgb.extend_from_slice(&px[..3]);
            }
            Some((width, height, rgb))
        },
    )
}

/// Collects one frame's flight recorder records and hands them to
/// [`diag`] under one lock (ADR-T47-1). Its buffers are reused every
/// frame.
struct FrameRecorder {
    records: Vec<(Instant, Event)>,
    tool: Tool,
    revision: u64,
}

impl FrameRecorder {
    /// Buffers for a session that starts with `editor`.
    fn new(editor: &Editor) -> Self {
        Self {
            records: Vec::with_capacity(256),
            tool: editor.tool(),
            revision: editor.document_revision(),
        }
    }

    /// Records the input so far, then drops the next diagnostics mark in
    /// the editor's situation; its number, or `None` without a recorder.
    fn mark(&mut self, collector: &mut Collector, editor: &Editor) -> Option<u32> {
        collector.take_records(&mut self.records);
        diag::record_all(&mut self.records);
        diag::mark(Instant::now(), frame_context(editor))
    }

    /// Adds the input, tool and revision records, records them, and
    /// writes the dump the user asked for. The frame's own record comes
    /// after the swap, from [`record_frame`].
    fn end(&mut self, collector: &mut Collector, editor: &Editor, dump_asked: bool) {
        collector.take_records(&mut self.records);
        let now = Instant::now();
        if editor.tool() != self.tool {
            self.tool = editor.tool();
            self.records.push((now, Event::Tool(self.tool)));
        }
        if editor.document_revision() != self.revision {
            self.revision = editor.document_revision();
            let revision = u32::try_from(self.revision).unwrap_or(u32::MAX);
            self.records.push((now, Event::Revision(revision)));
        }
        diag::record_all(&mut self.records);
        if dump_asked {
            match diag::dump("manual") {
                Some(path) => eprintln!("draw: diagnostics dump written to {}", path.display()),
                None => eprintln!("draw: diagnostics dump not written (no state directory)"),
            }
        }
    }
}

/// Records the frame that `presented` something, as drawn at `swap` (the
/// end of its CPU work) with `present` spent in the platform's present and
/// wait, and adds it to the segments (ADR-T200-1).
fn record_frame(
    editor: &Editor,
    presented: Option<(Redraw, Duration)>,
    swap: Instant,
    present: Duration,
) {
    let Some((kind, cpu)) = presented.and_then(|(r, t)| frame_kind(r).zip(Some(t))) else {
        return;
    };
    let micros = |time: Duration| u32::try_from(time.as_micros()).unwrap_or(u32::MAX);
    diag::frame(
        swap,
        FrameSample {
            kind,
            cpu_micros: micros(cpu),
            present_micros: micros(present),
            context: frame_context(editor),
        },
    );
}

/// The situation `editor` draws in, for the diagnostics (ADR-T200-1).
fn frame_context(editor: &Editor) -> Context {
    Context::new(
        editor.camera().zoom(),
        u32::try_from(editor.document().len()).unwrap_or(u32::MAX),
        editor.tool(),
        editor.page(),
    )
}

/// Collects automaton `effects` into redraw flag, diagnostics, and shell queue.
fn drain_machine_effects(step_effects: Vec<Effect>, out: &mut Vec<Effect>) -> bool {
    let mut redraw = false;
    for effect in step_effects {
        match effect {
            Effect::Redraw => redraw = true,
            // A key that refused to act says why (ADR-T84-1).
            Effect::Notify(notice) => diag::log(Level::Warn, &notice),
            other @ (Effect::Save
            | Effect::ExportPng
            | Effect::ExportSvg
            | Effect::CopyImage(_)
            | Effect::CopyView
            | Effect::Copied
            | Effect::Clipboard(_)
            | Effect::Schedule(_)) => {
                out.push(other);
            }
        }
    }
    redraw
}

/// Steps the control automaton with one `InputEvent`.
pub(crate) fn step_editor(editor: &mut Editor, event: InputEvent, out: &mut Vec<Effect>) -> bool {
    let machine = Machine::from_editor(std::mem::take(editor));
    let (next, effects) = machine::step(machine, Input::from_event(event));
    *editor = next.into_editor();
    drain_machine_effects(effects, out)
}

/// Applies a shell/toolbar command through the control automaton.
pub(super) fn apply_editor(
    editor: &mut Editor,
    command: crate::core::command::Command,
    out: &mut Vec<Effect>,
) -> bool {
    let mut machine = Machine::from_editor(std::mem::take(editor));
    let effects = machine.apply(command);
    *editor = machine.into_editor();
    drain_machine_effects(effects, out)
}

/// Sends one event to the toolbar or the control automaton. Returns whether
/// the view needs a redraw.
fn dispatch(editor: &mut Editor, event: InputEvent, effects: &mut Vec<Effect>) -> bool {
    let flyout = editor.tool() == Tool::Grid;
    match toolbar::route(editor.toolbar_visible(), flyout, editor.viewport(), event) {
        Route::Forward(event) => step_editor(editor, event, effects),
        Route::Apply(command) => apply_editor(editor, command, effects),
        Route::Swallow => false,
    }
}

/// Returns whether the adaptive tablet touch interface is enabled for the
/// current target and CLI `--tablet-ui` preview `flag` (T231, ADR-T231-1).
#[must_use]
pub fn tablet_ui_enabled(flag: bool) -> bool {
    #[cfg(target_os = "android")]
    {
        let _ = flag;
        true
    }
    #[cfg(not(target_os = "android"))]
    {
        flag
    }
}

/// Shell-side state coordinating the adaptive tablet touch interface, safe
/// insets, touch command palette, and finger-draws preference (T231,
/// ADR-T231-1).
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "two settings and three independent flags of one frame"
)]
pub struct TabletShell {
    /// Whether tablet touch UI mode is active (vs. classic desktop toolbar).
    pub enabled: bool,
    /// Current screen-edge safe-area insets in logical dp (`T2`).
    pub insets: SafeInsets,
    /// Current display density scale (`T1`).
    pub dpi: f32,
    /// Floating dock, popovers, selection bar, and minimap pin state.
    pub ui: TabletUiState,
    /// Touch command palette scroll, drag, and category filter state (`M3`).
    pub palette: TouchPaletteState,
    /// Whether finger touches draw strokes instead of panning (`P2` / `M3`).
    pub finger_draws: bool,
    /// The result message on the screen (T241).
    pub messages: MessageBoard,
    /// A left press reached the canvas in this frame (T236).
    canvas_pressed: bool,
    /// *Paste* was asked for in this frame (T236, T261).
    pub paste_asked: bool,
    /// The bar changed the text under the keyboard's composition (T236).
    ime_restart: bool,
    /// The export to do after the next frame (T244).
    export_asked: Option<ExportRequest>,
    /// The export the platform is doing (T244).
    export_sent: Option<SentExport>,
    /// The drawings screen, while it is open (T247).
    pub drawings: Option<DrawingsScreen>,
    /// The crop of an image, while it is open (T257).
    pub crop: Option<CropEdit>,
    /// A press that may be a tap on a locked image: the image and where the
    /// press was (T257).
    lock_press: Option<(ShapeId, Vec2)>,
    /// The last deleted drawing, for *Undo* (T247).
    pub trashed: Option<Trashed>,
    /// What the screen asked for, until the loop does it (T247).
    pub drawing_asked: Option<ScreenRequest>,
    /// The open drawing as the dock and its menu show it (T248).
    pub open_drawing: OpenDrawing,
    /// The rename field of the canvas, while it is open (T248).
    pub renaming: Option<RenameField>,
    /// Whether the settings panel is open (T260).
    pub settings_open: bool,
    /// The gesture guide, while it is open (T266).
    pub gesture_guide: Option<GestureGuide>,
    /// The panel of pages, while it is open (T251).
    pub pages: Option<PagesPanel>,
    /// *All drawings* was asked for, until the loop does it (T248).
    pub drawings_asked: bool,
    /// The drawings screen shows the list of before a save that still runs
    /// (T274).
    pub list_stale: bool,
    /// What waits has to be written, until the loop does it (T248).
    pub save_asked: bool,
    /// Where the flow of a PDF stands (T254).
    pub pdf: PdfFlow,
    /// A PDF was asked for, until the loop opens the picker (T254).
    pub pdf_asked: Option<PdfEntry>,
    /// An image was asked for, until the loop opens the picker (T259).
    pub image_asked: Option<draw_sys::android::images::ImageSource>,
    /// The document the loop closes next (T254).
    pub pdf_closing: Option<PdfId>,
    /// What the chooser asked for, until the loop does it (T254).
    pub pdf_answer: Option<ChooserRequest>,
    /// The canvas menu, while it is open (T263).
    pub canvas_menu: Option<CanvasMenu>,
    /// The world point of the *Paste here* that waits (T263).
    pub paste_at: Option<Vec2>,
    /// The world point the next pasted image is centred at (T263).
    pub image_at: Option<Vec2>,
}

/// An export handed to the platform, until its result arrives (T244).
#[derive(Debug, Clone, PartialEq)]
struct SentExport {
    id: FileRequestId,
    request: ExportRequest,
    name: String,
}

/// The bytes of the file `request` asks for.
fn export_bytes<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    frame: &CachedFrame<G>,
    editor: &Editor,
    request: ExportRequest,
) -> Result<Vec<u8>, ExportError> {
    match request.format {
        ExportFormat::Png => {
            let content = match request.what {
                ExportWhat::Page => Content::Page(request.page),
                ExportWhat::Selection => Content::Selection,
                ExportWhat::Screen => {
                    let (rgba, size) = frame.read_view(ctx)?;
                    return export::encode_png(size.0, size.1, &rgba);
                }
            };
            let backdrop = if request.transparent {
                Backdrop::Transparent
            } else {
                Backdrop::Canvas
            };
            let samples = u8::try_from(frame.samples.max(1)).unwrap_or(u8::MAX);
            let image = page_image::render(ctx, editor, content, backdrop, samples)?;
            export::encode_png(image.size.0, image.size.1, &image.rgba)
        }
        ExportFormat::Svg => {
            let document = page_image::content_box(editor, Content::Page(request.page))
                .and_then(|_| editor.page_document(request.page))
                .ok_or(ExportError::Empty)?;
            let outlines = svg_outlines().map_err(ExportError::Fonts)?;
            let canvas = Rgba::from_hex(theme::CANVAS);
            Ok(document_to_svg(document, canvas, &outlines).into_bytes())
        }
        ExportFormat::Draw => Ok(editor.file().to_text().into_bytes()),
    }
}

/// Hands the file to the platform, or writes it in `files_dir` when the
/// platform takes no file requests.
fn send_export<P: Platform>(
    platform: &mut P,
    shell: &mut TabletShell,
    request: ExportRequest,
    name: String,
    bytes: Result<Vec<u8>, ExportError>,
    files_dir: Option<&Path>,
) {
    let failed = |reason: String| FileOutcome::Failed { reason };
    let bytes = match bytes {
        Ok(bytes) => bytes,
        Err(err) => return end_export(shell, request, &name, &failed(err.to_string())),
    };
    // Kept for a platform that takes no file requests.
    let sent = platform.request_file(FileRequest {
        target: request.to.target(),
        name: name.clone(),
        mime_type: request.format.mime(),
        bytes: bytes.clone(),
    });
    match sent {
        Ok(id) => shell.export_sent = Some(SentExport { id, request, name }),
        Err(FileRequestError::Unsupported) => {
            let written = files_dir
                .ok_or_else(|| crate::shell::paths::NO_FILES_DIR.to_owned())
                .and_then(|dir| {
                    export::write_named(dir, &name, &bytes).map_err(|err| err.to_string())
                });
            match written {
                Ok(path) => {
                    diag::log(Level::Info, &format!("exported {}", path.display()));
                    shell.say(Message::saved_to(&path), Instant::now());
                }
                Err(reason) => end_export(shell, request, &name, &failed(reason)),
            }
        }
        Err(err) => end_export(shell, request, &name, &failed(err.to_string())),
    }
}

/// Logs how the export of `name` ended and says it.
fn end_export(shell: &mut TabletShell, request: ExportRequest, name: &str, outcome: &FileOutcome) {
    let level = if matches!(outcome, FileOutcome::Failed { .. }) {
        Level::Error
    } else {
        Level::Info
    };
    diag::log(level, &format!("export of {name}: {outcome:?}"));
    if let Some(message) = export_menu::result_message(request, name, outcome) {
        shell.say(message, Instant::now());
    }
}

/// Takes the file results of the platform and says how the export ended.
fn poll_exports<P: Platform>(platform: &mut P, shell: &mut TabletShell) {
    while let Some(result) = platform.poll_file_result() {
        if let Some(sent) = shell.export_sent.take_if(|sent| sent.id == result.id) {
            end_export(shell, sent.request, &sent.name, &result.outcome);
        }
    }
}

impl Default for TabletShell {
    fn default() -> Self {
        Self::new(false)
    }
}

impl TabletShell {
    /// Creates a new tablet shell state with tablet UI `enabled`.
    #[must_use]
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            insets: SafeInsets::default(),
            dpi: 1.0,
            ui: TabletUiState::default(),
            palette: TouchPaletteState::default(),
            finger_draws: false,
            messages: MessageBoard::default(),
            canvas_pressed: false,
            paste_asked: false,
            ime_restart: false,
            export_asked: None,
            export_sent: None,
            drawings: None,
            crop: None,
            lock_press: None,
            trashed: None,
            drawing_asked: None,
            open_drawing: OpenDrawing::default(),
            renaming: None,
            settings_open: false,
            gesture_guide: None,
            pages: None,
            drawings_asked: false,
            list_stale: false,
            save_asked: false,
            pdf: PdfFlow::Idle,
            pdf_asked: None,
            image_asked: None,
            pdf_closing: None,
            pdf_answer: None,
            canvas_menu: None,
            paste_at: None,
            image_at: None,
        }
    }

    /// Whether one finger works with the tool in use instead of moving the
    /// page.
    #[must_use]
    pub fn finger_acts(&self, editor: &Editor) -> bool {
        // A finger must be able to open a text block to type in (T236).
        self.finger_draws || editor.tool() == Tool::Text || editor.text_edit().is_some()
    }

    /// Shows a result message; nothing when the tablet interface is off.
    pub fn say(&mut self, message: Message, now: Instant) {
        if self.enabled {
            self.messages.show(message, now);
        }
    }

    /// Shows a message about a PDF, also with the tablet interface off (T233).
    pub fn say_pdf(&mut self, message: Message, now: Instant) {
        self.messages.show(message, now);
    }

    /// Where `pos` lands on the message on the screen, if it does.
    fn message_at(&self, editor: &Editor, pos: Vec2) -> Option<MessageTap> {
        let message = self.messages.message()?;
        let layout =
            tablet_ui::layout_message(editor.viewport(), self.insets, &self.ui, editor, message);
        tablet_ui::message_tap(&layout, pos)
    }
}

/// Routes one [`InputEvent`] against the open touch command palette and
/// executes any chosen command or document quick action.
fn dispatch_touch_palette(
    editor: &mut Editor,
    shell: &mut TabletShell,
    event: InputEvent,
    effects: &mut Vec<Effect>,
) -> bool {
    let Some(palette) = editor.palette() else {
        return false;
    };
    let route = command_palette::route_touch_palette(
        editor.viewport(),
        command_palette::above_keyboard(shell.insets, shell.ui.ime_bottom_dp),
        palette,
        &mut shell.palette,
        event.clone(),
    );
    let dismiss_palette = InputEvent::KeyDown {
        key: Key::Escape,
        mods: Modifiers::NONE,
    };
    match route {
        TouchPaletteRoute::Ignored => {
            let enter = matches!(
                event,
                InputEvent::KeyDown {
                    key: Key::Enter,
                    ..
                }
            );
            // The search key of the soft keyboard only closes it: the
            // highlighted row does not show with no keyboard attached.
            if enter && shell.palette.searching && !shell.palette.keyboard_attached {
                shell.palette.searching = false;
                return true;
            }
            // Enter runs the highlighted row inside the editor.
            let clears = enter
                && palette
                    .rows()
                    .nth(palette.selected())
                    .is_some_and(|(_, command, _)| {
                        command == crate::core::command::Command::ClearAll
                    });
            let query = palette.query().to_owned();
            let before = editor.document_revision();
            let dirty = step_editor(editor, event, effects);
            if clears {
                say_if_cleared(editor, shell, before);
            }
            if editor.palette().is_some_and(|list| list.query() != query) {
                shell.palette.scroll_px = 0.0;
            }
            dirty
        }
        TouchPaletteRoute::Swallow => false,
        TouchPaletteRoute::Redraw => true,
        TouchPaletteRoute::Search => {
            // As a tap on the canvas: the keyboard is asked for again.
            shell.canvas_pressed = true;
            true
        }
        TouchPaletteRoute::Dismiss => step_editor(editor, dismiss_palette, effects),
        TouchPaletteRoute::Apply(cmd) => {
            let mut dirty = step_editor(editor, dismiss_palette, effects);
            dirty |= apply_and_report(editor, shell, cmd, effects);
            dirty
        }
    }
}

/// Gives `event` to the open panel of pages and does what it asks. The panel
/// was taken from the shell: it goes back unless it closes.
fn dispatch_pages(
    editor: &mut Editor,
    shell: &mut TabletShell,
    mut panel: PagesPanel,
    event: &InputEvent,
    effects: &mut Vec<Effect>,
) -> bool {
    use crate::core::command::{Command, PageAction};

    let (viewport, insets, hand) = (editor.viewport(), shell.insets, shell.ui.handedness);
    let (changed, request) = panel.handle(event, editor, viewport, insets, hand);
    let (action, page) = match request {
        None => {
            shell.pages = Some(panel);
            return changed;
        }
        Some(PagesRequest::Close) => return true,
        Some(PagesRequest::Show(page)) => {
            apply_editor(editor, Command::GoToPage(page), effects);
            return true;
        }
        Some(PagesRequest::ToggleDots) => {
            apply_editor(editor, Command::ToggleGridSnap, effects);
            shell.pages = Some(panel);
            return true;
        }
        Some(PagesRequest::ClearBackground) => {
            editor.set_background(None);
            shell.pages = Some(panel);
            return true;
        }
        Some(PagesRequest::DarkPaper(dark)) => {
            editor.set_dark_paper(dark);
            shell.pages = Some(panel);
            return true;
        }
        Some(PagesRequest::DarkPaperAll(dark)) => {
            editor.set_dark_paper_on_all(dark);
            shell.pages = Some(panel);
            return true;
        }
        Some(PagesRequest::Menu(action, page)) => (action, page),
    };
    let on_page = |action| Command::Page(action, Some(page));
    match action {
        PageMenuAction::AddAfter => {
            apply_editor(editor, on_page(PageAction::Add), effects);
        }
        PageMenuAction::Duplicate => {
            apply_editor(editor, on_page(PageAction::Duplicate), effects);
        }
        PageMenuAction::MoveEarlier => {
            apply_editor(editor, on_page(PageAction::MoveEarlier), effects);
            panel.show_page(page.saturating_sub(1), editor, viewport, insets, hand);
            shell.pages = Some(panel);
        }
        PageMenuAction::MoveLater => {
            apply_editor(editor, on_page(PageAction::MoveLater), effects);
            panel.show_page(page + 1, editor, viewport, insets, hand);
            shell.pages = Some(panel);
        }
        PageMenuAction::Export => {
            apply_editor(editor, Command::GoToPage(page), effects);
            shell.ui.popover = ActivePopover::Export;
            shell.ui.export.what = ExportWhat::Page;
        }
        PageMenuAction::Clear => {
            // The message and its *Undo* speak of the page shown.
            apply_editor(editor, Command::GoToPage(page), effects);
            apply_and_report(editor, shell, Command::ClearAll, effects);
        }
        PageMenuAction::Delete => {
            if apply_editor(editor, on_page(PageAction::Delete), effects) {
                let message =
                    Message::page_deleted(page, editor.page(), editor.document_revision());
                shell.say(message, Instant::now());
            }
        }
    }
    true
}

/// Says that the page was cleared, if the revision `before` is gone.
fn say_if_cleared(editor: &Editor, shell: &mut TabletShell, before: u64) {
    let revision = editor.document_revision();
    if revision == before {
        return;
    }
    let page = editor.page();
    let locked_left = editor.page_has_shapes(page);
    shell.say(
        Message::page_cleared(page, locked_left, revision),
        Instant::now(),
    );
}

/// Applies `command` from the tablet interface; a clear says what it did.
pub(crate) fn apply_and_report(
    editor: &mut Editor,
    shell: &mut TabletShell,
    command: crate::core::command::Command,
    effects: &mut Vec<Effect>,
) -> bool {
    let before = editor.document_revision();
    let dirty = apply_editor(editor, command, effects);
    // The tablet interface clears only the page shown.
    if matches!(
        command,
        crate::core::command::Command::ClearAll
            | crate::core::command::Command::Page(crate::core::command::PageAction::Clear, None)
    ) {
        say_if_cleared(editor, shell, before);
    }
    dirty
}

/// Opens the panel of pages (T251). Returns `true`: the view needs a redraw.
fn open_pages(editor: &mut Editor, shell: &mut TabletShell, effects: &mut Vec<Effect>) -> bool {
    // Commits an open text, as leaving the page would.
    let stay = crate::core::command::Command::GoToPage(editor.page());
    apply_editor(editor, stay, effects);
    shell.pages = Some(PagesPanel::open(
        editor,
        editor.viewport(),
        shell.insets,
        shell.ui.handedness,
    ));
    true
}

/// Does the action of the message at `pos`, if one is there. Returns whether
/// the press was on a message.
fn tap_message(
    editor: &mut Editor,
    shell: &mut TabletShell,
    pos: Vec2,
    effects: &mut Vec<Effect>,
) -> bool {
    let Some(tap) = shell.message_at(editor, pos) else {
        return false;
    };
    if let Some(action) = shell.messages.tap(tap) {
        if let MessageAction::ExportAgain(request) = action {
            shell.export_asked = Some(request);
        } else if action == MessageAction::RestoreDrawing {
            shell.drawing_asked = shell.trashed.take().map(ScreenRequest::Restore);
        } else if action == MessageAction::StopPdf {
            if let Some(doc) = shell.pdf.stop() {
                shell.pdf_closing = Some(doc);
            }
        } else if let MessageAction::Unlock { id, page } | MessageAction::MoveImage { id, page } =
            action
        {
            if editor.page() == page {
                editor.unlock_image(id);
            }
        } else if let Some(command) = action.command() {
            apply_editor(editor, command, effects);
        }
    }
    true
}

/// Gives a left press on the message to it. Returns whether it took it.
fn press_on_message(
    editor: &mut Editor,
    shell: &mut TabletShell,
    event: &InputEvent,
    effects: &mut Vec<Effect>,
) -> bool {
    matches!(
        event,
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            ..
        } if tap_message(editor, shell, *pos, effects)
    )
}

/// Gives every event but a resize to an open chooser of a PDF; `None` when
/// the event goes on. The window still has to reach the editor.
fn event_to_chooser(editor: &Editor, shell: &mut TabletShell, event: &InputEvent) -> Option<bool> {
    let PdfFlow::Choosing(chooser) = &mut shell.pdf else {
        return None;
    };
    if matches!(event, InputEvent::Resize { .. }) {
        return None;
    }
    let (changed, request) = chooser.handle(event, editor.viewport(), shell.insets);
    if request.is_some() {
        shell.pdf_answer = request;
    }
    Some(changed)
}

/// Switches the dark paper of the one selected image. Returns whether it did.
fn toggle_dark_paper(editor: &mut Editor) -> bool {
    let Some(id) = image_edit::selected_image(editor) else {
        return false;
    };
    let dark = matches!(
        editor.document().get(id),
        Some(Shape::Image { dark: true, .. })
    );
    editor.set_image_dark(id, !dark)
}

/// Follows a press that may be a tap on a locked image (T257). Returns that
/// image when `event` releases such a tap.
fn watch_locked_tap(
    editor: &Editor,
    shell: &mut TabletShell,
    event: &InputEvent,
) -> Option<ShapeId> {
    match *event {
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            mods,
        } => {
            let idle = mods == Modifiers::NONE
                && editor.tool() == Tool::Select
                && editor.text_edit().is_none();
            shell.lock_press = idle
                .then(|| locked_image_at(editor, pos))
                .flatten()
                .map(|id| (id, pos));
            None
        }
        InputEvent::PointerMove { pos, .. } => {
            if let Some((_, from)) = shell.lock_press
                && (pos - from).length() > HIT_TOLERANCE_PX
            {
                shell.lock_press = None;
            }
            None
        }
        InputEvent::PointerUp {
            button: PointerButton::Left,
            ..
        } => shell.lock_press.take().map(|(id, _)| id),
        InputEvent::PointerDown { .. }
        | InputEvent::PointerUp { .. }
        | InputEvent::Scroll { .. }
        | InputEvent::KeyDown { .. }
        | InputEvent::KeyUp { .. }
        | InputEvent::Char { .. }
        | InputEvent::Pressure { .. }
        | InputEvent::Paste(_)
        | InputEvent::PasteGrid(_)
        | InputEvent::Resize { .. } => None,
    }
}

/// The topmost locked shape under `pos` (on screen), when it is an image and
/// no unlocked shape is there.
fn locked_image_at(editor: &Editor, pos: Vec2) -> Option<ShapeId> {
    let camera = editor.camera();
    let at = camera.screen_to_world(pos);
    let tol = camera.world_len(HIT_TOLERANCE_PX);
    let doc = editor.document();
    let mut top = None;
    for (id, shape) in doc.shapes() {
        if shape.hit(at, tol) {
            if !doc.is_locked(id) {
                return None;
            }
            top = Some((id, shape));
        }
    }
    top.filter(|(_, shape)| matches!(shape, Shape::Image { .. }))
        .map(|(id, _)| id)
}

/// Routes one [`InputEvent`] through either the adaptive tablet touch
/// interface (when `shell.enabled`) or the classic desktop toolbar, then into
/// [`Editor`] (T231, ADR-T231-1). Returns whether the view needs a redraw.
pub fn dispatch_with_shell(
    editor: &mut Editor,
    shell: &mut TabletShell,
    event: InputEvent,
    effects: &mut Vec<Effect>,
) -> bool {
    // The desktop interface has no chrome of its own, except that of a PDF
    // (T233).
    if !shell.enabled {
        if press_on_message(editor, shell, &event, effects) {
            return true;
        }
        return event_to_chooser(editor, shell, &event)
            .unwrap_or_else(|| dispatch(editor, event, effects));
    }

    image_edit::drop_stale(&mut shell.crop, editor);

    if let Some(redraw) = canvas_menu::handle(editor, shell, &event, effects) {
        return redraw;
    }

    if editor.palette().is_some() && shell.drawings.is_none() {
        return dispatch_touch_palette(editor, shell, event, effects);
    }

    shell
        .messages
        .drop_stale(editor.document_revision(), editor.page());
    if press_on_message(editor, shell, &event, effects) {
        return true;
    }

    // The chooser of a PDF covers the drawings screen and the canvas.
    if let Some(changed) = event_to_chooser(editor, shell, &event) {
        return changed;
    }

    // The window still has to reach the editor.
    if !matches!(event, InputEvent::Resize { .. })
        && let Some(screen) = &mut shell.drawings
    {
        let (changed, request) = screen.handle(&event, editor.viewport(), shell.insets);
        if request.is_some() {
            shell.drawing_asked = request;
        }
        return changed;
    }

    if !matches!(event, InputEvent::Resize { .. }) && shell.renaming.is_some() {
        return drawing_menu::handle_rename(shell, &event, editor.viewport());
    }

    if !matches!(event, InputEvent::Resize { .. }) && shell.settings_open {
        return settings::handle(editor, shell, &event);
    }
    if !matches!(event, InputEvent::Resize { .. }) && shell.gesture_guide.is_some() {
        return gesture_guide::handle(editor, shell, &event);
    }

    // The window and the view still reach the editor.
    if shell.crop.is_some()
        && !matches!(event, InputEvent::Resize { .. } | InputEvent::Scroll { .. })
    {
        let metrics = TouchMetrics::for_dpi(shell.dpi);
        return image_edit::handle(&mut shell.crop, editor, shell.insets, metrics, &event);
    }

    if !matches!(event, InputEvent::Resize { .. })
        && let Some(panel) = shell.pages.take()
    {
        return dispatch_pages(editor, shell, panel, &event, effects);
    }

    let was_open = shell.ui.popover == ActivePopover::Drawing;
    let metrics = TouchMetrics::for_dpi(shell.dpi);
    let route = tablet_ui::route(
        editor.viewport(),
        shell.insets,
        metrics,
        &mut shell.ui,
        editor,
        event,
    );
    // Opening the menu writes what waits, so *Saved* is true when shown.
    shell.save_asked |= !was_open && shell.ui.popover == ActivePopover::Drawing;
    serve_route(editor, shell, route, effects)
}

/// Does what [`tablet_ui::route`] decided for an event. Returns whether the
/// view needs a redraw.
fn serve_route(
    editor: &mut Editor,
    shell: &mut TabletShell,
    route: TabletRoute,
    effects: &mut Vec<Effect>,
) -> bool {
    match route {
        // The app pastes the newest copy after the input (ADR-T261-1).
        TabletRoute::Forward(InputEvent::KeyDown { key, mods })
            if editor.text_edit().is_none()
                && crate::core::keymap::resolve(key, mods)
                    == Some(crate::core::command::Command::Paste) =>
        {
            shell.paste_asked = true;
            true
        }
        TabletRoute::Forward(ev) => {
            let ev = crate::shell::tool_options::keep_proportions(
                ev,
                shell.ui.keep_proportions,
                editor.tool(),
            );
            shell.canvas_pressed |= matches!(
                ev,
                InputEvent::PointerDown {
                    button: PointerButton::Left,
                    ..
                }
            );
            let clears = editor.text_edit().is_none()
                && matches!(
                    ev,
                    InputEvent::KeyDown { key, mods }
                        if crate::core::keymap::resolve(key, mods)
                            == Some(crate::core::command::Command::ClearAll)
                );
            let before = editor.document_revision();
            let tapped = watch_locked_tap(editor, shell, &ev);
            let dirty = step_editor(editor, ev, effects);
            if clears {
                say_if_cleared(editor, shell, before);
            }
            if let Some(id) = tapped {
                let message = Message::image_locked(id, editor.page());
                shell.messages.show(message, Instant::now());
                return true;
            }
            dirty
        }
        TabletRoute::Apply(cmd) => apply_and_report(editor, shell, cmd, effects),
        TabletRoute::Redraw => true,
        TabletRoute::Swallow => false,
        TabletRoute::Export(request) => {
            shell.export_asked = Some(request);
            true
        }
        TabletRoute::DrawingMenu(action) => drawing_menu::choose(action, editor, shell, effects),
        TabletRoute::Insert(item) => {
            crate::shell::insert_menu::choose(item, editor, shell, effects)
        }
        TabletRoute::Smoothing(level) => {
            crate::shell::settings::Settings::of(editor, shell)
                .with(crate::shell::settings::SettingChoice::Smoothing(level))
                .apply(editor, shell);
            true
        }
        TabletRoute::OpenPages => open_pages(editor, shell, effects),
        TabletRoute::CropImage => {
            shell.crop = CropEdit::open(editor);
            true
        }
        TabletRoute::ToggleDarkPaper => toggle_dark_paper(editor),
        TabletRoute::TexInsert { text, back } => {
            shell.ime_restart = true;
            insert_tex(editor, text, back, effects)
        }
        TabletRoute::PasteClipboard => {
            shell.paste_asked = true;
            true
        }
        TabletRoute::GrabText(end) => editor.grab_text_end(end),
    }
}

/// Opens the palette panel.
pub(crate) fn open_palette(
    editor: &mut Editor,
    shell: &mut TabletShell,
    effects: &mut Vec<Effect>,
) -> bool {
    shell.palette.reset();
    let mods = Modifiers {
        shift: true,
        ctrl: true,
        alt: false,
    };
    step_editor(editor, InputEvent::KeyDown { key: Key::P, mods }, effects)
}

/// Types `text` at the caret, then moves the caret `back` places left.
fn insert_tex(editor: &mut Editor, text: &str, back: u8, effects: &mut Vec<Effect>) -> bool {
    let mut dirty = step_editor(editor, InputEvent::Paste(text.to_owned()), effects);
    for _ in 0..back {
        let left = InputEvent::KeyDown {
            key: Key::ArrowLeft,
            mods: Modifiers::NONE,
        };
        dirty |= step_editor(editor, left, effects);
    }
    dirty
}

/// Decides when to show or hide the soft keyboard, so the platform is only
/// asked on a change or a new tap (T236, ADR-T236-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ImeSync {
    /// Whether a text block was open in the last step.
    editing: bool,
}

impl ImeSync {
    /// Takes whether a text block is open and whether the canvas was
    /// `tapped`. Returns the visibility to request, if any.
    fn step(&mut self, editing: bool, tapped: bool) -> Option<bool> {
        let was_editing = std::mem::replace(&mut self.editing, editing);
        if editing {
            (!was_editing || tapped).then_some(true)
        } else {
            was_editing.then_some(false)
        }
    }
}

/// Space kept between the edited text and the TeX bar, in screen pixels.
const TEXT_LIFT_CLEARANCE_PX: f32 = 16.0;

/// The keyboard height in whole dp, rounded up; zero for odd values.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a float cast saturates and maps NaN to zero"
)]
fn ime_bottom_dp(bottom: f32) -> u16 {
    if bottom.is_finite() {
        bottom.ceil() as u16
    } else {
        0
    }
}

/// Puts the text of the copied shapes on a clipboard that is described, and
/// remembers its stamp (ADR-T261-1).
fn remember_copy<P: Platform>(platform: &mut P, editor: &Editor, shell: &mut TabletShell) {
    if platform.clip_info().is_none() {
        return;
    }
    if let Some(text) = editor.copied_text() {
        platform.set_clipboard_text(&text);
    }
    shell.ui.copied_stamp = platform.clip_info().map(|clip| clip.stamp);
}

/// Puts the text copied from an open text on the clipboard and remembers its
/// stamp (ADR-T279-1).
fn write_copied_text<P: Platform>(platform: &mut P, state: &mut InputState) {
    let shell = &mut state.tablet_shell;
    state.effects.retain(|effect| {
        let Effect::Clipboard(ClipboardOp::Write(text)) = effect else {
            return true;
        };
        platform.set_clipboard_text(text);
        shell.ui.text_stamp = platform.clip_info().map(|clip| clip.stamp);
        shell.ime_restart = true;
        false
    });
}

/// Pastes the newest copy, reading only what its description promises
/// (ADR-T261-1). Returns whether the view changed.
fn paste_newest<P: Platform>(
    platform: &mut P,
    editor: &mut Editor,
    state: &mut InputState,
) -> bool {
    const NO_TEXT: &str = "There is no text to paste";
    let clip = platform.clip_info();
    let shell = &mut state.tablet_shell;
    // Where the canvas menu asked for it (T263).
    let at = shell.paste_at.take();
    let refusal = if editor.text_edit().is_some() {
        shell.ime_restart = true;
        if clip.is_none() {
            return paste_clipboard(platform, editor, paste_event, &mut state.effects);
        }
        let text_kind = draw_sys::android::clipboard::ClipKind::Text;
        let has_text = clip.is_some_and(|clip| clip.kind == text_kind);
        let text = has_text.then(|| platform.clipboard_text()).flatten();
        if let Some(event) = paste_event(text) {
            return dispatch(editor, event, &mut state.effects);
        }
        NO_TEXT
    } else {
        match shell.ui.paste_kind_of(clip, editor) {
            PasteKind::Shapes => {
                if let Some(at) = at {
                    return editor.paste_at(at);
                }
                let paste = crate::core::command::Command::Paste;
                return apply_editor(editor, paste, &mut state.effects);
            }
            PasteKind::Text => {
                let free = free_view(editor.viewport(), shell.insets, shell.ui.dock_edge);
                let center = at.unwrap_or_else(|| editor.camera().screen_to_world(free.center()));
                let text = platform.clipboard_text().unwrap_or_default();
                if editor.insert_text(&text, center).is_some() {
                    return true;
                }
                NO_TEXT
            }
            PasteKind::Image => {
                let source = draw_sys::android::images::ImageSource::Clipboard;
                shell.image_asked = Some(source);
                shell.image_at = at;
                return true;
            }
            PasteKind::Other => "draw cannot paste this",
            PasteKind::Nothing => "Nothing to paste",
        }
    };
    shell
        .messages
        .show(Message::failed(refusal), Instant::now());
    true
}

/// Carries out what the frame's input asked of the soft keyboard: the bar's
/// paste, showing or hiding, forgetting a split composition, and moving the
/// open text above the bar (ADR-T236-1). Returns whether the view changed.
fn sync_ime<P: Platform>(platform: &mut P, editor: &mut Editor, state: &mut InputState) -> bool {
    if !state.tablet_shell.enabled {
        return false;
    }
    let mut dirty = false;
    // A copy of this frame is newer than the clip its paste looks at (T261).
    if state.effects.contains(&Effect::Copied) {
        state.effects.retain(|effect| *effect != Effect::Copied);
        remember_copy(platform, editor, &mut state.tablet_shell);
    }
    if std::mem::take(&mut state.tablet_shell.paste_asked) {
        dirty |= paste_newest(platform, editor, state);
    }
    // Asked for once, when the insert menu opens.
    let ui = &mut state.tablet_shell.ui;
    if ui.popover != ActivePopover::Insert {
        ui.clip = None;
    } else if ui.clip.is_none() {
        ui.clip = platform.clip_info();
    }
    if let Some(menu) = &mut state.tablet_shell.canvas_menu
        && menu.clip.is_none()
    {
        menu.clip = platform.clip_info();
    }
    let tapped = std::mem::take(&mut state.tablet_shell.canvas_pressed);
    let was_editing = state.ime_sync.editing;
    let renaming = state.tablet_shell.drawings.as_ref();
    let typing = editor.text_edit().is_some()
        || renaming.is_some_and(|s| s.rename.is_some())
        || state.tablet_shell.renaming.is_some();
    // With the list open only its search field takes the keyboard; an open text
    // was committed when the list opened.
    let editing = if editor.palette().is_some() {
        state.tablet_shell.palette.searching
    } else {
        state.tablet_shell.palette.searching = false;
        typing
    };
    if let Some(visible) = state.ime_sync.step(editing, tapped) {
        platform.set_ime_visible(visible);
    }
    // A tap moves the caret away from the text the keyboard composes.
    // A step of an open text changes it under the keyboard (ADR-T280-1).
    let walks = editor.text_walks();
    let walked = std::mem::replace(&mut state.text_walks, walks) != walks;
    // The next text of the keyboard replaces the selection (T282).
    let selecting = editor.text_edit().is_some_and(|e| e.selection().is_some());
    platform.set_ime_selecting(selecting);
    let selected = !std::mem::replace(&mut state.text_selecting, selecting) && selecting;
    let restart = std::mem::take(&mut state.tablet_shell.ime_restart)
        || (tapped && was_editing)
        || walked
        || selected;
    if restart && editing {
        platform.restart_ime();
    }
    if !editing {
        state.tablet_shell.ui.tex_symbols_open = false;
    }
    dirty | lift_open_text(editor, state)
}

/// Pans the open text above the TeX bar when its caret or the bar moved since
/// the last call, so a manual pan stays (ADR-T236-1).
fn lift_open_text(editor: &mut Editor, state: &mut InputState) -> bool {
    let shell = &state.tablet_shell;
    let bar = tablet_ui::layout_tex_bar(editor.viewport(), shell.insets, &shell.ui, editor);
    let (Some(bar), Some(edit), Some([_, caret])) = (bar, editor.text_edit(), editor.text_caret())
    else {
        state.lift_key = None;
        return false;
    };
    let bar_top = bar.frame.min.y;
    if state.lift_key == Some((caret, bar_top)) || editor.active_gesture().is_some() {
        return false;
    }
    state.lift_key = Some((caret, bar_top));

    let camera = editor.camera();
    let world = edit.bounds();
    let block = Aabb::from_corners(
        camera.world_to_screen(world.min),
        camera.world_to_screen(world.max),
    );
    let caret_bottom = camera.world_to_screen(caret).y;
    let lift = text_lift_px(block, caret_bottom, shell.insets.top, bar_top);
    if lift <= 0.0 {
        return false;
    }
    let from = editor.viewport() * 0.5;
    let to = from - Vec2::new(0.0, lift);
    let (button, mods) = (PointerButton::Middle, Modifiers::NONE);
    let mut dirty = false;
    for event in [
        InputEvent::PointerDown {
            pos: from,
            button,
            mods,
        },
        InputEvent::PointerMove { pos: to, mods },
        InputEvent::PointerUp {
            pos: to,
            button,
            mods,
        },
    ] {
        dirty |= step_editor(editor, event, &mut state.effects);
    }
    dirty
}

/// Screen pixels to move the view up so the text `block` ends 16 px above
/// `bar_top`. The caret stays below `safe_top` and above the bar when the
/// block is too tall. Zero when nothing is covered or an input is not finite.
fn text_lift_px(block: Aabb, caret_bottom: f32, safe_top: f32, bar_top: f32) -> f32 {
    let limit = bar_top - TEXT_LIFT_CLEARANCE_PX;
    let fits = block.height() <= limit - safe_top;
    let bottom = if fits {
        block.max.y.max(caret_bottom)
    } else {
        caret_bottom
    };
    let lift = bottom - limit;
    if lift.is_finite() && safe_top.is_finite() && caret_bottom.is_finite() {
        lift.max(0.0)
    } else {
        0.0
    }
}

/// Current overlay, camera, pixel size and cache key for one frame.
fn layer_state(
    editor: &Editor,
    viewport: Vec2,
    dpi: f32,
) -> ((u32, u32), Overlay, Camera, LayerKey) {
    let size = physical_size(viewport, dpi);
    let overlay = editor.overlay();
    let camera = *editor.camera();
    let key = LayerKey {
        revision: editor.document_revision(),
        len: editor.document().len(),
        camera,
        size,
        hidden: overlay.hidden.clone(),
        underlay: editor.helpers().grid_snap,
    };
    (size, overlay, camera, key)
}

/// Whether [`CachedFrame`] renders unchanged frames (for platforms that
/// swap unconditionally) or skips them (when `Platform::next_idle` does not
/// swap).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IdlePolicy {
    Draw,
    Skip,
}

/// The document layer: background, underlay and document shapes in a
/// multisampled render target the size of the framebuffer plus a margin,
/// resolved into a plain texture (ADR-T15-1, ADR-T24-1, ADR-T26-1). The
/// overlay is drawn on the window every frame (ADR-T24-2).
#[allow(
    clippy::struct_excessive_bools,
    reason = "one setting and three independent flags of the last frame"
)]
struct CachedFrame<G: Gpu> {
    /// The document layer.
    document: Option<G::Target>,
    /// What `document` shows.
    key: Option<LayerKey>,
    /// Where `document` lies in window pixels at the camera in `key`.
    layer: Aabb,
    /// Filter currently set on `document`'s texture.
    filter: Filter,
    /// Camera of the last frame.
    last_camera: Option<Camera>,
    /// When the camera last changed.
    changed_at: Instant,
    /// CPU time of the last full re-render (ADR-T26-3).
    last_full: Option<Duration>,
    /// Whether live preview shapes currently use feathered anti-aliasing.
    preview_aa: PreviewAa,
    /// MSAA samples per pixel for new targets.
    samples: i32,
    /// Whether every re-render logs its time (`DRAW_FRAME_TIMES`).
    timed: bool,
    /// Whether the next frame re-renders the layer in full because the
    /// glyph atlas overflowed (ADR-T32-1).
    rerender: bool,
    /// The last frame wants another one even without input.
    wake: bool,
    /// Whether this turn drew to the window, so it must be presented; what
    /// [`CachedFrame::present`] returns does not say it (ADR-T218-1).
    drawn: bool,
    /// Whether unchanged frames can skip GPU drawing (`IdlePolicy::Skip`).
    idle: IdlePolicy,
    /// The minimap's overview of the shapes (ADR-T110-1).
    overview: Option<G::Target>,
    /// What `overview` shows.
    overview_key: Option<OverviewKey>,
    /// The retained scene, when `--renderer retained` is on (T172).
    retained: Option<RetainedScene<G::Buffer>>,
    /// The badge of the last diagnostics mark (ADR-T200-1).
    badge: MarkBadge,
    /// Touch/pen hover cursor and hold-at-end confirmation pulse (T230, ADR-T230-1).
    touch_overlay: TouchOverlay,
    /// The preview textures of the drawings screen; a lost device drops them
    /// with the frame (T247).
    previews: Previews<G>,
    page_previews: PagePreviews<G>,
    /// The worker that decodes page images, with the tablet interface only
    /// (ADR-T252-1).
    images: Option<PageImages>,
}

impl<G: Gpu> CachedFrame<G> {
    /// An empty cache whose targets use `samples` per pixel; `timed` turns
    /// on the frame timer.
    fn new(samples: i32, timed: bool) -> Self {
        Self {
            document: None,
            key: None,
            layer: Aabb::from_corners(Vec2::ZERO, Vec2::ZERO),
            filter: FRAME_FILTER,
            last_camera: None,
            changed_at: Instant::now(),
            last_full: None,
            preview_aa: PreviewAa::Feathered,
            samples,
            timed,
            rerender: false,
            wake: false,
            drawn: false,
            idle: IdlePolicy::Draw,
            overview: None,
            overview_key: None,
            retained: None,
            badge: MarkBadge::default(),
            touch_overlay: TouchOverlay::default(),
            page_previews: PagePreviews::new(),
            images: None,
            previews: Previews::new(
                crate::shell::paths::state_dir().map(|dir| dir.join(drawings_screen::PREVIEWS_DIR)),
            ),
        }
    }

    /// Updates the document layer as [`plan_redraw`], [`reuse_if_slow`] and
    /// [`settle`] say,
    /// then blits it to the window and draws the overlay on top. `dirty`
    /// says whether input changed editor state; `trail` is the laser,
    /// drawn last. Returns what the frame re-rendered and its CPU time,
    /// for the flight recorder (ADR-T47-1).
    #[allow(clippy::too_many_arguments)]
    fn present(
        &mut self,
        ctx: &mut RenderCtx<G>,
        editor: &Editor,
        viewport: Vec2,
        dpi: f32,
        dirty: bool,
        trail: &[Segment],
        tablet_shell: &TabletShell,
    ) -> Option<(Redraw, Duration)> {
        self.wake = false;
        if let Some(mut scene) = self.retained.take() {
            let result = self.present_retained(
                ctx,
                editor,
                &mut scene,
                viewport,
                dpi,
                dirty,
                trail,
                tablet_shell,
            );
            self.retained = Some(scene);
            return result;
        }
        let (size, overlay, camera, key) = layer_state(editor, viewport, dpi);
        let now = Instant::now();
        if self.last_camera != Some(camera) {
            self.last_camera = Some(camera);
            self.changed_at = now;
        }
        let base = editor.document_base_revision();
        let planned = plan_redraw(self.key.as_ref(), &key, base, dirty);
        let planned = reuse_if_slow(planned, self.last_full);
        let redraw = settle(planned, now.saturating_duration_since(self.changed_at));
        let redraw = if std::mem::take(&mut self.rerender) {
            Redraw::Full
        } else {
            redraw
        };
        if self.idle == IdlePolicy::Skip
            && redraw == Redraw::None
            && self.document.is_some()
            && self.key.is_some()
        {
            return None;
        }
        let cleared = render::begin_text_frame();
        render::take_text_stats();
        let started = Instant::now();
        let from = match redraw {
            Redraw::Full => Some(0),
            Redraw::Append { from } => Some(from),
            Redraw::Moved | Redraw::Overlay | Redraw::None => None,
        };
        if let Some(from) = from {
            self.update_document_layer(
                ctx, editor, &camera, &overlay, viewport, size, dpi, redraw, from, key,
            );
        }
        // Nothing while the minimap is hidden (ADR-T110-1), unless pinned
        // from the tablet Zoom popover (T231, ADR-T231-1).
        let minimap = effective_minimap(editor, &camera, viewport, tablet_shell);
        let overview = minimap
            .as_ref()
            .and_then(|map| self.update_overview(ctx, editor, map, dpi));
        let (Some(document), Some(cached)) = (&self.document, &self.key) else {
            return None;
        };
        self.drawn = true;
        if redraw == Redraw::Moved {
            // The moved layer may not cover the window; wake again until the
            // camera settles (ADR-T26-1).
            self.wake = true;
        }
        let dest = blit_rect(&cached.camera, &camera, self.layer);
        // Always clear FBO 0 and blit the cached layer in a single pass so
        // stale triple-buffered swapchain pixels never bleed through on
        // resize/rotation while preserving the 2-submit frame budget
        // (ADR-T234-1).
        blit_layer(
            ctx,
            document,
            &mut self.filter,
            blit_filter(redraw),
            dest,
            hex_color(theme::CANVAS),
        );
        draw_overlay(
            ctx,
            editor,
            &overlay,
            viewport,
            self.preview_aa,
            tablet_shell,
            (&self.previews, &self.page_previews),
        );
        draw_touch_overlay(ctx, editor, &self.touch_overlay, started);
        draw_laser(ctx, trail);
        draw_mark_badge(ctx, self.badge.label(), viewport);
        self.draw_minimap(ctx, minimap.as_ref(), overview.as_ref(), &camera, viewport);
        if rerender_after_overflow(render::text_overflowed(), cleared) {
            // Glyphs were dropped from the layer; draw it again next frame
            // with the atlas cleared.
            self.rerender = true;
            self.wake = true;
        }
        let text = render::take_text_stats();
        if redraw == Redraw::None {
            return None;
        }
        let elapsed = started.elapsed();
        self.preview_aa = next_preview_aa(self.preview_aa, Some(elapsed));
        if self.timed {
            let shapes = editor.document().len();
            let text = (text != TextStats::default()).then_some(text);
            eprintln!("{}", frame_log_line(redraw, elapsed, text, shapes));
        }
        Some((redraw, elapsed))
    }

    /// Re-renders the cached document layer (full or append from `from`) and
    /// updates the cached frame bounds and key.
    #[allow(clippy::too_many_arguments)]
    fn update_document_layer(
        &mut self,
        ctx: &mut RenderCtx<G>,
        editor: &Editor,
        camera: &Camera,
        overlay: &Overlay,
        viewport: Vec2,
        size: (u32, u32),
        dpi: f32,
        redraw: Redraw,
        from: usize,
        key: LayerKey,
    ) {
        let margin = layer_margin(size);
        if self.key.as_ref().is_none_or(|cached| cached.size != size) {
            self.document = None;
            self.document = self.new_target(ctx, layer_size(size, margin));
            self.filter = FRAME_FILTER;
        }
        let pad = margin as f32 / sanitize_dpi(dpi);
        let extent = Vec2::new(viewport.x + 2.0 * pad, viewport.y + 2.0 * pad);
        let layer_camera = layer_camera(camera, pad);
        let rendering = Instant::now();
        if let Some(document) = &self.document {
            // The background only when the layer starts from scratch.
            let clear = (from == 0).then(|| hex_color(theme::CANVAS));
            render_into(ctx, document, extent, clear, |ctx| {
                draw_document(ctx, editor, &layer_camera, overlay, extent, from);
            });
        }
        if redraw == Redraw::Full {
            self.last_full = Some(rendering.elapsed());
        }
        self.layer = Aabb::from_corners(
            Vec2::new(-pad, -pad),
            Vec2::new(viewport.x + pad, viewport.y + pad),
        );
        self.key = Some(key);
    }

    /// The frame of `--renderer retained` (T172): the document's chunks
    /// drawn straight on the window under the camera uniform, then the
    /// overlay, the laser and the minimap. No layer, no settle, no blit.
    #[allow(clippy::too_many_arguments)]
    fn present_retained(
        &mut self,
        ctx: &mut RenderCtx<G>,
        editor: &Editor,
        scene: &mut RetainedScene<G::Buffer>,
        viewport: Vec2,
        dpi: f32,
        dirty: bool,
        trail: &[Segment],
        tablet_shell: &TabletShell,
    ) -> Option<(Redraw, Duration)> {
        // The same plan as the layer path, so a frame woken by a mouse
        // move over an unchanged document is not logged as a re-render.
        let (size, overlay, camera, key) = layer_state(editor, viewport, dpi);
        let planned = plan_redraw(
            self.key.as_ref(),
            &key,
            editor.document_base_revision(),
            dirty,
        );
        let forced = std::mem::take(&mut self.rerender);
        let redraw = if forced {
            Redraw::Full
        } else {
            match planned {
                Redraw::Append { .. } => Redraw::Full,
                other @ (Redraw::None | Redraw::Overlay | Redraw::Moved | Redraw::Full) => other,
            }
        };
        if self.idle == IdlePolicy::Skip && redraw == Redraw::None && self.key.is_some() {
            return None;
        }
        let cleared = render::begin_text_frame();
        render::take_text_stats();
        let started = Instant::now();
        let minimap = effective_minimap(editor, &camera, viewport, tablet_shell);
        let overview = minimap
            .as_ref()
            .and_then(|map| self.update_overview(ctx, editor, map, dpi));
        let revision = editor.document_revision();
        let mut draw_scene = |ctx: &mut RenderCtx<G>, cam: &Camera, port: Vec2| {
            ctx.keep_images(editor.document());
            ctx.draw_background_world(editor.background(), cam);
            ctx.draw_underlay(editor, cam, port);
            let zoom_same = scene.is_current(revision, &overlay.hidden);
            if zoom_same {
                scene.draw_cached(ctx, cam, port);
            }
            if !zoom_same || !scene.is_current(revision, &overlay.hidden) {
                // Changed document, or a zoom bucket change dropped the chunks.
                let shapes: Vec<(ShapeId, &Shape)> = editor.document().shapes().collect();
                scene.draw_revision(ctx, revision, &shapes, &overlay.hidden, cam, port);
            }
        };
        if self.key.as_ref().is_some_and(|cached| cached.size != size) {
            self.document = None;
        }
        if forced {
            let margin = layer_margin(size);
            if self.key.as_ref().is_none_or(|cached| cached.size != size) || self.document.is_none()
            {
                self.document = self.new_target(ctx, layer_size(size, margin));
                self.filter = FRAME_FILTER;
            }
            let pad = margin as f32 / sanitize_dpi(dpi);
            let extent = Vec2::new(viewport.x + 2.0 * pad, viewport.y + 2.0 * pad);
            let export_cam = layer_camera(&camera, pad);
            if let Some(document) = &self.document {
                let clear = Some(hex_color(theme::CANVAS));
                render_into(ctx, document, extent, clear, |ctx| {
                    draw_scene(ctx, &export_cam, extent);
                });
            }
        }
        self.key = Some(key);
        self.drawn = true;
        ctx.clear_window(hex_color(theme::CANVAS));
        draw_scene(ctx, &camera, viewport);
        draw_overlay(
            ctx,
            editor,
            &overlay,
            viewport,
            self.preview_aa,
            tablet_shell,
            (&self.previews, &self.page_previews),
        );
        draw_touch_overlay(ctx, editor, &self.touch_overlay, started);
        draw_laser(ctx, trail);
        draw_mark_badge(ctx, self.badge.label(), viewport);
        self.draw_minimap(ctx, minimap.as_ref(), overview.as_ref(), &camera, viewport);
        if rerender_after_overflow(render::text_overflowed(), cleared) {
            self.rerender = true;
            self.wake = true;
        }
        let text = render::take_text_stats();
        if redraw == Redraw::None {
            return None;
        }
        let elapsed = started.elapsed();
        self.preview_aa = next_preview_aa(self.preview_aa, Some(elapsed));
        if self.timed {
            let shapes = editor.document().len();
            let text = (text != TextStats::default()).then_some(text);
            eprintln!("{}", frame_log_line(redraw, elapsed, text, shapes));
        }
        Some((redraw, elapsed))
    }

    /// The window's part of the document layer, read back as RGBA rows from
    /// the top, and its size in physical pixels (ADR-T92-2).
    fn read_view(&self, ctx: &mut RenderCtx<G>) -> Result<(Vec<u8>, (u32, u32)), ExportError> {
        let (Some(document), Some(key)) = (&self.document, &self.key) else {
            return Err(ExportError::Pixels);
        };
        let texture = ctx.gpu_mut().target_texture(document);
        let bytes = ctx
            .gpu_mut()
            .read_texture(&texture)
            .map_err(|_| ExportError::Pixels)?;
        let margin = layer_margin(key.size);
        let layer = layer_size(key.size, margin);
        let rgba = export::view_pixels(&bytes, layer, key.size, margin)?;
        Ok((rgba, key.size))
    }

    /// Draws the minimap panel over the window, with the cached overview
    /// when there is one.
    fn draw_minimap(
        &self,
        ctx: &mut RenderCtx<G>,
        map: Option<&Minimap>,
        fit: Option<&Fit>,
        camera: &Camera,
        viewport: Vec2,
    ) {
        let Some(map) = map else {
            return;
        };
        let view = camera.visible_world_rect(viewport);
        let texture = self
            .overview
            .as_ref()
            .map(|target| ctx.gpu_mut().target_texture(target));
        minimap::draw_panel(ctx, map, view, texture.as_ref().zip(fit));
    }

    /// Renders the minimap's overview if the document changed since it was
    /// last rendered, and returns the map it was rendered through; `None`
    /// for an empty document. The camera is not part of its key, so
    /// panning never renders it again (ADR-T110-1).
    fn update_overview(
        &mut self,
        ctx: &mut RenderCtx<G>,
        editor: &Editor,
        map: &Minimap,
        dpi: f32,
    ) -> Option<Fit> {
        let key = OverviewKey::of(editor, map, dpi)?;
        let area = map.area();
        let image = key.image(area);
        if minimap::needs_render(self.overview_key.as_ref(), &key) {
            let resized = self
                .overview_key
                .as_ref()
                .is_none_or(|cached| cached.size != key.size);
            if resized || self.overview.is_none() {
                self.overview = self.new_target(ctx, key.size);
                if let Some(target) = &self.overview {
                    // Drawn smaller when the view leaves the content.
                    let texture = ctx.gpu_mut().target_texture(target);
                    let _ = ctx.gpu_mut().set_filter(&texture, Filter::Linear);
                }
            }
            if let Some(target) = &self.overview {
                let extent = Vec2::new(area.width(), area.height());
                let clear = Some(minimap::clear_color());
                render_into(ctx, target, extent, clear, |ctx| {
                    minimap::draw_overview(ctx, editor, &image);
                });
            }
            self.overview_key = Some(key);
        }
        Some(image)
    }

    /// A render target of `size` physical pixels with this cache's sample
    /// count.
    /// `None` if the backend cannot make it.
    fn new_target(&self, ctx: &mut RenderCtx<G>, size: (u32, u32)) -> Option<G::Target> {
        let desc = frame_target_desc(size, self.samples);
        ctx.gpu_mut().create_target(desc).ok()
    }
}

/// Clears `FBO 0` to `clear` and blits the layer `document` over `dest` (if
/// any) in a single pass, after switching its texture from `current` to
/// `wanted` (ADR-T234-1).
fn blit_layer<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    document: &G::Target,
    current: &mut Filter,
    wanted: Filter,
    dest: Option<Aabb>,
    clear: Color,
) {
    let texture = ctx.gpu_mut().target_texture(document);
    if wanted != *current {
        // The handle is the cache's own; a refusal keeps the old filter.
        if ctx.gpu_mut().set_filter(&texture, wanted).is_ok() {
            *current = wanted;
        }
    }
    let draws = if let Some(dest) = dest {
        // GL textures start at the bottom row.
        let (vertices, indices) = render::texture_quad(dest, true, [255; 4]);
        vec![Command::Draw {
            pipeline: ctx.alpha_pipeline(),
            texture: Some(texture),
            geometry: Geometry::Inline {
                vertices: vertices.to_vec(),
                indices: indices.to_vec(),
            },
        }]
    } else {
        Vec::new()
    };
    let list = render::wrap_pass::<G>(None, ctx.window(), Some(clear), draws);
    ctx.submit(&list);
}

/// Framebuffer size in physical pixels for a logical `viewport`, at least 1×1.
fn physical_size(viewport: Vec2, dpi: f32) -> (u32, u32) {
    let scale = sanitize_dpi(dpi);
    // Saturating float-to-int casts; NaN becomes 0 and is raised to 1.
    let side = |logical: f32| ((logical * scale).round() as u32).max(1);
    (side(viewport.x), side(viewport.y))
}

/// `dpi` if it is finite and positive, else 1.
fn sanitize_dpi(dpi: f32) -> f32 {
    if dpi.is_finite() && dpi > 0.0 {
        dpi
    } else {
        1.0
    }
}

/// Runs `draw` with `target` as the destination, `viewport` logical pixels
/// wide, cleared to `clear` first if given: one pass (ADR-T159-1).
fn render_into<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    target: &G::Target,
    viewport: Vec2,
    clear: Option<Color>,
    draw: impl FnOnce(&mut RenderCtx<G>),
) {
    let view = View {
        width: viewport.x,
        height: viewport.y,
    };
    ctx.render_to(target, view, clear, draw);
}

/// Draws the document layer through `camera` into a target of `viewport`
/// pixels: background, underlay and every shape the gesture in progress
/// does not hide. With `from > 0` only the shapes from that index on are
/// drawn over what the layer already holds (ADR-T24-3).
fn draw_document<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    editor: &Editor,
    camera: &Camera,
    overlay: &Overlay,
    viewport: Vec2,
    from: usize,
) {
    if from == 0 {
        ctx.keep_images(editor.document());
        ctx.draw_background(editor.background(), camera);
        ctx.draw_underlay(editor, camera, viewport);
    }
    let hidden: HashSet<ShapeId> = overlay.hidden.iter().copied().collect();
    let shapes = editor
        .document()
        .shapes()
        .skip(from)
        .filter(|(id, _)| !hidden.contains(id))
        .map(|(_, shape)| shape);
    ctx.draw_shapes(shapes, camera, viewport);
}

/// Resolves the active minimap, including the tablet Zoom popover's
/// shell-pinned minimap toggle (T231, ADR-T231-1).
fn effective_minimap(
    editor: &Editor,
    camera: &Camera,
    viewport: Vec2,
    tablet_shell: &TabletShell,
) -> Option<Minimap> {
    editor.minimap().or_else(|| {
        (tablet_shell.enabled && tablet_shell.ui.minimap_pinned)
            .then(|| {
                let view = camera.visible_world_rect(viewport);
                let content = crate::core::minimap::content_bounds(editor.document());
                Minimap::new(viewport, content, view)
            })
            .flatten()
    })
}

/// Draws the tablet interface: the drawings screen or the dock, then the
/// message and the palette over it.
fn draw_tablet_chrome<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    editor: &Editor,
    viewport: Vec2,
    tablet_shell: &TabletShell,
    previews: &Previews<G>,
    page_previews: &PagePreviews<G>,
) {
    if let PdfFlow::Choosing(chooser) = &tablet_shell.pdf {
        pdf_chooser::draw(ctx, chooser, &previews.pdf, editor, tablet_shell.insets);
    } else if let Some(screen) = &tablet_shell.drawings {
        drawings_screen::draw(
            ctx,
            screen,
            previews,
            viewport,
            tablet_shell.insets,
            std::time::SystemTime::now(),
        );
    } else {
        if let Some(edit) = &tablet_shell.crop {
            image_edit::draw(ctx, edit, editor, viewport, tablet_shell.insets);
        } else {
            tablet_ui::draw(
                ctx,
                editor,
                viewport,
                tablet_shell.insets,
                TouchMetrics::for_dpi(tablet_shell.dpi),
                &tablet_shell.ui,
                &tablet_shell.open_drawing,
            );
        }
        if let Some(panel) = &tablet_shell.pages {
            pages_panel::draw(
                ctx,
                panel,
                editor,
                page_previews,
                viewport,
                tablet_shell.insets,
                tablet_shell.ui.handedness,
            );
        }
    }
    draw_message(ctx, editor, viewport, tablet_shell);
    if let Some(palette) = editor.palette() {
        command_palette::draw_touch(
            ctx,
            palette,
            viewport,
            command_palette::above_keyboard(tablet_shell.insets, tablet_shell.ui.ime_bottom_dp),
            &tablet_shell.palette,
        );
    }
    if tablet_shell.settings_open {
        let panel = settings::layout(viewport, tablet_shell.insets);
        let values = settings::Settings::of(editor, tablet_shell);
        settings::draw(ctx, &panel, values);
    }
    if let Some(guide) = tablet_shell.gesture_guide {
        let facts = GuideFacts::of(editor, tablet_shell);
        let panel = gesture_guide::layout(viewport, tablet_shell.insets, facts, guide.scroll);
        gesture_guide::draw(ctx, &panel);
    }
    if let Some(field) = &tablet_shell.renaming {
        let panel = drawings_screen::rename_layout(viewport, tablet_shell.insets);
        drawings_screen::draw_rename(ctx, &panel, field);
    }
    if let Some(menu) = &tablet_shell.canvas_menu {
        let safe = tablet_ui::safe_rect(viewport, tablet_shell.insets);
        let paste = tablet_shell.ui.paste_kind_of(menu.clip, editor);
        canvas_menu::draw(ctx, menu, safe, paste);
    }
}

/// Draws the message, if there is one.
fn draw_message<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    editor: &Editor,
    viewport: Vec2,
    tablet_shell: &TabletShell,
) {
    if let Some(message) = tablet_shell.messages.message() {
        let layout = tablet_ui::layout_message(
            viewport,
            tablet_shell.insets,
            &tablet_shell.ui,
            editor,
            message,
        );
        tablet_ui::draw_message(ctx, &layout, message);
    }
}

/// Draws what lies above the document: gesture overlay, guides, selection,
/// marquee and toolbar.
fn draw_overlay<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    editor: &Editor,
    overlay: &Overlay,
    viewport: Vec2,
    preview_aa: PreviewAa,
    tablet_shell: &TabletShell,
    (previews, page_previews): (&Previews<G>, &PagePreviews<G>),
) {
    let camera = editor.camera();
    // The open text block shows its source, formulas untypeset (ADR-T30-1).
    let editing = editor.text_edit().map(TextEdit::shape);
    // Text on a filled shape or cell takes the background colour (ADR-T31-1).
    let on_fill = editor
        .text_edit()
        .and_then(TextEdit::host)
        .is_some_and(|host| host.filled);
    for shape in &overlay.shapes {
        if editing.as_ref() == Some(shape) {
            if let Some(edit) = editor.text_edit() {
                ctx.draw_text_selection(&edit.selection_bands(), camera, on_fill);
            }
            ctx.draw_source_preview(shape, camera, on_fill);
        } else if preview_aa == PreviewAa::Feathered {
            ctx.draw_feathered_preview(shape, camera);
        } else {
            ctx.draw_preview(shape, camera);
        }
    }
    ctx.draw_guides(&overlay.guides, camera);
    if let Some(edit) = editor.text_edit() {
        // The block being edited is outlined; its caret does not blink, so
        // the loop stays asleep (ADR-T29-2).
        ctx.draw_selection(edit.bounds(), camera);
        let [top, bottom] = edit.caret_line().map(|p| camera.world_to_screen(p));
        let color = if on_fill {
            hex_color(theme::TEXT_ON_FILL)
        } else {
            rgba_color(palette(edit.style.color))
        };
        let mut batch = Batch::new(CtxSink::new(ctx));
        batch.line(top, bottom, CARET_WIDTH_PX, color);
        batch.finish();
    }
    // The crop draws its own outline and handles.
    if editor.active_gesture().is_none()
        && tablet_shell.crop.is_none()
        && let Some(bounds) = editor.selection_bounds()
    {
        ctx.draw_selection(bounds, camera);
        if let Some(handles) = editor.selection_handles() {
            ctx.draw_selection_handles(&handles);
        }
    }
    if let Some(marquee) = overlay.marquee {
        let rect = Aabb::from_corners(
            camera.world_to_screen(marquee.min),
            camera.world_to_screen(marquee.max),
        );
        let fill = hex_color_alpha(theme::MARQUEE_FILL, theme::MARQUEE_FILL_ALPHA);
        let mut batch = Batch::new(CtxSink::new(ctx));
        batch.rect(rect, fill);
        ui_shapes::push_ring(
            &mut batch,
            rect,
            0.0,
            1.0,
            hex_color(theme::MARQUEE_OUTLINE),
        );
        batch.finish();
    }
    if tablet_shell.enabled {
        draw_tablet_chrome(ctx, editor, viewport, tablet_shell, previews, page_previews);
    } else {
        if let PdfFlow::Choosing(chooser) = &tablet_shell.pdf {
            pdf_chooser::draw(ctx, chooser, &previews.pdf, editor, tablet_shell.insets);
        } else {
            if editor.toolbar_visible() {
                toolbar::draw(ctx, editor, viewport);
            }
            if let Some(palette) = editor.palette() {
                command_palette::draw(ctx, palette, viewport);
            }
        }
        draw_message(ctx, editor, viewport, tablet_shell);
    }
    if let Some(sheet) = editor.sheet() {
        sheet::draw(ctx, sheet, viewport);
    }
}

/// Duration of the hold-at-end shape recognition confirmation pulse (T230, G4).
pub const SHAPE_PULSE_DURATION: Duration = Duration::from_millis(280);

/// Minimum logical radius of the stylus hover cursor ring in logical pixels (T230, P4).
const HOVER_MIN_RADIUS_PX: f32 = 3.0;

/// Stroke width of the stylus hover cursor ring in logical pixels (T230, P4).
const HOVER_RING_STROKE_PX: f32 = 1.5;

/// Opacity of the ring of the eraser (T230, T267).
const ERASER_RING_ALPHA: u8 = 0xb8;

/// Opacity of the area of the eraser while it erases (T267).
const ERASER_FILL_ALPHA: u8 = 0x26;

/// Visual metrics for the stylus hover cursor overlay ring (T230, P4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoverCursorRing {
    /// Center position in logical pixels.
    pub center: Vec2,
    /// Outer radius in logical pixels.
    pub radius: f32,
    /// Ring stroke width in logical pixels.
    pub stroke_width: f32,
    /// Ring colour (tinted by active palette colour or eraser cue).
    pub color: Color,
}

/// Active fading pulse shown after hold-at-end shape recognition snaps (T230, G4).
#[derive(Debug, Clone, Copy, PartialEq)]
struct ShapeRecognizedPulse {
    pos: Vec2,
    started_at: Instant,
}

/// Transient touch/pen overlay state drawn above the canvas (T230, ADR-T230-1).
#[derive(Debug, Clone, Default)]
pub struct TouchOverlay {
    hover: Option<HoverCursor>,
    eraser: Option<EraserArea>,
    pulse: Option<ShapeRecognizedPulse>,
}

impl TouchOverlay {
    /// Updates or clears the active stylus hover cursor (P4).
    pub fn set_hover(&mut self, cursor: Option<HoverCursor>) {
        self.hover = cursor;
    }

    /// Returns the active stylus hover cursor, if any (P4).
    #[must_use]
    pub fn hover(&self) -> Option<HoverCursor> {
        self.hover
    }

    /// Updates or clears the circle of the eraser. Returns whether it changed
    /// (T267, ADR-T267-1).
    pub fn set_eraser(&mut self, area: Option<EraserArea>) -> bool {
        let changed = self.eraser != area;
        self.eraser = area;
        changed
    }

    /// Starts a fading confirmation pulse at logical `pos` (G4).
    pub fn trigger_pulse(&mut self, pos: Vec2, now: Instant) {
        if pos.x.is_finite() && pos.y.is_finite() {
            self.pulse = Some(ShapeRecognizedPulse {
                pos,
                started_at: now,
            });
        }
    }

    /// Returns the normalized progress (`0.0..=1.0`) of an active confirmation
    /// pulse at `now`, or `None` once expired (G4).
    #[must_use]
    pub fn pulse_progress(&self, now: Instant) -> Option<f32> {
        let pulse = self.pulse?;
        let elapsed = now.saturating_duration_since(pulse.started_at);
        if elapsed >= SHAPE_PULSE_DURATION {
            return None;
        }
        let total = SHAPE_PULSE_DURATION.as_secs_f32();
        Some((elapsed.as_secs_f32() / total).clamp(0.0, 1.0))
    }

    /// Returns the logical position of the active confirmation pulse, if any (G4).
    #[must_use]
    pub fn pulse_pos(&self) -> Option<Vec2> {
        self.pulse.map(|p| p.pos)
    }

    /// Returns whether the touch overlay has an active animation requiring redraw.
    #[must_use]
    pub fn is_animating(&self, now: Instant) -> bool {
        self.pulse_progress(now).is_some()
    }
}

/// Computes the visual metrics of the stylus hover cursor ring from the active
/// editor tool and stroke width (T230, P4).
#[must_use]
pub fn hover_cursor_ring_metrics(editor: &Editor, cursor: HoverCursor) -> HoverCursorRing {
    let is_eraser = cursor.eraser || editor.tool() == Tool::Eraser;
    let radius = if is_eraser {
        ERASER_TOLERANCE_PX
    } else {
        (editor.style().width_px * 0.5).max(HOVER_MIN_RADIUS_PX)
    };
    let color = if is_eraser {
        hex_color_alpha(theme::RED, ERASER_RING_ALPHA)
    } else {
        let base = rgba_color(palette(editor.style().color));
        Color::rgba(base.r, base.g, base.b, 0.7)
    };
    HoverCursorRing {
        center: cursor.pos,
        radius,
        stroke_width: HOVER_RING_STROKE_PX,
        color,
    }
}

/// Draws the touch/pen hover cursor ring and hold-at-end confirmation pulse in
/// the overlay pass (T230, ADR-T230-1).
pub fn draw_touch_overlay<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    editor: &Editor,
    overlay: &TouchOverlay,
    now: Instant,
) {
    let eraser = overlay.eraser;
    // The circle of the eraser takes the place of the hover ring.
    let hover = overlay.hover().filter(|_| eraser.is_none());
    let pulse = overlay.pulse_pos().zip(overlay.pulse_progress(now));
    if hover.is_none() && eraser.is_none() && pulse.is_none() {
        return;
    }
    let mut batch = Batch::new(CtxSink::new(ctx));
    if let Some(area) = eraser {
        if area.erasing {
            let fill = hex_color_alpha(theme::RED, ERASER_FILL_ALPHA);
            ui_shapes::push_circle(&mut batch, area.center, area.radius, fill);
        }
        let color = hex_color_alpha(theme::RED, ERASER_RING_ALPHA);
        ui_shapes::push_circle_ring(
            &mut batch,
            area.center,
            area.radius,
            HOVER_RING_STROKE_PX,
            color,
        );
    }
    if let Some(cursor) = hover {
        let ring = hover_cursor_ring_metrics(editor, cursor);
        if ring.center.x.is_finite()
            && ring.center.y.is_finite()
            && ring.radius.is_finite()
            && ring.radius > 0.0
        {
            let rect = Aabb::from_corners(
                ring.center - Vec2::new(ring.radius, ring.radius),
                ring.center + Vec2::new(ring.radius, ring.radius),
            );
            ui_shapes::push_ring(&mut batch, rect, ring.radius, ring.stroke_width, ring.color);
        }
    }
    if let Some((pos, progress)) = pulse
        && pos.x.is_finite()
        && pos.y.is_finite()
    {
        let radius = 10.0 + progress * 14.0;
        let alpha = (1.0 - progress).clamp(0.0, 1.0) * 0.85;
        let base = rgba_color(palette(editor.style().color));
        let color = Color::rgba(base.r, base.g, base.b, alpha);
        let rect = Aabb::from_corners(
            pos - Vec2::new(radius, radius),
            pos + Vec2::new(radius, radius),
        );
        ui_shapes::push_ring(&mut batch, rect, radius, 2.0, color);
    }
    batch.finish();
}

/// Returns whether the editor's active stroke preview currently matches a
/// geometric shape under `core::recognize::recognize` (T230, G4).
#[must_use]
pub fn is_preview_recognizable(editor: &Editor) -> bool {
    editor
        .preview()
        .as_ref()
        .and_then(recognize::recognize)
        .is_some()
}

/// Dispatches [`TouchAction`] items produced by [`crate::shell::touch::TouchRouter`]
/// into [`Editor`] and [`TouchOverlay`] (T230, ADR-T230-1).
pub fn dispatch_touch_actions(
    editor: &mut Editor,
    actions: &[TouchAction],
    overlay: &mut TouchOverlay,
    now: Instant,
) {
    for action in actions {
        match action {
            TouchAction::Input(ev) => {
                editor.handle(ev.clone());
            }
            TouchAction::Command(cmd) => {
                editor.apply(*cmd);
            }
            // Notices are result messages, said by the app (T241). The replayed
            // gestures hold no finger still, so none opens the menu (T263).
            TouchAction::Notice(_) | TouchAction::OpenCanvasMenu { .. } => {}
            TouchAction::ShapeRecognizedFeedback { pos } => {
                overlay.trigger_pulse(*pos, now);
            }
        }
    }
}

/// The laser pointer with its clock and the trail to draw this frame
/// (ADR-T106-1).
struct LaserLayer {
    /// Start of the laser's time line.
    clock: Instant,
    /// Held key and trail.
    laser: Laser,
    /// This frame's pieces, reused every frame.
    trail: Vec<Segment>,
}

impl LaserLayer {
    /// Not held, no trail, time starting now.
    fn new() -> Self {
        Self {
            clock: Instant::now(),
            laser: Laser::new(),
            trail: Vec::new(),
        }
    }

    /// Seconds since [`Self::new`].
    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    /// Hands `event` to the laser before anything else sees it. Returns
    /// whether the laser used it, so the toolbar, the editor and the
    /// autosave must not see it.
    fn consumes(&mut self, event: &InputEvent, editor: &Editor) -> bool {
        let now = self.now();
        self.laser.route(event, EditorState::of(editor), now) == Routed::Consumed
    }

    /// Drops faded points and collects the pieces to draw. Asks for
    /// another frame while points are fading, so idle returns to 0 % once
    /// they are gone. Returns whether the overlay must be redrawn.
    fn tick(&mut self) -> bool {
        let now = self.now();
        let redraw = self.laser.tick(now);
        self.trail.clear();
        self.trail.extend(self.laser.segments(now));
        redraw
    }

    /// Whether points are still fading: the loop asks for another frame, so
    /// idle returns to 0 % once they are gone.
    fn fading(&self) -> bool {
        self.laser.is_fading()
    }
}

/// Draws the laser trail in window pixels, over everything: each piece a
/// line [`laser::WIDTH_PX`] wide with a round end, in [`theme::RED`] at
/// its opacity (ADR-T106-2).
fn draw_laser<G: Gpu>(ctx: &mut RenderCtx<G>, trail: &[Segment]) {
    let radius = laser::WIDTH_PX / 2.0;
    let mut batch = Batch::new(CtxSink::new(ctx));
    for segment in trail.iter().filter(|s| s.alpha > 0.0) {
        let color = hex_color_alpha(theme::RED, alpha_byte(segment.alpha));
        let (from, to) = (segment.from, segment.to);
        if from != to {
            batch.line(from, to, laser::WIDTH_PX, color);
        }
        batch.disc(to, radius, color);
    }
    batch.finish();
}

/// Text size of the mark badge, in logical pixels.
const BADGE_TEXT_PX: u16 = 15;

/// Padding around the badge's text, in logical pixels.
const BADGE_PAD_PX: f32 = 8.0;

/// Gap between the badge and the top of the window, in logical pixels.
const BADGE_TOP_PX: f32 = 12.0;

/// Draws the mark badge `label`, if any, centred at the top of a window
/// of `viewport` logical pixels (ADR-T200-1).
fn draw_mark_badge<G: Gpu>(ctx: &mut RenderCtx<G>, label: Option<&str>, viewport: Vec2) {
    let Some(label) = label else {
        return;
    };
    let size = ui_text::measure(label, BADGE_TEXT_PX);
    let width = size.width + 2.0 * BADGE_PAD_PX;
    let height = size.height + 2.0 * BADGE_PAD_PX;
    let left = ((viewport.x - width) / 2.0).max(0.0);
    let rect = Aabb::from_corners(
        Vec2::new(left, BADGE_TOP_PX),
        Vec2::new(left + width, BADGE_TOP_PX + height),
    );
    ui_shapes::fill(
        ctx,
        rect,
        BADGE_PAD_PX,
        hex_color_alpha(theme::MENU_ISLAND, theme::MENU_PANEL_ALPHA),
    );
    ui_shapes::ring(
        ctx,
        rect,
        BADGE_PAD_PX,
        1.0,
        hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA),
    );
    ctx.draw_menu_label(
        label,
        left + BADGE_PAD_PX,
        BADGE_TOP_PX + BADGE_PAD_PX + size.offset_y,
        BADGE_TEXT_PX,
        hex_color(theme::TOOLBAR_TEXT),
    );
}

/// An opacity in `[0, 1]` as a byte; out-of-range or NaN values clamp.
fn alpha_byte(alpha: f32) -> u8 {
    // Saturating cast after the clamp; NaN becomes 0.
    (alpha.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_faces_share_the_advance() {
        // Arrange: the regular face's advance, 600/1000 em.
        let Ok(regular) = ttf_parser::Face::parse(TEXT_FONT, 0) else {
            panic!("the regular face parses");
        };
        let Some(advance) = regular
            .glyph_index('a')
            .and_then(|a| regular.glyph_hor_advance(a))
        else {
            panic!("the regular face has `a`");
        };
        assert_eq!(
            u32::from(advance) * 1000,
            600 * u32::from(regular.units_per_em())
        );
        let faces = [
            ("bold", TEXT_BOLD_FONT),
            ("italic", TEXT_ITALIC_FONT),
            ("bold italic", TEXT_BOLD_ITALIC_FONT),
        ];
        for (name, bytes) in faces {
            // Act
            let Ok(face) = ttf_parser::Face::parse(bytes, 0) else {
                panic!("the {name} face parses");
            };

            // Assert: same em, every shared character as wide as in the
            // regular face (zero-width format characters stay zero), same
            // letters.
            assert_eq!(face.units_per_em(), regular.units_per_em(), "{name}");
            let mut shared = 0_u32;
            for ch in (0..=0x2_FFFF).filter_map(char::from_u32) {
                let width = |f: &ttf_parser::Face<'_>| {
                    f.glyph_index(ch).and_then(|g| f.glyph_hor_advance(g))
                };
                let (Some(want), Some(got)) = (width(&regular), width(&face)) else {
                    continue;
                };
                assert_eq!(got, want, "{name} {ch:?}");
                shared += 1;
            }
            assert!(shared > 1000, "{name} shares only {shared} characters");
            for ch in ['a', 'Z', '0', '*', '`', '~', 'é', 'β'] {
                assert!(
                    regular.glyph_index(ch).is_none() || face.glyph_index(ch).is_some(),
                    "{name} lacks {ch:?}"
                );
            }
        }
    }

    #[test]
    fn open_file_argument_reports_a_missing_folder() {
        // Arrange: the folder of the file does not exist.
        let path = std::env::temp_dir()
            .join(format!("draw-app-{}-no-folder", std::process::id()))
            .join("no/such/x.draw");
        let mut editor = Editor::new();
        let mut reported: Vec<(Level, String)> = Vec::new();

        // Act
        let target = open_file_argument(&mut editor, &path, &mut |level, message| {
            reported.push((level, message.to_owned()));
        });

        // Assert: the window still opens on a blank canvas, the problem is
        // told, and nothing is created.
        assert_eq!(target, Some(path.clone()));
        assert!(
            reported
                .iter()
                .any(|(level, message)| *level == Level::Error && message.contains("x.draw")),
            "{reported:?}"
        );
        assert!(!path.exists());
    }

    #[test]
    fn open_file_argument_reports_nothing_for_an_empty_file() {
        // Arrange
        let dir = std::env::temp_dir().join(format!("draw-app-{}-empty", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap_or_else(|err| panic!("{err}"));
        let path = dir.join("e.draw");
        std::fs::write(&path, "").unwrap_or_else(|err| panic!("{err}"));
        let mut editor = Editor::new();
        let mut reported: Vec<(Level, String)> = Vec::new();

        // Act
        let target = open_file_argument(&mut editor, &path, &mut |level, message| {
            reported.push((level, message.to_owned()));
        });

        // Assert
        assert_eq!(target, Some(path));
        assert!(reported.iter().all(|(level, _)| *level != Level::Error));
    }

    #[test]
    fn view_wanted_arms_on_copy_view() {
        // Arrange
        let none = ViewWanted::default();

        // Act
        let copy = view_wanted(none, &[Effect::CopyView], true);
        let both = view_wanted(copy, &[Effect::ExportPng], true);
        let kept = view_wanted(both, &[], true);

        // Assert: requests stay until served, and ExportPng still arms.
        assert_eq!(
            copy,
            ViewWanted {
                file: false,
                clipboard: true
            }
        );
        assert_eq!(
            both,
            ViewWanted {
                file: true,
                clipboard: true
            }
        );
        assert_eq!(kept, both);
        assert!(kept.any());
        assert!(!none.any());
        assert_eq!(view_wanted(none, &[Effect::Save], true), none);
    }

    #[test]
    fn view_wanted_drops_requests_that_may_not_export() {
        // Arrange
        let both = ViewWanted {
            file: true,
            clipboard: true,
        };

        // Act
        let dropped = view_wanted(both, &[Effect::CopyView, Effect::ExportPng], false);

        // Assert
        assert_eq!(dropped, ViewWanted::default());
    }
    use crate::core::camera::{ZOOM_MAX, ZOOM_MIN};
    use crate::core::geom::approx_eq;
    #[cfg(target_os = "linux")]
    use draw_sys::signal;
    use proptest::prelude::*;

    #[test]
    fn alpha_byte_scales_and_clamps() {
        assert_eq!(alpha_byte(0.0), 0);
        assert_eq!(alpha_byte(0.5), 128);
        assert_eq!(alpha_byte(1.0), 255);
        assert_eq!(alpha_byte(-1.0), 0);
        assert_eq!(alpha_byte(2.0), 255);
        assert_eq!(alpha_byte(f32::NAN), 0);
    }

    #[test]
    fn app_names_no_window_clipboard_pen_or_loop_function() {
        // Arrange: the source above the tests; a call through the platform
        // has a `.` before the name.
        let source = include_str!("app.rs");
        let code = source.split("#[cfg(test)]").next().unwrap_or(source);
        let names = [
            "screen_width",
            "screen_height",
            "screen_dpi_scale",
            "clipboard_get",
            "clipboard_set",
            "schedule_update",
            "next_frame",
            "take_samples",
            "repeat_all_miniquad_input",
            "register_input_subscriber",
        ];

        // Act
        let direct: Vec<&str> = names
            .into_iter()
            .filter(|name| {
                code.match_indices(name)
                    .any(|(at, _)| !code[..at].ends_with('.'))
            })
            .collect();

        // Assert
        assert_eq!(direct, Vec::<&str>::new());
    }

    #[test]
    fn frames_over_the_recording_platform_resize_and_dispatch_input() {
        use crate::shell::recording::{PlatformCall, RecordingPlatform};
        use draw_sys::platform::{RawKey, RawMods, WindowMetrics};
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        // Arrange
        let metrics = WindowMetrics {
            width: 640.0,
            height: 480.0,
            scale: 1.0,
        };
        let mut platform = RecordingPlatform::new(metrics);
        platform.queue(RawEvent::Key {
            key: RawKey::Letter('R'),
            mods: RawMods::default(),
            down: true,
            repeat: false,
        });
        let mut editor = Editor::new();
        let mut collector = Collector::new();
        let mut laser = LaserLayer::new();
        let mut state = InputState::default();

        // Act: three frames; the key arrives in the first only.
        for _ in 0..3 {
            let _ = gather_input(
                &mut platform,
                &mut collector,
                &mut editor,
                &mut state,
                &mut laser,
            );
            let mut next = pin!(platform.next_frame());
            let mut cx = Context::from_waker(Waker::noop());
            assert_eq!(next.as_mut().poll(&mut cx), Poll::Ready(()));
        }

        // Assert
        assert_eq!(editor.tool(), Tool::Rect);
        assert!(editor.viewport().approx_eq(Vec2::new(640.0, 480.0), 0.5));
        let calls = platform.take_calls();
        let frames = calls
            .iter()
            .filter(|call| **call == PlatformCall::NextFrame)
            .count();
        let windows = calls
            .iter()
            .filter(|call| **call == PlatformCall::Window)
            .count();
        assert_eq!((frames, windows), (3, 3));
    }

    /// A platform that ends the loop: after `left` frames its `next_frame`
    /// never completes, so the loop's future stays pending.
    struct StopAfter {
        inner: crate::shell::recording::RecordingPlatform,
        left: usize,
        frames: std::rc::Rc<std::cell::Cell<usize>>,
    }

    impl Platform for StopAfter {
        fn poll(&mut self, out: &mut Vec<RawEvent>) {
            self.inner.poll(out);
        }
        fn window(&mut self) -> WindowMetrics {
            self.inner.window()
        }
        fn clipboard_text(&mut self) -> Option<String> {
            self.inner.clipboard_text()
        }
        fn set_clipboard_text(&mut self, text: &str) {
            self.inner.set_clipboard_text(text);
        }
        fn set_clipboard_png(&mut self, png: &[u8]) {
            self.inner.set_clipboard_png(png);
        }
        fn schedule_update(&mut self) {
            self.inner.schedule_update();
        }
        fn skips_idle_swap(&self) -> bool {
            self.inner.skips_idle_swap()
        }
        fn paused(&self) -> bool {
            self.inner.paused()
        }
        fn next_frame(&mut self) -> impl std::future::Future<Output = ()> {
            let stop = self.left == 0;
            self.left = self.left.saturating_sub(1);
            if !stop {
                self.frames.set(self.frames.get() + 1);
            }
            async move {
                if stop {
                    std::future::pending::<()>().await;
                }
            }
        }
        fn next_idle(&mut self) -> impl std::future::Future<Output = ()> {
            self.next_frame()
        }
    }

    #[test]
    fn run_over_recording_platform_and_gpu_draws_frames() {
        use crate::shell::recording::{RecordingGpu, RecordingPlatform};
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        // Arrange
        let metrics = WindowMetrics {
            width: 640.0,
            height: 480.0,
            scale: 1.0,
        };
        let frames = std::rc::Rc::new(std::cell::Cell::new(0));
        let mut inner = RecordingPlatform::new(metrics);
        inner.queue(RawEvent::Key {
            key: draw_sys::platform::RawKey::Tab,
            mods: draw_sys::platform::RawMods::default(),
            down: true,
            repeat: false,
        });
        let platform = StopAfter {
            inner,
            left: 3,
            frames: std::rc::Rc::clone(&frames),
        };
        let backend = Backend::X11;
        let tablet = tablet::detect(crate::shell::options::TabletMode::Off);

        // Act
        let mut run = pin!(run(
            platform,
            RecordingGpu::default(),
            Options::default(),
            backend,
            tablet
        ));
        let mut cx = Context::from_waker(Waker::noop());
        let polled = run.as_mut().poll(&mut cx);

        // Assert
        assert_eq!(polled, Poll::Pending);
        assert_eq!(frames.get(), 3);
    }

    #[test]
    fn no_redraw_without_input() {
        use crate::shell::recording::{GpuCall, RecordingGpu, RecordingPlatform};
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        // Arrange: one initial frame with Tab, then 4 idle frames with no input.
        let metrics = WindowMetrics {
            width: 640.0,
            height: 480.0,
            scale: 1.0,
        };
        let frames = std::rc::Rc::new(std::cell::Cell::new(0));
        let mut inner = RecordingPlatform::new(metrics);
        inner.set_skips_idle_swap(true);
        inner.queue(RawEvent::Key {
            key: draw_sys::platform::RawKey::Tab,
            mods: draw_sys::platform::RawMods::default(),
            down: true,
            repeat: false,
        });
        let gpu = RecordingGpu::default();
        let calls_gpu = gpu.calls_handle();
        let platform = StopAfter {
            inner,
            left: 5,
            frames: std::rc::Rc::clone(&frames),
        };

        // Act
        let mut run = pin!(run(
            platform,
            gpu,
            Options::default(),
            Backend::X11,
            tablet::detect(crate::shell::options::TabletMode::Off)
        ));
        let mut cx = Context::from_waker(Waker::noop());
        assert_eq!(run.as_mut().poll(&mut cx), Poll::Pending);

        // Assert: only the first frame submits GPU commands (layer target +
        // window blit = 2 submits); frames 2..5 emit zero GPU submits.
        let submits = calls_gpu
            .borrow()
            .iter()
            .filter(|call| matches!(call, GpuCall::Submit { .. }))
            .count();
        assert_eq!(submits, 2);
        assert_eq!(frames.get(), 5);
    }

    #[test]
    fn device_lost_rebuilds_the_gpu_caches() {
        use crate::shell::recording::{GpuCall, RecordingGpu, RecordingPlatform};
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        // Arrange: as `no_redraw_without_input`, but the first frame's
        // second submit loses the device (ADR-T189-2).
        let metrics = WindowMetrics {
            width: 640.0,
            height: 480.0,
            scale: 1.0,
        };
        let frames = std::rc::Rc::new(std::cell::Cell::new(0));
        let mut inner = RecordingPlatform::new(metrics);
        inner.set_skips_idle_swap(true);
        inner.queue(RawEvent::Key {
            key: draw_sys::platform::RawKey::Tab,
            mods: draw_sys::platform::RawMods::default(),
            down: true,
            repeat: false,
        });
        let mut gpu = RecordingGpu::default();
        gpu.lose_device_at_submit(2);
        let calls_gpu = gpu.calls_handle();
        let platform = StopAfter {
            inner,
            left: 5,
            frames: std::rc::Rc::clone(&frames),
        };

        // Act
        let mut run = pin!(run(
            platform,
            gpu,
            Options::default(),
            Backend::X11,
            tablet::detect(crate::shell::options::TabletMode::Off)
        ));
        let mut cx = Context::from_waker(Waker::noop());
        assert_eq!(run.as_mut().poll(&mut cx), Poll::Pending);

        // Assert: after the lost submit the layer target is made again and
        // the next frame draws it and the window, with no input.
        let calls = calls_gpu.borrow();
        let lost_at = calls
            .iter()
            .enumerate()
            .filter(|(_, call)| matches!(call, GpuCall::Submit { .. }))
            .nth(1)
            .map_or(calls.len(), |(at, _)| at);
        let (before, after) = calls.split_at((lost_at + 1).min(calls.len()));
        let targets = |calls: &[GpuCall]| {
            calls
                .iter()
                .filter(|call| matches!(call, GpuCall::CreateTarget { .. }))
                .count()
        };
        let submits_after = after
            .iter()
            .filter(|call| matches!(call, GpuCall::Submit { .. }))
            .count();
        assert!(targets(before) > 0);
        assert_eq!(targets(after), targets(before));
        assert_eq!(submits_after, 2);
        assert_eq!(frames.get(), 5);
    }

    /// A platform that hands out one batch of events per frame and notes,
    /// at the end of each frame, how many GPU calls were made so far. The
    /// loop stays pending once the batches are used up.
    struct PerFrame {
        inner: crate::shell::recording::RecordingPlatform,
        batches: std::collections::VecDeque<Vec<RawEvent>>,
        gpu_calls: std::rc::Rc<std::cell::RefCell<Vec<crate::shell::recording::GpuCall>>>,
        ends: std::rc::Rc<std::cell::RefCell<Vec<usize>>>,
    }

    impl Platform for PerFrame {
        fn poll(&mut self, out: &mut Vec<RawEvent>) {
            self.inner.poll(out);
        }
        fn window(&mut self) -> WindowMetrics {
            self.inner.window()
        }
        fn clipboard_text(&mut self) -> Option<String> {
            self.inner.clipboard_text()
        }
        fn set_clipboard_text(&mut self, text: &str) {
            self.inner.set_clipboard_text(text);
        }
        fn set_clipboard_png(&mut self, png: &[u8]) {
            self.inner.set_clipboard_png(png);
        }
        fn schedule_update(&mut self) {
            self.inner.schedule_update();
        }
        fn skips_idle_swap(&self) -> bool {
            self.inner.skips_idle_swap()
        }
        fn paused(&self) -> bool {
            self.inner.paused()
        }
        fn next_frame(&mut self) -> impl std::future::Future<Output = ()> {
            self.ends.borrow_mut().push(self.gpu_calls.borrow().len());
            let batch = self.batches.pop_front();
            let stop = batch.is_none();
            for event in batch.into_iter().flatten() {
                self.inner.queue(event);
            }
            async move {
                if stop {
                    std::future::pending::<()>().await;
                }
            }
        }
        fn next_idle(&mut self) -> impl std::future::Future<Output = ()> {
            self.next_frame()
        }
    }

    #[test]
    #[allow(non_snake_case)] // `regression_<ID>_<slug>` (Workflow)
    fn regression_T184_select_click_release_draws_the_handles() {
        use crate::shell::recording::{GpuCall, RecordingGpu, RecordingPlatform};
        use draw_sys::platform::RawButton;
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        // Arrange: one unselected text block and the Select tool; idle
        // frames are skipped as on the desktop, and the press and the
        // release of the click come in different frames.
        let metrics = WindowMetrics {
            width: 800.0,
            height: 600.0,
            scale: 1.0,
        };
        let mut inner = RecordingPlatform::new(metrics);
        inner.set_skips_idle_swap(true);
        let (x, y) = (110.0, 120.0);
        let button = |down| RawEvent::Button {
            button: RawButton::Left,
            x,
            y,
            down,
        };
        let gpu = RecordingGpu::default();
        let gpu_calls = gpu.calls_handle();
        let ends = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let platform = PerFrame {
            inner,
            batches: [
                vec![RawEvent::PointerMove { x, y }, button(true)],
                vec![button(false)],
                Vec::new(),
            ]
            .into(),
            gpu_calls: std::rc::Rc::clone(&gpu_calls),
            ends: std::rc::Rc::clone(&ends),
        };
        let options = Options {
            snapshot: Some(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/snapshots/regressions/T184-select-click-shows-handles.snap"),
            ),
            ..Options::default()
        };

        // Act
        let mut run = pin!(run(
            platform,
            gpu,
            options,
            Backend::X11,
            tablet::detect(crate::shell::options::TabletMode::Off)
        ));
        let mut cx = Context::from_waker(Waker::noop());
        assert_eq!(run.as_mut().poll(&mut cx), Poll::Pending);

        // Assert: frames are start, press, release, idle. The release
        // frame submits, so the handles it shows reach the window.
        let ends = ends.borrow();
        assert_eq!(ends.len(), 4, "frame ends: {ends:?}");
        let calls = gpu_calls.borrow();
        let release = &calls[ends[1]..ends[2]];
        assert!(
            release
                .iter()
                .any(|call| matches!(call, GpuCall::Submit { .. })),
            "the release frame must draw the selection handles"
        );
    }

    #[test]
    fn paused_window_draws_nothing() {
        use crate::shell::recording::{GpuCall, RecordingGpu, RecordingPlatform};
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        // Arrange: window starts paused/hidden, even with input queued.
        let metrics = WindowMetrics {
            width: 640.0,
            height: 480.0,
            scale: 1.0,
        };
        let frames = std::rc::Rc::new(std::cell::Cell::new(0));
        let mut inner = RecordingPlatform::new(metrics);
        inner.set_paused(true);
        inner.queue(RawEvent::Key {
            key: draw_sys::platform::RawKey::Tab,
            mods: draw_sys::platform::RawMods::default(),
            down: true,
            repeat: false,
        });
        let gpu = RecordingGpu::default();
        let calls_gpu = gpu.calls_handle();
        let platform = StopAfter {
            inner,
            left: 3,
            frames: std::rc::Rc::clone(&frames),
        };

        // Act
        let mut run = pin!(run(
            platform,
            gpu,
            Options::default(),
            Backend::X11,
            tablet::detect(crate::shell::options::TabletMode::Off)
        ));
        let mut cx = Context::from_waker(Waker::noop());
        assert_eq!(run.as_mut().poll(&mut cx), Poll::Pending);

        // Assert: zero GPU submits while paused.
        let submits = calls_gpu
            .borrow()
            .iter()
            .filter(|call| matches!(call, GpuCall::Submit { .. }))
            .count();
        assert_eq!(submits, 0);
        assert_eq!(frames.get(), 3);
    }

    /// What the loop asks of a [`Paced`] platform about the frame's pace.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Pacing {
        Handle(Option<usize>),
        NextFrame,
        NextIdle,
    }

    /// A pacing call and what the GPU was asked before it.
    #[derive(Debug, Clone, Copy)]
    struct Paces {
        /// GPU calls made before it.
        calls: usize,
        /// Window calls (present, resize) made before it.
        window: usize,
        pacing: Pacing,
    }

    /// The pacing calls, oldest first.
    type PacingLog = std::rc::Rc<std::cell::RefCell<Vec<Paces>>>;

    /// A platform with one batch of events per turn that keeps the pacing
    /// calls in order with the GPU calls (T218). The loop stays pending
    /// once the batches are used up, so it runs one turn more than them.
    struct Paced {
        inner: crate::shell::recording::RecordingPlatform,
        batches: std::collections::VecDeque<Vec<RawEvent>>,
        gpu_calls: std::rc::Rc<std::cell::RefCell<Vec<crate::shell::recording::GpuCall>>>,
        window_calls: std::rc::Rc<std::cell::RefCell<crate::shell::recording::WindowCalls>>,
        log: PacingLog,
    }

    impl Paced {
        fn note(&self, pacing: Pacing) {
            self.log.borrow_mut().push(Paces {
                calls: self.gpu_calls.borrow().len(),
                window: self.window_calls.borrow().len(),
                pacing,
            });
        }

        fn end_turn(&mut self) -> impl std::future::Future<Output = ()> + use<> {
            let batch = self.batches.pop_front();
            let stop = batch.is_none();
            for event in batch.into_iter().flatten() {
                self.inner.queue(event);
            }
            async move {
                if stop {
                    std::future::pending::<()>().await;
                }
            }
        }
    }

    impl Platform for Paced {
        fn poll(&mut self, out: &mut Vec<RawEvent>) {
            self.inner.poll(out);
        }
        fn window(&mut self) -> WindowMetrics {
            self.inner.window()
        }
        fn clipboard_text(&mut self) -> Option<String> {
            self.inner.clipboard_text()
        }
        fn set_clipboard_text(&mut self, text: &str) {
            self.inner.set_clipboard_text(text);
        }
        fn set_clipboard_png(&mut self, png: &[u8]) {
            self.inner.set_clipboard_png(png);
        }
        fn schedule_update(&mut self) {
            self.inner.schedule_update();
        }
        fn skips_idle_swap(&self) -> bool {
            self.inner.skips_idle_swap()
        }
        fn paused(&self) -> bool {
            self.inner.paused()
        }
        fn pace_frames(&mut self, handle: Option<usize>) {
            self.note(Pacing::Handle(handle));
        }
        fn next_frame(&mut self) -> impl std::future::Future<Output = ()> {
            self.note(Pacing::NextFrame);
            self.end_turn()
        }
        fn next_idle(&mut self) -> impl std::future::Future<Output = ()> {
            self.note(Pacing::NextIdle);
            self.end_turn()
        }
    }

    /// One turn of the loop: its GPU calls, how it waited and the latency
    /// handle in force during that wait.
    #[derive(Debug)]
    struct Turn {
        calls: Vec<crate::shell::recording::GpuCall>,
        /// Each with the number of this turn's `calls` before it.
        window: crate::shell::recording::WindowCalls,
        wait: Pacing,
        handle: Option<usize>,
    }

    impl Turn {
        /// Positions in `calls` of the calls that `wanted` accepts.
        fn at(&self, wanted: impl Fn(&crate::shell::recording::GpuCall) -> bool) -> Vec<usize> {
            (0..self.calls.len())
                .filter(|&i| wanted(&self.calls[i]))
                .collect()
        }

        fn submits(&self) -> Vec<usize> {
            self.at(|call| matches!(call, crate::shell::recording::GpuCall::Submit { .. }))
        }

        /// The number of calls of this turn before each present.
        fn presents(&self) -> Vec<usize> {
            self.window
                .iter()
                .filter(|(_, call)| *call == crate::shell::recording::WindowCall::Present)
                .map(|(before, _)| *before)
                .collect()
        }

        /// The sizes asked, each after the number of calls before it.
        fn resizes(&self) -> Vec<(usize, (u32, u32))> {
            self.window
                .iter()
                .filter_map(|(before, call)| match call {
                    crate::shell::recording::WindowCall::Resize(size) => Some((*before, *size)),
                    crate::shell::recording::WindowCall::Present => None,
                })
                .collect()
        }

        /// Whether a submit of this turn has a pass to the window.
        fn drew_window(&self) -> bool {
            self.calls.iter().any(|call| match call {
                crate::shell::recording::GpuCall::Submit { commands } => {
                    commands.iter().any(|command| {
                        matches!(
                            command,
                            draw_gfx::gpu::Command::BeginPass { target: None, .. }
                        )
                    })
                }
                _ => false,
            })
        }

        /// Whether the wait is on the swap chain's latency handle.
        fn waits_on_handle(&self) -> bool {
            self.wait == Pacing::NextFrame && self.handle.is_some()
        }
    }

    /// What [`run_paced`] saw.
    struct PacedRun {
        turns: Vec<Turn>,
        calls: Vec<crate::shell::recording::GpuCall>,
        log: Vec<Paces>,
    }

    impl PacedRun {
        /// The latency handles the platform got, without repeats in a row
        /// and without the times the loop took the handle away.
        fn handles(&self) -> Vec<usize> {
            let mut handles: Vec<usize> = self
                .log
                .iter()
                .filter_map(|paces| match paces.pacing {
                    Pacing::Handle(handle) => handle,
                    _ => None,
                })
                .collect();
            handles.dedup();
            handles
        }
    }

    /// A 640 by 480 window that skips idle swaps or not.
    fn paced_window(skips_idle: bool) -> crate::shell::recording::RecordingPlatform {
        let mut inner = crate::shell::recording::RecordingPlatform::new(WindowMetrics {
            width: 640.0,
            height: 480.0,
            scale: 1.0,
        });
        inner.set_skips_idle_swap(skips_idle);
        inner
    }

    /// A GPU whose first device has the latency handle 11, and the one
    /// after a loss 22.
    fn paced_gpu() -> crate::shell::recording::RecordingGpu {
        let mut gpu = crate::shell::recording::RecordingGpu::default();
        gpu.set_latency_handles(vec![11, 22]);
        gpu
    }

    /// Runs the loop for one turn more than `batches`.
    fn run_paced(
        inner: crate::shell::recording::RecordingPlatform,
        gpu: crate::shell::recording::RecordingGpu,
        options: Options,
        batches: Vec<Vec<RawEvent>>,
    ) -> PacedRun {
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        let expected = batches.len() + 1;
        let gpu_calls = gpu.calls_handle();
        let window_calls = gpu.window_calls_handle();
        let log = PacingLog::default();
        let platform = Paced {
            inner,
            batches: batches.into(),
            gpu_calls: std::rc::Rc::clone(&gpu_calls),
            window_calls: std::rc::Rc::clone(&window_calls),
            log: std::rc::Rc::clone(&log),
        };
        let mut run = pin!(run(
            platform,
            gpu,
            options,
            Backend::X11,
            tablet::detect(crate::shell::options::TabletMode::Off)
        ));
        let mut cx = Context::from_waker(Waker::noop());
        assert_eq!(run.as_mut().poll(&mut cx), Poll::Pending);

        let (calls, log) = (gpu_calls.borrow().clone(), log.borrow().clone());
        let window_calls = window_calls.borrow();
        let (mut turns, mut from, mut window_from, mut handle) = (Vec::new(), 0, 0, None);
        for paces in &log {
            if let Pacing::Handle(new) = paces.pacing {
                handle = new;
                continue;
            }
            turns.push(Turn {
                calls: calls[from..paces.calls].to_vec(),
                window: window_calls[window_from..paces.window]
                    .iter()
                    .map(|(before, call)| (before - from, *call))
                    .collect(),
                wait: paces.pacing,
                handle,
            });
            (from, window_from) = (paces.calls, paces.window);
        }
        assert_eq!(turns.len(), expected, "the loop ended early");
        PacedRun { turns, calls, log }
    }

    #[test]
    fn run_presents_each_drawn_frame_before_the_wait() {
        for renderer in [Renderer::default(), Renderer::Retained] {
            // Arrange: no idle skipping, as on Windows, so every turn draws.
            let options = Options {
                renderer,
                ..Options::default()
            };

            // Act
            let run = run_paced(
                paced_window(false),
                paced_gpu(),
                options,
                vec![Vec::new(); 3],
            );

            // Assert: one present per turn, after the last submit, and
            // the turn ends in the paced wait.
            for turn in &run.turns {
                assert!(turn.drew_window(), "{renderer:?}: {turn:?}");
                let presents = turn.presents();
                assert_eq!(presents.len(), 1, "{renderer:?}: {turn:?}");
                assert!(presents.first() > turn.submits().last(), "{turn:?}");
                assert!(turn.waits_on_handle(), "{renderer:?}: {turn:?}");
            }
            assert_eq!(run.handles(), [11]);
        }
    }

    #[test]
    fn run_presents_nothing_when_idle_or_paused() {
        // Arrange: a shown window that skips idle swaps, and a minimized
        // one without and with the end-to-end hooks, which wait in
        // `next_frame` on every turn.
        let hooks = Options {
            e2e: crate::shell::options::E2eFiles {
                idle: Some(std::env::temp_dir().join("draw-T218-paused.idle")),
                ..Default::default()
            },
            ..Options::default()
        };
        let mut paused = paced_window(false);
        paused.set_paused(true);

        // Act
        let idle = run_paced(
            paced_window(true),
            paced_gpu(),
            Options::default(),
            vec![Vec::new(); 3],
        );
        let minimized = run_paced(
            paused.clone(),
            paced_gpu(),
            Options::default(),
            vec![Vec::new(); 2],
        );
        let hooked = run_paced(paused, paced_gpu(), hooks, vec![Vec::new(); 2]);

        // Assert: only the first frame of the shown window is presented.
        assert_eq!(idle.turns[0].presents().len(), 1);
        let silent = idle.turns[1..]
            .iter()
            .chain(&minimized.turns)
            .chain(&hooked.turns);
        for turn in silent {
            assert_eq!(turn.presents(), Vec::<usize>::new(), "{turn:?}");
            assert!(!turn.drew_window(), "{turn:?}");
            assert!(!turn.waits_on_handle(), "{turn:?}");
        }
        // The hooks need turns while paused, so the platform's timer runs
        // them: `next_frame` with the handle taken away.
        for turn in &hooked.turns {
            assert_eq!((turn.wait, turn.handle), (Pacing::NextFrame, None));
        }
    }

    #[test]
    fn run_resizes_the_window_target_before_drawing() {
        use crate::shell::recording::RecordingPlatform;

        // Arrange: a fractional size, a resize with a new scale, and the
        // zero size of a minimized window.
        let window = |width, height, scale| WindowMetrics {
            width,
            height,
            scale,
        };
        let batches = vec![
            vec![RawEvent::Resize(window(800.0, 600.0, 1.25))],
            vec![RawEvent::Resize(window(0.0, 0.0, 1.0))],
        ];

        // Act
        let run = run_paced(
            RecordingPlatform::new(window(640.4, 480.0, 1.5)),
            paced_gpu(),
            Options::default(),
            batches,
        );

        // Assert: physical pixels, rounded, before anything is drawn.
        for (turn, size) in run.turns.iter().zip([(961, 720), (1000, 750)]) {
            let resizes = turn.resizes();
            assert_eq!(resizes.len(), 1, "{turn:?}");
            assert_eq!(resizes[0].1, size, "{turn:?}");
            assert!(!turn.submits().is_empty(), "{turn:?}");
            assert!(resizes[0].0 <= turn.submits()[0], "{turn:?}");
        }
        assert_eq!(run.turns[2].resizes(), []);
    }

    #[test]
    fn run_paces_frames_and_again_after_a_device_loss() {
        use crate::shell::recording::GpuCall;

        // Arrange: the second submit, in the middle of the first frame,
        // loses the device (as in `device_lost_rebuilds_the_gpu_caches`).
        let mut gpu = paced_gpu();
        gpu.lose_device_at_submit(2);

        // Act
        let run = run_paced(
            paced_window(true),
            gpu,
            Options::default(),
            vec![Vec::new(); 3],
        );

        // Assert: the first handle before any wait, the second before the
        // new device draws.
        assert_eq!(
            run.log.first().map(|paces| paces.pacing),
            Some(Pacing::Handle(Some(11)))
        );
        assert_eq!(run.handles(), [11, 22]);
        let repaced = run
            .log
            .iter()
            .find(|paces| paces.pacing == Pacing::Handle(Some(22)))
            .map_or(usize::MAX, |paces| paces.calls);
        let submits: Vec<usize> = (0..run.calls.len())
            .filter(|&i| matches!(run.calls[i], GpuCall::Submit { .. }))
            .collect();
        assert!(submits[1] < repaced, "paced again before the loss");
        // The rest of the lost frame is still submitted, so the new device
        // draws from the second turn on.
        let lost_frame = run.turns[0].calls.len();
        let redrawn = submits.iter().copied().find(|&at| at >= lost_frame);
        assert!(run.turns[1].drew_window(), "{:?}", run.turns[1]);
        assert!(Some(repaced) <= redrawn, "the new device drew unpaced");
    }

    #[test]
    fn run_survives_a_failed_present() {
        use crate::shell::recording::GpuCall;

        // Arrange: every present fails, every resize fails, and a present
        // that loses the device.
        let mut no_present = paced_gpu();
        no_present.fail_presents();
        let mut no_resize = paced_gpu();
        no_resize.fail_resizes();
        let mut lost = paced_gpu();
        lost.lose_device_at_present(1);
        let turns = || vec![Vec::new(); 3];

        // Act: `run_paced` checks that the loop goes on.
        let unpresented = run_paced(paced_window(false), no_present, Options::default(), turns());
        let unresized = run_paced(paced_window(false), no_resize, Options::default(), turns());
        let rebuilt = run_paced(paced_window(true), lost, Options::default(), turns());

        // Assert: a failed present is tried again with the next frame and
        // nothing waits for it; a failed resize costs no frame.
        for turn in &unpresented.turns {
            assert_eq!(turn.presents().len(), 1, "{turn:?}");
            assert!(!turn.waits_on_handle(), "{turn:?}");
        }
        for turn in &unresized.turns {
            assert!(turn.drew_window(), "{turn:?}");
            assert_eq!(turn.presents().len(), 1, "{turn:?}");
        }
        // The loss makes the layer again and shows it with no input.
        let second = &rebuilt.turns[1];
        let targets = |call: &GpuCall| matches!(call, GpuCall::CreateTarget { .. });
        assert!(!second.at(targets).is_empty(), "{second:?}");
        assert!(second.drew_window(), "{second:?}");
        assert_eq!(second.presents().len(), 1, "{second:?}");
        assert_eq!(rebuilt.handles(), [11, 22]);
    }

    #[test]
    fn wm_class_is_draw() {
        assert_eq!(WM_CLASS, "draw");
    }

    #[test]
    fn frame_target_desc_uses_size_samples_and_frame_filter() {
        // Arrange / Act
        let desc = frame_target_desc((640, 400), 4);

        // Assert
        assert_eq!((desc.width, desc.height, desc.samples), (640, 400, 4));
        assert_eq!(desc.filter, FRAME_FILTER);
    }

    #[test]
    fn frame_target_desc_clamps_the_sample_count_to_a_byte() {
        // Arrange / Act / Assert
        assert_eq!(frame_target_desc((1, 1), 1_000).samples, u8::MAX);
        assert_eq!(frame_target_desc((1, 1), -3).samples, 1);
    }

    #[test]
    fn default_msaa_is_four_samples() {
        assert_eq!(DEFAULT_MSAA_SAMPLES, 4);
    }

    #[test]
    fn frame_filter_is_nearest() {
        assert_eq!(FRAME_FILTER, Filter::Nearest);
    }

    #[test]
    fn physical_size_scales_by_dpi() {
        // Arrange / Act
        let size = physical_size(Vec2::new(640.0, 400.0), 2.0);

        // Assert
        assert_eq!(size, (1280, 800));
    }

    #[test]
    fn physical_size_is_at_least_one_pixel() {
        assert_eq!(physical_size(Vec2::ZERO, 1.0), (1, 1));
        assert_eq!(physical_size(Vec2::new(f32::NAN, -5.0), 1.0), (1, 1));
    }

    #[test]
    fn physical_size_bad_dpi_uses_one() {
        for dpi in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                physical_size(Vec2::new(300.0, 200.0), dpi),
                (300, 200),
                "dpi {dpi}"
            );
        }
    }

    // ---- T24 AC-1 frame timer ---------------------------------------------

    #[test]
    fn frame_log_line_names_layers_time_and_shapes() {
        // Arrange
        let elapsed = Duration::from_micros(12_345);

        // Act
        let full = frame_log_line(Redraw::Full, elapsed, None, 5120);
        let overlay = frame_log_line(Redraw::Overlay, Duration::from_micros(800), None, 7);

        // Assert
        assert_eq!(full, "draw: full re-render 12.345 ms, 5120 shapes");
        assert_eq!(overlay, "draw: overlay re-render 0.800 ms, 7 shapes");
    }

    // ---- T24 AC-2 layer planning -------------------------------------------

    fn key() -> LayerKey {
        LayerKey {
            revision: 3,
            len: 10,
            camera: Camera::default(),
            size: (800, 600),
            hidden: vec![ShapeId(1)],
            underlay: false,
        }
    }

    #[test]
    fn plan_redraw_without_cache_is_full() {
        assert_eq!(plan_redraw(None, &key(), 0, false), Redraw::Full);
        assert_eq!(plan_redraw(None, &key(), 0, true), Redraw::Full);
    }

    #[test]
    fn plan_redraw_same_key_clean_is_none() {
        assert_eq!(plan_redraw(Some(&key()), &key(), 0, false), Redraw::None);
    }

    #[test]
    fn plan_redraw_same_key_dirty_is_overlay() {
        assert_eq!(plan_redraw(Some(&key()), &key(), 0, true), Redraw::Overlay);
    }

    #[test]
    fn plan_redraw_changed_key_is_full() {
        // Arrange
        let changed = [
            LayerKey {
                revision: 4,
                ..key()
            },
            LayerKey {
                size: (801, 600),
                ..key()
            },
            LayerKey {
                hidden: vec![ShapeId(1), ShapeId(2)],
                ..key()
            },
            LayerKey {
                hidden: Vec::new(),
                ..key()
            },
            LayerKey {
                underlay: true,
                ..key()
            },
        ];

        for next in changed {
            for dirty in [false, true] {
                // Act
                let redraw = plan_redraw(Some(&key()), &next, 0, dirty);

                // Assert
                assert_eq!(redraw, Redraw::Full, "{next:?} dirty {dirty}");
            }
        }
    }

    // ---- T24 AC-3c append-only updates -------------------------------------

    fn appended() -> LayerKey {
        LayerKey {
            revision: 5,
            len: 12,
            ..key()
        }
    }

    #[test]
    fn plan_redraw_appended_shapes_only_is_append() {
        for dirty in [false, true] {
            assert_eq!(
                plan_redraw(Some(&key()), &appended(), 2, dirty),
                Redraw::Append { from: 10 },
                "dirty {dirty}"
            );
        }
        assert_eq!(
            plan_redraw(Some(&key()), &appended(), 3, true),
            Redraw::Append { from: 10 }
        );
    }

    #[test]
    fn plan_redraw_append_after_rewrite_is_full() {
        assert_eq!(
            plan_redraw(Some(&key()), &appended(), 4, true),
            Redraw::Full
        );
    }

    #[test]
    fn plan_redraw_append_with_other_change_is_full() {
        // Arrange
        let mut panned = Camera::default();
        panned.pan_by_screen(Vec2::new(10.0, 0.0));
        let changed = [
            LayerKey {
                camera: panned,
                ..appended()
            },
            LayerKey {
                size: (801, 600),
                ..appended()
            },
            LayerKey {
                hidden: Vec::new(),
                ..appended()
            },
            LayerKey {
                underlay: true,
                ..appended()
            },
        ];

        for next in changed {
            // Act / Assert
            assert_eq!(
                plan_redraw(Some(&key()), &next, 0, true),
                Redraw::Full,
                "{next:?}"
            );
        }
    }

    #[test]
    fn plan_redraw_shorter_document_is_full() {
        let next = LayerKey {
            revision: 4,
            len: 8,
            ..key()
        };

        assert_eq!(plan_redraw(Some(&key()), &next, 0, true), Redraw::Full);
    }

    #[test]
    fn frame_log_line_names_appends() {
        let line = frame_log_line(
            Redraw::Append { from: 3 },
            Duration::from_micros(250),
            None,
            4,
        );

        assert_eq!(line, "draw: append re-render 0.250 ms, 4 shapes");
    }

    // ---- T26 AC-1 reuse during a gesture -----------------------------------

    fn panned_camera() -> Camera {
        let mut camera = Camera::default();
        camera.pan_by_screen(Vec2::new(10.0, 0.0));
        camera
    }

    fn assert_rect_eq(actual: Aabb, expected: Aabb) {
        assert!(
            actual.min.approx_eq(expected.min, 1e-3) && actual.max.approx_eq(expected.max, 1e-3),
            "{actual:?} != {expected:?}"
        );
    }

    #[test]
    fn plan_redraw_camera_only_is_moved() {
        // Arrange
        let next = LayerKey {
            camera: panned_camera(),
            ..key()
        };

        for dirty in [false, true] {
            // Act
            let redraw = plan_redraw(Some(&key()), &next, 0, dirty);

            // Assert
            assert_eq!(redraw, Redraw::Moved, "dirty {dirty}");
        }
    }

    #[test]
    fn blit_rect_same_camera_is_layer() {
        // Arrange
        let camera = Camera::new(Vec2::new(-30.0, 12.5), 2.5);
        let layer = Aabb::from_corners(Vec2::new(-100.0, -100.0), Vec2::new(900.0, 700.0));

        // Act
        let Some(rect) = blit_rect(&camera, &camera, layer) else {
            panic!("finite cameras give a finite rect");
        };

        // Assert
        assert_rect_eq(rect, layer);
    }

    #[test]
    fn blit_rect_pan_moves_by_screen_delta() {
        // Arrange
        let cached = Camera::new(Vec2::ZERO, 2.0);
        let mut current = cached;
        current.pan_by_screen(Vec2::new(40.0, -25.0));
        let layer = Aabb::from_corners(Vec2::new(-50.0, -50.0), Vec2::new(850.0, 650.0));

        // Act
        let Some(rect) = blit_rect(&cached, &current, layer) else {
            panic!("finite cameras give a finite rect");
        };

        // Assert
        assert_rect_eq(rect, layer.translate(Vec2::new(40.0, -25.0)));
    }

    #[test]
    fn blit_rect_zoom_scales_about_anchor() {
        // Arrange
        let cached = Camera::default();
        let mut current = cached;
        let anchor = Vec2::new(200.0, 100.0);
        current.zoom_at(anchor, 1.0);
        let k = current.zoom() / cached.zoom();
        let layer = Aabb::from_corners(Vec2::ZERO, Vec2::new(800.0, 600.0));

        // Act
        let Some(rect) = blit_rect(&cached, &current, layer) else {
            panic!("finite cameras give a finite rect");
        };

        // Assert
        let expected = Aabb::from_corners(anchor - anchor * k, anchor + (layer.max - anchor) * k);
        assert_rect_eq(rect, expected);
        assert!(approx_eq(rect.width(), 800.0 * k, 1e-3));
    }

    #[test]
    fn blit_filter_moved_is_linear() {
        assert_eq!(blit_filter(Redraw::Moved), Filter::Linear);
    }

    #[test]
    fn blit_filter_at_rest_is_nearest() {
        for redraw in [
            Redraw::None,
            Redraw::Overlay,
            Redraw::Append { from: 2 },
            Redraw::Full,
        ] {
            assert_eq!(blit_filter(redraw), FRAME_FILTER, "{redraw:?}");
        }
    }

    #[test]
    fn frame_log_line_names_moved() {
        let line = frame_log_line(Redraw::Moved, Duration::from_micros(90), None, 5120);

        assert_eq!(line, "draw: moved re-render 0.090 ms, 5120 shapes");
    }

    // ---- T26 AC-1b only when slow -------------------------------------------

    #[test]
    fn reuse_threshold_is_8_ms() {
        assert_eq!(REUSE_ABOVE, Duration::from_millis(8));
    }

    #[test]
    fn reuse_if_slow_fast_last_full_is_full() {
        for last in [Duration::ZERO, Duration::from_micros(7_999)] {
            assert_eq!(
                reuse_if_slow(Redraw::Moved, Some(last)),
                Redraw::Full,
                "{last:?}"
            );
        }
    }

    #[test]
    fn reuse_if_slow_slow_last_full_stays_moved() {
        for last in [REUSE_ABOVE, Duration::from_millis(50)] {
            assert_eq!(
                reuse_if_slow(Redraw::Moved, Some(last)),
                Redraw::Moved,
                "{last:?}"
            );
        }
    }

    #[test]
    fn reuse_if_slow_unmeasured_is_full() {
        assert_eq!(reuse_if_slow(Redraw::Moved, None), Redraw::Full);
    }

    #[test]
    fn reuse_if_slow_other_redraws_are_unchanged() {
        for redraw in [
            Redraw::None,
            Redraw::Overlay,
            Redraw::Append { from: 4 },
            Redraw::Full,
        ] {
            for last in [None, Some(Duration::ZERO), Some(Duration::from_secs(1))] {
                assert_eq!(reuse_if_slow(redraw, last), redraw, "{redraw:?} {last:?}");
            }
        }
    }

    #[test]
    fn preview_aa_stays_on_until_slow_then_recovers_with_hysteresis() {
        assert_eq!(
            next_preview_aa(PreviewAa::Feathered, None),
            PreviewAa::Feathered
        );
        assert_eq!(
            next_preview_aa(PreviewAa::Feathered, Some(Duration::from_millis(12))),
            PreviewAa::Feathered
        );
        assert_eq!(
            next_preview_aa(PreviewAa::Feathered, Some(PREVIEW_AA_DISABLE_ABOVE)),
            PreviewAa::Fast
        );
        assert_eq!(
            next_preview_aa(PreviewAa::Fast, Some(Duration::from_millis(12))),
            PreviewAa::Fast
        );
        assert_eq!(
            next_preview_aa(PreviewAa::Fast, Some(Duration::from_millis(7))),
            PreviewAa::Feathered
        );
    }

    // ---- T26 AC-2 settle ----------------------------------------------------

    #[test]
    fn settle_period_is_100_ms() {
        assert_eq!(SETTLE, Duration::from_millis(100));
    }

    #[test]
    fn settle_moved_before_quiet_period_stays_moved() {
        for quiet in [Duration::ZERO, Duration::from_millis(99)] {
            assert_eq!(settle(Redraw::Moved, quiet), Redraw::Moved, "{quiet:?}");
        }
    }

    #[test]
    fn settle_moved_after_quiet_period_is_full() {
        for quiet in [SETTLE, Duration::from_secs(5)] {
            assert_eq!(settle(Redraw::Moved, quiet), Redraw::Full, "{quiet:?}");
        }
    }

    #[test]
    fn settle_other_redraws_are_unchanged() {
        for redraw in [
            Redraw::None,
            Redraw::Overlay,
            Redraw::Append { from: 4 },
            Redraw::Full,
        ] {
            for quiet in [Duration::ZERO, SETTLE] {
                assert_eq!(settle(redraw, quiet), redraw, "{redraw:?} {quiet:?}");
            }
        }
    }

    // ---- T26 AC-3 margin ----------------------------------------------------

    #[test]
    fn layer_margin_is_eighth_of_longer_side() {
        assert_eq!(layer_margin((2560, 1600)), 320);
        assert_eq!(layer_margin((1280, 800)), 160);
        assert_eq!(layer_margin((600, 1000)), 125);
        assert_eq!(layer_margin((1, 1)), 0);
    }

    #[test]
    fn layer_margin_keeps_layer_within_max_side() {
        // Arrange
        let cases = [(7680, 4320), (8000, 100), (8192, 8192), (20_000, 10)];

        for size in cases {
            // Act
            let margin = layer_margin(size);
            let layer = layer_size(size, margin);

            // Assert
            let longest = size.0.max(size.1);
            assert!(
                layer.0.max(layer.1) <= MAX_LAYER_SIDE.max(longest),
                "{size:?} margin {margin}"
            );
        }
        assert_eq!(layer_margin((7680, 4320)), 256);
        assert_eq!(layer_margin((8192, 8192)), 0);
    }

    #[test]
    fn layer_size_adds_margin_on_both_sides() {
        assert_eq!(layer_size((2560, 1600), 320), (3200, 2240));
        assert_eq!(layer_size((1, 1), 0), (1, 1));
        assert_eq!(layer_size((u32::MAX, 5), 10), (u32::MAX, 25));
    }

    #[test]
    fn layer_camera_shows_window_origin_at_margin() {
        // Arrange
        let camera = Camera::new(Vec2::new(17.0, -4.0), 2.5);
        let margin = 64.0;

        // Act
        let shifted = layer_camera(&camera, margin);

        // Assert
        let world = camera.screen_to_world(Vec2::ZERO);
        assert!(
            shifted
                .world_to_screen(world)
                .approx_eq(Vec2::new(margin, margin), 1e-3)
        );
        assert!(approx_eq(shifted.zoom(), camera.zoom(), 1e-6));
    }

    // ---- T26 AC-4 any other change wins -------------------------------------

    #[test]
    fn plan_redraw_camera_and_other_change_is_full() {
        // Arrange
        let camera = panned_camera();
        let changed = [
            LayerKey {
                camera,
                revision: 4,
                ..key()
            },
            LayerKey {
                camera,
                size: (801, 600),
                ..key()
            },
            LayerKey {
                camera,
                hidden: Vec::new(),
                ..key()
            },
            LayerKey {
                camera,
                underlay: true,
                ..key()
            },
        ];

        for next in changed {
            for dirty in [false, true] {
                // Act
                let redraw = plan_redraw(Some(&key()), &next, 0, dirty);

                // Assert
                assert_eq!(redraw, Redraw::Full, "{next:?} dirty {dirty}");
            }
        }
    }

    proptest! {
        #[test]
        fn blit_rect_maps_corners_through_cameras(
            ox in -1e4f32..1e4, oy in -1e4f32..1e4, z0 in ZOOM_MIN..ZOOM_MAX,
            px in -1e4f32..1e4, py in -1e4f32..1e4, z1 in ZOOM_MIN..ZOOM_MAX,
            w in 1.0f32..4000.0, h in 1.0f32..4000.0, m in 0.0f32..500.0,
        ) {
            // Arrange
            let cached = Camera::new(Vec2::new(ox, oy), z0);
            let current = Camera::new(Vec2::new(px, py), z1);
            let layer = Aabb::from_corners(Vec2::new(-m, -m), Vec2::new(w + m, h + m));

            // Act
            let rect = blit_rect(&cached, &current, layer);

            // Assert
            let Some(rect) = rect else {
                panic!("finite cameras give a finite rect");
            };
            let corner = current.world_to_screen(cached.screen_to_world(layer.min));
            let tol = 1e-3 * (1.0 + corner.x.abs().max(corner.y.abs()));
            prop_assert!(rect.min.approx_eq(corner, tol), "{rect:?} {corner:?}");
            // The width is the difference of two screen coordinates, so it
            // also carries their f32 rounding, which grows with their size.
            let far = current.world_to_screen(cached.screen_to_world(layer.max));
            let reach = corner.x.abs().max(far.x.abs());
            let scale = z1 / z0;
            let width_tol = 1e-3 * (1.0 + layer.width() * scale) + 1e-5 * reach;
            prop_assert!(approx_eq(rect.width(), layer.width() * scale, width_tol));
        }
    }

    // ---- T32 text stats and atlas overflow ---------------------------------

    #[test]
    fn frame_log_line_with_text_stats_names_them() {
        // Arrange
        let text = TextStats {
            time: Duration::from_micros(3_210),
            rasterized: 45,
        };

        // Act
        let line = frame_log_line(
            Redraw::Full,
            Duration::from_micros(12_345),
            Some(text),
            5120,
        );

        // Assert
        assert_eq!(
            line,
            "draw: full re-render 12.345 ms (text 3.210 ms, 45 rasterized), 5120 shapes"
        );
    }

    #[test]
    fn page_images_are_decoded_ahead_with_the_tablet_interface_only() {
        use crate::shell::recording::RecordingGpu;

        // Arrange: a page with an image.
        let png = crate::shell::export::encode_png(2, 2, &[200; 16])
            .unwrap_or_else(|err| panic!("{err}"));
        let image = crate::core::background::BackgroundImage::from_png(png, Vec2::ZERO, 1.0)
            .unwrap_or_else(|err| panic!("{err}"));
        let mut editor = Editor::new();
        assert!(editor.set_background(Some(image)));
        let mut ctx = RenderCtx::new(RecordingGpu::new());
        let mut frame = CachedFrame::new(1, false);
        let shell = TabletShell::new(true);

        // Act, Assert: the desktop has no worker and is always ready.
        decode_ahead(&mut ctx, &mut frame, false);
        assert_eq!(
            step_page_images(&mut ctx, &mut frame, &shell, &editor),
            None
        );
        assert!(ctx.background_ready(editor.background()));
        assert!(!frame.rerender);

        // The tablet waits for the worker, then draws the page again; a
        // lost device starts it over.
        decode_ahead(&mut ctx, &mut frame, true);
        for _ in 0..2 {
            assert!(!ctx.background_ready(editor.background()));
            frame.rerender = false;
            for _ in 0..1000 {
                if step_page_images(&mut ctx, &mut frame, &shell, &editor).is_none() {
                    break;
                }
                assert!(!frame.rerender);
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(ctx.background_ready(editor.background()));
            assert!(frame.rerender);
            ctx = rebuild_after_device_loss(ctx, &mut frame);
        }
    }

    #[test]
    fn glyph_overflow_rerenders_once() {
        // An overflow clears the atlas next frame and re-renders the layer;
        // an overflow right after a clear is accepted (ADR-T32-1).
        assert!(rerender_after_overflow(true, false));
        assert!(!rerender_after_overflow(true, true));
        assert!(!rerender_after_overflow(false, false));
        assert!(!rerender_after_overflow(false, true));
    }

    // ---- T29 text font -----------------------------------------------------

    #[test]
    fn embedded_font_is_truetype() {
        // A TrueType file starts with the sfnt version 1.0.
        assert_eq!(TEXT_FONT.get(..4), Some(&[0, 1, 0, 0][..]));
        assert!(TEXT_FONT.len() < 200_000, "{} bytes", TEXT_FONT.len());
    }

    // ---- T33 math font -----------------------------------------------------

    #[test]
    fn math_font_is_embedded_and_small() {
        // An OpenType font with CFF outlines starts with "OTTO".
        assert_eq!(MATH_FONT.get(..4), Some(&b"OTTO"[..]));
        // ADR-T55-1: under 300 KB.
        assert!(MATH_FONT.len() < 300_000, "{} bytes", MATH_FONT.len());
        let font = fontdue::Font::from_bytes(MATH_FONT, fontdue::FontSettings::default());
        assert!(font.is_ok());
    }

    #[test]
    fn dump_chord_is_ctrl_shift_l() {
        // Arrange
        use crate::core::input::{Key, Modifiers};
        use crate::core::keymap::KeyChord;
        let ctrl_shift = Modifiers {
            shift: true,
            ctrl: true,
            alt: false,
        };
        let press = |key, mods| InputEvent::KeyDown { key, mods };

        // Act / Assert
        assert_eq!(DUMP_CHORD, KeyChord::ctrl_shift(Key::L));
        assert!(is_dump_chord(&press(Key::L, ctrl_shift)));
        assert!(!is_dump_chord(&press(
            Key::L,
            Modifiers {
                shift: false,
                ..ctrl_shift
            }
        )));
        assert!(!is_dump_chord(&press(
            Key::L,
            Modifiers {
                alt: true,
                ..ctrl_shift
            }
        )));
        assert!(!is_dump_chord(&press(Key::K, ctrl_shift)));
        assert!(!is_dump_chord(&InputEvent::KeyUp {
            key: Key::L,
            mods: ctrl_shift
        }));
    }

    #[test]
    fn dump_chord_is_not_an_editor_command() {
        // Arrange / Act / Assert
        assert_eq!(
            crate::core::keymap::resolve(DUMP_CHORD.key, DUMP_CHORD.mods),
            None
        );
    }

    #[test]
    fn mark_chord_is_ctrl_shift_m() {
        // Arrange
        use crate::core::input::{Key, Modifiers};
        use crate::core::keymap::KeyChord;
        let ctrl_shift = Modifiers {
            shift: true,
            ctrl: true,
            alt: false,
        };
        let press = |key, mods| InputEvent::KeyDown { key, mods };

        // Act / Assert
        assert_eq!(MARK_CHORD, KeyChord::ctrl_shift(Key::M));
        assert!(is_mark_chord(&press(Key::M, ctrl_shift)));
        assert!(!is_mark_chord(&press(Key::M, Modifiers::NONE)));
        assert!(!is_mark_chord(&press(
            Key::M,
            Modifiers {
                shift: false,
                ..ctrl_shift
            }
        )));
        assert!(!is_mark_chord(&press(Key::L, ctrl_shift)));
        assert!(!is_mark_chord(&InputEvent::KeyUp {
            key: Key::M,
            mods: ctrl_shift
        }));
        for other in [DUMP_CHORD, SNAPSHOT_CHORD, e2e::SYNC_CHORD] {
            assert_ne!(MARK_CHORD, other);
        }
    }

    #[test]
    fn mark_chord_is_not_an_editor_command() {
        // Arrange / Act / Assert
        assert_eq!(
            crate::core::keymap::resolve(MARK_CHORD.key, MARK_CHORD.mods),
            None
        );
    }

    #[test]
    fn mark_chord_is_caught_before_the_editor() {
        use crate::shell::recording::RecordingPlatform;
        use draw_sys::platform::{RawKey, RawMods, WindowMetrics};

        // Arrange
        let metrics = WindowMetrics {
            width: 640.0,
            height: 480.0,
            scale: 1.0,
        };
        let mut platform = RecordingPlatform::new(metrics);
        let mods = RawMods {
            shift: true,
            ctrl: true,
            alt: false,
        };
        for down in [true, false] {
            platform.queue(RawEvent::Key {
                key: RawKey::Letter('M'),
                mods,
                down,
                repeat: false,
            });
        }
        let mut editor = Editor::new();
        let before = (editor.document_revision(), editor.tool(), editor.page());
        let mut collector = Collector::new();
        let mut laser = LaserLayer::new();
        let mut state = InputState::default();

        // Act
        let gathered = gather_input(
            &mut platform,
            &mut collector,
            &mut editor,
            &mut state,
            &mut laser,
        );

        // Assert
        assert!(gathered.mark_asked);
        assert!(!gathered.dump_asked);
        let after = (editor.document_revision(), editor.tool(), editor.page());
        assert_eq!(after, before);
    }

    #[test]
    fn mark_badge_shows_number_then_expires() {
        // Arrange
        let start = Instant::now();
        let mut badge = MarkBadge::default();
        assert_eq!(badge.label(), None);

        // Act
        badge.show(3, start);
        let early = badge.expire(start + Duration::from_millis(1000));
        let shown = badge.label().map(str::to_owned);
        let gone = badge.expire(start + MARK_BADGE_TIME);
        let again = badge.expire(start + Duration::from_secs(5));

        // Assert
        assert!(!early);
        assert_eq!(shown.as_deref(), Some("mark 3"));
        assert!(gone);
        assert_eq!(badge.label(), None);
        assert!(!again);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn quit_signal_numbers_and_names_match_linux() {
        // Arrange
        let cases = [
            (QuitSignal::Interrupt, 2, "SIGINT"),
            (QuitSignal::Terminate, 15, "SIGTERM"),
        ];

        for (signal, number, name) in cases {
            // Act / Assert
            assert_eq!(signal.number(), number);
            assert_eq!(signal.name(), name);
            assert_eq!(QuitSignal::from_number(number), Some(signal));
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn fatal_signal_numbers_and_names_match_linux() {
        // Arrange
        let cases = [
            (FatalSignal::Segv, 11, "SIGSEGV"),
            (FatalSignal::Bus, 7, "SIGBUS"),
            (FatalSignal::Ill, 4, "SIGILL"),
            (FatalSignal::Fpe, 8, "SIGFPE"),
            (FatalSignal::Abrt, 6, "SIGABRT"),
        ];

        for (signal, number, name) in cases {
            // Act / Assert
            assert_eq!(signal.number(), number);
            assert_eq!(signal.name(), name);
            assert_eq!(FatalSignal::from_number(number), Some(signal));
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn signal_from_unknown_number_is_none() {
        // Arrange / Act / Assert
        for number in [0, 1, 3, 9, 14, 64, -1] {
            assert_eq!(QuitSignal::from_number(number), None, "{number}");
        }
        for number in [0, 2, 9, 15, 64, -1] {
            assert_eq!(FatalSignal::from_number(number), None, "{number}");
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn install_quit_records_a_sent_sigterm() -> std::io::Result<()> {
        // Arrange
        assert!(signal::install_quit());
        let pid = std::process::id().to_string();

        // Act: the handler catches it instead of the default action, which
        // would end the test binary.
        let status = std::process::Command::new("kill")
            .args(["-TERM", &pid])
            .status()?;
        assert!(status.success());
        let deadline = Instant::now() + Duration::from_secs(1);
        while signal::received().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }

        // Assert
        assert_eq!(signal::received(), Some(QuitSignal::Terminate));
        Ok(())
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn exit_reason_without_signal_is_window_closed() {
        // Arrange / Act / Assert
        assert_eq!(exit_reason(None), "window closed");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn exit_reason_with_signal_is_its_name() {
        // Arrange / Act / Assert
        assert_eq!(exit_reason(Some(QuitSignal::Interrupt)), "SIGINT");
        assert_eq!(exit_reason(Some(QuitSignal::Terminate)), "SIGTERM");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn signal_line_names_the_signal() {
        // Arrange / Act
        let line = signal_line(QuitSignal::Interrupt);

        // Assert
        assert_eq!(line, "signal: SIGINT, window closed in order");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn fatal_dump_reason_is_lowercase_name() {
        // Arrange / Act / Assert
        assert_eq!(fatal_dump_reason(FatalSignal::Segv), "sigsegv");
        assert_eq!(fatal_dump_reason(FatalSignal::Abrt), "sigabrt");
        assert_eq!(fatal_dump_reason(FatalSignal::Bus), "sigbus");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn fatal_line_names_the_signal() {
        // Arrange / Act
        let line = fatal_line(FatalSignal::Segv);

        // Assert
        assert_eq!(line, "fatal signal: SIGSEGV");
    }

    // T74: snapshots from the shell.

    #[test]
    fn snapshot_chord_is_ctrl_shift_s() {
        // Arrange
        use crate::core::input::{Key, Modifiers};
        use crate::core::keymap::KeyChord;
        let ctrl_shift = Modifiers {
            shift: true,
            ctrl: true,
            alt: false,
        };
        let press = |key, mods| InputEvent::KeyDown { key, mods };

        // Act / Assert
        assert_eq!(SNAPSHOT_CHORD, KeyChord::ctrl_shift(Key::S));
        assert!(is_snapshot_chord(&press(Key::S, ctrl_shift)));
        assert!(!is_snapshot_chord(&press(Key::S, Modifiers::NONE)));
        assert!(!is_snapshot_chord(&press(
            Key::S,
            Modifiers {
                shift: false,
                ..ctrl_shift
            }
        )));
        assert!(!is_snapshot_chord(&press(Key::L, ctrl_shift)));
        assert!(!is_dump_chord(&press(Key::S, ctrl_shift)));
        // Not bound in the keymap: the chord never reaches a command.
        assert_eq!(crate::core::keymap::resolve(Key::S, ctrl_shift), None);
    }

    #[test]
    fn snapshot_path_is_in_state_dir() {
        // Arrange
        let dir = std::path::Path::new("/state/draw");

        // Act
        let path = snapshot_path(dir, 951_782_400);

        // Assert
        assert_eq!(
            path,
            std::path::Path::new("/state/draw/snapshots/snapshot-20000229T000000Z.snap")
        );
    }

    #[test]
    fn startup_snapshot_unset_is_none() {
        // Arrange
        let read = |_: &std::path::Path| -> std::io::Result<String> { panic!("nothing to read") };

        // Act / Assert
        let (snapshot, error) = startup_snapshot(None, read);
        assert!(snapshot.is_none() && error.is_none());
    }

    #[test]
    fn startup_snapshot_missing_file_reports_error() {
        // Arrange
        let read = |_: &std::path::Path| -> std::io::Result<String> {
            Err(std::io::Error::from(std::io::ErrorKind::NotFound))
        };

        // Act
        let (snapshot, error) = startup_snapshot(Some(Path::new("/no/such.snap")), read);

        // Assert
        assert!(snapshot.is_none());
        let error = error.unwrap_or_default();
        assert!(error.contains("/no/such.snap"), "{error}");
        assert!(error.contains("--snapshot"), "{error}");
    }

    #[test]
    fn startup_snapshot_bad_file_reports_line() {
        // Arrange
        let read = |_: &std::path::Path| -> std::io::Result<String> {
            Ok(format!(
                "draw-snapshot {}\n[nonsense]\n",
                crate::core::snapshot::VERSION
            ))
        };

        // Act
        let (snapshot, error) = startup_snapshot(Some(Path::new("bad.snap")), read);

        // Assert
        assert!(snapshot.is_none());
        let error = error.unwrap_or_default();
        assert!(
            error.contains("bad.snap") && error.contains("line 2"),
            "{error}"
        );
    }

    #[test]
    fn startup_snapshot_loads_valid_file() {
        // Arrange
        let mut editor = Editor::new();
        editor.apply(crate::core::command::Command::ToggleToolbar);
        let text = editor.snapshot().to_text();
        let read = move |_: &std::path::Path| -> std::io::Result<String> { Ok(text.clone()) };

        // Act
        let (snapshot, error) = startup_snapshot(Some(Path::new("ok.snap")), read);

        // Assert
        assert!(error.is_none(), "{error:?}");
        let loaded = snapshot.map(Editor::from_snapshot);
        assert_eq!(loaded, Some(editor));
    }

    // T233: `draw file.pdf`.

    /// T233 AC-2: `Ctrl+S` never writes over the PDF, and a PDF counts as
    /// something to open instead of the last drawing.
    #[test]
    fn pdf_argument_keeps_the_save_target_empty() {
        // Arrange: an empty file is the last drawing.
        let state =
            std::env::temp_dir().join(format!("draw-app-pdf-argument-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state);
        std::fs::create_dir_all(&state).unwrap_or_else(|err| panic!("{err}"));
        let last = state.join("last.draw");
        let pointer = state.join(crate::shell::drawing_store::LAST_FILE);
        for (path, text) in [
            (&last, String::new()),
            (&pointer, last.display().to_string()),
        ] {
            std::fs::write(path, text).unwrap_or_else(|err| panic!("{err}"));
        }
        let start = |pdf: Option<PathBuf>, tablet_ui: bool| {
            let options = Options {
                pdf,
                ..Options::default()
            };
            let mut editor = Editor::new();
            let inputs = StartupInputs::of(&options);
            let (save_path, store) = open_drawing(&mut editor, inputs, tablet_ui, Some(&state));
            assert_eq!(editor.document().len(), 0);
            let open = store.map(|store| store.path().map(Path::to_path_buf));
            (save_path, open)
        };
        let pdf = Some(state.join("Lista.pdf"));

        // Act, Assert: the tablet interface opens the last drawing only
        // without a PDF.
        assert_eq!(start(None, true), (None, Some(Some(last))));
        assert_eq!(start(pdf.clone(), true), (None, Some(None)));
        assert_eq!(start(pdf, false), (None, None));
        let _ = std::fs::remove_dir_all(&state);
    }

    /// T233 AC-2: the desktop interface draws the chooser alone, as the
    /// tablet interface does, and the messages of a PDF.
    #[test]
    fn pdf_chooser_and_messages_show_without_the_tablet_interface() {
        use crate::shell::recording::RecordingGpu;
        use draw_sys::android::pdf::{PdfInfo, PdfPageSize, PdfRequests};

        // Arrange
        let size = Vec2::new(1000.0, 700.0);
        let drawn = |shell: &TabletShell| {
            let mut ctx = RenderCtx::new(RecordingGpu::new());
            ctx.sync_window(WindowMetrics {
                width: size.x,
                height: size.y,
                scale: 1.0,
            });
            let mut editor = Editor::new();
            editor.handle(InputEvent::Resize { size });
            let mut frame = CachedFrame::new(1, false);
            let _ = frame.present(&mut ctx, &editor, size, 1.0, true, &[], shell);
            ctx.gpu_mut().take_calls()
        };
        let doc = must(PdfRequests::new().begin_open().ok(), "document");
        let choosing = |enabled: bool| {
            let page = PdfPageSize {
                width: 595.0,
                height: 842.0,
            };
            let info = PdfInfo {
                name: "Lista.pdf".to_owned(),
                pages: vec![page; 2],
            };
            let mut shell = TabletShell::new(enabled);
            let chooser = pdf_chooser::PdfChooser::new(doc, info, PdfEntry::Received);
            shell.pdf = PdfFlow::Choosing(chooser);
            shell
        };
        let blank = drawn(&TabletShell::new(false));

        // Act, Assert: the chooser.
        let desktop = drawn(&choosing(false));
        assert!(desktop != blank, "the chooser is not drawn");
        assert!(desktop == drawn(&choosing(true)), "not only the chooser");

        // Act, Assert: a message.
        let mut shell = TabletShell::new(false);
        shell.say_pdf(Message::done("Pages added: 2"), Instant::now());
        assert!(drawn(&shell) != blank, "the message is not drawn");
    }

    /// T233 AC-2: the button of a PDF message works in the desktop interface.
    #[test]
    fn pdf_message_takes_the_press_without_the_tablet_interface() {
        // Arrange
        let mut rig = ImeRig::new(false);
        let requests = draw_sys::android::pdf::PdfRequests::new().begin_open();
        let doc = must(requests.ok(), "document");
        let shell = &mut rig.state.tablet_shell;
        shell.pdf = PdfFlow::Importing(pdf_chooser::PdfImport {
            doc,
            name: "Lista".to_owned(),
            pages: vec![0, 1],
            done: 0,
            failed: Vec::new(),
            next_at: 0,
        });
        shell.say_pdf(Message::pdf_progress(1, 2), Instant::now());

        // Act
        let (button, _) = message_spots(&rig);
        tap_at(&mut rig, button);

        // Assert
        assert_eq!(rig.state.tablet_shell.pdf, PdfFlow::Idle);
        assert_eq!(rig.state.tablet_shell.pdf_closing, Some(doc));
        assert_eq!(rig.editor.document().len(), 0);
    }

    // T230: Android touch/pen overlay and dispatch.

    #[test]
    fn app_hover_cursor_ring_metrics_follow_tool_width_and_eraser() {
        // Arrange
        use crate::core::command::Command;
        use crate::core::geom::approx_eq;
        use crate::core::tools::eraser::ERASER_TOLERANCE_PX;
        use crate::shell::touch::HoverCursor;

        let mut editor = Editor::new();
        let pen_cursor = HoverCursor {
            pos: Vec2::new(120.0, 80.0),
            eraser: false,
            tilt: 0.2,
            orientation: 0.0,
        };
        let eraser_cursor = HoverCursor {
            eraser: true,
            ..pen_cursor
        };

        // Act
        let default_ring = hover_cursor_ring_metrics(&editor, pen_cursor);
        for _ in 0..5 {
            editor.apply(Command::WidthUp);
        }
        let thick_ring = hover_cursor_ring_metrics(&editor, pen_cursor);
        let barrel_eraser_ring = hover_cursor_ring_metrics(&editor, eraser_cursor);
        editor.apply(Command::SetTool(Tool::Eraser));
        let tool_eraser_ring = hover_cursor_ring_metrics(&editor, pen_cursor);

        // Assert
        assert!(default_ring.center.approx_eq(Vec2::new(120.0, 80.0), 1e-4));
        assert!(default_ring.radius >= 3.0);
        assert!(thick_ring.radius > default_ring.radius);
        assert!(approx_eq(
            thick_ring.radius,
            editor.style().width_px * 0.5,
            1e-4
        ));
        assert!(approx_eq(
            barrel_eraser_ring.radius,
            ERASER_TOLERANCE_PX,
            1e-4
        ));
        assert!(approx_eq(
            tool_eraser_ring.radius,
            ERASER_TOLERANCE_PX,
            1e-4
        ));
        assert_ne!(default_ring.color, barrel_eraser_ring.color);
    }

    fn app_test_touch_sample(
        pointer_id: i32,
        tool: draw_sys::android::input::ToolType,
        phase: draw_sys::android::input::TouchPhase,
        x: f32,
        y: f32,
        time_ms: u64,
    ) -> draw_sys::android::input::TouchSample {
        use draw_sys::android::input::{ToolType, TouchPhase, TouchSample};
        TouchSample {
            pointer_id,
            tool,
            phase,
            x,
            y,
            pressure: if matches!(tool, ToolType::Stylus | ToolType::Eraser) {
                0.6
            } else {
                1.0
            },
            size: 0.05,
            touch_major: 10.0,
            touch_minor: 10.0,
            tilt: 0.0,
            orientation: 0.0,
            stylus_primary: false,
            canceled: phase == TouchPhase::Cancel,
            historical: false,
            time_ms,
        }
    }

    struct TouchTestHarness {
        router: crate::shell::touch::TouchRouter,
        editor: Editor,
        overlay: TouchOverlay,
        now: Instant,
    }

    impl TouchTestHarness {
        fn new() -> Self {
            Self {
                router: crate::shell::touch::TouchRouter::new(
                    crate::shell::touch::TouchConfig::default(),
                ),
                editor: Editor::new(),
                overlay: TouchOverlay::default(),
                now: Instant::now(),
            }
        }

        fn feed(&mut self, samples: &[draw_sys::android::input::TouchSample]) {
            let mut actions = Vec::new();
            for &sample in samples {
                self.router
                    .handle_sample(sample, self.editor.tool(), &mut actions);
            }
            dispatch_touch_actions(&mut self.editor, &actions, &mut self.overlay, self.now);
        }

        fn tick_hold(&mut self, now_ms: u64) -> bool {
            let mut actions = Vec::new();
            let editor = &self.editor;
            let snapped =
                self.router
                    .tick_hold(now_ms, || is_preview_recognizable(editor), &mut actions);
            dispatch_touch_actions(&mut self.editor, &actions, &mut self.overlay, self.now);
            snapped
        }
    }

    #[test]
    fn app_dispatch_touch_actions_drives_editor_pen_pan_pinch_undo_redo_and_hold_recognize() {
        // Arrange
        use draw_sys::android::input::{ToolType, TouchPhase};

        let sample = app_test_touch_sample;
        let mut h = TouchTestHarness::new();

        // Act 1: stylus draws a straight line and holds 350 ms -> snaps to Shape::Line
        let mut stroke = vec![sample(
            1,
            ToolType::Stylus,
            TouchPhase::Down,
            100.0,
            100.0,
            0,
        )];
        for step in 1..=8 {
            let x = 100.0 + step as f32 * 20.0;
            stroke.push(sample(
                1,
                ToolType::Stylus,
                TouchPhase::Move,
                x,
                100.0,
                step * 10,
            ));
        }
        h.feed(&stroke);
        let snapped = h.tick_hold(450);
        h.feed(&[sample(
            1,
            ToolType::Stylus,
            TouchPhase::Up,
            260.0,
            100.0,
            470,
        )]);

        // Assert 1
        assert!(snapped);
        assert!(h.overlay.pulse_progress(h.now).is_some());
        assert_eq!(h.editor.document().len(), 1);
        assert!(matches!(
            h.editor.document().shapes().next().map(|(_, s)| s),
            Some(Shape::Line { .. })
        ));

        // Act 2: finger pan after palm grace window
        let offset_before_pan = h.editor.camera().offset();
        h.feed(&[
            sample(0, ToolType::Finger, TouchPhase::Down, 200.0, 200.0, 900),
            sample(0, ToolType::Finger, TouchPhase::Move, 260.0, 240.0, 920),
            sample(0, ToolType::Finger, TouchPhase::Up, 260.0, 240.0, 940),
        ]);
        assert!(
            !h.editor
                .camera()
                .offset()
                .approx_eq(offset_before_pan, 1e-3)
        );

        // Act 3: two-finger pinch zoom
        let zoom_before = h.editor.camera().zoom();
        h.feed(&[
            sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 200.0, 1000),
            sample(1, ToolType::Finger, TouchPhase::Down, 200.0, 200.0, 1005),
            sample(0, ToolType::Finger, TouchPhase::Move, 50.0, 200.0, 1025),
            sample(1, ToolType::Finger, TouchPhase::Move, 250.0, 200.0, 1025),
            sample(0, ToolType::Finger, TouchPhase::Up, 50.0, 200.0, 1045),
            sample(1, ToolType::Finger, TouchPhase::Up, 250.0, 200.0, 1050),
        ]);
        assert!(h.editor.camera().zoom() > zoom_before);

        // Act 4: two-finger tap Undo reverts RecognizeShape back to Stroke
        h.feed(&[
            sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 1200),
            sample(1, ToolType::Finger, TouchPhase::Down, 160.0, 100.0, 1210),
            sample(0, ToolType::Finger, TouchPhase::Up, 101.0, 100.0, 1270),
            sample(1, ToolType::Finger, TouchPhase::Up, 161.0, 100.0, 1280),
        ]);
        assert!(matches!(
            h.editor.document().shapes().next().map(|(_, s)| s),
            Some(Shape::Stroke { .. })
        ));

        // Act 5: three-finger tap Redo restores Shape::Line
        h.feed(&[
            sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 1500),
            sample(1, ToolType::Finger, TouchPhase::Down, 160.0, 100.0, 1510),
            sample(2, ToolType::Finger, TouchPhase::Down, 220.0, 100.0, 1520),
            sample(0, ToolType::Finger, TouchPhase::Up, 101.0, 100.0, 1570),
            sample(1, ToolType::Finger, TouchPhase::Up, 161.0, 100.0, 1580),
            sample(2, ToolType::Finger, TouchPhase::Up, 221.0, 100.0, 1590),
        ]);
        assert!(matches!(
            h.editor.document().shapes().next().map(|(_, s)| s),
            Some(Shape::Line { .. })
        ));
    }

    #[test]
    fn adr_t230_1_exists_and_records_arbitration_contract() {
        // Arrange
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("docs/decisions/ADR-T230-1 Android touch and pen input arbitration.md");

        // Act
        let Ok(text) = std::fs::read_to_string(&path) else {
            panic!("ADR-T230-1 must exist at {}", path.display());
        };

        // Assert
        for required in [
            "id: ADR-T230-1",
            "P1",
            "P2",
            "P3",
            "P4",
            "G1",
            "G2",
            "G4",
            "decode_motion_batch",
            "TouchRouter",
            "TouchOverlay",
        ] {
            assert!(
                text.contains(required),
                "ADR-T230-1 missing required contract token `{required}`"
            );
        }
    }

    // T231: adaptive tablet touch interface and overlay routing.

    #[test]
    fn app_tablet_ui_handle_snap_enlarges_resize_target_without_changing_desktop() {
        // Arrange
        use crate::core::command::Command;
        use crate::core::input::{Modifiers, PointerButton};

        let viewport = Vec2::new(1280.0, 800.0);
        let mut base = Editor::new();
        base.handle(InputEvent::Resize { size: viewport });
        base.apply(Command::SetTool(Tool::Rect));
        base.handle(InputEvent::PointerDown {
            pos: Vec2::new(300.0, 300.0),
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        });
        base.handle(InputEvent::PointerMove {
            pos: Vec2::new(500.0, 460.0),
            mods: Modifiers::NONE,
        });
        base.handle(InputEvent::PointerUp {
            pos: Vec2::new(500.0, 460.0),
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        });
        base.apply(Command::SetTool(Tool::Select));
        base.apply(Command::SelectAll);

        let orig_bounds = must(base.selection_bounds(), "selection bounds");
        let handles = must(base.selection_handles(), "selection handles");
        let br = must(
            handles
                .into_iter()
                .max_by(|a, b| (a.x + a.y).total_cmp(&(b.x + b.y))),
            "bottom-right handle",
        );

        // 16 dp outside the corner: misses desktop 10 px handle, hits tablet 48 dp box.
        let near = br + Vec2::new(16.0, 16.0);
        let dragged = br + Vec2::new(66.0, 66.0);
        let drag_events = [
            InputEvent::PointerDown {
                pos: near,
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            },
            InputEvent::PointerMove {
                pos: dragged,
                mods: Modifiers::NONE,
            },
            InputEvent::PointerUp {
                pos: dragged,
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            },
        ];

        // Act 1: desktop mode does NOT snap
        let mut desktop_editor = base.clone();
        let mut desktop_shell = TabletShell::new(false);
        let mut effects = Vec::new();
        for ev in drag_events.clone() {
            dispatch_with_shell(&mut desktop_editor, &mut desktop_shell, ev, &mut effects);
        }
        let desktop_shape_bounds = must(desktop_editor.document().shapes().next(), "rect shape")
            .1
            .bounds();

        // Act 2: tablet UI mode snaps PointerDown to handle center and resizes
        let mut tablet_editor = base;
        let mut tablet_shell = TabletShell::new(true);
        for ev in drag_events {
            dispatch_with_shell(&mut tablet_editor, &mut tablet_shell, ev, &mut effects);
        }
        let tablet_shape_bounds = must(tablet_editor.document().shapes().next(), "rect shape")
            .1
            .bounds();

        // Assert
        assert!(
            desktop_shape_bounds.max.approx_eq(orig_bounds.max, 1e-2),
            "desktop should not resize from 16px outside handle: {desktop_shape_bounds:?} vs {orig_bounds:?}"
        );
        assert!(
            tablet_shape_bounds.max.x > orig_bounds.max.x + 30.0
                && tablet_shape_bounds.max.y > orig_bounds.max.y + 30.0,
            "tablet should resize via 48dp handle snap: {tablet_shape_bounds:?} vs {orig_bounds:?}"
        );
    }

    #[test]
    fn app_desktop_mode_keeps_classic_toolbar_when_tablet_ui_is_off() {
        // Arrange
        use crate::core::input::{Modifiers, PointerButton};

        #[cfg(not(target_os = "android"))]
        assert!(!tablet_ui_enabled(false));
        assert!(tablet_ui_enabled(true));

        let viewport = Vec2::new(1280.0, 800.0);
        let mut editor = Editor::new();
        editor.handle(InputEvent::Resize { size: viewport });
        let mut shell = TabletShell::new(false);
        let mut effects = Vec::new();

        // Act 1: click classic left toolbar Rect button
        let rect_btn = must(
            toolbar::layout(viewport)
                .into_iter()
                .find(|b| b.kind == toolbar::ButtonKind::Tool(Tool::Rect)),
            "classic Rect button",
        );
        dispatch_with_shell(
            &mut editor,
            &mut shell,
            InputEvent::PointerDown {
                pos: rect_btn.rect.center(),
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            },
            &mut effects,
        );
        assert_eq!(editor.tool(), Tool::Rect);

        // Act 2: drag across top-center where tablet dock would sit -> draws on canvas
        for ev in [
            InputEvent::PointerDown {
                pos: Vec2::new(600.0, 24.0),
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            },
            InputEvent::PointerMove {
                pos: Vec2::new(720.0, 120.0),
                mods: Modifiers::NONE,
            },
            InputEvent::PointerUp {
                pos: Vec2::new(720.0, 120.0),
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            },
        ] {
            dispatch_with_shell(&mut editor, &mut shell, ev, &mut effects);
        }

        // Assert
        assert_eq!(editor.document().len(), 1);
    }

    fn must<T>(opt: Option<T>, msg: &str) -> T {
        let Some(value) = opt else {
            panic!("{msg}");
        };
        value
    }

    fn dock_control_center(
        dock: &crate::shell::tablet_ui::DockLayout,
        kind: crate::shell::tablet_ui::DockControlKind,
        label: &str,
    ) -> Vec2 {
        must(dock.controls.iter().find(|c| c.kind == kind), label)
            .rect
            .center()
    }

    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one walk through the whole tablet UI, each step on the state of the last"
    )]
    fn app_tablet_ui_end_to_end_routes_dock_selection_bar_palette_and_pages_panel() {
        // Arrange
        use crate::core::command::Command;
        use crate::core::input::{Modifiers, PointerButton};
        use crate::shell::pages_panel;
        use crate::shell::settings::{self, SettingChoice};
        use crate::shell::tablet_ui::{
            ActivePopover, DockControlKind, SelectionControlKind, layout_dock, layout_page_buttons,
            layout_popover, layout_selection_bar,
        };
        use draw_sys::android::lifecycle::SafeInsets;

        let viewport = Vec2::new(1280.0, 800.0);
        let mut editor = Editor::new();
        editor.handle(InputEvent::Resize { size: viewport });
        let mut shell = TabletShell::new(true);
        shell.insets = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 0.0,
            right: 0.0,
        };
        let mut effects = Vec::new();
        let down = |pos: Vec2| InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        };

        // Act 1: tap the Shapes button, which shows Rect, and draw a shape
        shell.ui.last_shape = Some(Tool::Rect);
        let dock = layout_dock(viewport, shell.insets, &shell.ui, &editor);
        let rect_pos = dock_control_center(&dock, DockControlKind::Shape(Tool::Rect), "dock Rect");
        dispatch_with_shell(&mut editor, &mut shell, down(rect_pos), &mut effects);
        assert_eq!(editor.tool(), Tool::Rect);

        for ev in [
            down(Vec2::new(320.0, 320.0)),
            InputEvent::PointerMove {
                pos: Vec2::new(500.0, 460.0),
                mods: Modifiers::NONE,
            },
            InputEvent::PointerUp {
                pos: Vec2::new(500.0, 460.0),
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            },
        ] {
            dispatch_with_shell(&mut editor, &mut shell, ev, &mut effects);
        }
        assert_eq!(editor.document().len(), 1);
        editor.apply(Command::SetTool(Tool::Select));
        editor.apply(Command::SelectAll);

        // Act 2: tap Duplicate on contextual selection bar
        let dock = layout_dock(viewport, shell.insets, &shell.ui, &editor);
        let bar = must(
            layout_selection_bar(viewport, shell.insets, &dock, &shell.ui, &editor),
            "selection bar visible",
        );
        let dup_pos = must(
            bar.controls
                .iter()
                .find(|c| c.kind == SelectionControlKind::Duplicate),
            "Duplicate button",
        )
        .rect
        .center();
        dispatch_with_shell(&mut editor, &mut shell, down(dup_pos), &mut effects);
        assert_eq!(editor.document().len(), 2);

        // Act 3: open the Pages panel and add a blank page
        let buttons = layout_page_buttons(viewport, shell.insets, &shell.ui, &editor);
        let number_pos = must(buttons, "page buttons").number.center();
        dispatch_with_shell(&mut editor, &mut shell, down(number_pos), &mut effects);
        let panel = must(shell.pages.as_ref(), "Pages panel");
        let hand = shell.ui.handedness;
        let found = pages_panel::layout(panel, &editor, viewport, shell.insets, hand);
        let add_pos = must(found.add, "Blank page card").center();
        let lift = InputEvent::PointerUp {
            pos: add_pos,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        };
        dispatch_with_shell(&mut editor, &mut shell, down(add_pos), &mut effects);
        dispatch_with_shell(&mut editor, &mut shell, lift, &mut effects);
        assert_eq!(shell.pages, None);
        assert_eq!((editor.page_count(), editor.page()), (2, 1));
        assert!(editor.page_has_shapes(0));
        assert!(!editor.page_has_shapes(1));

        // Act 4: open the settings, let a finger draw, dismiss on outside tap
        let dock = layout_dock(viewport, shell.insets, &shell.ui, &editor);
        let name = DockControlKind::OpenPopover(ActivePopover::Drawing);
        let name_pos = dock_control_center(&dock, name, "name of the drawing");
        dispatch_with_shell(&mut editor, &mut shell, down(name_pos), &mut effects);
        let menu = must(layout_popover(&dock, &shell.ui, &editor), "drawing menu");
        let row =
            DockControlKind::DrawingMenu(crate::shell::drawing_menu::DrawingMenuAction::Settings);
        let settings_pos = must(menu.controls.iter().find(|c| c.kind == row), "Settings")
            .rect
            .center();
        dispatch_with_shell(&mut editor, &mut shell, down(settings_pos), &mut effects);
        assert!(shell.settings_open);

        let panel = settings::layout(viewport, shell.insets);
        let draws = SettingChoice::Finger(true);
        let finger_pos = must(panel.choices.iter().find(|c| c.0 == draws), "Draws")
            .1
            .center();
        assert!(!shell.finger_draws);
        dispatch_with_shell(&mut editor, &mut shell, down(finger_pos), &mut effects);
        assert!(shell.finger_draws);

        dispatch_with_shell(
            &mut editor,
            &mut shell,
            down(Vec2::new(2.0, 2.0)),
            &mut effects,
        );
        assert!(!shell.settings_open);
        assert!(editor.palette().is_none());
    }

    #[test]
    fn adr_t231_1_exists_and_records_touch_interface_contract() {
        // Arrange
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "docs/decisions/ADR-T231-1 Adaptive tablet touch interface and overlay routing.md",
        );

        // Act
        let Ok(text) = std::fs::read_to_string(&path) else {
            panic!("ADR-T231-1 must exist at {}", path.display());
        };

        // Assert
        for required in [
            "id: ADR-T231-1",
            "T1",
            "T2",
            "M1",
            "M2",
            "M3",
            "M4",
            "L1",
            "L2",
            "TouchMetrics",
            "safe_rect",
            "system_gesture_exclusion_rects",
            "SizeClass",
            "DockEdge",
            "Handedness",
            "PaletteCategory",
            "QuickAction",
            "TouchPaletteState",
        ] {
            assert!(
                text.contains(required),
                "ADR-T231-1 missing required contract token `{required}`"
            );
        }
    }

    #[test]
    fn cached_frame_rotation_clears_window_and_rebuilds_document_layer() {
        use crate::shell::recording::{GpuCall, RecordingGpu};
        use draw_gfx::gpu::{Command, View};

        // Arrange: tablet shell starting in landscape 1280x800 @ 1.5x (1920x1200 px).
        let mut ctx = RenderCtx::new(RecordingGpu::new());
        let mut editor = Editor::new();
        let mut frame = CachedFrame::new(1, false);
        let shell = TabletShell::new(true);
        let canvas_clear = hex_color(theme::CANVAS);

        let has_window_clear = |calls: &[GpuCall], expected_view: View| {
            calls.iter().any(|call| match call {
                GpuCall::Submit { commands } => commands.iter().any(|cmd| {
                    matches!(
                        cmd,
                        Command::BeginPass {
                            target: None,
                            view,
                            clear: Some(color),
                        } if approx_eq(view.width, expected_view.width, 1e-3)
                            && approx_eq(view.height, expected_view.height, 1e-3)
                            && approx_eq(color.r, canvas_clear.r, 1e-4)
                            && approx_eq(color.g, canvas_clear.g, 1e-4)
                            && approx_eq(color.b, canvas_clear.b, 1e-4)
                            && approx_eq(color.a, canvas_clear.a, 1e-4)
                    )
                }),
                GpuCall::CreateBuffer { .. }
                | GpuCall::CreateTexture { .. }
                | GpuCall::WriteTexture { .. }
                | GpuCall::CreateTarget { .. }
                | GpuCall::Pipeline { .. }
                | GpuCall::SetFilter { .. }
                | GpuCall::ReadTexture { .. } => false,
            })
        };

        let target_sizes = |calls: &[GpuCall]| -> Vec<(u32, u32)> {
            calls
                .iter()
                .filter_map(|call| match call {
                    GpuCall::CreateTarget { desc, .. } => Some((desc.width, desc.height)),
                    GpuCall::CreateBuffer { .. }
                    | GpuCall::CreateTexture { .. }
                    | GpuCall::WriteTexture { .. }
                    | GpuCall::Pipeline { .. }
                    | GpuCall::SetFilter { .. }
                    | GpuCall::ReadTexture { .. }
                    | GpuCall::Submit { .. } => None,
                })
                .collect()
        };

        // Act 1: initial landscape frame.
        let land_vp = Vec2::new(1280.0, 800.0);
        let land_view = View {
            width: land_vp.x,
            height: land_vp.y,
        };
        ctx.set_window(land_view, 1.5);
        editor.handle(InputEvent::Resize { size: land_vp });
        let _ = frame.present(&mut ctx, &editor, land_vp, 1.5, true, &[], &shell);
        let land_calls = ctx.gpu_mut().take_calls();

        // Assert 1: document layer is landscape and FBO 0 is cleared to theme::CANVAS.
        let land_targets = target_sizes(&land_calls);
        assert!(
            land_targets.iter().any(|&(w, h)| w > h),
            "expected landscape document target, got {land_targets:?}"
        );
        assert!(
            has_window_clear(&land_calls, land_view),
            "expected FBO 0 clear on initial landscape frame"
        );

        // Act 2: rotate to portrait 800x1280 @ 1.5x (1200x1920 px).
        let port_vp = Vec2::new(800.0, 1280.0);
        let port_view = View {
            width: port_vp.x,
            height: port_vp.y,
        };
        ctx.set_window(port_view, 1.5);
        editor.handle(InputEvent::Resize { size: port_vp });
        let _ = frame.present(&mut ctx, &editor, port_vp, 1.5, false, &[], &shell);
        let port_calls = ctx.gpu_mut().take_calls();

        // Assert 2: document layer rebuilt for portrait and FBO 0 cleared across portrait viewport.
        let port_targets = target_sizes(&port_calls);
        assert!(
            port_targets.iter().any(|&(w, h)| h > w),
            "expected rebuilt portrait document target, got {port_targets:?}"
        );
        assert!(
            has_window_clear(&port_calls, port_view),
            "expected FBO 0 clear on portrait rotation frame"
        );

        // Act 3: rotate back to landscape 1280x800 @ 1.5x.
        ctx.set_window(land_view, 1.5);
        editor.handle(InputEvent::Resize { size: land_vp });
        let _ = frame.present(&mut ctx, &editor, land_vp, 1.5, false, &[], &shell);
        let back_calls = ctx.gpu_mut().take_calls();

        // Assert 3: document layer rebuilt for landscape again and FBO 0 cleared.
        let back_targets = target_sizes(&back_calls);
        assert!(
            back_targets.iter().any(|&(w, h)| w > h),
            "expected rebuilt landscape document target, got {back_targets:?}"
        );
        assert!(
            has_window_clear(&back_calls, land_view),
            "expected FBO 0 clear after rotating back to landscape"
        );
    }

    struct PollMutatingPlatform {
        metrics: WindowMetrics,
        insets: draw_sys::android::lifecycle::SafeInsets,
        pending_rotation: Option<(WindowMetrics, draw_sys::android::lifecycle::SafeInsets)>,
        redraw_needed: bool,
        debug_log: Option<String>,
    }

    impl Platform for PollMutatingPlatform {
        fn poll(&mut self, out: &mut Vec<RawEvent>) {
            if let Some((metrics, insets)) = self.pending_rotation.take() {
                self.metrics = metrics;
                self.insets = insets;
                self.redraw_needed = true;
                self.debug_log = Some("android rotation 1200x1920".to_owned());
                out.push(RawEvent::Resize(metrics));
            }
        }

        fn window(&mut self) -> WindowMetrics {
            self.metrics
        }

        fn clipboard_text(&mut self) -> Option<String> {
            None
        }

        fn set_clipboard_text(&mut self, _text: &str) {}

        fn set_clipboard_png(&mut self, _png: &[u8]) {}

        fn schedule_update(&mut self) {}

        fn next_frame(&mut self) -> impl std::future::Future<Output = ()> {
            std::future::ready(())
        }

        fn safe_insets(&self) -> draw_sys::android::lifecycle::SafeInsets {
            self.insets
        }

        fn take_redraw_needed(&mut self) -> bool {
            std::mem::take(&mut self.redraw_needed)
        }

        fn take_debug_log(&mut self) -> Option<String> {
            self.debug_log.take()
        }
    }

    #[test]
    fn gather_input_applies_poll_resize_and_insets_in_same_frame() {
        use draw_sys::android::lifecycle::SafeInsets;

        // Arrange: start in landscape; arm a rotation that only takes effect during poll().
        let landscape = WindowMetrics {
            width: 1280.0,
            height: 800.0,
            scale: 1.5,
        };
        let portrait = WindowMetrics {
            width: 800.0,
            height: 1280.0,
            scale: 1.5,
        };
        let mut platform = PollMutatingPlatform {
            metrics: landscape,
            insets: SafeInsets {
                top: 28.0,
                bottom: 16.0,
                left: 0.0,
                right: 0.0,
            },
            pending_rotation: None,
            redraw_needed: false,
            debug_log: None,
        };
        let mut editor = Editor::new();
        let mut collector = Collector::new();
        let mut laser = LaserLayer::new();
        let mut state = InputState::default();

        // Frame 1: settles landscape.
        let frame1 = gather_input(
            &mut platform,
            &mut collector,
            &mut editor,
            &mut state,
            &mut laser,
        );
        assert!(frame1.viewport.approx_eq(Vec2::new(1280.0, 800.0), 1e-3));

        // Act: arm portrait rotation + new insets delivered during Frame 2's poll().
        platform.pending_rotation = Some((
            portrait,
            SafeInsets {
                top: 32.0,
                bottom: 20.0,
                left: 0.0,
                right: 0.0,
            },
        ));
        let frame2 = gather_input(
            &mut platform,
            &mut collector,
            &mut editor,
            &mut state,
            &mut laser,
        );

        // Assert: metrics, viewport, editor, insets, and debug log all reflect portrait
        // in the very same frame (no 1-frame lag).
        assert!(approx_eq(frame2.metrics.width, 800.0, 1e-3));
        assert!(approx_eq(frame2.metrics.height, 1280.0, 1e-3));
        assert!(frame2.viewport.approx_eq(Vec2::new(800.0, 1280.0), 1e-3));
        assert!(editor.viewport().approx_eq(Vec2::new(800.0, 1280.0), 1e-3));
        assert!(approx_eq(state.tablet_shell.insets.top, 32.0, 1e-3));
        assert!(approx_eq(state.tablet_shell.insets.bottom, 20.0, 1e-3));
        assert!(frame2.dirty);
        assert!(platform.debug_log.is_none());

        // Act: redraw_needed alone (without resize) also marks the frame dirty.
        platform.redraw_needed = true;
        let frame3 = gather_input(
            &mut platform,
            &mut collector,
            &mut editor,
            &mut state,
            &mut laser,
        );
        assert!(frame3.dirty);
    }

    // T236: soft keyboard and TeX accessory bar.

    use draw_sys::android::ime::{ImeEvent, ImeState};
    use draw_sys::platform::RawButton;

    /// A platform with a soft keyboard, a clipboard and queued input.
    struct ImePlatform {
        events: Vec<RawEvent>,
        batches: Vec<MotionBatch>,
        ime_bottom: f32,
        clipboard: Option<String>,
        /// What the system says about the clip; `None` where it says nothing.
        clip: Option<ClipInfo>,
        /// How often the description and the content were asked for (T261).
        infos: usize,
        reads: usize,
        /// The texts draw put on the clipboard.
        written: Vec<String>,
        ime_calls: Vec<bool>,
        restarts: usize,
        /// Presses of Back that wait (T245).
        backs: u32,
        /// The keyboard state that Android keeps (T282).
        ime: ImeState,
        /// How often the next frame was asked for, and the waits of the loop
        /// (T263).
        updates: usize,
        wakes: Vec<Option<Duration>>,
    }

    impl Platform for ImePlatform {
        fn wake_within(&mut self, after: Option<Duration>) {
            self.wakes.push(after);
        }

        fn set_ime_selecting(&mut self, selecting: bool) {
            self.ime.set_selecting(selecting);
        }

        fn has_hardware_keyboard(&self) -> bool {
            self.ime.hardware_keyboard()
        }

        fn clip_info(&mut self) -> Option<ClipInfo> {
            self.infos += 1;
            self.clip
        }

        fn take_back(&mut self) -> bool {
            let waits = self.backs > 0;
            self.backs = self.backs.saturating_sub(1);
            waits
        }

        fn poll(&mut self, out: &mut Vec<RawEvent>) {
            out.append(&mut self.events);
        }

        fn window(&mut self) -> WindowMetrics {
            WindowMetrics {
                width: 1280.0,
                height: 800.0,
                scale: 1.0,
            }
        }

        fn clipboard_text(&mut self) -> Option<String> {
            self.reads += 1;
            self.clipboard.clone()
        }

        fn set_clipboard_text(&mut self, text: &str) {
            self.written.push(text.to_owned());
            self.clipboard = Some(text.to_owned());
            if let Some(clip) = &mut self.clip {
                *clip = ClipInfo {
                    kind: ClipKind::Text,
                    own: true,
                    stamp: clip.stamp + 1,
                };
            }
        }

        fn set_clipboard_png(&mut self, _png: &[u8]) {}

        fn schedule_update(&mut self) {
            self.updates += 1;
        }

        fn next_frame(&mut self) -> impl std::future::Future<Output = ()> {
            std::future::ready(())
        }

        fn drain_motion_batches(&mut self, out: &mut Vec<MotionBatch>) {
            out.append(&mut self.batches);
        }

        fn set_ime_visible(&mut self, visible: bool) {
            self.ime_calls.push(visible);
            self.ime.set_visible(visible);
        }

        fn restart_ime(&mut self) {
            self.restarts += 1;
            self.ime.restart();
        }

        fn ime_inset_bottom_dp(&self) -> f32 {
            self.ime_bottom
        }
    }

    /// The input phase of the loop over an [`ImePlatform`].
    struct ImeRig {
        platform: ImePlatform,
        collector: Collector,
        editor: Editor,
        laser: LaserLayer,
        state: InputState,
    }

    impl ImeRig {
        /// Where the tests open a text block: low, but above a closed keyboard.
        const TEXT_POS: Vec2 = Vec2::new(640.0, 600.0);

        fn new(tablet_ui: bool) -> Self {
            let mut rig = Self {
                platform: ImePlatform {
                    events: Vec::new(),
                    batches: Vec::new(),
                    ime_bottom: 0.0,
                    clipboard: None,
                    clip: None,
                    infos: 0,
                    reads: 0,
                    written: Vec::new(),
                    ime_calls: Vec::new(),
                    restarts: 0,
                    backs: 0,
                    ime: ImeState::default(),
                    updates: 0,
                    wakes: Vec::new(),
                },
                collector: Collector::new(),
                editor: Editor::new(),
                laser: LaserLayer::new(),
                state: InputState {
                    tablet_shell: TabletShell::new(tablet_ui),
                    ..InputState::default()
                },
            };
            rig.frame();
            rig.editor
                .apply(crate::core::command::Command::SetTool(Tool::Text));
            rig
        }

        fn frame(&mut self) {
            let _ = self.gather();
        }

        fn gather(&mut self) -> Gathered {
            gather_input(
                &mut self.platform,
                &mut self.collector,
                &mut self.editor,
                &mut self.state,
                &mut self.laser,
            )
        }

        fn settle(&mut self) {
            for _ in 0..3 {
                self.frame();
            }
        }

        /// One touch-screen tap: down in one frame, up in the next.
        fn tap(&mut self, tool: ToolType, pos: Vec2, time_ms: u64) {
            use draw_sys::android::input::MotionAction;

            for (action, time_ms) in [
                (MotionAction::Down, time_ms),
                (MotionAction::Up, time_ms + 40),
            ] {
                self.queue_touch(action, tool, pos, time_ms);
                self.frame();
            }
        }

        /// Queues one touch-screen event for the next frame.
        fn queue_touch(
            &mut self,
            action: draw_sys::android::input::MotionAction,
            tool: ToolType,
            pos: Vec2,
            time_ms: u64,
        ) {
            self.queue_pointers(action, 0, &[(tool, pos)], time_ms);
        }

        /// Queues one touch-screen event of several pointers, whose ids are
        /// their places in `pointers`; `action_index` is the one it is about.
        fn queue_pointers(
            &mut self,
            action: draw_sys::android::input::MotionAction,
            action_index: usize,
            pointers: &[(ToolType, Vec2)],
            time_ms: u64,
        ) {
            use draw_sys::android::input::PointerSample;

            let current = (0..)
                .zip(pointers)
                .map(|(pointer_id, &(tool, pos))| PointerSample {
                    pointer_id,
                    tool,
                    x: pos.x,
                    y: pos.y,
                    pressure: 0.5,
                    size: 0.01,
                    touch_major: 8.0,
                    touch_minor: 8.0,
                    tilt: 0.0,
                    orientation: 0.0,
                });
            self.platform.batches.push(MotionBatch {
                action,
                action_index,
                flags: 0,
                button_state: 0,
                time_ms,
                history: Vec::new(),
                current: current.collect(),
            });
        }

        /// One event of the soft keyboard, through its state, and a frame.
        fn ime(&mut self, event: ImeEvent) {
            self.platform.ime.apply(event, &mut self.platform.events);
            self.frame();
        }

        fn click(&mut self, pos: Vec2) {
            self.drag(RawButton::Left, pos, pos);
        }

        fn drag(&mut self, button: RawButton, from: Vec2, to: Vec2) {
            let press = |pos: Vec2, down| RawEvent::Button {
                button,
                x: pos.x,
                y: pos.y,
                down,
            };
            self.platform.events.extend([
                RawEvent::PointerMove {
                    x: from.x,
                    y: from.y,
                },
                press(from, true),
            ]);
            self.frame();
            self.platform
                .events
                .push(RawEvent::PointerMove { x: to.x, y: to.y });
            self.frame();
            self.platform.events.push(press(to, false));
            self.frame();
        }

        fn type_char(&mut self, ch: char) {
            self.platform.events.push(RawEvent::Char {
                ch,
                mods: draw_sys::platform::RawMods::default(),
                repeat: false,
            });
            self.frame();
        }

        fn bar(&self) -> crate::shell::tablet_ui::TexBarLayout {
            let shell = &self.state.tablet_shell;
            must(
                tablet_ui::layout_tex_bar(
                    self.editor.viewport(),
                    shell.insets,
                    &shell.ui,
                    &self.editor,
                ),
                "TeX bar",
            )
        }

        fn tex_key_center(&self, key: crate::shell::tablet_ui::TexKey) -> Vec2 {
            must(self.bar().controls.iter().find(|c| c.key == key), "TeX key")
                .rect
                .center()
        }

        fn text(&self) -> &str {
            must(self.editor.text_edit(), "open text").text()
        }

        /// Bottom of the caret on the screen.
        fn caret_y(&self) -> f32 {
            let [_, bottom] = must(self.editor.text_caret(), "caret");
            self.editor.camera().world_to_screen(bottom).y
        }
    }

    #[test]
    fn ime_sync_shows_on_enter_and_hides_on_leave_once() {
        // Arrange
        let mut sync = ImeSync::default();

        // Act / Assert
        for (editing, expected) in [
            (false, None),
            (true, Some(true)),
            (true, None),
            (false, Some(false)),
            (false, None),
            (true, Some(true)),
        ] {
            assert_eq!(sync.step(editing, false), expected);
        }
    }

    #[test]
    fn ime_sync_tap_while_editing_shows_again() {
        // Arrange
        let mut sync = ImeSync::default();

        // Act / Assert
        assert_eq!(sync.step(false, true), None);
        assert_eq!(sync.step(true, true), Some(true));
        assert_eq!(sync.step(true, false), None);
        assert_eq!(sync.step(true, true), Some(true));
        assert_eq!(sync.step(false, true), Some(false));
        assert_eq!(sync.step(false, true), None);
    }

    #[test]
    fn app_text_tool_tap_requests_ime_and_done_hides_it() {
        use crate::shell::tablet_ui::TexKey;

        for tool in [ToolType::Stylus, ToolType::Finger] {
            // Arrange
            let mut rig = ImeRig::new(true);
            assert_eq!(rig.platform.ime_calls, [] as [bool; 0]);

            // Act / Assert: a tap opens a text block and the keyboard.
            rig.tap(tool, ImeRig::TEXT_POS, 1_000);
            assert!(rig.editor.text_edit().is_some(), "{tool:?}");
            assert_eq!(rig.platform.ime_calls, [true], "{tool:?}");

            // A second tap brings back a keyboard the user dismissed.
            rig.tap(tool, ImeRig::TEXT_POS, 3_000);
            assert!(rig.editor.text_edit().is_some(), "{tool:?}");
            assert_eq!(rig.platform.ime_calls, [true, true], "{tool:?}");

            // Done is not a canvas tap: it closes both.
            let done = rig.tex_key_center(TexKey::Done);
            rig.tap(ToolType::Finger, done, 5_000);
            rig.settle();
            assert!(rig.editor.text_edit().is_none(), "{tool:?}");
            assert_eq!(rig.platform.ime_calls, [true, true, false], "{tool:?}");
        }
    }

    // ---- T281 select words and lines by clicks -----------------------------

    /// The screen point in the middle of column `col` of the open one-line
    /// text "hello world".
    fn hello_col(rig: &ImeRig, col: f32) -> Vec2 {
        let b = must(rig.editor.text_edit(), "open text").bounds();
        let x = b.min.x + (col + 0.5) * (b.max.x - b.min.x) / 11.0;
        rig.editor
            .camera()
            .world_to_screen(Vec2::new(x, b.center().y))
    }

    fn selected_text(rig: &ImeRig) -> Option<&str> {
        must(rig.editor.text_edit(), "open text").selected_text()
    }

    #[test]
    fn double_click_in_an_open_text_selects_the_word() {
        // Arrange
        let mut rig = ImeRig::new(false);
        rig.click(ImeRig::TEXT_POS);
        "hello world".chars().for_each(|ch| rig.type_char(ch));
        let pos = hello_col(&rig, 7.0);

        // Act / Assert: the frames of a test take far less than 400 ms.
        for want in [None, Some("world"), Some("hello world"), None] {
            rig.click(pos);
            assert_eq!(selected_text(&rig), want);
        }

        // One second later the row starts again.
        let started = rig.state.started.checked_sub(Duration::from_secs(1));
        rig.state.started = must(started, "an earlier instant");
        rig.click(pos);
        assert_eq!(selected_text(&rig), None);
        rig.click(pos);
        assert_eq!(selected_text(&rig), Some("world"));
    }

    /// A rig with "hello world" open, typed after a tap of `tool` at 1 s.
    fn tapped_hello(tool: ToolType) -> ImeRig {
        let mut rig = ImeRig::new(true);
        rig.tap(tool, ImeRig::TEXT_POS, 1_000);
        "hello world".chars().for_each(|ch| rig.type_char(ch));
        rig.settle();
        rig
    }

    #[test]
    fn pen_and_finger_double_tap_select_the_word() {
        for tool in [ToolType::Stylus, ToolType::Finger] {
            let mut rig = tapped_hello(tool);
            let pos = hello_col(&rig, 7.0);

            for (time_ms, want) in [
                (3_000, None),
                (3_200, Some("world")),
                (3_400, Some("hello world")),
            ] {
                rig.tap(tool, pos, time_ms);
                assert_eq!(selected_text(&rig), want, "{tool:?} at {time_ms}");
            }

            // 11 dp apart is still one place for a tap.
            rig.tap(tool, pos, 5_000);
            rig.tap(tool, pos + Vec2::new(11.0, 0.0), 5_200);
            assert_eq!(selected_text(&rig), Some("world"), "{tool:?}");
        }
    }

    #[test]
    fn taps_apart_by_time_or_place_are_single() {
        for tool in [ToolType::Stylus, ToolType::Finger] {
            for (dx, after_ms) in [(0.0, 401), (14.0, 200)] {
                let mut rig = tapped_hello(tool);
                let pos = hello_col(&rig, 7.0);

                rig.tap(tool, pos, 3_000);
                rig.tap(tool, pos + Vec2::new(dx, 0.0), 3_000 + after_ms);

                assert_eq!(selected_text(&rig), None, "{tool:?}: {dx}, {after_ms}");
                assert_eq!(rig.text(), "hello world");
            }
        }
    }

    // ---- T282 select text by touch -----------------------------------------

    use crate::core::tools::text::TextEnd;
    use crate::shell::text_selection::{self, TextHandle, TextTouch};
    use draw_sys::android::input::MotionAction;

    const FULL_TEXT_BAR: [SelectionControlKind; 4] = [
        SelectionControlKind::Cut,
        SelectionControlKind::Copy,
        SelectionControlKind::Paste,
        SelectionControlKind::SelectAll,
    ];
    const SHORT_TEXT_BAR: [SelectionControlKind; 2] =
        [SelectionControlKind::Paste, SelectionControlKind::SelectAll];

    /// [`tapped_hello`] with "world" selected by a double tap at 3 s.
    fn tapped_world(tool: ToolType) -> ImeRig {
        let mut rig = tapped_hello(tool);
        let pos = hello_col(&rig, 7.0);
        rig.tap(tool, pos, 3_000);
        rig.tap(tool, pos, 3_200);
        assert_eq!(selected_text(&rig), Some("world"), "{tool:?}");
        rig
    }

    fn text_handles(rig: &ImeRig) -> Vec<TextHandle> {
        let (view, shell) = (rig.editor.viewport(), &rig.state.tablet_shell);
        let free = text_selection::free_area(view, shell.insets, &shell.ui, &rig.editor);
        text_selection::handles(&rig.editor, free)
    }

    /// The middle of the area to touch of the handle at `end`.
    fn handle_spot(rig: &ImeRig, end: TextEnd) -> Vec2 {
        let handles = text_handles(rig);
        must(handles.iter().find(|h| h.end == end), "handle")
            .touch
            .center()
    }

    /// The buttons of the bar of the open text, with their middles.
    fn text_bar(rig: &ImeRig) -> Vec<(SelectionControlKind, Vec2)> {
        let (view, shell) = (rig.editor.viewport(), &rig.state.tablet_shell);
        let dock = tablet_ui::layout_dock(view, shell.insets, &shell.ui, &rig.editor);
        let bar =
            text_selection::layout_text_bar(view, shell.insets, &dock, &shell.ui, &rig.editor);
        let controls = bar.map_or_else(Vec::new, |bar| bar.controls);
        controls.iter().map(|c| (c.kind, c.rect.center())).collect()
    }

    fn text_bar_kinds(rig: &ImeRig) -> Vec<SelectionControlKind> {
        text_bar(rig).into_iter().map(|(kind, _)| kind).collect()
    }

    fn tap_text_bar(rig: &mut ImeRig, kind: SelectionControlKind, time_ms: u64) {
        let bar = text_bar(rig);
        let (_, spot) = *must(bar.iter().find(|(k, _)| *k == kind), "text bar button");
        rig.tap(ToolType::Finger, spot, time_ms);
        rig.frame();
    }

    /// The middle of the caret on the screen.
    fn caret_spot(rig: &ImeRig) -> Vec2 {
        let [top, bottom] = must(rig.editor.text_caret(), "caret");
        rig.editor.camera().world_to_screen((top + bottom) * 0.5)
    }

    /// The width of one column of "hello world" on the screen.
    fn hello_step(rig: &ImeRig) -> Vec2 {
        hello_col(rig, 1.0) - hello_col(rig, 0.0)
    }

    fn touch_drag(rig: &mut ImeRig, tool: ToolType, from: Vec2, to: Vec2, time_ms: u64) {
        for (action, pos, after_ms) in [
            (MotionAction::Down, from, 0),
            (MotionAction::Move, from + (to - from) * 0.5, 20),
            (MotionAction::Move, to, 40),
            (MotionAction::Up, to, 60),
        ] {
            rig.queue_touch(action, tool, pos, time_ms + after_ms);
            rig.frame();
        }
    }

    /// T282 AC-1.
    #[test]
    fn finger_and_pen_drag_the_text_handles() {
        for tool in [ToolType::Stylus, ToolType::Finger] {
            // Arrange
            let mut rig = tapped_world(tool);
            let step = hello_step(&rig);

            // Act / Assert: the start, the end, and the start past the end.
            for (end, columns, want, time_ms) in [
                (TextEnd::Start, -3.0, 3..11, 5_000),
                (TextEnd::End, -2.0, 3..9, 7_000),
                (TextEnd::Start, 8.0, 9..11, 9_000),
            ] {
                let from = handle_spot(&rig, end);
                touch_drag(&mut rig, tool, from, from + step * columns, time_ms);
                let selection = must(rig.editor.text_edit(), "open text").selection();
                assert_eq!(selection, Some(want), "{tool:?} {end:?}");
            }
            assert_eq!(rig.text(), "hello world");
            assert_eq!(text_handles(&rig).len(), 2);
        }
    }

    /// T282 AC-1.
    #[test]
    fn tap_on_a_text_handle_keeps_the_selection() {
        for tool in [ToolType::Stylus, ToolType::Finger] {
            let mut rig = tapped_world(tool);

            // Off the middle too, and twice in a row.
            for (end, dy, time_ms) in [
                (TextEnd::Start, 0.0, 5_000),
                (TextEnd::Start, 0.0, 5_200),
                (TextEnd::End, 20.0, 7_000),
                (TextEnd::End, -20.0, 9_000),
            ] {
                let pos = handle_spot(&rig, end) + Vec2::new(0.0, dy);
                rig.tap(tool, pos, time_ms);
                assert_eq!(selected_text(&rig), Some("world"), "{tool:?} at {time_ms}");
            }
            assert_eq!(rig.text(), "hello world");
        }
    }

    /// T282 AC-1.
    #[test]
    fn other_finger_does_not_move_a_held_handle() {
        for tool in [ToolType::Stylus, ToolType::Finger] {
            // Arrange: the start is held three columns to the left.
            let mut rig = tapped_world(tool);
            let step = hello_step(&rig);
            let from = handle_spot(&rig, TextEnd::Start);
            let held = from - step * 3.0;
            let corner = rig.editor.camera().world_to_screen(Vec2::ZERO);
            rig.queue_touch(MotionAction::Down, tool, from, 5_000);
            rig.frame();
            rig.queue_touch(MotionAction::Move, tool, held, 5_020);
            rig.frame();
            assert_eq!(selected_text(&rig), Some("lo world"), "{tool:?}");

            // Act: another finger lands on the canvas, moves and lifts.
            let other = Vec2::new(640.0, 300.0);
            for (action, index, pos, time_ms) in [
                (MotionAction::PointerDown, 1, other, 5_100),
                (MotionAction::Move, 0, other + Vec2::new(90.0, 40.0), 5_120),
                (MotionAction::PointerUp, 1, other, 5_140),
            ] {
                let pointers = [(tool, held), (ToolType::Finger, pos)];
                rig.queue_pointers(action, index, &pointers, time_ms);
                rig.frame();

                // Assert
                assert_eq!(selected_text(&rig), Some("lo world"), "{tool:?}");
                let now = rig.editor.camera().world_to_screen(Vec2::ZERO);
                assert_eq!(now, corner, "{tool:?}");
            }

            // The first one still holds it, and a later tap is a tap.
            rig.queue_touch(MotionAction::Move, tool, held - step, 5_160);
            rig.frame();
            rig.queue_touch(MotionAction::Up, tool, held - step, 5_180);
            rig.frame();
            assert_eq!(selected_text(&rig), Some("llo world"), "{tool:?}");
            let inside = hello_col(&rig, 5.0);
            rig.tap(tool, inside, 7_000);
            assert_eq!(selected_text(&rig), None, "{tool:?}");
            assert_eq!(rig.text(), "hello world");
        }
    }

    /// T282 AC-1.
    #[test]
    fn triple_tap_still_selects_the_line() {
        for tool in [ToolType::Stylus, ToolType::Finger] {
            // The columns next to the handles that the second tap brings.
            for col in [6.0, 8.0, 10.0] {
                let mut rig = tapped_hello(tool);
                let pos = hello_col(&rig, col);

                rig.tap(tool, pos, 3_000);
                rig.tap(tool, pos, 3_200);
                assert_eq!(text_handles(&rig).len(), 2);
                rig.tap(tool, pos, 3_400);

                assert_eq!(selected_text(&rig), Some("hello world"), "{tool:?} {col}");
            }
        }
    }

    /// T282 AC-2.
    #[test]
    fn text_bar_cuts_copies_pastes_and_selects_all() {
        let mut rig = tapped_world(ToolType::Finger);
        assert_eq!(text_bar_kinds(&rig), FULL_TEXT_BAR);

        // Copy keeps the selection and closes the bar.
        tap_text_bar(&mut rig, SelectionControlKind::Copy, 5_000);
        assert_eq!(rig.platform.written, ["world"]);
        assert_eq!(selected_text(&rig), Some("world"));
        assert_eq!(text_bar_kinds(&rig), []);

        // A touch of a handle brings it back for the cut.
        let handle = handle_spot(&rig, TextEnd::End);
        rig.tap(ToolType::Finger, handle, 7_000);
        tap_text_bar(&mut rig, SelectionControlKind::Cut, 9_000);
        assert_eq!(rig.platform.written, ["world", "world"]);
        assert_eq!((rig.text(), selected_text(&rig)), ("hello ", None));

        // Paste from the short bar, which it closes.
        let caret = caret_spot(&rig);
        rig.tap(ToolType::Finger, caret, 11_000);
        tap_text_bar(&mut rig, SelectionControlKind::Paste, 13_000);
        assert_eq!(rig.text(), "hello world");
        assert_eq!(text_bar_kinds(&rig), []);

        // Select all from the short bar, and paste over the selection.
        let caret = caret_spot(&rig);
        rig.tap(ToolType::Finger, caret, 15_000);
        tap_text_bar(&mut rig, SelectionControlKind::SelectAll, 17_000);
        assert_eq!(selected_text(&rig), Some("hello world"));
        assert_eq!(text_bar_kinds(&rig), FULL_TEXT_BAR);
        tap_text_bar(&mut rig, SelectionControlKind::Paste, 19_000);
        assert_eq!((rig.text(), selected_text(&rig)), ("world", None));
    }

    /// T282 AC-2.
    #[test]
    fn text_bar_reads_the_clipboard_only_on_paste() {
        // Arrange: text of another app waits.
        let mut rig = tapped_hello(ToolType::Finger);
        rig.platform.clipboard = Some("theirs".to_owned());
        rig.platform.clip = Some(their_clip(ClipKind::Text, 5));

        // Act / Assert: both bars show without a look at the clipboard.
        let caret = caret_spot(&rig);
        rig.tap(ToolType::Finger, caret, 3_000);
        assert_eq!(text_bar_kinds(&rig), SHORT_TEXT_BAR);
        tap_text_bar(&mut rig, SelectionControlKind::SelectAll, 5_000);
        assert_eq!(text_bar_kinds(&rig), FULL_TEXT_BAR);
        rig.settle();
        assert_eq!((rig.platform.infos, rig.platform.reads), (0, 0));

        tap_text_bar(&mut rig, SelectionControlKind::Paste, 7_000);
        assert_eq!((rig.text(), rig.platform.reads), ("theirs", 1));
    }

    /// T282 AC-2.
    #[test]
    fn tap_on_the_caret_shows_and_hides_the_short_bar() {
        for tool in [ToolType::Stylus, ToolType::Finger] {
            // The tap that opened the text shows nothing.
            let mut rig = tapped_hello(tool);
            assert_eq!(text_bar_kinds(&rig), [], "{tool:?}");

            // Act / Assert: on the caret it shows, hides and shows.
            for (time_ms, shown) in [(3_000, true), (5_000, false), (7_000, true)] {
                let caret = caret_spot(&rig);
                rig.tap(tool, caret, time_ms);
                let want: &[_] = if shown { &SHORT_TEXT_BAR } else { &[] };
                assert_eq!(text_bar_kinds(&rig), want, "{tool:?} at {time_ms}");
            }

            // A tap that moves the caret hides it, and so does a letter.
            let away = hello_col(&rig, 2.0);
            rig.tap(tool, away, 9_000);
            assert_eq!(text_bar_kinds(&rig), [], "{tool:?}");
            let caret = caret_spot(&rig);
            rig.tap(tool, caret, 11_000);
            assert_eq!(text_bar_kinds(&rig), SHORT_TEXT_BAR, "{tool:?}");
            rig.type_char('x');
            assert_eq!(text_bar_kinds(&rig), [], "{tool:?}");
        }
    }

    /// T282 AC-2.
    #[test]
    fn tap_beside_the_caret_of_an_empty_text_keeps_it_open() {
        for tool in [ToolType::Stylus, ToolType::Finger] {
            // Arrange
            let mut rig = ImeRig::new(true);
            rig.tap(tool, ImeRig::TEXT_POS, 1_000);
            rig.settle();
            let (line, caret) = (rig.editor.text_caret(), caret_spot(&rig));

            // Act / Assert: 20 dp to a side or under it is the caret.
            for (dx, dy, time_ms) in [(20.0, 0.0, 3_000), (-20.0, 0.0, 5_000), (0.0, 20.0, 7_000)] {
                rig.tap(tool, caret + Vec2::new(dx, dy), time_ms);
                assert_eq!(rig.text(), "", "{tool:?}: {dx}, {dy}");
                assert_eq!(rig.editor.text_caret(), line, "{tool:?}: {dx}, {dy}");
            }
            assert_eq!(text_bar_kinds(&rig), SHORT_TEXT_BAR, "{tool:?}");

            // 100 dp away is outside the text.
            rig.tap(tool, caret + Vec2::new(-100.0, 0.0), 9_000);
            assert_ne!(rig.editor.text_caret(), line, "{tool:?}");
        }
    }

    /// T282 AC-2.
    #[test]
    fn finger_places_the_caret_with_the_select_tool() {
        // Arrange: "abc" open in a rectangle, reached with the Select tool.
        let mut rig = ImeRig::new(true);
        draw_rect(&mut rig.editor);
        rig.editor.apply(Command::SetTool(Tool::Select));
        rig.click(Vec2::new(320.0, 390.0));
        rig.click(Vec2::new(410.0, 390.0));
        "abc".chars().for_each(|ch| rig.type_char(ch));
        rig.settle();
        assert_eq!((rig.text(), rig.editor.tool()), ("abc", Tool::Select));
        let press = |rig: &mut ImeRig, key| {
            let mods = Modifiers::NONE;
            for _ in 0..3 {
                send(rig, InputEvent::KeyDown { key, mods });
            }
            rig.settle();
        };
        press(&mut rig, Key::ArrowLeft);
        let start = caret_spot(&rig);
        press(&mut rig, Key::ArrowRight);
        assert_eq!(must(rig.editor.text_edit(), "open text").caret(), 3);

        // Act
        rig.tap(ToolType::Finger, start, 3_000);

        // Assert
        assert_eq!(must(rig.editor.text_edit(), "open text").caret(), 0);
        assert_eq!(rig.text(), "abc");
    }

    /// T282 AC-3.
    #[test]
    fn selecting_restarts_the_keyboard_once() {
        // Arrange
        let mut rig = tapped_hello(ToolType::Finger);
        let shift = Modifiers {
            shift: true,
            ..Modifiers::NONE
        };
        let before = rig.platform.restarts;

        // Act / Assert: once when a selection appears, not when it changes.
        ctrl_key(&mut rig, 'A');
        rig.settle();
        assert_eq!(rig.platform.restarts, before + 1);
        let from = handle_spot(&rig, TextEnd::Start);
        let to = from + hello_step(&rig) * 3.0;
        touch_drag(&mut rig, ToolType::Finger, from, to, 5_000);
        assert_eq!(selected_text(&rig), Some("lo world"));
        assert_eq!(rig.platform.restarts, before + 1);

        // Gone, and then another one that grows.
        for (key, mods, restarts) in [
            (Key::ArrowRight, Modifiers::NONE, before + 1),
            (Key::ArrowLeft, shift, before + 2),
            (Key::ArrowLeft, shift, before + 2),
        ] {
            send(&mut rig, InputEvent::KeyDown { key, mods });
            rig.frame();
            assert_eq!(rig.platform.restarts, restarts, "{key:?}");
        }
        assert_eq!(selected_text(&rig), Some("ld"));
    }

    /// T282 AC-3.
    #[test]
    fn keyboard_input_replaces_the_selection() {
        let compose = |text: &str| ImeEvent::Compose(text.to_owned());
        let commit = |text: &str| ImeEvent::Commit(text.to_owned());
        let delete = |before, after| ImeEvent::Delete { before, after };

        // "world" by a double tap, or the whole text by the keys, while the
        // keyboard composes "world".
        for (by_tap, kept) in [(true, "hello "), (false, "")] {
            for (events, typed) in [
                (vec![compose("W"), compose("Wo")], "Wo"),
                (vec![commit("worlds ")], "worlds "),
                (vec![compose("worl"), commit("world")], "world"),
                (vec![delete(1, 0)], ""),
                (vec![delete(3, 0), commit("x")], "x"),
                (vec![delete(0, 2)], ""),
            ] {
                // Arrange
                let mut rig = ImeRig::new(true);
                rig.tap(ToolType::Finger, ImeRig::TEXT_POS, 1_000);
                rig.ime(commit("hello "));
                rig.ime(compose("world"));
                rig.settle();
                assert_eq!(rig.text(), "hello world");
                if by_tap {
                    let pos = hello_col(&rig, 7.0);
                    rig.tap(ToolType::Finger, pos, 3_000);
                    rig.tap(ToolType::Finger, pos, 3_200);
                    assert_eq!(selected_text(&rig), Some("world"));
                } else {
                    ctrl_key(&mut rig, 'A');
                    assert_eq!(selected_text(&rig), Some("hello world"));
                }

                // Act
                let label = format!("{by_tap} {events:?}");
                for event in events {
                    rig.ime(event);
                }

                // Assert
                assert_eq!(rig.text(), format!("{kept}{typed}"), "{label}");
                assert_eq!(selected_text(&rig), None, "{label}");
            }
        }
    }

    /// T282 AC-5.
    #[test]
    fn desktop_selection_has_no_handles_and_no_bar() {
        // Where the tablet interface has a handle, and where it has *Cut*.
        for on_bar in [false, true] {
            // Arrange
            let mut rig = ImeRig::new(false);
            rig.click(ImeRig::TEXT_POS);
            "hello world".chars().for_each(|ch| rig.type_char(ch));
            let word = hello_col(&rig, 7.0);
            rig.click(word);
            rig.click(word);
            assert_eq!(selected_text(&rig), Some("world"));
            let spot = if on_bar {
                let bar = text_bar(&rig);
                must(bar.first(), "the place of Cut").1
            } else {
                handle_spot(&rig, TextEnd::Start)
            };

            // Act
            rig.click(spot);

            // Assert: a press outside the text, which closes it.
            let selection = rig.editor.text_edit().and_then(TextEdit::selection);
            assert_eq!(selection, None, "bar {on_bar}");
            assert_eq!(texts(&rig), ["hello world"], "bar {on_bar}");
            assert_eq!(rig.platform.written, [""; 0]);
            assert_eq!(rig.state.tablet_shell.ui.text, TextTouch::default());
        }
    }

    #[test]
    fn text_lift_clears_the_bar_and_keeps_the_caret_visible() {
        // Arrange
        let block = |top: f32, bottom: f32| {
            Aabb::from_corners(Vec2::new(100.0, top), Vec2::new(300.0, bottom))
        };
        let (safe_top, bar_top) = (24.0, 400.0);
        let lift = |b, caret| text_lift_px(b, caret, safe_top, bar_top);

        // Act / Assert: clear already, then covered with 16 px of clearance.
        assert!(approx_eq(lift(block(100.0, 200.0), 200.0), 0.0, 1e-3));
        assert!(approx_eq(lift(block(300.0, 384.0), 384.0), 0.0, 1e-3));
        assert!(approx_eq(lift(block(380.0, 500.0), 500.0), 116.0, 1e-3));

        // Too tall: the caret wins over the ends of the block.
        assert!(approx_eq(lift(block(100.0, 900.0), 880.0), 496.0, 1e-3));
        let caret_on_top = lift(block(100.0, 900.0), 140.0);
        assert!((0.0..=76.0).contains(&caret_on_top), "{caret_on_top}");

        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let ok = block(380.0, 500.0);
            for px in [
                text_lift_px(ok, bad, safe_top, bar_top),
                text_lift_px(ok, 500.0, bad, bar_top),
                text_lift_px(ok, 500.0, safe_top, bad),
            ] {
                assert!(approx_eq(px, 0.0, 1e-6), "{bad} gave {px}");
            }
        }
    }

    #[test]
    fn app_lift_keeps_text_open_and_respects_manual_pan() {
        // Arrange
        let mut rig = ImeRig::new(true);
        rig.click(ImeRig::TEXT_POS);
        rig.type_char('a');
        let clears_bar = |rig: &ImeRig| rig.caret_y() <= rig.bar().frame.min.y - 16.0 + 0.5;

        // Act: the keyboard covers the block.
        rig.platform.ime_bottom = 300.0;
        rig.settle();

        // Assert
        assert_eq!(rig.state.tablet_shell.ui.ime_bottom_dp, 300);
        assert_eq!(rig.text(), "a");
        assert!(clears_bar(&rig), "caret at {}", rig.caret_y());

        // Act: the user pans the block back under the bar.
        let lifted = rig.caret_y();
        rig.drag(
            RawButton::Middle,
            Vec2::new(640.0, 250.0),
            Vec2::new(640.0, 400.0),
        );
        rig.settle();

        // Assert: the pan stays until the caret moves.
        assert_eq!(rig.text(), "a");
        assert!(approx_eq(rig.caret_y(), lifted + 150.0, 1.0));
        rig.type_char('b');
        rig.settle();
        assert_eq!(rig.text(), "ab");
        assert!(clears_bar(&rig), "caret at {}", rig.caret_y());
    }

    #[test]
    fn app_tex_bar_frac_places_caret_in_the_numerator() {
        use crate::shell::tablet_ui::TexKey;

        // Arrange
        let mut rig = ImeRig::new(true);
        rig.click(ImeRig::TEXT_POS);
        rig.platform.ime_bottom = 300.0;
        rig.settle();
        let restarts = rig.platform.restarts;

        // Act
        let frac = rig.tex_key_center(TexKey::Frac);
        rig.tap(ToolType::Finger, frac, 1_000);

        // Assert: the keyboard forgets its composition, which the insert split.
        assert_eq!(rig.text(), "\\frac{}{}");
        assert!(rig.platform.restarts > restarts);
        rig.type_char('x');
        assert_eq!(rig.text(), "\\frac{x}{}");
    }

    #[test]
    fn app_tex_bar_paste_reads_the_platform_clipboard() {
        use crate::shell::tablet_ui::TexKey;

        // Arrange
        let mut rig = ImeRig::new(true);
        rig.click(ImeRig::TEXT_POS);
        rig.settle();
        let paste = rig.tex_key_center(TexKey::Paste);

        // Act / Assert: an empty clipboard changes nothing.
        rig.tap(ToolType::Finger, paste, 1_000);
        assert_eq!(rig.text(), "");

        rig.platform.clipboard = Some("\\sqrt{2}".to_owned());
        rig.tap(ToolType::Finger, paste, 3_000);
        assert_eq!(rig.text(), "\\sqrt{2}");
    }

    // ---- result messages (T241) ---------------------------------------------

    use crate::core::command::Command;
    use crate::shell::message::{Message, MessageAction};

    const CTRL_BACKSPACE: InputEvent = InputEvent::KeyDown {
        key: Key::Backspace,
        mods: Modifiers {
            shift: false,
            ctrl: true,
            alt: false,
        },
    };

    fn press_at(pos: Vec2) -> InputEvent {
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        }
    }

    /// Draws one rectangle on the current page and goes back to the Text tool.
    fn draw_rect(editor: &mut Editor) {
        let len = editor.document().len();
        editor.apply(Command::SetTool(Tool::Rect));
        editor.handle(press_at(Vec2::new(320.0, 320.0)));
        let pos = Vec2::new(500.0, 460.0);
        editor.handle(InputEvent::PointerMove {
            pos,
            mods: Modifiers::NONE,
        });
        editor.handle(InputEvent::PointerUp {
            pos,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        });
        editor.apply(Command::SetTool(Tool::Text));
        assert_eq!(editor.document().len(), len + 1);
    }

    fn said(rig: &ImeRig) -> Option<&str> {
        let message = rig.state.tablet_shell.messages.message();
        message.map(|message| message.text.as_str())
    }

    /// Sends one event the way the input phase does.
    fn send(rig: &mut ImeRig, event: InputEvent) -> bool {
        let state = &mut rig.state;
        dispatch_with_shell(
            &mut rig.editor,
            &mut state.tablet_shell,
            event,
            &mut state.effects,
        )
    }

    /// Presses and lifts at `pos`.
    fn tap_at(rig: &mut ImeRig, pos: Vec2) {
        send(rig, press_at(pos));
        let lift = InputEvent::PointerUp {
            pos,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        };
        send(rig, lift);
    }

    /// Opens the Pages panel with the page number in the corner.
    fn open_pages(rig: &mut ImeRig) {
        let shell = &rig.state.tablet_shell;
        let viewport = rig.editor.viewport();
        let buttons =
            tablet_ui::layout_page_buttons(viewport, shell.insets, &shell.ui, &rig.editor);
        tap_at(rig, must(buttons, "page buttons").number.center());
        assert!(rig.state.tablet_shell.pages.is_some());
    }

    /// The open Pages panel as it is on the screen.
    fn pages_layout(rig: &ImeRig) -> PanelLayout {
        let shell = &rig.state.tablet_shell;
        let panel = must(shell.pages.as_ref(), "Pages panel");
        let hand = shell.ui.handedness;
        pages_panel::layout(
            panel,
            &rig.editor,
            rig.editor.viewport(),
            shell.insets,
            hand,
        )
    }

    /// Taps `action` in the menu of `page`; the panel is open.
    fn choose_for_page(rig: &mut ImeRig, page: usize, action: PageMenuAction) {
        let cards = pages_layout(rig).cards;
        let card = must(cards.into_iter().find(|card| card.page == page), "card");
        tap_at(rig, card.more.center());
        let menu = must(pages_layout(rig).menu, "page menu");
        let row = menu.into_iter().find(|(found, _)| *found == action);
        tap_at(rig, must(row, "row").1.center());
    }

    /// Clears the page shown with the menu of the Pages panel.
    fn clear_from_pages(rig: &mut ImeRig) {
        open_pages(rig);
        let page = rig.editor.page();
        choose_for_page(rig, page, PageMenuAction::Clear);
    }

    /// Three pages with 1, 2 and 3 shapes, showing `page`.
    fn three_pages(page: usize) -> ImeRig {
        let mut rig = ImeRig::new(true);
        for at in 0..3 {
            rig.editor.apply(Command::GoToPage(at));
            for _ in 0..=at {
                draw_rect(&mut rig.editor);
            }
        }
        rig.editor.apply(Command::GoToPage(page));
        assert_eq!(shape_counts(&rig), [1, 2, 3]);
        rig
    }

    /// How many shapes each page has.
    fn shape_counts(rig: &ImeRig) -> Vec<usize> {
        let count = |page| {
            rig.editor
                .page_document(page)
                .map_or(0, draw_core::core::document::Document::len)
        };
        (0..rig.editor.page_count()).map(count).collect()
    }

    // ---- T251 pages panel ----------------------------------------------------

    use crate::shell::pages_panel::{self, PageMenuAction, PanelLayout};

    #[test]
    fn pages_panel_runs_what_was_asked() {
        use crate::core::command::PageAction;
        use crate::shell::export_menu::ExportWhat;
        use crate::shell::tablet_ui::ActivePopover;

        for (action, commands, counts) in [
            (
                PageMenuAction::AddAfter,
                vec![Command::Page(PageAction::Add, Some(1))],
                vec![1, 2, 0, 3],
            ),
            (
                PageMenuAction::Duplicate,
                vec![Command::Page(PageAction::Duplicate, Some(1))],
                vec![1, 2, 2, 3],
            ),
            (
                PageMenuAction::MoveEarlier,
                vec![Command::Page(PageAction::MoveEarlier, Some(1))],
                vec![2, 1, 3],
            ),
            (
                PageMenuAction::MoveLater,
                vec![Command::Page(PageAction::MoveLater, Some(1))],
                vec![1, 3, 2],
            ),
            (
                PageMenuAction::Export,
                vec![Command::GoToPage(1)],
                vec![1, 2, 3],
            ),
            (
                PageMenuAction::Clear,
                vec![Command::GoToPage(1), Command::ClearAll],
                vec![1, 0, 3],
            ),
            (
                PageMenuAction::Delete,
                vec![Command::Page(PageAction::Delete, Some(1))],
                vec![1, 3],
            ),
        ] {
            // Arrange: the same drawing, changed by the commands alone.
            let mut wanted = three_pages(0);
            for command in commands {
                wanted.editor.apply(command);
            }
            let mut rig = three_pages(0);
            rig.state.tablet_shell.ui.export.what = ExportWhat::Selection;
            open_pages(&mut rig);

            // Act
            choose_for_page(&mut rig, 1, action);

            // Assert
            assert_eq!(shape_counts(&rig), counts, "{action:?}");
            assert_eq!(rig.editor.page(), wanted.editor.page(), "{action:?}");
            let shell = &rig.state.tablet_shell;
            let moves = matches!(
                action,
                PageMenuAction::MoveEarlier | PageMenuAction::MoveLater
            );
            let menu = shell.pages.as_ref().map(|panel| panel.menu);
            assert_eq!(menu, moves.then_some(None), "{action:?}");
            let exports = action == PageMenuAction::Export;
            assert_eq!(shell.ui.popover == ActivePopover::Export, exports);
            assert_eq!(shell.ui.export.what == ExportWhat::Page, exports);
            let speaks = matches!(action, PageMenuAction::Clear | PageMenuAction::Delete);
            assert_eq!(said(&rig).is_some(), speaks, "{action:?}");
        }
    }

    #[test]
    fn pages_panel_shows_a_page_or_closes() {
        // Act, Assert: a card shows its page.
        let mut rig = three_pages(0);
        open_pages(&mut rig);
        let preview = pages_layout(&rig).cards[2].preview.center();
        tap_at(&mut rig, preview);
        assert_eq!(rig.editor.page(), 2);
        assert_eq!(rig.state.tablet_shell.pages, None);

        // Act, Assert: the footer changes the canvas and leaves it open.
        let png = crate::shell::export::encode_png(64, 32, &[200; 64 * 32 * 4]);
        let png = must(png.ok(), "PNG");
        let image = crate::core::background::BackgroundImage::from_png(png, Vec2::ZERO, 1.0);
        rig.editor.load_background(must(image.ok(), "background"));
        open_pages(&mut rig);
        let dotted = rig.editor.helpers().grid_snap;
        let dots = pages_layout(&rig).dots.center();
        tap_at(&mut rig, dots);
        assert_eq!(rig.editor.helpers().grid_snap, !dotted);
        assert!(rig.state.tablet_shell.pages.is_some());
        let clear = must(pages_layout(&rig).clear_background, "remove the background");
        tap_at(&mut rig, clear.center());
        assert!(rig.editor.background().is_none());
        assert!(rig.state.tablet_shell.pages.is_some());

        // Act, Assert: a tap beside it only closes it.
        let frame = pages_layout(&rig).frame;
        tap_at(&mut rig, frame.min - Vec2::new(4.0, 4.0));
        assert_eq!(rig.state.tablet_shell.pages, None);
        assert!(rig.editor.text_edit().is_none());
        assert_eq!(rig.editor.page(), 2);
        assert_eq!(shape_counts(&rig), [1, 2, 3]);
    }

    #[test]
    fn a_moved_page_stays_in_view() {
        // Arrange: the last page that is wholly in view, of 40.
        let mut rig = ImeRig::new(true);
        rig.editor.apply(Command::GoToPage(39));
        rig.editor.apply(Command::GoToPage(0));
        open_pages(&mut rig);
        let whole = |found: &PanelLayout, page: usize| {
            let clip = found.clip;
            found.cards.iter().any(|c| {
                c.page == page
                    && c.card.min.y >= clip.min.y - 0.1
                    && c.card.max.y <= clip.max.y + 0.1
            })
        };
        let found = pages_layout(&rig);
        let page = must((0..39).rev().find(|page| whole(&found, *page)), "card");

        // Act
        choose_for_page(&mut rig, page, PageMenuAction::MoveLater);

        // Assert
        assert!(whole(&pages_layout(&rig), page + 1), "{page}");
    }

    #[test]
    fn clear_and_delete_of_a_page_offer_undo() {
        for shown in 0..3 {
            for (action, text, counts) in [
                (PageMenuAction::Clear, "Page 2 cleared", vec![1, 0, 3]),
                (PageMenuAction::Delete, "Page 2 deleted", vec![1, 3]),
            ] {
                // Arrange
                let mut rig = three_pages(shown);
                open_pages(&mut rig);

                // Act
                choose_for_page(&mut rig, 1, action);

                // Assert
                assert_eq!(shape_counts(&rig), counts, "{shown} {action:?}");
                assert_eq!(said(&rig), Some(text), "{shown}");
                let message = must(rig.state.tablet_shell.messages.message(), "message");
                let undo = MessageAction::Undo {
                    revision: rig.editor.document_revision(),
                    page: rig.editor.page(),
                };
                assert_eq!(message.action, Some(undo), "{shown} {action:?}");

                // Act, Assert: the button brings all of it back.
                let (button, _) = message_spots(&rig);
                tap_at(&mut rig, button);
                assert_eq!(shape_counts(&rig), [1, 2, 3], "{shown} {action:?}");
                assert_eq!(said(&rig), None);
            }
        }

        // Act, Assert: with only locked shapes nothing changes or is said.
        let mut rig = ImeRig::new(true);
        draw_rect(&mut rig.editor);
        rig.editor.apply(Command::SelectAll);
        rig.editor.apply(Command::LockSelection);
        clear_from_pages(&mut rig);
        assert_eq!((shape_counts(&rig), said(&rig)), (vec![1], None));
    }

    /// Centres of the button and of the text of the message on the screen.
    fn message_spots(rig: &ImeRig) -> (Vec2, Vec2) {
        let shell = &rig.state.tablet_shell;
        let message = must(shell.messages.message(), "message");
        let viewport = rig.editor.viewport();
        let layout =
            tablet_ui::layout_message(viewport, shell.insets, &shell.ui, &rig.editor, message);
        let button = must(layout.button, "message button");
        (button.center(), layout.text.center())
    }

    #[test]
    fn clear_page_offers_undo() {
        // Arrange: a shape on page 2.
        let mut rig = ImeRig::new(true);
        rig.editor.apply(Command::GoToPage(1));
        draw_rect(&mut rig.editor);

        // Act
        clear_from_pages(&mut rig);

        // Assert
        assert_eq!(rig.editor.document().len(), 0);
        let revision = rig.editor.document_revision();
        assert_eq!(
            rig.state.tablet_shell.messages.message(),
            Some(&Message::page_cleared(1, false, revision))
        );

        // Act: the button.
        let (button, _) = message_spots(&rig);
        assert!(send(&mut rig, press_at(button)));

        // Assert: the shape is back and the message is gone.
        assert_eq!(rig.editor.document().len(), 1);
        assert_eq!(said(&rig), None);

        // Act, Assert: what is locked stays, and the message says so.
        rig.editor.apply(Command::SelectAll);
        rig.editor.apply(Command::LockSelection);
        draw_rect(&mut rig.editor);
        clear_from_pages(&mut rig);
        assert_eq!(rig.editor.document().len(), 1);
        assert_eq!(said(&rig), Some("Page 2 cleared. What is locked stayed"));

        // Act, Assert: a clear that removes nothing says nothing.
        let mut rig = ImeRig::new(true);
        clear_from_pages(&mut rig);
        assert_eq!(said(&rig), None);
    }

    #[test]
    fn clear_by_keyboard_offers_undo() {
        // Arrange
        let mut rig = ImeRig::new(true);
        draw_rect(&mut rig.editor);

        // Act
        send(&mut rig, CTRL_BACKSPACE);

        // Assert
        let undo = MessageAction::Undo {
            revision: rig.editor.document_revision(),
            page: 0,
        };
        assert_eq!(rig.editor.document().len(), 0);
        assert_eq!(said(&rig), Some("Page 1 cleared"));
        let message = must(rig.state.tablet_shell.messages.message(), "message");
        assert_eq!(message.action, Some(undo));
    }

    #[test]
    fn message_taps_never_reach_the_canvas() {
        let tap = |rig: &mut ImeRig, tool: Option<ToolType>, pos| match tool {
            Some(tool) => rig.tap(tool, pos, 1_000),
            None => rig.click(pos),
        };
        for tool in [None, Some(ToolType::Finger), Some(ToolType::Stylus)] {
            for on_button in [true, false] {
                // Arrange: a cleared page, and the Text tool, which opens a
                // text block wherever the canvas is tapped.
                let mut rig = ImeRig::new(true);
                draw_rect(&mut rig.editor);
                send(&mut rig, CTRL_BACKSPACE);
                let (button, body) = message_spots(&rig);
                let pos = if on_button { button } else { body };

                // Act
                tap(&mut rig, tool, pos);

                // Assert: Undo ran exactly once, or nothing happened.
                let label = format!("{tool:?} button {on_button}");
                assert!(rig.editor.text_edit().is_none(), "{label}");
                assert_eq!(
                    rig.editor.document().len(),
                    usize::from(on_button),
                    "{label}"
                );
                assert_eq!(said(&rig).is_none(), on_button, "{label}");

                // The same tap with no message is one on the canvas.
                let mut bare = ImeRig::new(true);
                tap(&mut bare, tool, pos);
                assert!(bare.editor.text_edit().is_some(), "{label}");
            }
        }
    }

    #[test]
    fn gesture_undo_speaks_only_when_it_changed_something() {
        // Arrange
        let mut rig = ImeRig::new(true);
        let gesture = |rig: &mut ImeRig, command, notice| {
            for action in [TouchAction::Command(command), TouchAction::Notice(notice)] {
                apply_touch_action(&mut rig.editor, &mut rig.state, action);
            }
        };

        // Act, Assert: nothing to undo or redo.
        gesture(&mut rig, Command::Undo, GestureNotice::Undo);
        assert_eq!(said(&rig), None);
        gesture(&mut rig, Command::Redo, GestureNotice::Redo);
        assert_eq!(said(&rig), None);

        // Act, Assert: a shape goes and comes back.
        draw_rect(&mut rig.editor);
        gesture(&mut rig, Command::Undo, GestureNotice::Undo);
        assert_eq!(rig.editor.document().len(), 0);
        assert_eq!(said(&rig), Some("Undone"));
        gesture(&mut rig, Command::Redo, GestureNotice::Redo);
        assert_eq!(rig.editor.document().len(), 1);
        assert_eq!(said(&rig), Some("Redone"));
    }

    #[test]
    fn desktop_shows_no_message() {
        // Arrange
        let mut rig = ImeRig::new(false);
        draw_rect(&mut rig.editor);

        // Act
        let now = Instant::now();
        rig.state.tablet_shell.say(Message::done("Saved"), now);
        send(&mut rig, CTRL_BACKSPACE);

        // Assert
        assert_eq!(rig.editor.document().len(), 0);
        assert_eq!(said(&rig), None);
        assert_eq!(rig.state.tablet_shell.messages.wake_in(now), None);
        assert!(!rig.state.tablet_shell.messages.tick(now));
    }

    #[test]
    fn loop_wakes_for_the_earlier_of_save_and_message() {
        let (one, two) = (Duration::from_secs(1), Duration::from_secs(2));
        assert_eq!(earliest_wake(None, None), None);
        assert_eq!(earliest_wake(Some(one), None), Some(one));
        assert_eq!(earliest_wake(None, Some(two)), Some(two));
        assert_eq!(earliest_wake(Some(one), Some(two)), Some(one));
        assert_eq!(earliest_wake(Some(two), Some(one)), Some(one));
    }

    #[test]
    fn exports_and_saves_say_how_they_went() {
        // Arrange: the source above the tests.
        let source = include_str!("app.rs");
        let code = source.split("#[cfg(test)]").next().unwrap_or(source);

        // Act, Assert
        for call in [
            "Message::png_exported",
            "Message::svg_exported",
            ".failed_writes()",
            "save_watch",
            ".drop_stale(",
            ".wake_in(",
            "earliest_wake(",
            "draw_message(",
        ] {
            assert!(code.contains(call), "app.rs does not use {call}");
        }
        assert_eq!(code.matches(".wake_within(").count(), 1);
        for gone in ["pending_notices", "set_notice"] {
            assert!(!code.contains(gone), "app.rs still has {gone}");
        }
    }

    // ---- Select text in a block (T278) ----------------------------------------

    #[test]
    fn open_text_selection_is_drawn_before_the_glyphs() {
        // Arrange: the source above the tests.
        let source = include_str!("app.rs");
        let code = source.split("#[cfg(test)]").next().unwrap_or(source);
        let at = |call: &str| must(code.find(call), call);

        // Act, Assert
        assert!(at(".draw_text_selection(") < at(".draw_source_preview("));
        assert_eq!(code.matches(".draw_text_selection(").count(), 1);
    }

    // ---- Hold and scribble on the desktop (T275) ------------------------------

    /// The classic desktop with the pen tool.
    fn desktop_pen() -> ImeRig {
        let mut rig = ImeRig::new(false);
        rig.editor
            .apply(crate::core::command::Command::SetTool(Tool::Pen));
        rig
    }

    /// Presses the left button and moves through `points`, one frame each.
    fn mouse_path(rig: &mut ImeRig, points: &[Vec2]) {
        for (at, pos) in points.iter().enumerate() {
            let (x, y) = (pos.x, pos.y);
            rig.platform.events.push(RawEvent::PointerMove { x, y });
            if at == 0 {
                rig.platform.events.push(mouse_button(*pos, true));
            }
            rig.frame();
        }
    }

    fn mouse_button(pos: Vec2, down: bool) -> RawEvent {
        RawEvent::Button {
            button: RawButton::Left,
            x: pos.x,
            y: pos.y,
            down,
        }
    }

    fn mouse_lift(rig: &mut ImeRig, pos: Vec2) {
        rig.platform.events.push(mouse_button(pos, false));
        rig.frame();
    }

    /// Points along the straight lines between `corners`.
    fn along(corners: &[Vec2]) -> Vec<Vec2> {
        let sides = corners.windows(2).flat_map(|side| {
            (0..10).map(|step| side[0] + (side[1] - side[0]) * (step as f32 / 10.0))
        });
        sides.chain(corners.last().copied()).collect()
    }

    fn only_shape(rig: &ImeRig) -> Shape {
        let mut shapes = rig.editor.document().shapes();
        let (Some((_, shape)), None) = (shapes.next(), shapes.next()) else {
            panic!("not one shape: {}", rig.editor.document().len());
        };
        shape.clone()
    }

    #[test]
    fn held_mouse_stroke_becomes_a_shape() {
        // Arrange
        let at = Vec2::new;
        let line = along(&[at(300.0, 300.0), at(600.0, 310.0)]);
        let rect = along(&[
            at(300.0, 300.0),
            at(600.0, 300.0),
            at(600.0, 500.0),
            at(300.0, 500.0),
            at(300.0, 300.0),
        ]);
        let circle: Vec<Vec2> = (0..=48)
            .map(|step| {
                let angle = step as f32 / 48.0 * std::f32::consts::TAU;
                at(500.0 + 120.0 * angle.cos(), 400.0 + 120.0 * angle.sin())
            })
            .collect();
        let is_line: fn(&Shape) -> bool = |shape| matches!(shape, Shape::Line { .. });
        let is_rect: fn(&Shape) -> bool = |shape| matches!(shape, Shape::Rect { .. });
        let is_ellipse: fn(&Shape) -> bool = |shape| matches!(shape, Shape::Ellipse { .. });

        for (path, expected) in [(line, is_line), (rect, is_rect), (circle, is_ellipse)] {
            let mut rig = desktop_pen();
            let end = path[path.len() - 1];

            // Act: too early nothing happens.
            mouse_path(&mut rig, &path);
            assert!(!snap_held_stroke(
                &mut rig.editor,
                &mut rig.state,
                Instant::now()
            ));
            let later = Instant::now() + Duration::from_secs(1);
            assert!(snap_held_stroke(&mut rig.editor, &mut rig.state, later));

            // Assert: the rest of the press adds nothing.
            mouse_path(&mut rig, &[]);
            mouse_lift(&mut rig, end);
            let shape = only_shape(&rig);
            assert!(expected(&shape), "{shape:?}");
            assert_eq!(rig.state.pending_pulses.len(), 1);

            // Assert: one undo gives the ink back.
            rig.editor.apply(crate::core::command::Command::Undo);
            assert!(matches!(only_shape(&rig), Shape::Stroke { .. }));
        }
    }

    #[test]
    fn held_mouse_squiggle_goes_on() {
        // Arrange: an open corner is no shape.
        let at = Vec2::new;
        let mut rig = desktop_pen();
        let path = along(&[at(300.0, 300.0), at(500.0, 300.0), at(500.0, 500.0)]);
        mouse_path(&mut rig, &path);

        // Act
        let later = Instant::now() + Duration::from_secs(1);
        let snapped = snap_held_stroke(&mut rig.editor, &mut rig.state, later);

        // Assert
        assert!(!snapped);
        assert!(rig.editor.document().is_empty());
        mouse_lift(&mut rig, at(500.0, 500.0));
        assert!(matches!(only_shape(&rig), Shape::Stroke { .. }));
    }

    #[test]
    fn held_stroke_wakes_the_loop() {
        // Arrange
        let mut rig = desktop_pen();
        let path = along(&[Vec2::new(300.0, 300.0), Vec2::new(600.0, 310.0)]);
        assert_eq!(rig.state.hold.wake_in(Instant::now()), None);

        // Act
        mouse_path(&mut rig, &path);

        // Assert
        let wake = rig.state.hold.wake_in(Instant::now());
        assert!(wake.is_some_and(|wait| wait <= crate::shell::hold::DWELL));
        let source = include_str!("app.rs");
        let code = source.split("#[cfg(test)]").next().unwrap_or(source);
        assert!(code.contains("hold.wake_in("));

        // Act, Assert: nothing is left to wait for.
        mouse_lift(&mut rig, Vec2::new(600.0, 310.0));
        assert_eq!(rig.state.hold.wake_in(Instant::now()), None);
    }

    #[test]
    fn mouse_scribble_erases_on_the_desktop() {
        // At every smoothing level: smoothing shortens the sweeps.
        for level in 0..4 {
            // Arrange: a short word of ink.
            let at = Vec2::new;
            let mut rig = desktop_pen();
            for _ in 0..level {
                rig.editor
                    .apply(crate::core::command::Command::CycleSmoothing);
            }
            let word = along(&[at(320.0, 300.0), at(340.0, 320.0), at(380.0, 300.0)]);
            mouse_path(&mut rig, &word);
            mouse_lift(&mut rig, at(380.0, 300.0));
            assert_eq!(rig.editor.document().len(), 1);

            // Act: back and forth over it.
            let turns: Vec<Vec2> = (0..20)
                .map(|turn| {
                    let y = if turn % 2 == 0 { 270.0 } else { 350.0 };
                    at(305.0 + turn as f32 * 5.0, y)
                })
                .collect();
            mouse_path(&mut rig, &along(&turns));
            mouse_lift(&mut rig, turns[19]);

            // Assert
            assert!(rig.editor.document().is_empty(), "smoothing {level}");
            rig.editor.apply(crate::core::command::Command::Undo);
            assert_eq!(rig.editor.document().len(), 2);
        }
    }

    // ---- The list of commands (T265) -----------------------------------------

    /// Opens the list as its row in the menu does, and runs a frame.
    fn open_list(rig: &mut ImeRig) {
        let state = &mut rig.state;
        open_palette(&mut rig.editor, &mut state.tablet_shell, &mut state.effects);
        rig.frame();
        assert!(rig.editor.palette().is_some());
    }

    fn list_layout(rig: &ImeRig) -> command_palette::TouchPaletteLayout {
        let shell = &rig.state.tablet_shell;
        command_palette::touch_layout(
            rig.editor.viewport(),
            command_palette::above_keyboard(shell.insets, shell.ui.ime_bottom_dp),
            must(rig.editor.palette(), "list"),
            &shell.palette,
        )
    }

    fn tap_search(rig: &mut ImeRig, time_ms: u64) {
        let pos = list_layout(rig).search.center();
        rig.tap(ToolType::Finger, pos, time_ms);
    }

    fn list_query(rig: &ImeRig) -> &str {
        must(rig.editor.palette(), "list").query()
    }

    #[test]
    fn list_opens_without_the_keyboard_and_a_tap_on_search_opens_it() {
        // Act, Assert: the list alone asks for nothing.
        let mut rig = ImeRig::new(true);
        open_list(&mut rig);
        rig.settle();
        assert_eq!(rig.platform.ime_calls, [] as [bool; 0]);

        // Each tap asks: the keyboard may have been dismissed.
        tap_search(&mut rig, 1_000);
        assert_eq!(rig.platform.ime_calls, [true]);
        rig.platform.ime_bottom = 300.0;
        rig.settle();
        assert!(list_layout(&rig).panel.max.y <= 500.0);
        assert_eq!(rig.platform.ime_calls, [true]);
        tap_search(&mut rig, 3_000);
        assert_eq!(rig.platform.ime_calls, [true, true]);

        // The keyboard types in the field.
        let all = list_layout(&rig).total_rows;
        rig.ime(ImeEvent::Commit("page".to_owned()));
        assert_eq!(list_query(&rig), "page");
        assert!(list_layout(&rig).total_rows < all);
        assert_eq!(rig.platform.ime_calls, [true, true]);
    }

    #[test]
    fn closing_the_list_closes_its_keyboard() {
        for on_row in [true, false] {
            // Arrange
            let mut rig = ImeRig::new(true);
            open_list(&mut rig);
            tap_search(&mut rig, 1_000);
            rig.platform.ime_bottom = 300.0;
            rig.settle();

            // Act
            let row = must(list_layout(&rig).rows.first(), "row").rect.center();
            let pos = if on_row { row } else { Vec2::new(2.0, 2.0) };
            rig.tap(ToolType::Finger, pos, 3_000);

            // Assert
            assert!(rig.editor.palette().is_none(), "{on_row}");
            assert_eq!(rig.platform.ime_calls, [true, false], "{on_row}");
            assert!(!rig.state.tablet_shell.palette.searching, "{on_row}");

            // Opened again, it has no keyboard.
            rig.platform.ime_bottom = 0.0;
            open_list(&mut rig);
            rig.settle();
            assert_eq!(rig.platform.ime_calls, [true, false], "{on_row}");
        }
    }

    #[test]
    fn list_over_an_open_text_hides_the_keyboard_until_it_closes() {
        // Arrange
        let mut rig = ImeRig::new(true);
        rig.tap(ToolType::Finger, ImeRig::TEXT_POS, 1_000);
        rig.ime(ImeEvent::Commit("a".to_owned()));
        assert_eq!(rig.platform.ime_calls, [true]);

        // Act, Assert
        open_list(&mut rig);
        assert_eq!(rig.platform.ime_calls, [true, false]);
        let escape = InputEvent::KeyDown {
            key: Key::Escape,
            mods: Modifiers::NONE,
        };
        send(&mut rig, escape);
        rig.frame();
        assert!(rig.editor.palette().is_none());

        // Opening the list ended the text: the document holds it, and no
        // keyboard comes back.
        assert!(rig.editor.text_edit().is_none());
        assert_eq!(texts(&rig), ["a"]);
        assert_eq!(rig.platform.ime_calls, [true, false]);
    }

    #[test]
    fn search_key_of_the_soft_keyboard_runs_nothing() {
        for attached in [false, true] {
            // Arrange: the Rectangle tool is the highlighted row.
            let mut rig = ImeRig::new(true);
            rig.ime(ImeEvent::HardwareKeyboard { attached });
            open_list(&mut rig);
            tap_search(&mut rig, 1_000);
            let rect = Command::SetTool(Tool::Rect);
            let row = must(rig.editor.palette(), "list")
                .rows()
                .find(|row| row.1 == rect);
            let name = must(row, "Rectangle").2;
            rig.ime(ImeEvent::Commit(name.to_owned()));
            let highlighted = must(rig.editor.palette(), "list").highlighted();
            assert_eq!(must(highlighted, "a row").1, rect);

            // Act
            rig.ime(ImeEvent::Commit("\n".to_owned()));

            // Assert: the soft keyboard closes in both.
            assert_eq!(rig.platform.ime_calls, [true, false], "{attached}");
            assert!(!rig.state.tablet_shell.palette.searching, "{attached}");
            if attached {
                assert!(rig.editor.palette().is_none());
                assert_eq!(rig.editor.tool(), Tool::Rect);
            } else {
                assert_eq!(list_query(&rig), name);
                assert_eq!(rig.editor.tool(), Tool::Text);
            }
        }
    }

    #[test]
    fn attaching_a_keyboard_redraws_the_list() {
        let mut rig = ImeRig::new(true);
        open_list(&mut rig);
        rig.settle();
        assert!(!rig.state.tablet_shell.palette.keyboard_attached);
        for attached in [true, false] {
            // Act
            let event = ImeEvent::HardwareKeyboard { attached };
            rig.platform.ime.apply(event, &mut rig.platform.events);

            // Assert
            assert!(rig.gather().dirty, "{attached}");
            let shell = &rig.state.tablet_shell;
            assert_eq!(shell.palette.keyboard_attached, attached);
            assert!(!rig.gather().dirty, "{attached}");
        }
    }

    #[test]
    fn desktop_platforms_count_as_having_a_keyboard() {
        use crate::shell::recording::RecordingPlatform;

        let platform = RecordingPlatform::new(WindowMetrics {
            width: 1280.0,
            height: 800.0,
            scale: 1.0,
        });
        assert!(platform.has_hardware_keyboard());
    }

    #[test]
    fn a_new_query_starts_at_the_top_of_the_list() {
        // Arrange
        let mut rig = ImeRig::new(true);
        open_list(&mut rig);
        let key = |key| InputEvent::KeyDown {
            key,
            mods: Modifiers::NONE,
        };
        let letter = InputEvent::Char {
            ch: 'e',
            mods: Modifiers::NONE,
        };

        // Act, Assert: only a change of the query scrolls.
        for (event, query, scroll) in [
            (key(Key::ArrowDown), "", 100.0),
            (letter, "e", 0.0),
            (key(Key::Backspace), "", 0.0),
        ] {
            rig.state.tablet_shell.palette.scroll_px = 100.0;
            send(&mut rig, event);
            assert_eq!(list_query(&rig), query);
            let found = rig.state.tablet_shell.palette.scroll_px;
            assert!((found - scroll).abs() < 1e-3, "{query:?}: {found}");
        }
    }

    // ---- Back (T245) ---------------------------------------------------------

    #[test]
    fn back_during_text_hides_the_keyboard_in_the_same_turn() {
        // Arrange
        let mut rig = ImeRig::new(true);
        rig.tap(ToolType::Finger, ImeRig::TEXT_POS, 1_000);
        rig.type_char('a');
        assert_eq!(rig.text(), "a");
        assert_eq!(rig.platform.ime_calls, [true]);

        // Act
        rig.platform.backs = 1;
        let gathered = rig.gather();

        // Assert: the text is kept and draw stays.
        assert!(rig.editor.text_edit().is_none());
        assert_eq!(rig.editor.document().len(), 1);
        assert_eq!(rig.platform.ime_calls, [true, false]);
        assert!(gathered.dirty);
        assert!(gathered.had_input);
        assert!(!gathered.leave);
    }

    #[test]
    fn back_after_a_cancelled_touch_is_served() {
        use draw_sys::android::input::MotionAction;

        // Arrange: a finger rests on the text of a message with a button.
        let mut rig = ImeRig::new(true);
        draw_rect(&mut rig.editor);
        send(&mut rig, CTRL_BACKSPACE);
        let (_, body) = message_spots(&rig);
        rig.queue_touch(MotionAction::Down, ToolType::Finger, body, 1_000);
        rig.frame();
        assert!(rig.state.ui_finger_id.is_some());

        // Act, Assert: a Back while it is down does nothing.
        rig.platform.backs = 1;
        assert!(!rig.gather().leave);
        assert_eq!(said(&rig), Some("Page 1 cleared"));

        // Act: the Back gesture cancels its touch and arrives with it.
        rig.queue_touch(MotionAction::Cancel, ToolType::Finger, body, 1_040);
        rig.platform.backs = 1;
        let gathered = rig.gather();

        // Assert: the message is closed and its Undo did not run.
        assert_eq!(said(&rig), None);
        assert_eq!(rig.editor.document().len(), 0);
        assert!(gathered.dirty);
        assert!(!gathered.leave);
    }

    #[test]
    fn loop_serves_back_and_leaves() {
        // Arrange
        let mut rig = ImeRig::new(true);
        rig.platform.backs = 1;

        // Act, Assert: a Back on the bare canvas asks for the drawings, once.
        let gathered = rig.gather();
        assert!(gathered.open_drawings && !gathered.leave);
        let gathered = rig.gather();
        assert!(!gathered.open_drawings && !gathered.leave);

        // Act, Assert: a Back on the drawings asks to leave, once.
        let screen = DrawingsScreen::new(Path::new("no-such-folder"), None);
        rig.state.tablet_shell.drawings = Some(screen);
        rig.platform.backs = 1;
        assert!(rig.gather().leave);
        assert!(!rig.gather().leave);

        // Arrange: the source above the tests.
        let source = include_str!("app.rs");
        let code = source.split("#[cfg(test)]").next().unwrap_or(source);
        let at = |call: &str| must(code.find(call), call);

        // Act, Assert: after the touches, before the keyboard.
        assert!(at("process_android_motion_batches(platform") < at("back::serve("));
        assert!(at("back::serve(") < at("sync_ime(platform"));

        // Act, Assert: the loop leaves after the store had its turn.
        assert!(at("tick_store(&mut platform") < at("gathered.leave"));
        assert!(at("gathered.leave") < at("back::leave("));
        assert!(at("back::leave(") < at("should_exit(platform.close_state()"));

        // Assert: the loop opens the drawings, serves them and makes previews.
        for call in [
            "gathered.open_drawings",
            "drawings_screen::serve(",
            "drawings_screen::draw(",
            ".prune(",
        ] {
            assert!(code.contains(call), "app.rs does not use {call}");
        }
    }

    // ---- files of other apps (T264) -------------------------------------------

    use crate::shell::incoming::IncomingDesk;
    use draw_sys::android::images as sys_images;
    use draw_sys::android::incoming::{Incoming, IncomingFailure, IncomingFile, IncomingKind};
    use draw_sys::android::pdf as sys_pdf;

    /// A platform whose files, documents and images the test gives.
    struct ReceivePlatform {
        incoming: std::collections::VecDeque<Incoming>,
        pdf: sys_pdf::PdfRequests,
        images: sys_images::ImageRequests,
        opened: Vec<PathBuf>,
        closed: Vec<PdfId>,
    }

    impl Platform for ReceivePlatform {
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
        fn next_frame(&mut self) -> impl std::future::Future<Output = ()> {
            std::future::ready(())
        }
        fn poll_incoming(&mut self) -> Option<Incoming> {
            self.incoming.pop_front()
        }
        fn open_pdf_file(&mut self, file: &IncomingFile) -> Result<PdfId, sys_pdf::PdfError> {
            let doc = self.pdf.begin_open()?;
            self.opened.push(file.path.clone());
            Ok(doc)
        }
        fn poll_pdf(&mut self) -> Option<sys_pdf::PdfEvent> {
            self.pdf.poll()
        }
        fn close_pdf(&mut self, doc: PdfId) {
            self.closed.push(doc);
            self.pdf.close(doc);
        }
        fn request_image_file(
            &mut self,
            _file: &IncomingFile,
        ) -> Result<sys_images::ImageRequestId, sys_images::ImageRequestError> {
            self.images.begin(sys_images::ImageSource::Received)
        }
        fn poll_image(&mut self) -> Option<sys_images::ImageResult> {
            self.images.poll()
        }
    }

    /// The three desks over a files folder whose `A.draw` is open.
    struct ReceiveRig {
        root: PathBuf,
        files: PathBuf,
        platform: ReceivePlatform,
        pdf: PdfDesk,
        image: ImageDesk,
        incoming: IncomingDesk,
        shell: TabletShell,
        store: DrawingStore,
        editor: Editor,
    }

    impl Drop for ReceiveRig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    impl ReceiveRig {
        /// `A.draw` has one saved rectangle and one that is not saved yet.
        fn new(test: &str) -> Self {
            let name = format!("draw-receive-{}-{test}", std::process::id());
            let root = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&root);
            let files = root.join("files");
            must(std::fs::create_dir_all(&files).ok(), "files folder");
            let mut editor = Editor::new();
            let size = Vec2::new(1280.0, 800.0);
            editor.handle(InputEvent::Resize { size });
            Self::start_rect(&mut editor);
            Self::release(&mut editor);
            let a = files.join("A.draw");
            must(std::fs::write(&a, editor.file().to_text()).ok(), "A");
            let mut store = DrawingStore::new(Some(files.clone()), None, None, &editor);
            must(store.switch(&mut editor, Some(&a)).ok(), "open A");
            Self::start_rect(&mut editor);
            Self::release(&mut editor);
            assert_eq!(editor.document().len(), 2);
            Self {
                platform: ReceivePlatform {
                    incoming: std::collections::VecDeque::new(),
                    pdf: sys_pdf::PdfRequests::new(),
                    images: sys_images::ImageRequests::new(),
                    opened: Vec::new(),
                    closed: Vec::new(),
                },
                pdf: PdfDesk::new(Some(&files)),
                image: ImageDesk::new(Some(&files)),
                incoming: IncomingDesk::new(),
                shell: TabletShell::new(true),
                root,
                files,
                store,
                editor,
            }
        }

        fn start_rect(editor: &mut Editor) {
            editor.apply(crate::core::command::Command::SetTool(Tool::Rect));
            let (button, mods) = (PointerButton::Left, Modifiers::NONE);
            let pos = Vec2::new(320.0, 320.0);
            editor.handle(InputEvent::PointerDown { pos, button, mods });
            let pos = Vec2::new(500.0, 460.0);
            editor.handle(InputEvent::PointerMove { pos, mods });
        }

        fn release(editor: &mut Editor) {
            editor.handle(InputEvent::PointerUp {
                pos: Vec2::new(500.0, 460.0),
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            });
        }

        /// Some turns of the loop, in the order of the app.
        fn settle(&mut self) {
            for _ in 0..4 {
                let (files, now) = (Some(self.files.as_path()), Instant::now());
                let (platform, shell) = (&mut self.platform, &mut self.shell);
                let (store, editor) = (&mut self.store, &mut self.editor);
                self.pdf
                    .step(platform, shell, Some(&mut *store), editor, files, now);
                self.image.step(platform, shell, editor, now);
                let (pdf, image) = (&mut self.pdf, &mut self.image);
                self.incoming
                    .step(platform, pdf, image, shell, Some(store), editor, files, now);
            }
        }

        /// Another app hands over a file; its copy is at the path given back.
        fn receive(&mut self, kind: IncomingKind, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.root.join("copy");
            must(std::fs::write(&path, bytes).ok(), "copy");
            self.platform.incoming.push_back(Ok(IncomingFile {
                kind,
                name: name.to_owned(),
                path: path.clone(),
            }));
            path
        }

        fn finish_image(&mut self, bytes: &[u8]) {
            let path = self.root.join("image.png");
            must(std::fs::write(&path, bytes).ok(), "image");
            let id = must(self.platform.images.pending(), "image request").get();
            let name = "photo.jpg".to_owned();
            let image = sys_images::PickedImage { name, path };
            let done = sys_images::ImageOutcome::Done(image);
            assert!(self.platform.images.deliver(id, done));
            self.settle();
        }

        fn open_name(&self) -> String {
            self.store.path().map_or_default(drawings::name_of)
        }

        fn saved_a(&self) -> String {
            std::fs::read_to_string(self.files.join("A.draw")).unwrap_or_default()
        }

        fn message(&self) -> String {
            let message = self.shell.messages.message();
            message.map_or_default(|m| m.text.clone())
        }

        fn file_count(&self) -> usize {
            std::fs::read_dir(&self.files).map_or(0, Iterator::count)
        }
    }

    fn blank_drawing() -> String {
        Editor::new().file().to_text()
    }

    /// T264 AC-2.
    #[test]
    fn received_pdf_opens_the_chooser() {
        // Act: over the drawings screen.
        let mut rig = ReceiveRig::new("pdf");
        rig.shell.drawings = Some(DrawingsScreen::new(Path::new("no-such-folder"), None));
        let copy = rig.receive(IncomingKind::Pdf, "Lesson.pdf", b"%PDF-1.7");
        rig.settle();

        // Assert
        let PdfFlow::Opening(doc, PdfEntry::Received) = rig.shell.pdf else {
            panic!("not opening: {:?}", rig.shell.pdf);
        };
        assert_eq!(rig.platform.opened, [copy]);
        assert!(rig.shell.drawings.is_none());
        let info = sys_pdf::PdfInfo {
            name: "Lesson".to_owned(),
            pages: vec![sys_pdf::PdfPageSize {
                width: 595.0,
                height: 842.0,
            }],
        };
        let open = sys_pdf::PdfOpen::Done(info);
        assert!(rig.platform.pdf.deliver_open(doc.get(), open));
        rig.settle();
        let PdfFlow::Choosing(chooser) = &rig.shell.pdf else {
            panic!("no chooser: {:?}", rig.shell.pdf);
        };
        assert_eq!(chooser.target, pdf_chooser::PdfTarget::NewDrawing);

        // Act, Assert: the next one closes the open chooser.
        rig.receive(IncomingKind::Pdf, "Two.pdf", b"%PDF-1.7");
        rig.settle();
        assert!(rig.platform.closed.contains(&doc));
        let PdfFlow::Opening(next, PdfEntry::Received) = rig.shell.pdf else {
            panic!("not opening: {:?}", rig.shell.pdf);
        };
        assert_ne!(next, doc);

        // Act, Assert: a damaged one says so.
        let damaged = sys_pdf::PdfOpen::from_code(4, "");
        assert!(rig.platform.pdf.deliver_open(next.get(), damaged));
        rig.settle();
        assert_eq!(rig.shell.pdf, PdfFlow::Idle);
        assert!(rig.message().starts_with("Could not open the PDF: "));
        assert_eq!(rig.open_name(), "A");
    }

    /// T264 AC-3.
    #[test]
    fn received_photo_starts_a_drawing() {
        // Act
        let mut rig = ReceiveRig::new("photo");
        let before = rig.editor.file().to_text();
        rig.receive(IncomingKind::Image, "photo.jpg", b"jpg");
        rig.settle();
        let png = crate::shell::export::encode_png(4, 3, &[200; 48]);
        rig.finish_image(&must(png.ok(), "PNG"));

        // Assert
        let shapes: Vec<_> = rig.editor.document().shapes().collect();
        let [(id, Shape::Image { .. })] = shapes[..] else {
            panic!("not one image: {shapes:?}");
        };
        assert!(rig.editor.document().is_locked(id));
        assert_eq!((rig.editor.page(), rig.editor.tool()), (0, Tool::Pen));
        assert_ne!(rig.open_name(), "A");
        assert_eq!(rig.saved_a(), before);
    }

    /// T264 AC-3.
    #[test]
    fn received_damaged_photo_keeps_the_open_drawing() {
        let mut rig = ReceiveRig::new("bad-photo");
        let before = rig.editor.file().to_text();
        rig.receive(IncomingKind::Image, "photo.jpg", b"jpg");
        rig.settle();
        rig.finish_image(b"no image");
        assert!(rig.message().starts_with("Could not open the image: "));
        assert_eq!(rig.open_name(), "A");
        assert_eq!(rig.editor.file().to_text(), before);
        assert_eq!(rig.file_count(), 1);
    }

    /// T264 AC-4.
    #[test]
    fn received_drawing_is_copied_first() {
        let mut rig = ReceiveRig::new("drawing");
        let text = blank_drawing();
        let copy = rig.receive(IncomingKind::Drawing, "Graph.draw", text.as_bytes());
        rig.settle();
        assert_eq!(
            rig.store.path(),
            Some(rig.files.join("Graph.draw").as_path())
        );
        let written = std::fs::read_to_string(rig.files.join("Graph.draw"));
        assert_eq!(written.ok(), Some(text));
        assert_eq!(rig.editor.document().len(), 0);
        assert!(!copy.exists());
    }

    /// T264 AC-4.
    #[test]
    fn received_damaged_drawing_leaves_nothing() {
        let mut rig = ReceiveRig::new("bad-drawing");
        let before = rig.editor.file().to_text();
        for bytes in [b"".as_slice(), b"hello", b"\xff\xfe\0"] {
            let copy = rig.receive(IncomingKind::Drawing, "Graph.draw", bytes);
            rig.settle();
            let text = "Could not open the file: it is not a draw drawing";
            assert_eq!(rig.message(), text);
            assert!(!copy.exists());
            assert_eq!((rig.open_name().as_str(), rig.file_count()), ("A", 1));
            assert_eq!(rig.editor.file().to_text(), before);
        }

        // A copy that failed in Java.
        let failed = Err(IncomingFailure::TooLarge);
        rig.platform.incoming.push_back(failed);
        rig.settle();
        let text = "Could not open the file: it is larger than 256 MB";
        assert_eq!(rig.message(), text);
    }

    /// T264 AC-5.
    #[test]
    fn received_file_waits_for_the_gesture() {
        // Act, Assert: a gesture holds it.
        let mut rig = ReceiveRig::new("gesture");
        ReceiveRig::start_rect(&mut rig.editor);
        rig.receive(IncomingKind::Drawing, "B.draw", blank_drawing().as_bytes());
        rig.settle();
        assert_eq!(rig.open_name(), "A");
        assert!(rig.editor.active_gesture().is_some());
        ReceiveRig::release(&mut rig.editor);
        rig.settle();
        assert_eq!(rig.open_name(), "B");

        // Act, Assert: a running import holds it.
        let doc = must(sys_pdf::PdfRequests::new().begin_open().ok(), "document");
        rig.shell.pdf = PdfFlow::Importing(pdf_chooser::PdfImport {
            doc,
            name: "Lesson".to_owned(),
            pages: vec![0],
            done: 0,
            failed: Vec::new(),
            next_at: 0,
        });
        rig.receive(IncomingKind::Drawing, "C.draw", blank_drawing().as_bytes());
        rig.settle();
        assert_eq!(rig.open_name(), "B");

        // Act, Assert: an open text and a menu do not.
        rig.shell.pdf = PdfFlow::Idle;
        rig.shell.ui.popover = ActivePopover::Insert;
        rig.shell.gesture_guide = Some(GestureGuide::default());
        rig.editor
            .apply(crate::core::command::Command::SetTool(Tool::Text));
        let (button, mods) = (PointerButton::Left, Modifiers::NONE);
        let pos = Vec2::new(600.0, 400.0);
        rig.editor
            .handle(InputEvent::PointerDown { pos, button, mods });
        rig.editor
            .handle(InputEvent::PointerUp { pos, button, mods });
        assert!(rig.editor.text_edit().is_some());
        rig.settle();
        assert_eq!(rig.open_name(), "C");
        assert!(rig.editor.text_edit().is_none());
        assert_eq!(rig.shell.ui.popover, ActivePopover::None);
        assert_eq!(rig.shell.gesture_guide, None);
    }

    /// T264 AC-5.
    #[test]
    fn received_file_saves_the_open_drawing_first() {
        let mut rig = ReceiveRig::new("save-first");
        let before = rig.editor.file().to_text();
        assert_ne!(rig.saved_a(), before);
        rig.receive(IncomingKind::Drawing, "B.draw", blank_drawing().as_bytes());
        rig.settle();
        assert_eq!(rig.open_name(), "B");
        assert_eq!(rig.saved_a(), before);
    }

    /// T264 AC-5.
    #[test]
    fn received_file_stays_out_when_the_save_fails() {
        let kinds = [
            IncomingKind::Pdf,
            IncomingKind::Image,
            IncomingKind::Drawing,
        ];
        for kind in kinds {
            // Arrange: a file is where the files folder was.
            let mut rig = ReceiveRig::new("save-fails");
            must(std::fs::remove_dir_all(&rig.files).ok(), "removal");
            must(std::fs::write(&rig.files, "x").ok(), "block");

            // Act
            let copy = rig.receive(kind, "B", blank_drawing().as_bytes());
            rig.settle();

            // Assert
            assert!(rig.message().starts_with("Could not open the file: "));
            assert_eq!(rig.open_name(), "A");
            assert_eq!(rig.editor.document().len(), 2);
            assert_eq!(rig.platform.opened, [] as [PathBuf; 0]);
            assert_eq!(rig.platform.images.pending(), None);
            assert!(!copy.exists());
        }
    }

    // ---- drawings screen (T247) ----------------------------------------------

    use crate::shell::drawings::DrawingEntry;
    use crate::shell::drawings_screen::{self, DrawingsScreen, RenameField, ScreenRequest};

    /// A rig with the drawings screen open over one drawing, and the middle
    /// of its preview.
    fn drawings_rig() -> (ImeRig, Vec2) {
        let mut rig = ImeRig::new(true);
        let mut screen = DrawingsScreen::new(Path::new("no-such-folder"), None);
        screen.entries.push(DrawingEntry {
            path: PathBuf::from("A.draw"),
            name: "A".to_owned(),
            modified: std::time::SystemTime::UNIX_EPOCH,
            bytes: 1,
            pages: Ok(1),
        });
        let insets = rig.state.tablet_shell.insets;
        let layout = drawings_screen::layout(&screen, rig.editor.viewport(), insets);
        let card = must(layout.cards.first(), "card").preview.center();
        rig.state.tablet_shell.drawings = Some(screen);
        (rig, card)
    }

    /// T274 AC-1.
    #[test]
    fn list_is_read_again_when_the_save_ends() -> std::io::Result<()> {
        // Arrange: the list of before a drawing was written.
        let dir = std::env::temp_dir().join(format!("draw-list-again-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (mut rig, _) = drawings_rig();
        let store = DrawingStore::new(Some(dir.clone()), None, None, &rig.editor);
        std::fs::write(dir.join("B.draw"), rig.editor.file().to_text())?;
        let shell = &mut rig.state.tablet_shell;

        // Act, Assert: only when it is stale, and once.
        assert!(!read_list_again(shell, &store, &dir));
        shell.list_stale = true;
        assert!(read_list_again(shell, &store, &dir));
        assert!(!shell.list_stale);
        assert!(!read_list_again(shell, &store, &dir));
        let names = shell.drawings.iter().flat_map(|screen| &screen.entries);
        let names: Vec<&str> = names.map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["B"]);

        // Act, Assert: a screen that was closed needs no list.
        shell.list_stale = true;
        shell.drawings = None;
        assert!(!read_list_again(shell, &store, &dir));
        assert!(!shell.list_stale);
        std::fs::remove_dir_all(&dir)
    }

    #[test]
    fn the_drawings_screen_takes_every_touch() {
        use draw_sys::android::input::MotionAction;

        let open = Some(ScreenRequest::Open(PathBuf::from("A.draw")));
        for tool in [None, Some(ToolType::Finger), Some(ToolType::Stylus)] {
            // Arrange: the Text tool opens a text wherever the canvas is hit.
            let (mut rig, card) = drawings_rig();
            let camera = *rig.editor.camera();
            for (pos, asked) in [(ImeRig::TEXT_POS, None), (card, open.clone())] {
                // Act
                match tool {
                    Some(tool) => rig.tap(tool, pos, 1_000),
                    None => rig.click(pos),
                }

                // Assert
                assert_eq!(rig.state.tablet_shell.drawing_asked, asked, "{tool:?}");
                assert!(rig.editor.text_edit().is_none(), "{tool:?}");
            }
            assert_eq!(rig.editor.document().len(), 0, "{tool:?}");
            assert_eq!(*rig.editor.camera(), camera, "{tool:?}");
        }

        // Act: a second finger, while the first one rests on the card.
        let (mut rig, card) = drawings_rig();
        let camera = *rig.editor.camera();
        rig.queue_touch(MotionAction::Down, ToolType::Finger, card, 1_000);
        rig.frame();
        for (action, x, time_ms) in [
            (MotionAction::PointerDown, 640.0, 1_010),
            (MotionAction::Move, 900.0, 1_020),
            (MotionAction::PointerUp, 900.0, 1_030),
        ] {
            rig.queue_touch(action, ToolType::Finger, card, time_ms);
            let batch = must(rig.platform.batches.last_mut(), "batch");
            let mut second = batch.current[0];
            second.pointer_id = 1;
            (second.x, second.y) = (x, 600.0);
            batch.current.push(second);
            batch.action_index = 1;
            rig.frame();
        }

        // Assert: it reaches neither the canvas nor the card.
        assert!(rig.editor.text_edit().is_none());
        assert_eq!(*rig.editor.camera(), camera);
        assert_eq!(rig.state.tablet_shell.drawing_asked, None);

        // Act, Assert: a cancelled finger opens nothing.
        rig.queue_touch(MotionAction::Cancel, ToolType::Finger, card, 1_040);
        rig.frame();
        assert_eq!(rig.state.tablet_shell.drawing_asked, None);
        assert!(rig.state.tablet_shell.drawings.is_some());
    }

    #[test]
    fn the_keyboard_follows_the_rename_field() {
        // Arrange
        let (mut rig, _) = drawings_rig();
        rig.frame();
        assert_eq!(rig.platform.ime_calls, [] as [bool; 0]);

        // Act, Assert: it opens with the field, once.
        let screen = must(rig.state.tablet_shell.drawings.as_mut(), "screen");
        screen.rename = Some(RenameField {
            path: PathBuf::from("A.draw"),
            text: "A".to_owned(),
            error: None,
        });
        rig.settle();
        assert_eq!(rig.platform.ime_calls, [true]);

        // Act, Assert: the keys go to the field.
        rig.type_char('b');
        let screen = must(rig.state.tablet_shell.drawings.as_ref(), "screen");
        assert_eq!(must(screen.rename.as_ref(), "field").text, "Ab");

        // Act, Assert: Back closes the field and the keyboard in one turn.
        rig.platform.backs = 1;
        assert!(!rig.gather().leave);
        assert_eq!(rig.platform.ime_calls, [true, false]);
    }

    // ---- drawing menu (T248) -------------------------------------------------

    use crate::shell::drawing_menu::DrawingMenuAction;

    /// The middle of the name in the dock, or of a row of the open menu.
    fn menu_spot(rig: &ImeRig, row: Option<DrawingMenuAction>) -> Vec2 {
        use crate::shell::tablet_ui::{ActivePopover, DockControlKind};

        let shell = &rig.state.tablet_shell;
        let dock =
            tablet_ui::layout_dock(rig.editor.viewport(), shell.insets, &shell.ui, &rig.editor);
        let (kind, controls) = match row {
            None => (
                DockControlKind::OpenPopover(ActivePopover::Drawing),
                dock.controls,
            ),
            Some(row) => {
                let menu = tablet_ui::layout_popover(&dock, &shell.ui, &rig.editor);
                (
                    DockControlKind::DrawingMenu(row),
                    must(menu, "menu").controls,
                )
            }
        };
        must(controls.iter().find(|c| c.kind == kind), "spot")
            .rect
            .center()
    }

    fn rename_field() -> RenameField {
        RenameField {
            path: PathBuf::from("A.draw"),
            text: "A".to_owned(),
            error: None,
        }
    }

    #[test]
    fn settings_and_commands_open_their_panels() {
        let mut rig = ImeRig::new(true);
        for (row, settings) in [
            (DrawingMenuAction::AllCommands, false),
            (DrawingMenuAction::Settings, true),
        ] {
            // Act
            let name = menu_spot(&rig, None);
            send(&mut rig, press_at(name));
            let spot = menu_spot(&rig, Some(row));
            send(&mut rig, press_at(spot));

            // Assert
            assert_eq!(rig.state.tablet_shell.settings_open, settings);
            assert_eq!(rig.editor.palette().is_some(), !settings, "{row:?}");
            let escape = InputEvent::KeyDown {
                key: Key::Escape,
                mods: Modifiers::NONE,
            };
            send(&mut rig, escape);
            assert!(!rig.state.tablet_shell.settings_open, "{row:?}");
            assert!(rig.editor.palette().is_none(), "{row:?}");
        }

        // Act, Assert: after the settings, the chord opens the commands.
        let chord = InputEvent::KeyDown {
            key: Key::P,
            mods: Modifiers {
                shift: true,
                ctrl: true,
                alt: false,
            },
        };
        send(&mut rig, chord);
        assert!(rig.editor.palette().is_some());
        assert!(!rig.state.tablet_shell.settings_open);
    }

    /// T260 AC-1.
    #[test]
    fn settings_panel_takes_finger_taps() {
        use crate::shell::settings::{self, SettingChoice};
        use crate::shell::tablet_ui::DockEdge;

        // Arrange: a finger moves the page; the Text tool would open a text.
        let mut rig = ImeRig::new(true);
        let camera = *rig.editor.camera();
        assert!(!rig.state.tablet_shell.finger_draws);
        rig.state.tablet_shell.settings_open = true;
        rig.settle();
        let panel = settings::layout(rig.editor.viewport(), rig.state.tablet_shell.insets);
        let spot = |choice: SettingChoice| {
            let found = panel.choices.iter().find(|c| c.0 == choice);
            must(found, "choice").1.center()
        };

        // Act, Assert: a choice, with either use of the finger.
        rig.tap(
            ToolType::Finger,
            spot(SettingChoice::Dock(DockEdge::Left)),
            1_000,
        );
        assert_eq!(rig.state.tablet_shell.ui.dock_edge, DockEdge::Left);
        rig.tap(ToolType::Finger, spot(SettingChoice::Finger(true)), 3_000);
        assert!(rig.state.tablet_shell.finger_draws);
        rig.tap(ToolType::Finger, spot(SettingChoice::Finger(false)), 5_000);
        assert!(!rig.state.tablet_shell.finger_draws);
        assert!(rig.state.tablet_shell.settings_open);

        // Act, Assert: *Done*. Nothing reached the canvas or the keyboard.
        rig.tap(ToolType::Finger, panel.done.center(), 7_000);
        assert!(!rig.state.tablet_shell.settings_open);
        assert_eq!(*rig.editor.camera(), camera);
        assert!(rig.editor.text_edit().is_none());
        assert_eq!(rig.editor.document().len(), 0);
        assert_eq!(rig.platform.ime_calls, [] as [bool; 0]);
    }

    // ---- gesture guide (T266) ------------------------------------------------

    use crate::shell::gesture_guide::{self, GestureGuide, GuideFacts};

    /// T266 AC-1.
    #[test]
    fn gesture_guide_takes_every_touch() {
        for tool in [ToolType::Finger, ToolType::Stylus] {
            // Arrange: the Text tool opens a text wherever the canvas is hit.
            let mut rig = ImeRig::new(true);
            let camera = *rig.editor.camera();
            rig.state.tablet_shell.gesture_guide = Some(GestureGuide::default());
            rig.settle();
            let shell = &rig.state.tablet_shell;
            let facts = GuideFacts::of(&rig.editor, shell);
            let guide = gesture_guide::layout(rig.editor.viewport(), shell.insets, facts, 0.0);
            let outside = Vec2::new(800.0, 150.0);
            assert!(!guide.frame.contains(outside));

            // Act, Assert: a row does nothing, and a key goes nowhere.
            rig.tap(tool, guide.rows[0].1.center(), 1_000);
            rig.type_char('r');
            let open = rig.state.tablet_shell.gesture_guide;
            assert_eq!(open, Some(GestureGuide::default()), "{tool:?}");
            assert_eq!(rig.editor.tool(), Tool::Text, "{tool:?}");

            // Act, Assert: *Done*, and a tap outside, only close it.
            for (pos, time_ms) in [(guide.done.center(), 3_000), (outside, 5_000)] {
                rig.state.tablet_shell.gesture_guide = Some(GestureGuide::default());
                rig.tap(tool, pos, time_ms);
                assert_eq!(rig.state.tablet_shell.gesture_guide, None, "{tool:?}");
                assert!(rig.editor.text_edit().is_none(), "{tool:?}");
                assert_eq!(rig.editor.document().len(), 0, "{tool:?}");
                assert_eq!(*rig.editor.camera(), camera, "{tool:?}");
            }

            // Act, Assert: the same place is the canvas again.
            rig.tap(tool, outside, 7_000);
            assert!(rig.editor.text_edit().is_some(), "{tool:?}");
        }
    }

    /// T266 AC-2.
    #[test]
    fn guide_says_what_one_finger_does() {
        use draw_sys::android::input::MotionAction;

        for tool in [Tool::Pen, Tool::Rect, Tool::Select, Tool::Text] {
            for finger_draws in [false, true] {
                // Arrange
                let mut rig = ImeRig::new(true);
                rig.editor
                    .apply(crate::core::command::Command::SetTool(tool));
                rig.state.tablet_shell.finger_draws = finger_draws;
                let camera = *rig.editor.camera();
                let facts = GuideFacts::of(&rig.editor, &rig.state.tablet_shell);
                let rows = gesture_guide::rows(facts);
                let row = must(rows.iter().find(|row| row.title == "One finger"), "row");

                // Act: a finger dragged over the empty canvas.
                for (action, y, time_ms) in [
                    (MotionAction::Down, 300.0, 1_000),
                    (MotionAction::Move, 340.0, 1_020),
                    (MotionAction::Move, 400.0, 1_040),
                    (MotionAction::Up, 400.0, 1_060),
                ] {
                    let pos = Vec2::new(800.0, y);
                    rig.queue_touch(action, ToolType::Finger, pos, time_ms);
                    rig.frame();
                }

                // Assert
                let moved = *rig.editor.camera() != camera;
                let says = row.text == "Moves the page";
                assert_eq!(moved, says, "{tool:?} {finger_draws}");
                assert_eq!(says, !finger_draws && tool != Tool::Text, "{tool:?}");
            }
        }
    }

    #[test]
    fn the_rename_field_takes_every_event_on_the_canvas() {
        for tool in [None, Some(ToolType::Finger), Some(ToolType::Stylus)] {
            // Arrange: the Text tool opens a text wherever the canvas is hit.
            let mut rig = ImeRig::new(true);
            let camera = *rig.editor.camera();
            rig.state.tablet_shell.renaming = Some(rename_field());
            rig.settle();
            assert_eq!(rig.platform.ime_calls, [true], "{tool:?}");
            let insets = rig.state.tablet_shell.insets;
            let panel = drawings_screen::rename_layout(rig.editor.viewport(), insets);
            assert!(!panel.panel.contains(ImeRig::TEXT_POS));

            // Act, Assert: keys go to the field, a tap on it keeps it.
            rig.type_char('b');
            let tap = |rig: &mut ImeRig, pos, time_ms| match tool {
                Some(tool) => rig.tap(tool, pos, time_ms),
                None => rig.click(pos),
            };
            tap(&mut rig, panel.field.center(), 1_000);
            let field = must(rig.state.tablet_shell.renaming.as_ref(), "field");
            assert_eq!(field.text, "Ab", "{tool:?}");

            // Act, Assert: a tap outside only closes it.
            tap(&mut rig, ImeRig::TEXT_POS, 3_000);
            assert_eq!(rig.state.tablet_shell.renaming, None, "{tool:?}");
            assert!(rig.editor.text_edit().is_none(), "{tool:?}");
            assert_eq!(rig.editor.document().len(), 0, "{tool:?}");
            assert_eq!(*rig.editor.camera(), camera, "{tool:?}");

            // Act, Assert: the pen writes on the canvas again.
            rig.tap(ToolType::Stylus, ImeRig::TEXT_POS, 5_000);
            assert!(rig.editor.text_edit().is_some(), "{tool:?}");
        }
    }

    #[test]
    fn a_pen_that_opened_the_field_writes_again() {
        // Arrange: the pen opens the menu, then the field.
        let mut rig = ImeRig::new(true);
        let name = menu_spot(&rig, None);
        rig.tap(ToolType::Stylus, name, 1_000);
        let row = menu_spot(&rig, Some(DrawingMenuAction::Rename));
        rig.tap(ToolType::Stylus, row, 3_000);
        assert!(rig.state.tablet_shell.renaming.is_some());

        // Act
        let escape = InputEvent::KeyDown {
            key: Key::Escape,
            mods: Modifiers::NONE,
        };
        send(&mut rig, escape);
        assert_eq!(rig.state.tablet_shell.renaming, None);
        assert!(rig.editor.text_edit().is_none());
        rig.tap(ToolType::Stylus, ImeRig::TEXT_POS, 5_000);

        // Assert
        assert!(rig.editor.text_edit().is_some());
    }

    #[test]
    fn loop_serves_the_drawing_menu() {
        let source = include_str!("app.rs");
        let code = source.split("#[cfg(test)]").next().unwrap_or(source);
        let at = |call: &str| must(code.find(call), call);

        assert!(at("tick_store(&mut platform") < at("drawing_menu::refresh("));
        for call in ["drawings_asked", "There is no folder for drawings"] {
            assert!(code.contains(call), "app.rs does not use {call}");
        }
    }

    // ---- images (T257) -------------------------------------------------------

    use crate::core::document::ShapeId;
    use crate::core::geom::Aabb;
    use crate::core::shape::Shape;
    use crate::shell::image_edit::{self, CropButton, CropEdit, testkit::add_image};
    use crate::shell::tablet_ui::SelectionControlKind;

    /// One image from (440, 300) to (840, 500), the Select tool, and fingers
    /// that do not draw.
    fn image_rig(selected: bool) -> (ImeRig, ShapeId) {
        let mut rig = ImeRig::new(true);
        let id = add_image(&mut rig.editor, Vec2::new(440.0, 300.0));
        if selected {
            rig.editor.apply(Command::SelectAll);
            assert_eq!(rig.editor.selection(), [id]);
        }
        assert!(!rig.state.tablet_shell.finger_draws);
        (rig, id)
    }

    /// Locks every shape and selects nothing.
    fn lock_all(rig: &mut ImeRig) {
        rig.editor.apply(Command::SelectAll);
        assert!(rig.editor.apply(Command::LockSelection));
        rig.editor.apply(Command::SetTool(Tool::Select));
        rig.editor.apply(Command::Cancel);
        assert_eq!(rig.editor.selection(), []);
    }

    fn first_shape(rig: &ImeRig) -> Shape {
        must(rig.editor.document().shapes().next(), "shape")
            .1
            .clone()
    }

    fn first_bounds(rig: &ImeRig) -> Aabb {
        first_shape(rig).bounds()
    }

    fn finger_drag(rig: &mut ImeRig, from: Vec2, to: Vec2) {
        use draw_sys::android::input::MotionAction;

        for (action, pos, time_ms) in [
            (MotionAction::Down, from, 1_000),
            (MotionAction::Move, from + (to - from) * 0.5, 1_020),
            (MotionAction::Move, to, 1_040),
            (MotionAction::Up, to, 1_060),
        ] {
            rig.queue_touch(action, ToolType::Finger, pos, time_ms);
            rig.frame();
        }
    }

    /// Centre of a button of the selection bar.
    fn bar_spot(rig: &ImeRig, kind: SelectionControlKind) -> Vec2 {
        let (viewport, shell) = (rig.editor.viewport(), &rig.state.tablet_shell);
        let dock = tablet_ui::layout_dock(viewport, shell.insets, &shell.ui, &rig.editor);
        let bar =
            tablet_ui::layout_selection_bar(viewport, shell.insets, &dock, &shell.ui, &rig.editor);
        let bar = must(bar, "selection bar");
        let mut controls = bar.controls.iter().chain(&bar.sub_controls);
        let control = controls.find(|c| c.kind == kind);
        must(control, "button").rect.center()
    }

    #[test]
    fn finger_takes_the_corner_of_an_image() {
        // Arrange: a selected rectangle.
        let mut rig = ImeRig::new(true);
        draw_rect(&mut rig.editor);
        rig.editor.apply(Command::SetTool(Tool::Select));
        rig.editor.apply(Command::SelectAll);
        let before = first_shape(&rig);

        // Act, Assert: a finger does not take its corner.
        finger_drag(&mut rig, Vec2::new(500.0, 460.0), Vec2::new(600.0, 560.0));
        assert_eq!(first_shape(&rig), before);

        // Arrange: a selected image.
        let (mut rig, id) = image_rig(true);
        let before = first_shape(&rig);
        let camera = *rig.editor.camera();

        // Act: from 20 dp off the corner on both axes.
        finger_drag(&mut rig, Vec2::new(860.0, 520.0), Vec2::new(960.0, 570.0));

        // Assert
        let bounds = first_bounds(&rig);
        assert!(bounds.min.approx_eq(before.bounds().min, 1e-2));
        assert!(bounds.max.x > 900.0, "{bounds:?}");
        assert_eq!(*rig.editor.camera(), camera);
        assert_eq!(rig.editor.selection(), [id]);
        assert!(rig.editor.apply(Command::Undo));
        assert_eq!(first_shape(&rig), before);
    }

    #[test]
    fn finger_drags_a_side_of_the_crop() {
        // Arrange: the crop opened with its button.
        let (mut rig, id) = image_rig(true);
        let spot = bar_spot(&rig, SelectionControlKind::Crop);
        tap_at(&mut rig, spot);
        let revision = rig.editor.document_revision();
        let camera = *rig.editor.camera();
        let layout = |rig: &ImeRig| {
            let shell = &rig.state.tablet_shell;
            let edit = must(shell.crop.as_ref(), "crop");
            assert_eq!(edit.id(), id);
            let found = image_edit::layout(edit, &rig.editor, rig.editor.viewport(), shell.insets);
            must(found, "layout")
        };

        // Act: the left side, from 10 dp off its handle.
        let from = layout(&rig).handles[0] + Vec2::new(10.0, 0.0);
        finger_drag(&mut rig, from, from + Vec2::new(100.0, 0.0));

        // Assert: only the pending crop changed.
        let pending = rig.state.tablet_shell.crop.as_ref().map(CropEdit::crop);
        let pending = must(pending, "crop");
        assert!(pending.min().approx_eq(Vec2::new(0.25, 0.0), 1e-3));
        assert!(pending.max().approx_eq(Vec2::new(1.0, 1.0), 1e-3));
        assert_eq!(rig.editor.document_revision(), revision);
        assert_eq!(*rig.editor.camera(), camera);

        // Act, Assert: a finger taps Done.
        let buttons = layout(&rig).buttons;
        let done = buttons.iter().find(|(kind, _)| *kind == CropButton::Done);
        rig.tap(ToolType::Finger, must(done, "Done").1.center(), 3_000);
        assert_eq!(rig.state.tablet_shell.crop, None);
        let bounds = first_bounds(&rig);
        assert!(bounds.min.approx_eq(Vec2::new(540.0, 300.0), 1e-1));
        assert!(bounds.max.approx_eq(Vec2::new(840.0, 500.0), 1e-1));
    }

    #[test]
    fn dark_paper_button_switches_the_image() {
        let (mut rig, id) = image_rig(true);
        for on in [true, false] {
            // Act
            let spot = bar_spot(&rig, SelectionControlKind::DarkPaper);
            tap_at(&mut rig, spot);

            // Assert
            let shape = first_shape(&rig);
            assert!(matches!(shape, Shape::Image { dark, .. } if dark == on));
            let ui = &rig.state.tablet_shell.ui;
            let kind = SelectionControlKind::DarkPaper;
            let active = tablet_ui::selection_control_is_active(kind, ui, &rig.editor);
            assert_eq!(active, on);
            assert_eq!(rig.editor.selection(), [id]);
        }
    }

    #[test]
    fn locked_image_offers_unlock() {
        for tool in [None, Some(ToolType::Stylus)] {
            // Arrange: two locked images.
            let (mut rig, id) = image_rig(false);
            let other = add_image(&mut rig.editor, Vec2::new(440.0, 540.0));
            lock_all(&mut rig);
            let revision = rig.editor.document_revision();
            let tap = |rig: &mut ImeRig, pos, time_ms| match tool {
                Some(tool) => rig.tap(tool, pos, time_ms),
                None => rig.click(pos),
            };

            // Act
            tap(&mut rig, Vec2::new(640.0, 400.0), 1_000);

            // Assert: it only says so.
            let expected = Message::image_locked(id, 0);
            let shown = rig.state.tablet_shell.messages.message();
            assert_eq!(shown, Some(&expected), "{tool:?}");
            assert_eq!(rig.editor.document_revision(), revision);
            assert_eq!(rig.editor.selection(), []);

            // Act: the button.
            let (button, _) = message_spots(&rig);
            tap(&mut rig, button, 3_000);

            // Assert: that image only, selected, in one step.
            assert_eq!(said(&rig), None, "{tool:?}");
            assert!(!rig.editor.document().is_locked(id));
            assert!(rig.editor.document().is_locked(other));
            assert_eq!(rig.editor.selection(), [id]);
            assert!(rig.editor.apply(Command::Undo));
            assert!(rig.editor.document().is_locked(id));
            assert!(rig.editor.document().is_locked(other));
        }
    }

    #[test]
    fn locked_image_stays_quiet() {
        let (from, to) = (Vec2::new(640.0, 400.0), Vec2::new(700.0, 440.0));

        // The pen draws over it.
        let (mut rig, _) = image_rig(false);
        lock_all(&mut rig);
        rig.editor.apply(Command::SetTool(Tool::Pen));
        rig.drag(RawButton::Left, from, to);
        assert_eq!((rig.editor.document().len(), said(&rig)), (2, None));

        // A drag that starts on it, also one that comes back.
        let (mut rig, _) = image_rig(false);
        lock_all(&mut rig);
        rig.drag(RawButton::Left, from, to);
        assert_eq!(said(&rig), None);
        send(&mut rig, press_at(from));
        for pos in [to, from] {
            let mods = Modifiers::NONE;
            send(&mut rig, InputEvent::PointerMove { pos, mods });
        }
        let lift = InputEvent::PointerUp {
            pos: from,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        };
        send(&mut rig, lift);
        assert_eq!(said(&rig), None);

        // A tap on the edge of an unlocked rectangle, above and below it.
        draw_rect(&mut rig.editor);
        rig.editor.apply(Command::SetTool(Tool::Select));
        let rect = rig.editor.document().topmost_unlocked_where(|_| true);
        let rect = must(rect, "rectangle");
        for y in [400.0, 430.0] {
            rig.editor.apply(Command::Cancel);
            assert_eq!(rig.editor.selection(), []);
            tap_at(&mut rig, Vec2::new(500.0, y));
            assert_eq!(rig.editor.selection(), [rect]);
            assert_eq!(said(&rig), None);
            rig.editor.apply(Command::SelectionToBottom);
        }

        // A locked rectangle, beside the image and above it.
        let (mut rig, _) = image_rig(false);
        draw_rect(&mut rig.editor);
        lock_all(&mut rig);
        for x in [320.0, 500.0] {
            tap_at(&mut rig, Vec2::new(x, 400.0));
            assert_eq!(said(&rig), None, "{x}");
        }
        tap_at(&mut rig, Vec2::new(700.0, 400.0));
        assert_eq!(said(&rig), Some("It is locked."));
    }

    // ---- export menu (T244) --------------------------------------------------

    use crate::shell::export_menu::{
        self, ExportControl, ExportDestination, ExportFormat, ExportRequest, ExportWhat,
    };
    use draw_sys::android::storage::{
        FileOutcome, FileRequest, FileRequestError, FileRequestId, FileRequests, FileResult,
        FileTarget,
    };

    /// A platform that hands files out as Android does, or not at all.
    struct FilePlatform {
        supported: bool,
        requests: FileRequests,
        files: Vec<FileRequest>,
    }

    impl FilePlatform {
        fn new(supported: bool) -> Self {
            Self {
                supported,
                requests: FileRequests::new(),
                files: Vec::new(),
            }
        }

        /// Ends the running request with `outcome`.
        fn end(&mut self, outcome: FileOutcome) {
            let id = must(self.requests.pending(), "running request");
            assert!(self.requests.deliver(id.get(), outcome));
        }
    }

    impl Platform for FilePlatform {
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

        fn next_frame(&mut self) -> impl std::future::Future<Output = ()> {
            std::future::ready(())
        }

        fn request_file(
            &mut self,
            request: FileRequest,
        ) -> Result<FileRequestId, FileRequestError> {
            if !self.supported {
                return Err(FileRequestError::Unsupported);
            }
            let id = self.requests.begin(request.target, request.mime_type)?;
            self.files.push(request);
            Ok(id)
        }

        fn poll_file_result(&mut self) -> Option<FileResult> {
            self.requests.poll()
        }
    }

    /// A request for page 2.
    fn export_of(what: ExportWhat, format: ExportFormat, to: ExportDestination) -> ExportRequest {
        ExportRequest {
            what,
            format,
            transparent: false,
            to,
            page: 1,
        }
    }

    fn page_png(to: ExportDestination) -> ExportRequest {
        export_of(ExportWhat::Page, ExportFormat::Png, to)
    }

    const EXPORT_NAME: &str = "graphs-p2.png";

    /// Sends `bytes` as [`EXPORT_NAME`], with no files folder.
    fn send_bytes(platform: &mut FilePlatform, shell: &mut TabletShell, request: ExportRequest) {
        let bytes = Ok(b"bytes".to_vec());
        send_export(
            platform,
            shell,
            request,
            EXPORT_NAME.to_owned(),
            bytes,
            None,
        );
    }

    fn failed_export(request: ExportRequest, reason: &str) -> Option<Message> {
        let outcome = FileOutcome::Failed {
            reason: reason.to_owned(),
        };
        export_menu::result_message(request, EXPORT_NAME, &outcome)
    }

    #[test]
    fn export_bytes_follow_the_request() {
        use crate::shell::page_image::{self, Backdrop, Content};
        use crate::shell::recording::RecordingGpu;

        // Arrange: one rectangle on page 2, selected, and a drawn frame.
        let size = Vec2::new(800.0, 600.0);
        let mut ctx = RenderCtx::new(RecordingGpu::new());
        ctx.sync_window(WindowMetrics {
            width: size.x,
            height: size.y,
            scale: 1.0,
        });
        let mut editor = Editor::new();
        editor.handle(InputEvent::Resize { size });
        editor.apply(Command::GoToPage(1));
        draw_rect(&mut editor);
        editor.apply(Command::SelectAll);
        assert!(editor.selection_bounds().is_some());
        let mut frame = CachedFrame::new(1, false);
        let shell = TabletShell::new(true);
        let _ = frame.present(&mut ctx, &editor, size, 1.0, true, &[], &shell);
        let to = ExportDestination::Folder;

        // Act, Assert: the PNG of the page and of the selection.
        for (what, content) in [
            (ExportWhat::Page, Content::Page(1)),
            (ExportWhat::Selection, Content::Selection),
        ] {
            for (transparent, backdrop) in
                [(false, Backdrop::Canvas), (true, Backdrop::Transparent)]
            {
                let request = ExportRequest {
                    transparent,
                    ..export_of(what, ExportFormat::Png, to)
                };
                let image = page_image::render(&mut ctx, &editor, content, backdrop, 1)
                    .unwrap_or_else(|err| panic!("{err}"));
                let expected = export::encode_png(image.size.0, image.size.1, &image.rgba).ok();
                assert!(expected.is_some());
                let bytes = export_bytes(&mut ctx, &frame, &editor, request);
                assert!(bytes.ok() == expected, "{request:?}");
            }
        }

        // Act, Assert: what is on screen.
        let (rgba, view) = frame
            .read_view(&mut ctx)
            .unwrap_or_else(|err| panic!("{err}"));
        let request = export_of(ExportWhat::Screen, ExportFormat::Png, to);
        let bytes = export_bytes(&mut ctx, &frame, &editor, request);
        assert_eq!(bytes.ok(), export::encode_png(view.0, view.1, &rgba).ok());

        // Act, Assert: SVG and the drawing itself.
        let svg = export_of(ExportWhat::Page, ExportFormat::Svg, to);
        let of_page_2 = must(export_bytes(&mut ctx, &frame, &editor, svg).ok(), "SVG");
        assert!(String::from_utf8_lossy(&of_page_2).contains("<svg"));
        let draw = export_of(ExportWhat::Page, ExportFormat::Draw, to);
        let bytes = export_bytes(&mut ctx, &frame, &editor, draw).ok();
        assert_eq!(bytes, Some(editor.file().to_text().into_bytes()));

        // Act, Assert: page 1 is empty.
        let png = page_png(to);
        for request in [png, svg] {
            let request = ExportRequest { page: 0, ..request };
            let result = export_bytes(&mut ctx, &frame, &editor, request);
            assert!(matches!(result, Err(ExportError::Empty)), "{request:?}");
        }

        // Act, Assert: the page asked for, not the current one.
        editor.apply(Command::GoToPage(0));
        assert!(export_bytes(&mut ctx, &frame, &editor, png).is_ok());
        let bytes = export_bytes(&mut ctx, &frame, &editor, svg).ok();
        assert_eq!(bytes, Some(of_page_2));
    }

    #[test]
    fn export_results_become_messages() {
        // Done, cancelled and failed, for each destination.
        for to in [
            ExportDestination::Gallery,
            ExportDestination::Folder,
            ExportDestination::Share,
        ] {
            for outcome in [
                FileOutcome::Done {
                    place: "Pictures/draw".to_owned(),
                },
                FileOutcome::Cancelled,
                FileOutcome::Failed {
                    reason: "no app can open it".to_owned(),
                },
            ] {
                // Arrange
                let mut platform = FilePlatform::new(true);
                let mut shell = TabletShell::new(true);
                let request = page_png(to);

                // Act, Assert: the platform gets the file, and nothing is said.
                send_bytes(&mut platform, &mut shell, request);
                assert_eq!(
                    platform.files,
                    [FileRequest {
                        target: to.target(),
                        name: EXPORT_NAME.to_owned(),
                        mime_type: request.format.mime(),
                        bytes: b"bytes".to_vec(),
                    }]
                );
                let sent = must(shell.export_sent.as_ref(), "sent export");
                assert_eq!(Some(sent.id), platform.requests.pending());
                assert_eq!(sent.request, request);
                assert_eq!(sent.name, EXPORT_NAME);
                poll_exports(&mut platform, &mut shell);
                assert!(shell.export_sent.is_some());
                assert_eq!(shell.messages.message(), None);

                // Act, Assert: the result is said once.
                platform.end(outcome.clone());
                poll_exports(&mut platform, &mut shell);
                assert!(shell.export_sent.is_none());
                let expected = export_menu::result_message(request, EXPORT_NAME, &outcome);
                assert_eq!(shell.messages.message(), expected.as_ref(), "{outcome:?}");
            }
        }

        // Refused: the first export still runs, and its result is said.
        let mut platform = FilePlatform::new(true);
        let mut shell = TabletShell::new(true);
        let (first, second) = (
            page_png(ExportDestination::Gallery),
            page_png(ExportDestination::Share),
        );
        send_bytes(&mut platform, &mut shell, first);
        send_bytes(&mut platform, &mut shell, second);
        let busy = FileRequestError::Busy.to_string();
        assert_eq!(
            shell.messages.message(),
            failed_export(second, &busy).as_ref()
        );
        assert_eq!(
            shell.export_sent.as_ref().map(|sent| sent.request),
            Some(first)
        );
        let done = FileOutcome::Done {
            place: "Pictures/draw".to_owned(),
        };
        platform.end(done.clone());
        poll_exports(&mut platform, &mut shell);
        let expected = export_menu::result_message(first, EXPORT_NAME, &done);
        assert_eq!(shell.messages.message(), expected.as_ref());

        // No bytes: the reason is said, and the platform is not asked.
        let mut platform = FilePlatform::new(true);
        let mut shell = TabletShell::new(true);
        send_export(
            &mut platform,
            &mut shell,
            first,
            EXPORT_NAME.to_owned(),
            Err(ExportError::Empty),
            None,
        );
        assert!(platform.files.is_empty() && shell.export_sent.is_none());
        let reason = ExportError::Empty.to_string();
        assert_eq!(
            shell.messages.message(),
            failed_export(first, &reason).as_ref()
        );

        // An unknown result is dropped, and does not end the running export.
        let mut platform = FilePlatform::new(true);
        let mut shell = TabletShell::new(true);
        send_bytes(&mut platform, &mut shell, first);
        let sent = must(platform.requests.pending(), "running request");
        platform.requests.abort(sent);
        let other = platform
            .requests
            .begin(first.to.target(), first.format.mime());
        assert!(other.is_ok_and(|other| other != sent));
        platform.end(done);
        poll_exports(&mut platform, &mut shell);
        assert_eq!(platform.requests.poll(), None);
        assert_eq!(shell.messages.message(), None);
        assert_eq!(shell.export_sent.as_ref().map(|sent| sent.id), Some(sent));
    }

    #[test]
    fn try_again_repeats_the_export() {
        // Arrange: a failed export with choices that are not the defaults.
        let mut rig = ImeRig::new(true);
        let request = ExportRequest {
            transparent: true,
            ..page_png(ExportDestination::Share)
        };
        let message = must(failed_export(request, "no app can open it"), "message");
        rig.state.tablet_shell.say(message, Instant::now());
        let revision = rig.editor.document_revision();
        let (button, _) = message_spots(&rig);

        // Act
        assert!(send(&mut rig, press_at(button)));

        // Assert: asked once, and nothing else happened.
        assert_eq!(rig.state.tablet_shell.export_asked.take(), Some(request));
        assert_eq!(said(&rig), None);
        assert_eq!(rig.editor.document_revision(), revision);
        assert_eq!(rig.state.effects, []);
        send(&mut rig, press_at(button));
        assert_eq!(rig.state.tablet_shell.export_asked, None);

        // Act, Assert: a destination of the panel asks the same way.
        let mut rig = ImeRig::new(true);
        rig.state.tablet_shell.ui.popover = tablet_ui::ActivePopover::Export;
        let shell = &rig.state.tablet_shell;
        let dock =
            tablet_ui::layout_dock(rig.editor.viewport(), shell.insets, &shell.ui, &rig.editor);
        let panel = must(
            tablet_ui::layout_popover(&dock, &shell.ui, &rig.editor),
            "export panel",
        );
        let gallery =
            tablet_ui::DockControlKind::Export(ExportControl::To(ExportDestination::Gallery));
        let control = panel.controls.iter().find(|c| c.kind == gallery);
        let pos = must(control, "gallery").rect.center();
        assert!(send(&mut rig, press_at(pos)));
        let expected = ExportRequest {
            page: 0,
            ..page_png(ExportDestination::Gallery)
        };
        assert_eq!(rig.state.tablet_shell.export_asked, Some(expected));
    }

    #[test]
    fn loop_sends_and_polls_exports() {
        // Arrange: the source above the tests. A definition has `<` after
        // its name, so only calls match.
        let source = include_str!("app.rs");
        let code = source.split("#[cfg(test)]").next().unwrap_or(source);

        // Act, Assert
        for call in ["export_bytes(", "send_export(", "poll_exports("] {
            assert!(code.contains(call), "app.rs does not call {call}");
        }
    }

    #[test]
    fn desktop_destinations_write_to_the_files_folder() {
        // Arrange: no file requests, and a new folder.
        let dir = std::env::temp_dir().join(format!("draw-export-menu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap_or_else(|err| panic!("{err}"));
        let mut platform = FilePlatform::new(false);
        let mut shell = TabletShell::new(true);

        // Act, Assert: each one writes a new file and names it.
        for (to, file) in [
            (ExportDestination::Gallery, "graphs-p2.png"),
            (ExportDestination::Folder, "graphs-p2-1.png"),
            (ExportDestination::Share, "graphs-p2-2.png"),
        ] {
            send_export(
                &mut platform,
                &mut shell,
                page_png(to),
                EXPORT_NAME.to_owned(),
                Ok(file.as_bytes().to_vec()),
                Some(&dir),
            );
            let path = dir.join(file);
            assert_eq!(
                std::fs::read(&path).ok().as_deref(),
                Some(file.as_bytes()),
                "{file}"
            );
            assert_eq!(shell.messages.message(), Some(&Message::saved_to(&path)));
            assert!(shell.export_sent.is_none());
        }
        let _ = std::fs::remove_dir_all(&dir);

        // Act, Assert: with no folder it says why.
        let request = page_png(ExportDestination::Folder);
        send_bytes(&mut platform, &mut shell, request);
        let expected = failed_export(request, crate::shell::paths::NO_FILES_DIR);
        assert_eq!(shell.messages.message(), expected.as_ref());
        assert!(shell.export_sent.is_none());
    }

    // ---- system clipboard (T261) ---------------------------------------------

    use crate::shell::insert_menu::{InsertItem, free_view};
    use crate::shell::tablet_ui::{ActivePopover, DockControlKind};
    use draw_sys::android::clipboard::{ClipInfo, ClipKind};
    use draw_sys::android::images::ImageSource;

    /// The ways to paste with no text open.
    #[derive(Debug, Clone, Copy)]
    enum PasteWay {
        Insert,
        SelectionBar,
        Keys,
    }

    const PASTE_WAYS: [PasteWay; 3] = [PasteWay::Insert, PasteWay::SelectionBar, PasteWay::Keys];

    /// A clip of another app.
    const fn their_clip(kind: ClipKind, stamp: i64) -> ClipInfo {
        let own = false;
        ClipInfo { kind, own, stamp }
    }

    /// One selected rectangle, and `text` copied in another app.
    fn clip_rig(text: Option<&str>) -> ImeRig {
        let mut rig = ImeRig::new(true);
        draw_rect(&mut rig.editor);
        rig.editor.apply(Command::SetTool(Tool::Select));
        rig.editor.apply(Command::SelectAll);
        rig.platform.clipboard = text.map(str::to_owned);
        rig.platform.clip = Some(match text {
            Some(_) => their_clip(ClipKind::Text, 5),
            None => their_clip(ClipKind::Empty, 0),
        });
        rig
    }

    /// Presses and lifts `letter` with Ctrl.
    fn ctrl_key(rig: &mut ImeRig, letter: char) {
        for down in [true, false] {
            rig.platform.events.push(RawEvent::Key {
                key: draw_sys::platform::RawKey::Letter(letter),
                mods: draw_sys::platform::RawMods {
                    ctrl: true,
                    ..Default::default()
                },
                down,
                repeat: false,
            });
            rig.frame();
        }
    }

    /// Taps a button of the dock or of its open popover.
    fn tap_dock(rig: &mut ImeRig, kind: DockControlKind) {
        let (viewport, shell) = (rig.editor.viewport(), &rig.state.tablet_shell);
        let dock = tablet_ui::layout_dock(viewport, shell.insets, &shell.ui, &rig.editor);
        let menu = tablet_ui::layout_popover(&dock, &shell.ui, &rig.editor);
        let in_menu = menu.iter().flat_map(|menu| &menu.controls);
        let control = dock.controls.iter().chain(in_menu).find(|c| c.kind == kind);
        let spot = must(control, "dock button").rect.center();
        tap_at(rig, spot);
        rig.frame();
    }

    /// Taps a button of the selection bar.
    fn tap_bar(rig: &mut ImeRig, kind: SelectionControlKind) {
        let spot = bar_spot(rig, kind);
        tap_at(rig, spot);
        rig.frame();
    }

    fn paste_by(rig: &mut ImeRig, way: PasteWay) {
        match way {
            PasteWay::Insert => {
                tap_dock(rig, DockControlKind::OpenPopover(ActivePopover::Insert));
                tap_dock(rig, DockControlKind::Insert(InsertItem::Paste));
            }
            PasteWay::SelectionBar => {
                tap_bar(rig, SelectionControlKind::ToggleOverflow);
                tap_bar(rig, SelectionControlKind::Paste);
            }
            PasteWay::Keys => ctrl_key(rig, 'V'),
        }
    }

    /// The text shapes of the page, from the bottom up.
    fn texts(rig: &ImeRig) -> Vec<&str> {
        let shapes = rig.editor.document().shapes();
        shapes
            .filter_map(|(_, shape)| match shape {
                Shape::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Opens an empty text and leaves its keyboard closed.
    fn open_text(rig: &mut ImeRig) {
        rig.editor.apply(Command::SetTool(Tool::Text));
        rig.click(ImeRig::TEXT_POS);
        rig.settle();
        assert_eq!(rig.text(), "");
    }

    /// T261 AC-1.
    #[test]
    fn copied_shapes_put_their_text_on_the_clipboard() {
        // Act, Assert: no text among the shapes, so the clip stays.
        let mut rig = clip_rig(Some("theirs"));
        ctrl_key(&mut rig, 'C');
        assert_eq!(rig.platform.written, [] as [&str; 0]);
        assert_eq!(rig.platform.clip, Some(their_clip(ClipKind::Text, 5)));

        // The shapes are newer than that clip, until another app copies.
        ctrl_key(&mut rig, 'V');
        assert_eq!((rig.editor.document().len(), rig.platform.reads), (2, 0));
        assert_eq!(texts(&rig), [] as [&str; 0]);
        rig.platform.clip = Some(their_clip(ClipKind::Text, 9));
        ctrl_key(&mut rig, 'V');
        assert_eq!(texts(&rig), ["theirs"]);

        // Act, Assert: a copy and a cut with a text shape.
        let mut rig = clip_rig(None);
        let at = Vec2::new(700.0, 400.0);
        assert!(rig.editor.insert_text("ação", at).is_some());
        rig.editor.apply(Command::SelectAll);
        ctrl_key(&mut rig, 'C');
        assert_eq!(rig.platform.written, ["ação"]);
        ctrl_key(&mut rig, 'V');
        assert_eq!((rig.editor.document().len(), rig.platform.reads), (4, 0));
        ctrl_key(&mut rig, 'X');
        assert_eq!(rig.editor.document().len(), 2);
        assert_eq!(rig.platform.written, ["ação", "ação"]);

        // Act, Assert: a platform that does not describe its clipboard.
        let mut rig = clip_rig(None);
        rig.platform.clip = None;
        assert!(rig.editor.insert_text("ação", at).is_some());
        rig.editor.apply(Command::SelectAll);
        ctrl_key(&mut rig, 'C');
        ctrl_key(&mut rig, 'V');
        assert_eq!(rig.platform.written, [] as [&str; 0]);
        assert_eq!((rig.editor.document().len(), rig.platform.reads), (4, 0));
    }

    /// T261 AC-1.
    #[test]
    fn paste_puts_text_from_another_app_on_the_page() {
        for way in PASTE_WAYS {
            // Arrange
            let mut rig = clip_rig(Some("one\ntwo"));

            // Act
            paste_by(&mut rig, way);

            // Assert: a selected text in the middle of the free view.
            assert_eq!(texts(&rig), ["one\ntwo"], "{way:?}");
            assert_eq!(rig.editor.document().len(), 2);
            assert_eq!(rig.editor.selection().len(), 1);
            let shell = &rig.state.tablet_shell;
            let free = free_view(rig.editor.viewport(), shell.insets, shell.ui.dock_edge);
            let bounds = must(rig.editor.selection_bounds(), "pasted text");
            let found = rig.editor.camera().world_to_screen(bounds.center());
            assert!(found.approx_eq(free.center(), 1.0), "{way:?}: {found:?}");
        }

        // Act: in an open text, also when shapes were copied after the clip.
        let mut rig = clip_rig(Some("one\ntwo"));
        ctrl_key(&mut rig, 'C');
        open_text(&mut rig);
        rig.type_char('a');
        ctrl_key(&mut rig, 'V');

        // Assert
        assert_eq!(rig.text(), "aone\ntwo");
        assert_eq!(texts(&rig), [] as [&str; 0]);
    }

    // ---- canvas menu (T263) --------------------------------------------------

    use crate::shell::canvas_menu::{self, CanvasMenu, CanvasMenuItem};

    /// Where the tests hold a finger: an empty place, far from the interface.
    const HOLD: Vec2 = Vec2::new(800.0, 300.0);

    /// Lands a finger at [`HOLD`] with the pen tool, at 5000 ms.
    fn land_finger(rig: &mut ImeRig, finger_draws: bool) {
        rig.state.tablet_shell.finger_draws = finger_draws;
        rig.editor.apply(Command::SetTool(Tool::Pen));
        rig.queue_touch(MotionAction::Down, ToolType::Finger, HOLD, 5_000);
        rig.frame();
        assert_eq!(rig.state.tablet_shell.canvas_menu, None);
    }

    /// Makes the last touch sample half a second older.
    fn half_a_second_later(rig: &mut ImeRig) {
        let (time_ms, read) = must(rig.state.touch_clock, "touch clock");
        assert_eq!(time_ms, 5_000);
        let read = must(read.checked_sub(Duration::from_millis(500)), "past");
        rig.state.touch_clock = Some((time_ms, read));
    }

    /// Taps the row of `item` in the open menu.
    fn tap_row(rig: &mut ImeRig, item: CanvasMenuItem) {
        let shell = &rig.state.tablet_shell;
        let menu = must(shell.canvas_menu, "canvas menu");
        let safe = tablet_ui::safe_rect(rig.editor.viewport(), shell.insets);
        let rows = canvas_menu::layout(&menu, safe).rows;
        let spot = must(rows.iter().find(|row| row.0 == item), "row")
            .1
            .center();
        rig.tap(ToolType::Finger, spot, 8_000);
    }

    /// Opens the menu at [`HOLD`]; the frame describes the clipboard.
    fn open_canvas_menu(rig: &mut ImeRig) {
        rig.state.tablet_shell.canvas_menu = Some(CanvasMenu::open(&rig.editor, HOLD));
        rig.frame();
    }

    /// Whether the middle of the selection is at [`HOLD`].
    fn selection_is_at_hold(rig: &ImeRig) -> bool {
        let bounds = must(rig.editor.selection_bounds(), "selection");
        let center = rig.editor.camera().world_to_screen(bounds.center());
        center.approx_eq(HOLD, 1.0)
    }

    /// T263 AC-1.
    #[test]
    fn canvas_hold_wakes_the_loop_once() {
        // Arrange
        let ms = Duration::from_millis;
        let mut rig = ImeRig::new(true);
        let now = Instant::now();
        assert_eq!(menu_wake_in(&rig.state, now), None);
        let updates = rig.platform.updates;
        land_finger(&mut rig, false);

        // Act, Assert: the wait counts from the landing, by a clock set here.
        rig.state.touch_clock = Some((5_000, now));
        for (passed, left) in [(0, 500), (200, 300), (499, 1), (500, 0), (900, 0)] {
            let wait = menu_wake_in(&rig.state, now + ms(passed));
            assert_eq!(wait, Some(ms(left)), "after {passed} ms");
        }
        rig.state.touch_clock = Some((5_200, now));
        assert_eq!(menu_wake_in(&rig.state, now), Some(ms(300)));

        // Act, Assert: the loop gets it as one wait, the sooner of all.
        rig.state.touch_clock = Some((5_000, Instant::now()));
        for (image_wake, least, most) in [(None, 1, 500), (Some(ms(0)), 0, 0)] {
            let (platform, state) = (&mut rig.platform, &mut rig.state);
            platform.wakes.clear();
            tick_store(platform, &mut None, &rig.editor, state, image_wake);
            let [Some(wait)] = platform.wakes[..] else {
                panic!("one wait: {:?}", platform.wakes);
            };
            assert!((ms(least)..=ms(most)).contains(&wait), "{wait:?}");
        }
        assert_eq!(rig.platform.updates, updates, "no polling");

        // Act, Assert: no wait without the finger.
        rig.queue_touch(MotionAction::Up, ToolType::Finger, HOLD, 5_300);
        rig.frame();
        assert_eq!(menu_wake_in(&rig.state, Instant::now()), None);
    }

    /// T263 AC-1.
    #[test]
    fn canvas_hold_opens_the_menu_without_new_samples() {
        for finger_draws in [false, true] {
            // Arrange
            let mut rig = clip_rig(Some("theirs"));
            let revision = rig.editor.document_revision();
            let infos = rig.platform.infos;
            land_finger(&mut rig, finger_draws);
            half_a_second_later(&mut rig);

            // Act: a frame with no touch event.
            let gathered = rig.gather();

            // Assert: it is there, and asks once what the clipboard has.
            assert!(gathered.dirty);
            let menu = must(rig.state.tablet_shell.canvas_menu, "canvas menu");
            assert_eq!((menu.at, menu.locked), (HOLD, None));
            assert_eq!(menu.clip, Some(their_clip(ClipKind::Text, 5)));
            rig.settle();
            assert_eq!((rig.platform.infos, rig.platform.reads), (infos + 1, 0));

            // Act, Assert: the lift does nothing; the next tap takes a row.
            rig.queue_touch(MotionAction::Up, ToolType::Finger, HOLD, 5_700);
            rig.frame();
            assert_eq!(rig.state.tablet_shell.canvas_menu, Some(menu));
            assert_eq!(rig.editor.document_revision(), revision);
            assert!(rig.editor.active_gesture().is_none());
            tap_row(&mut rig, CanvasMenuItem::SelectAll);
            assert_eq!(rig.state.tablet_shell.canvas_menu, None);
            assert_eq!(rig.editor.tool(), Tool::Select);
            assert_eq!(rig.editor.selection().len(), 1);
            assert_eq!(rig.editor.document_revision(), revision);
        }

        // Act, Assert: never without the tablet interface.
        let mut rig = ImeRig::new(false);
        land_finger(&mut rig, false);
        half_a_second_later(&mut rig);
        rig.frame();
        assert_eq!(rig.state.tablet_shell.canvas_menu, None);
    }

    /// T263 AC-3.
    #[test]
    fn paste_here_puts_shapes_and_text_at_the_finger() {
        // A moved view, so that world and screen differ.
        let moved_rig = |text: Option<&str>| {
            let mut rig = clip_rig(text);
            let from = Vec2::new(700.0, 560.0);
            rig.drag(RawButton::Middle, from, from + Vec2::new(60.0, 40.0));
            let origin = rig.editor.camera().screen_to_world(Vec2::ZERO);
            assert!(!origin.approx_eq(Vec2::ZERO, 1.0));
            rig
        };

        // Act, Assert: shapes; the next usual paste goes elsewhere.
        let mut rig = moved_rig(None);
        ctrl_key(&mut rig, 'C');
        rig.editor.apply(Command::SetTool(Tool::Pen));
        open_canvas_menu(&mut rig);
        tap_row(&mut rig, CanvasMenuItem::Paste);
        assert_eq!((rig.editor.document().len(), rig.platform.reads), (2, 0));
        assert_eq!(rig.editor.tool(), Tool::Select);
        assert_eq!(rig.editor.selection().len(), 1);
        assert!(selection_is_at_hold(&rig));
        assert_eq!(rig.state.tablet_shell.paste_at, None);
        ctrl_key(&mut rig, 'V');
        assert_eq!(rig.editor.document().len(), 3);
        assert!(!selection_is_at_hold(&rig));

        // Act, Assert: text of another app.
        let mut rig = moved_rig(Some("one\ntwo"));
        open_canvas_menu(&mut rig);
        tap_row(&mut rig, CanvasMenuItem::Paste);
        assert_eq!((texts(&rig), rig.platform.reads), (vec!["one\ntwo"], 1));
        assert_eq!(rig.editor.selection().len(), 1);
        assert!(selection_is_at_hold(&rig));
        assert_eq!(rig.state.tablet_shell.paste_at, None);

        // Act, Assert: an image is asked for, and its place goes with it.
        let mut rig = moved_rig(None);
        rig.platform.clip = Some(their_clip(ClipKind::Image, 5));
        open_canvas_menu(&mut rig);
        tap_row(&mut rig, CanvasMenuItem::Paste);
        let world = rig.editor.camera().screen_to_world(HOLD);
        let shell = &rig.state.tablet_shell;
        assert_eq!(shell.image_asked, Some(ImageSource::Clipboard));
        assert_eq!((shell.image_at, shell.paste_at), (Some(world), None));
        assert_eq!(rig.platform.reads, 0);

        // Act, Assert: a clip that went away leaves no place behind.
        let mut rig = moved_rig(Some("theirs"));
        open_canvas_menu(&mut rig);
        rig.platform.clip = Some(their_clip(ClipKind::Empty, 0));
        tap_row(&mut rig, CanvasMenuItem::Paste);
        assert_eq!(said(&rig), Some("Nothing to paste"));
        let shell = &rig.state.tablet_shell;
        assert_eq!((shell.image_at, shell.paste_at), (None, None));
        assert_eq!(rig.editor.document().len(), 1);
    }

    /// T261 AC-2.
    #[test]
    fn clipboard_is_read_only_on_paste() {
        use crate::shell::tablet_ui::TexKey;

        // Act, Assert: starting, copying and the two menus read nothing, and
        // an open menu does not ask for the description in every frame.
        let mut rig = clip_rig(Some("theirs"));
        rig.settle();
        ctrl_key(&mut rig, 'C');
        tap_bar(&mut rig, SelectionControlKind::ToggleOverflow);
        rig.settle();
        assert_eq!(rig.platform.reads, 0);
        let mut rig = clip_rig(Some("theirs"));
        tap_dock(
            &mut rig,
            DockControlKind::OpenPopover(ActivePopover::Insert),
        );
        assert_eq!(rig.state.tablet_shell.ui.popover, ActivePopover::Insert);
        let infos = rig.platform.infos;
        assert!(infos > 0);
        rig.settle();
        assert_eq!((rig.platform.infos, rig.platform.reads), (infos, 0));

        // Act, Assert: one read for each *Paste*.
        for way in PASTE_WAYS {
            let mut rig = clip_rig(Some("theirs"));
            paste_by(&mut rig, way);
            rig.settle();
            assert_eq!(rig.platform.reads, 1, "{way:?}");
        }
        let mut rig = clip_rig(Some("theirs"));
        open_text(&mut rig);
        assert_eq!(rig.platform.reads, 0);
        let paste = rig.tex_key_center(TexKey::Paste);
        rig.tap(ToolType::Finger, paste, 1_000);
        assert_eq!((rig.text(), rig.platform.reads), ("theirs", 1));
        ctrl_key(&mut rig, 'V');
        assert_eq!((rig.text(), rig.platform.reads), ("theirstheirs", 2));

        // An image is asked from the image bridge, not read here.
        for way in PASTE_WAYS {
            let mut rig = clip_rig(None);
            rig.platform.clip = Some(their_clip(ClipKind::Image, 5));
            paste_by(&mut rig, way);
            let asked = rig.state.tablet_shell.image_asked;
            assert_eq!(asked, Some(ImageSource::Clipboard), "{way:?}");
            assert_eq!(rig.platform.reads, 0);
        }
    }

    /// T261 AC-2.
    #[test]
    fn paste_with_nothing_usable_says_why() {
        const NO_TEXT: &str = "There is no text to paste";

        // Act, Assert: with no text open.
        for (kind, expected) in [
            (ClipKind::Empty, "Nothing to paste"),
            (ClipKind::Other, "draw cannot paste this"),
        ] {
            for way in [PasteWay::SelectionBar, PasteWay::Keys] {
                let mut rig = clip_rig(None);
                rig.platform.clip = Some(their_clip(kind, 5));
                paste_by(&mut rig, way);
                assert_eq!(said(&rig), Some(expected), "{way:?}");
                assert_eq!((rig.editor.document().len(), rig.platform.reads), (1, 0));
            }
        }

        // Act, Assert: with a text open, only text is wanted.
        for kind in [ClipKind::Empty, ClipKind::Image, ClipKind::Other] {
            let mut rig = clip_rig(None);
            ctrl_key(&mut rig, 'C');
            rig.platform.clip = Some(their_clip(kind, 5));
            open_text(&mut rig);
            ctrl_key(&mut rig, 'V');
            assert_eq!(said(&rig), Some(NO_TEXT), "{kind:?}");
            assert_eq!((rig.text(), rig.platform.reads), ("", 0));
            assert_eq!(rig.state.tablet_shell.image_asked, None);
        }

        // Act, Assert: text that Android described and then did not give.
        let mut rig = clip_rig(None);
        rig.platform.clip = Some(their_clip(ClipKind::Text, 5));
        ctrl_key(&mut rig, 'V');
        assert_eq!(said(&rig), Some(NO_TEXT));
        assert_eq!((rig.editor.document().len(), rig.platform.reads), (1, 1));
    }

    /// T261 AC-3.
    #[test]
    fn copy_image_of_the_selection_asks_for_a_png_of_it() {
        // Arrange
        let mut rig = clip_rig(None);
        rig.state.tablet_shell.ui.export.transparent = true;

        // Act
        tap_bar(&mut rig, SelectionControlKind::ToggleOverflow);
        tap_bar(&mut rig, SelectionControlKind::CopyImage);

        // Assert
        let asked = must(rig.state.tablet_shell.export_asked, "export");
        let expected = ExportRequest {
            what: ExportWhat::Selection,
            format: ExportFormat::Png,
            transparent: true,
            to: ExportDestination::Clipboard,
            page: 0,
        };
        assert_eq!(asked, expected);
        assert_eq!(rig.platform.reads, 0);

        // Act: the platform takes the file and copies it.
        let mut platform = FilePlatform::new(true);
        let shell = &mut rig.state.tablet_shell;
        send_bytes(&mut platform, shell, asked);
        assert_eq!(platform.files[0].target, FileTarget::Clipboard);
        let place = String::new();
        platform.end(FileOutcome::Done { place });
        poll_exports(&mut platform, shell);

        // Assert
        assert_eq!(said(&rig), Some("Image copied"));
    }

    // ---- cut and copy in an open text (T279) ---------------------------------

    /// An open block `text`, all of it selected.
    fn selected_text_rig(tablet_ui: bool, text: &str) -> ImeRig {
        let mut rig = ImeRig::new(tablet_ui);
        rig.click(ImeRig::TEXT_POS);
        rig.settle();
        for ch in text.chars() {
            rig.type_char(ch);
        }
        ctrl_key(&mut rig, 'A');
        assert_eq!(rig.text(), text);
        assert_eq!(selected_bytes(&rig), Some(0..text.len()));
        rig
    }

    fn selected_bytes(rig: &ImeRig) -> Option<std::ops::Range<usize>> {
        must(rig.editor.text_edit(), "open text").selection()
    }

    /// T279 AC-1.
    #[test]
    fn text_keys_write_the_clipboard_with_and_without_the_tablet_ui() {
        for tablet_ui in [false, true] {
            // Arrange
            let mut rig = selected_text_rig(tablet_ui, "ação b");

            // Act, Assert: each key writes once, and reads nothing.
            ctrl_key(&mut rig, 'C');
            assert_eq!(rig.platform.written, ["ação b"], "tablet {tablet_ui}");
            assert_eq!(rig.text(), "ação b");
            ctrl_key(&mut rig, 'X');
            assert_eq!(rig.platform.written, ["ação b", "ação b"]);
            assert_eq!((rig.text(), rig.platform.reads), ("", 0));

            // Act, Assert: with nothing selected the clipboard stays.
            ctrl_key(&mut rig, 'C');
            ctrl_key(&mut rig, 'X');
            assert_eq!(rig.platform.written.len(), 2, "tablet {tablet_ui}");
        }
    }

    /// T279 AC-1.
    #[test]
    fn text_cut_restarts_the_soft_keyboard() {
        // Arrange
        let mut rig = selected_text_rig(true, "word");
        let before = rig.platform.restarts;

        // Act, Assert: the keyboard forgets the word it was composing.
        ctrl_key(&mut rig, 'X');
        assert_eq!((rig.text(), rig.platform.restarts), ("", before + 1));

        // Act, Assert: a cut of nothing does not disturb it.
        ctrl_key(&mut rig, 'X');
        assert_eq!(rig.platform.restarts, before + 1);
    }

    /// An open text with "one two" typed in it, which is two steps.
    fn typed_text_rig() -> ImeRig {
        let mut rig = ImeRig::new(true);
        open_text(&mut rig);
        for ch in "one two".chars() {
            rig.type_char(ch);
        }
        assert_eq!(rig.text(), "one two");
        rig
    }

    /// Two fingers tap for undo, three for redo, and one frame passes.
    /// Returns whether the view changed.
    fn finger_tap(rig: &mut ImeRig, command: Command, notice: GestureNotice) -> bool {
        let action = TouchAction::Command(command);
        let changed = apply_touch_action(&mut rig.editor, &mut rig.state, action);
        let action = TouchAction::Notice(notice);
        apply_touch_action(&mut rig.editor, &mut rig.state, action);
        rig.frame();
        changed
    }

    /// T280 AC-6.
    #[test]
    fn dock_undo_and_redo_step_the_open_text() {
        // Arrange: a shape in the document, which must stay.
        let mut rig = ImeRig::new(true);
        draw_rect(&mut rig.editor);
        open_text(&mut rig);
        for ch in "one two".chars() {
            rig.type_char(ch);
        }

        // Act, Assert
        for (kind, text) in [
            (DockControlKind::Undo, "one "),
            (DockControlKind::Undo, ""),
            (DockControlKind::Undo, ""),
            (DockControlKind::Redo, "one "),
            (DockControlKind::Redo, "one two"),
            (DockControlKind::Redo, "one two"),
        ] {
            tap_dock(&mut rig, kind);
            assert_eq!(rig.text(), text, "{kind:?}");
            assert_eq!(rig.editor.document().len(), 1, "{kind:?}");
        }
    }

    /// T280 AC-6.
    #[test]
    fn finger_taps_undo_and_redo_the_open_text_without_a_message() {
        // Arrange
        let mut rig = typed_text_rig();

        // Act, Assert: the text itself shows the change.
        for (command, notice, changed, text) in [
            (Command::Undo, GestureNotice::Undo, true, "one "),
            (Command::Undo, GestureNotice::Undo, true, ""),
            (Command::Undo, GestureNotice::Undo, false, ""),
            (Command::Redo, GestureNotice::Redo, true, "one "),
            (Command::Redo, GestureNotice::Redo, true, "one two"),
            (Command::Redo, GestureNotice::Redo, false, "one two"),
        ] {
            assert_eq!(finger_tap(&mut rig, command, notice), changed, "{text:?}");
            assert_eq!((rig.text(), said(&rig)), (text, None));
        }
    }

    /// T280 AC-6.
    #[test]
    fn text_undo_restarts_the_soft_keyboard() {
        type Step = fn(&mut ImeRig);
        let ways: [(&str, Step, Step); 3] = [
            ("keys", |rig| ctrl_key(rig, 'Z'), |rig| ctrl_key(rig, 'Y')),
            (
                "dock",
                |rig| tap_dock(rig, DockControlKind::Undo),
                |rig| tap_dock(rig, DockControlKind::Redo),
            ),
            (
                "fingers",
                |rig| {
                    finger_tap(rig, Command::Undo, GestureNotice::Undo);
                },
                |rig| {
                    finger_tap(rig, Command::Redo, GestureNotice::Redo);
                },
            ),
        ];
        for (way, undo, redo) in ways {
            // Arrange
            let mut rig = typed_text_rig();
            let before = rig.platform.restarts;

            // Act, Assert: once for each step, and not without one.
            for (step, text, restarts) in [
                (undo, "one ", 1),
                (undo, "", 2),
                (undo, "", 2),
                (redo, "one ", 3),
                (redo, "one two", 4),
                (redo, "one two", 4),
            ] {
                step(&mut rig);
                let seen = (rig.text(), rig.platform.restarts - before);
                assert_eq!(seen, (text, restarts), "{way}");
            }
        }
    }

    /// T279 AC-2.
    #[test]
    fn text_paste_replaces_the_selection_with_and_without_the_tablet_ui() {
        for (tablet_ui, described) in [(false, false), (true, false), (true, true)] {
            // Arrange
            let mut rig = selected_text_rig(tablet_ui, "old");
            rig.platform.clipboard = Some("a\r\nb".to_owned());
            rig.platform.clip = described.then(|| their_clip(ClipKind::Text, 5));

            // Act
            ctrl_key(&mut rig, 'V');

            // Assert: the paste is cleaned as before (ADR-T83-1).
            assert_eq!(rig.text(), "a\nb", "{tablet_ui} {described}");
            assert_eq!((selected_bytes(&rig), rig.platform.reads), (None, 1));
        }
    }

    /// T279 AC-2.
    #[test]
    fn text_cut_and_paste_in_one_frame_use_the_new_text() {
        for (tablet_ui, described) in [(false, false), (true, false), (true, true)] {
            // Arrange: another text is on the clipboard.
            let mut rig = selected_text_rig(tablet_ui, "new");
            rig.platform.clipboard = Some("old".to_owned());
            rig.platform.clip = described.then(|| their_clip(ClipKind::Text, 5));

            // Act: cut, paste, paste, all before the next frame.
            for letter in ['X', 'V', 'V'] {
                for down in [true, false] {
                    rig.platform.events.push(RawEvent::Key {
                        key: draw_sys::platform::RawKey::Letter(letter),
                        mods: draw_sys::platform::RawMods {
                            ctrl: true,
                            ..Default::default()
                        },
                        down,
                        repeat: false,
                    });
                }
            }
            rig.frame();

            // Assert
            assert_eq!(rig.platform.written, ["new"], "{tablet_ui} {described}");
            assert_eq!(rig.text(), "newnew", "{tablet_ui} {described}");
        }
    }

    /// T279 AC-2.
    #[test]
    fn text_paste_of_nothing_keeps_the_selection() {
        for (tablet_ui, clip) in [
            (false, None),
            (true, None),
            (true, Some(their_clip(ClipKind::Empty, 0))),
            (true, Some(their_clip(ClipKind::Image, 5))),
        ] {
            // Arrange
            let mut rig = selected_text_rig(tablet_ui, "keep");
            rig.platform.clip = clip;

            // Act
            ctrl_key(&mut rig, 'V');

            // Assert
            assert_eq!(rig.text(), "keep", "{tablet_ui} {clip:?}");
            assert_eq!(selected_bytes(&rig), Some(0..4), "{tablet_ui} {clip:?}");
        }
    }

    /// Writes "mine" in a new block, copies it there and closes the block.
    fn copy_from_a_block(rig: &mut ImeRig) {
        open_text(rig);
        for ch in "mine".chars() {
            rig.type_char(ch);
        }
        ctrl_key(rig, 'A');
        ctrl_key(rig, 'C');
        rig.editor.apply(Command::SetTool(Tool::Select));
        rig.editor.apply(Command::SelectAll);
        rig.settle();
        assert!(rig.editor.text_edit().is_none());
        assert_eq!(texts(rig), ["mine"]);
    }

    /// T279 AC-3.
    #[test]
    fn newest_of_copied_text_and_copied_shapes_is_pasted() {
        for way in PASTE_WAYS {
            // Arrange: a copied rectangle, then a copied text.
            let mut rig = clip_rig(Some("theirs"));
            ctrl_key(&mut rig, 'C');
            copy_from_a_block(&mut rig);
            assert_eq!(rig.platform.written, ["mine"], "{way:?}");
            assert!(rig.editor.has_copied(), "{way:?}");

            // Act, Assert: the text is newer than the rectangle.
            paste_by(&mut rig, way);
            assert_eq!(texts(&rig), ["mine", "mine"], "{way:?}");
            assert_eq!((rig.editor.document().len(), rig.platform.reads), (3, 1));

            // Act, Assert: shapes copied after the text win again.
            rig.editor.apply(Command::SelectAll);
            ctrl_key(&mut rig, 'C');
            paste_by(&mut rig, way);
            assert_eq!((rig.editor.document().len(), rig.platform.reads), (6, 1));
        }

        // Act, Assert: also shapes without a text, which leave the clip as the
        // copied text wrote it.
        let mut rig = clip_rig(None);
        copy_from_a_block(&mut rig);
        let rect = must(rig.editor.document().shapes().next(), "rectangle").0;
        rig.editor.apply(Command::Undo);
        rig.editor.apply(Command::SelectAll);
        assert_eq!(rig.editor.selection(), [rect]);
        ctrl_key(&mut rig, 'C');
        assert_eq!(rig.platform.written, ["mine"]);
        ctrl_key(&mut rig, 'V');
        assert_eq!((rig.editor.document().len(), rig.platform.reads), (2, 0));
        assert_eq!(texts(&rig), [] as [&str; 0]);
    }

    /// T279 AC-3.
    #[test]
    fn copied_text_leaves_the_copied_shapes_without_a_described_clipboard() {
        for tablet_ui in [false, true] {
            // Arrange: a copied rectangle, then a copied text.
            let mut rig = ImeRig::new(tablet_ui);
            draw_rect(&mut rig.editor);
            rig.editor.apply(Command::SetTool(Tool::Select));
            rig.editor.apply(Command::SelectAll);
            ctrl_key(&mut rig, 'C');
            copy_from_a_block(&mut rig);
            assert_eq!(rig.platform.written, ["mine"], "tablet {tablet_ui}");

            // Act
            ctrl_key(&mut rig, 'V');

            // Assert: a second rectangle, as before T279.
            assert_eq!(rig.editor.document().len(), 3, "tablet {tablet_ui}");
            assert_eq!(texts(&rig), ["mine"], "tablet {tablet_ui}");
            assert_eq!(rig.platform.reads, 0, "tablet {tablet_ui}");
        }
    }

    #[test]
    fn app_desktop_mode_shows_no_tex_bar_and_never_lifts() {
        use crate::shell::tablet_ui::{TabletUiState, TexKey};

        // Arrange
        let mut rig = ImeRig::new(false);
        let camera = *rig.editor.camera();
        rig.click(ImeRig::TEXT_POS);
        rig.type_char('a');

        // Act
        rig.platform.ime_bottom = 300.0;
        rig.settle();

        // Assert: the view and the tablet state are untouched.
        assert_eq!(rig.text(), "a");
        assert_eq!(*rig.editor.camera(), camera);
        assert_eq!(rig.state.tablet_shell.ui, TabletUiState::default());

        // A click where the tablet bar would be goes to the canvas.
        let frac = rig.tex_key_center(TexKey::Frac);
        rig.click(frac);
        assert!(
            rig.editor
                .text_edit()
                .is_none_or(|edit| !edit.text().contains("frac"))
        );
        assert_eq!(*rig.editor.camera(), camera);
    }

    /// Wrapper whose `present()` returns `GpuError::DeviceLost` without
    /// setting a separate sticky `take_device_lost()` flag.
    struct SwapLossGpu {
        inner: crate::shell::recording::RecordingGpu,
        fail_next_present: bool,
    }

    impl draw_gfx::gpu::Gpu for SwapLossGpu {
        type Buffer = <crate::shell::recording::RecordingGpu as draw_gfx::gpu::Gpu>::Buffer;
        type Texture = <crate::shell::recording::RecordingGpu as draw_gfx::gpu::Gpu>::Texture;
        type Target = <crate::shell::recording::RecordingGpu as draw_gfx::gpu::Gpu>::Target;
        type Pipeline = <crate::shell::recording::RecordingGpu as draw_gfx::gpu::Gpu>::Pipeline;

        fn create_buffer(
            &mut self,
            vertices: &[draw_gfx::gpu::Vertex],
            indices: &[u32],
        ) -> Result<Self::Buffer, draw_gfx::gpu::GpuError> {
            self.inner.create_buffer(vertices, indices)
        }

        fn create_texture(
            &mut self,
            desc: draw_gfx::gpu::TextureDesc,
            rgba: &[u8],
        ) -> Result<Self::Texture, draw_gfx::gpu::GpuError> {
            self.inner.create_texture(desc, rgba)
        }

        fn write_texture(
            &mut self,
            texture: &Self::Texture,
            rect: [u32; 4],
            rgba: &[u8],
        ) -> Result<(), draw_gfx::gpu::GpuError> {
            self.inner.write_texture(texture, rect, rgba)
        }

        fn create_target(
            &mut self,
            desc: draw_gfx::gpu::TargetDesc,
        ) -> Result<Self::Target, draw_gfx::gpu::GpuError> {
            self.inner.create_target(desc)
        }

        fn target_texture(&self, target: &Self::Target) -> Self::Texture {
            self.inner.target_texture(target)
        }

        fn set_filter(
            &mut self,
            texture: &Self::Texture,
            filter: draw_gfx::gpu::Filter,
        ) -> Result<(), draw_gfx::gpu::GpuError> {
            self.inner.set_filter(texture, filter)
        }

        fn read_texture(
            &mut self,
            texture: &Self::Texture,
        ) -> Result<Vec<u8>, draw_gfx::gpu::GpuError> {
            self.inner.read_texture(texture)
        }

        fn pipeline(&mut self, desc: draw_gfx::gpu::PipelineDesc) -> Self::Pipeline {
            self.inner.pipeline(desc)
        }

        fn submit(
            &mut self,
            list: &draw_gfx::gpu::CommandList<Self>,
        ) -> Result<(), draw_gfx::gpu::GpuError> {
            let mut inner_list: draw_gfx::gpu::CommandList<crate::shell::recording::RecordingGpu> =
                draw_gfx::gpu::CommandList::new();
            for cmd in list.commands() {
                inner_list.push(cmd.clone());
            }
            self.inner.submit(&inner_list)
        }

        fn present(&mut self) -> Result<(), draw_gfx::gpu::GpuError> {
            if std::mem::take(&mut self.fail_next_present) {
                return Err(draw_gfx::gpu::GpuError::DeviceLost);
            }
            self.inner.present()
        }
    }

    #[test]
    fn presenter_present_records_device_lost_from_swap_failure() {
        use crate::shell::recording::{PlatformCall, RecordingGpu, RecordingPlatform};

        // Arrange: a cached frame with an active document target and a swap that returns DeviceLost.
        let metrics = WindowMetrics {
            width: 800.0,
            height: 600.0,
            scale: 1.0,
        };
        let mut platform = RecordingPlatform::new(metrics);
        let mut ctx = RenderCtx::new(SwapLossGpu {
            inner: RecordingGpu::new(),
            fail_next_present: true,
        });
        let mut editor = Editor::new();
        let mut frame = CachedFrame::new(1, false);
        let shell = TabletShell::new(true);
        ctx.sync_window(metrics);
        editor.handle(InputEvent::Resize {
            size: Vec2::new(metrics.width, metrics.height),
        });
        let _ = frame.present(
            &mut ctx,
            &editor,
            Vec2::new(metrics.width, metrics.height),
            1.0,
            true,
            &[],
            &shell,
        );
        assert!(frame.document.is_some());
        assert!(frame.key.is_some());

        let mut presenter = Presenter::default();

        // Act: present fails with DeviceLost, then recover runs.
        presenter.present(&mut platform, ctx.gpu_mut(), true);
        let lost_recorded = presenter.lost;
        let _ctx = presenter.recover(&mut platform, ctx, &mut frame);

        // Assert: Presenter recorded DeviceLost from gpu.present(), rebuilt caches, and scheduled a redraw.
        assert!(lost_recorded);
        assert!(!presenter.lost);
        assert!(frame.document.is_none());
        assert!(frame.key.is_none());
        assert!(platform.calls().contains(&PlatformCall::ScheduleUpdate));
    }
}
