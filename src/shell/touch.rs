//! Pure touch and pen input arbitration, palm rejection, pinch-zoom/pan,
//! multi-finger tap, and hold-at-end shape recognition (T230, ADR-T230-1).

use std::collections::HashSet;

use draw_sys::android::input::{ToolType, TouchPhase, TouchSample};

use crate::core::camera::ZOOM_STEP;
use crate::core::command::{Command, Tool};
use crate::core::geom::Vec2;
use crate::core::input::{InputEvent, Modifiers, PointerButton};

/// Default post-pen-lift palm rejection grace window in milliseconds (T230, P3).
pub const DEFAULT_PALM_GRACE_MS: u64 = 350;
/// Default major contact diameter threshold in logical dp above which touch is
/// rejected as a palm (T230, P3).
pub const DEFAULT_PALM_MAJOR_DP: f32 = 28.0;
/// Default normalized contact size threshold above which touch is rejected as a
/// palm (T230, P3).
pub const DEFAULT_PALM_SIZE_THRESHOLD: f32 = 0.45;
/// Default 1-finger pan deadzone in logical dp (T230, P1).
pub const DEFAULT_PAN_SLOP_DP: f32 = 4.0;
/// Default maximum duration in milliseconds for 2/3-finger tap Undo/Redo (T230, G2).
pub const DEFAULT_TAP_MAX_MS: u64 = 250;
/// Default maximum per-finger travel in logical dp for 2/3-finger tap Undo/Redo (T230, G2).
pub const DEFAULT_TAP_SLOP_DP: f32 = 12.0;
/// Default minimum 2-finger span in logical dp below which pinch zoom is ignored (T230, G1).
pub const DEFAULT_PINCH_MIN_SPAN_DP: f32 = 8.0;
/// Default pen dwell time in milliseconds before hold-at-end shape recognition fires (T230, G4).
pub const DEFAULT_HOLD_DWELL_MS: u64 = 350;
/// Default maximum pen tip drift in logical dp while holding for shape recognition (T230, G4).
pub const DEFAULT_HOLD_RADIUS_DP: f32 = 8.0;
/// Default minimum stroke travel in logical dp before hold-at-end recognition arms (T230, G4).
pub const DEFAULT_HOLD_MIN_TRAVEL_DP: f32 = 12.0;
/// Default time in milliseconds a still finger rests before the canvas menu
/// opens (T263).
pub const DEFAULT_MENU_HOLD_MS: u64 = 500;

/// Tunable thresholds and mode flags for [`TouchRouter`] (T230, ADR-T230-1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchConfig {
    /// When `false` (default on Android), fingers pan/zoom and only the stylus
    /// draws; when `true`, a single finger draws with the active tool while
    /// two-finger pinch/tap still work (P1, wired from M3 in T231).
    pub finger_draws: bool,
    /// Milliseconds after pen lift during which finger touches are rejected as
    /// palm contacts (P3).
    pub palm_grace_ms: u64,
    /// Contact major-axis threshold in logical dp for software palm rejection (P3).
    pub palm_major_dp: f32,
    /// Normalized contact size threshold for software palm rejection (P3).
    pub palm_size_threshold: f32,
    /// Distance in logical dp a single finger must travel before starting a pan (P1).
    pub pan_slop_dp: f32,
    /// Maximum elapsed time in milliseconds for a 2- or 3-finger tap (G2).
    pub tap_max_ms: u64,
    /// Maximum per-finger travel in logical dp for a 2- or 3-finger tap (G2).
    pub tap_slop_dp: f32,
    /// Minimum two-finger span in logical dp required to emit pinch zoom (G1).
    pub pinch_min_span_dp: f32,
    /// Dwell duration in milliseconds for hold-at-end shape recognition (G4).
    pub hold_dwell_ms: u64,
    /// Maximum tip movement in logical dp during a shape-recognition dwell (G4).
    pub hold_radius_dp: f32,
    /// Minimum stroke travel in logical dp required to arm hold-at-end recognition (G4).
    pub hold_min_travel_dp: f32,
    /// Time in milliseconds one still finger rests before the canvas menu
    /// opens (T263).
    pub menu_hold_ms: u64,
}

impl Default for TouchConfig {
    fn default() -> Self {
        Self {
            finger_draws: false,
            palm_grace_ms: DEFAULT_PALM_GRACE_MS,
            palm_major_dp: DEFAULT_PALM_MAJOR_DP,
            palm_size_threshold: DEFAULT_PALM_SIZE_THRESHOLD,
            pan_slop_dp: DEFAULT_PAN_SLOP_DP,
            tap_max_ms: DEFAULT_TAP_MAX_MS,
            tap_slop_dp: DEFAULT_TAP_SLOP_DP,
            pinch_min_span_dp: DEFAULT_PINCH_MIN_SPAN_DP,
            hold_dwell_ms: DEFAULT_HOLD_DWELL_MS,
            hold_radius_dp: DEFAULT_HOLD_RADIUS_DP,
            hold_min_travel_dp: DEFAULT_HOLD_MIN_TRAVEL_DP,
            menu_hold_ms: DEFAULT_MENU_HOLD_MS,
        }
    }
}

/// Active stylus hover cursor state in logical pixels (T230, P4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoverCursor {
    /// Hover position in logical pixels.
    pub pos: Vec2,
    /// Whether the stylus is currently acting as an eraser (flipped tail or barrel button).
    pub eraser: bool,
    /// Stylus tilt angle from surface normal in radians.
    pub tilt: f32,
    /// Stylus orientation angle in radians.
    pub orientation: f32,
}

/// Transient feedback notice emitted by multi-finger gesture shortcuts (T230, G2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GestureNotice {
    /// Two-finger tap triggered Undo.
    Undo,
    /// Three-finger tap triggered Redo.
    Redo,
}

/// Action emitted by [`TouchRouter`] for the shell to dispatch to [`crate::core::editor::Editor`]
/// and the overlay (T230, ADR-T230-1).
#[derive(Debug, Clone, PartialEq)]
pub enum TouchAction {
    /// Core pointer, pressure, or scroll event.
    Input(InputEvent),
    /// Core editor command (`Cancel`, `Undo`, `Redo`, `RecognizeShape`).
    Command(Command),
    /// Transient user-facing notice for a completed gesture shortcut.
    Notice(GestureNotice),
    /// Hold-at-end shape recognition confirmation pulse at logical position `pos`.
    ShapeRecognizedFeedback {
        /// Logical canvas coordinates of the held stroke endpoint.
        pos: Vec2,
    },
    /// One finger rested on the canvas: open the menu there (T263).
    OpenCanvasMenu {
        /// Logical position of the finger.
        pos: Vec2,
    },
}

/// Active stylus contact tracked by [`TouchRouter`].
#[derive(Debug, Clone, Copy)]
struct ActivePen {
    pointer_id: i32,
    button: PointerButton,
    tool: Tool,
    last_pos: Vec2,
    travel: f32,
    hold_anchor: Vec2,
    hold_since_ms: u64,
    hold_checked: bool,
    hold_snapped: bool,
}

/// Active touch finger tracked by [`TouchRouter`].
#[derive(Debug, Clone, Copy)]
struct ActiveFinger {
    pointer_id: i32,
    start_pos: Vec2,
    pos: Vec2,
    max_travel: f32,
    /// When the finger landed.
    down_ms: u64,
    /// The finger can no longer open the canvas menu (T263).
    menu_spent: bool,
}

/// Active multi-finger cohort for 2-finger Undo / 3-finger Redo detection (G2).
#[derive(Debug, Clone, Copy)]
struct TapCohort {
    start_ms: u64,
    max_fingers: usize,
    disqualified: bool,
}

/// Current finger gesture state inside [`TouchRouter`].
#[derive(Debug, Clone, Copy, PartialEq)]
enum FingerMode {
    /// No finger gesture active.
    Idle,
    /// Fingers down; deciding between tap, pan, draw, or pinch.
    Pending,
    /// Single-finger drawing in `finger_draws` mode.
    Drawing { pointer_id: i32 },
    /// Single-finger middle-button pan active.
    Panning { pointer_id: i32 },
    /// Two-finger midpoint pan and pinch zoom active.
    Pinching { prev_mid: Vec2, prev_span: f32 },
    /// Gesture cancelled or palm-rejected until all fingers lift.
    Suppressed,
}

/// Pure, platform-independent touch and pen arbitration state machine (T230, ADR-T230-1).
#[derive(Debug, Clone)]
pub struct TouchRouter {
    config: TouchConfig,
    dpi: f32,
    hover: Option<HoverCursor>,
    pen: Option<ActivePen>,
    last_pen_up_ms: Option<u64>,
    rejected_pointers: HashSet<i32>,
    fingers: Vec<ActiveFinger>,
    finger_mode: FingerMode,
    tap_cohort: Option<TapCohort>,
}

impl Default for TouchRouter {
    fn default() -> Self {
        Self::new(TouchConfig::default())
    }
}

impl TouchRouter {
    /// Creates a new touch router with the given [`TouchConfig`] at DPI `1.0`.
    #[must_use]
    pub fn new(config: TouchConfig) -> Self {
        Self {
            config,
            dpi: 1.0,
            hover: None,
            pen: None,
            last_pen_up_ms: None,
            rejected_pointers: HashSet::new(),
            fingers: Vec::new(),
            finger_mode: FingerMode::Idle,
            tap_cohort: None,
        }
    }

    /// Returns the active [`TouchConfig`].
    #[must_use]
    pub fn config(&self) -> TouchConfig {
        self.config
    }

    /// Sets the DPI scale factor (physical pixels per logical dp); non-finite or
    /// non-positive values are ignored.
    pub fn set_dpi(&mut self, dpi: f32) {
        if dpi.is_finite() && dpi > 0.0 {
            self.dpi = dpi;
        }
    }

    /// Returns whether single-finger drawing mode (`finger_draws`) is enabled (P1).
    #[must_use]
    pub fn finger_draws(&self) -> bool {
        self.config.finger_draws
    }

    /// Enables or disables single-finger drawing mode (`finger_draws`, P1 / M3).
    pub fn set_finger_draws(&mut self, enabled: bool) {
        self.config.finger_draws = enabled;
    }

    /// Returns the active stylus hover cursor, if the pen is hovering (P4).
    #[must_use]
    pub fn hover_cursor(&self) -> Option<HoverCursor> {
        self.hover
    }

    /// Processes one sanitized [`TouchSample`] for the currently selected [`Tool`]
    /// and appends any resulting [`TouchAction`]s to `out`.
    pub fn handle_sample(&mut self, sample: TouchSample, tool: Tool, out: &mut Vec<TouchAction>) {
        if !sample.x.is_finite() || !sample.y.is_finite() {
            return;
        }
        let pos = Vec2::new(sample.x / self.dpi, sample.y / self.dpi);
        if !pos.x.is_finite() || !pos.y.is_finite() {
            return;
        }

        match sample.tool {
            ToolType::Stylus | ToolType::Eraser => self.handle_pen(sample, pos, tool, out),
            ToolType::Palm => self.handle_palm(sample, out),
            ToolType::Finger => self.handle_finger(sample, pos, out),
            ToolType::Mouse | ToolType::Unknown => {}
        }
    }

    /// Returns the timestamp in milliseconds when the current hold-at-end shape
    /// recognition dwell timer will mature, or `None` if no dwell is armed (G4).
    #[must_use]
    pub fn pending_hold_deadline_ms(&self) -> Option<u64> {
        let pen = self.pen?;
        if pen.tool != Tool::Pen
            || pen.button != PointerButton::Left
            || pen.hold_snapped
            || pen.hold_checked
            || pen.travel < self.config.hold_min_travel_dp
        {
            return None;
        }
        Some(pen.hold_since_ms.saturating_add(self.config.hold_dwell_ms))
    }

    /// When the one finger down would open the canvas menu, while it still
    /// can (T263).
    #[must_use]
    pub fn menu_hold_deadline_ms(&self) -> Option<u64> {
        let [finger] = self.fingers.as_slice() else {
            return None;
        };
        let still = match self.finger_mode {
            FingerMode::Pending => true,
            FingerMode::Drawing { .. } => finger.max_travel <= self.config.tap_slop_dp,
            FingerMode::Idle
            | FingerMode::Panning { .. }
            | FingerMode::Pinching { .. }
            | FingerMode::Suppressed => false,
        };
        (still && !finger.menu_spent)
            .then(|| finger.down_ms.saturating_add(self.config.menu_hold_ms))
    }

    /// At or after the deadline asks `can_open` once; when it agrees, cancels
    /// a finger stroke, emits [`TouchAction::OpenCanvasMenu`], silences the
    /// finger until it lifts and returns `true` (T263).
    pub fn tick_menu_hold<F>(
        &mut self,
        now_ms: u64,
        can_open: F,
        out: &mut Vec<TouchAction>,
    ) -> bool
    where
        F: FnOnce(Vec2) -> bool,
    {
        if self
            .menu_hold_deadline_ms()
            .is_none_or(|deadline| now_ms < deadline)
        {
            return false;
        }
        let Some(finger) = self.fingers.first_mut() else {
            return false;
        };
        finger.menu_spent = true;
        let pos = finger.pos;
        if !can_open(pos) {
            return false;
        }
        if matches!(self.finger_mode, FingerMode::Drawing { .. }) {
            out.push(TouchAction::Command(Command::Cancel));
        }
        out.push(TouchAction::OpenCanvasMenu { pos });
        if let Some(cohort) = &mut self.tap_cohort {
            cohort.disqualified = true;
        }
        self.finger_mode = FingerMode::Suppressed;
        true
    }

    /// No finger now down can open the canvas menu any more (T263).
    fn spend_menu_hold(&mut self) {
        for finger in &mut self.fingers {
            finger.menu_spent = true;
        }
    }

    /// Ignores a contact until it lifts; a resting hand opens no menu (T263).
    fn reject(&mut self, pointer_id: i32) {
        self.rejected_pointers.insert(pointer_id);
        self.spend_menu_hold();
    }

    /// Checks whether the hold-at-end shape recognition dwell timer has matured
    /// at `now_ms`. When armed and `can_recognize()` returns `true`, commits the
    /// stroke and emits [`Command::RecognizeShape`] plus
    /// [`TouchAction::ShapeRecognizedFeedback`], returning `true` (G4).
    pub fn tick_hold<F>(
        &mut self,
        now_ms: u64,
        can_recognize: F,
        out: &mut Vec<TouchAction>,
    ) -> bool
    where
        F: FnOnce() -> bool,
    {
        let Some(deadline) = self.pending_hold_deadline_ms() else {
            return false;
        };
        if now_ms < deadline {
            return false;
        }
        let Some(pen) = &mut self.pen else {
            return false;
        };
        pen.hold_checked = true;
        if !can_recognize() {
            return false;
        }
        pen.hold_snapped = true;
        let pos = pen.last_pos;
        out.push(TouchAction::Input(InputEvent::PointerUp {
            pos,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        }));
        out.push(TouchAction::Command(Command::RecognizeShape));
        out.push(TouchAction::ShapeRecognizedFeedback { pos });
        true
    }

    fn handle_pen(
        &mut self,
        sample: TouchSample,
        pos: Vec2,
        tool: Tool,
        out: &mut Vec<TouchAction>,
    ) {
        let pressure = if sample.pressure.is_finite() {
            sample.pressure.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tilt = if sample.tilt.is_finite() {
            sample.tilt.clamp(0.0, std::f32::consts::FRAC_PI_2)
        } else {
            0.0
        };
        let orientation = if sample.orientation.is_finite() {
            sample.orientation
        } else {
            0.0
        };
        let is_eraser = sample.tool == ToolType::Eraser || sample.stylus_primary;
        let desired_button = if is_eraser {
            PointerButton::Right
        } else {
            PointerButton::Left
        };
        let phase = if sample.canceled {
            TouchPhase::Cancel
        } else {
            sample.phase
        };

        match phase {
            TouchPhase::HoverEnter | TouchPhase::HoverMove => {
                self.spend_menu_hold();
                self.hover = Some(HoverCursor {
                    pos,
                    eraser: is_eraser,
                    tilt,
                    orientation,
                });
            }
            TouchPhase::HoverExit => {
                self.hover = None;
            }
            TouchPhase::Down => {
                self.on_pen_down(sample, pos, tool, desired_button, pressure, out);
            }
            TouchPhase::Move => {
                self.on_pen_move(sample, pos, desired_button, pressure, out);
            }
            TouchPhase::Up => {
                self.on_pen_end(sample, pos, false, out);
            }
            TouchPhase::Cancel => {
                self.on_pen_end(sample, pos, true, out);
            }
        }
    }

    fn on_pen_down(
        &mut self,
        sample: TouchSample,
        pos: Vec2,
        tool: Tool,
        desired_button: PointerButton,
        pressure: f32,
        out: &mut Vec<TouchAction>,
    ) {
        self.hover = None;
        self.abort_fingers_for_pen(out);
        self.pen = Some(ActivePen {
            pointer_id: sample.pointer_id,
            button: desired_button,
            tool,
            last_pos: pos,
            travel: 0.0,
            hold_anchor: pos,
            hold_since_ms: sample.time_ms,
            hold_checked: false,
            hold_snapped: false,
        });
        out.push(TouchAction::Input(InputEvent::Pressure {
            pressure: Some(pressure),
        }));
        out.push(TouchAction::Input(InputEvent::PointerDown {
            pos,
            button: desired_button,
            mods: Modifiers::NONE,
        }));
    }

    fn on_pen_move(
        &mut self,
        sample: TouchSample,
        pos: Vec2,
        desired_button: PointerButton,
        pressure: f32,
        out: &mut Vec<TouchAction>,
    ) {
        let Some(pen) = &mut self.pen else {
            return;
        };
        if pen.pointer_id != sample.pointer_id || pen.hold_snapped {
            return;
        }
        if pen.button == PointerButton::Left && desired_button == PointerButton::Right {
            pen.button = PointerButton::Right;
            pen.last_pos = pos;
            out.push(TouchAction::Command(Command::Cancel));
            out.push(TouchAction::Input(InputEvent::Pressure {
                pressure: Some(pressure),
            }));
            out.push(TouchAction::Input(InputEvent::PointerDown {
                pos,
                button: PointerButton::Right,
                mods: Modifiers::NONE,
            }));
            return;
        }
        let step = (pos - pen.last_pos).length();
        if step.is_finite() {
            pen.travel += step;
        }
        pen.last_pos = pos;
        if (pos - pen.hold_anchor).length() > self.config.hold_radius_dp {
            pen.hold_anchor = pos;
            pen.hold_since_ms = sample.time_ms;
            pen.hold_checked = false;
        }
        out.push(TouchAction::Input(InputEvent::Pressure {
            pressure: Some(pressure),
        }));
        out.push(TouchAction::Input(InputEvent::PointerMove {
            pos,
            mods: Modifiers::NONE,
        }));
    }

    fn on_pen_end(
        &mut self,
        sample: TouchSample,
        pos: Vec2,
        canceled: bool,
        out: &mut Vec<TouchAction>,
    ) {
        self.last_pen_up_ms = Some(sample.time_ms);
        if self.pen.is_some_and(|p| p.pointer_id == sample.pointer_id) {
            let Some(pen) = self.pen.take() else {
                return;
            };
            if !pen.hold_snapped {
                if canceled {
                    out.push(TouchAction::Command(Command::Cancel));
                } else {
                    out.push(TouchAction::Input(InputEvent::PointerUp {
                        pos,
                        button: pen.button,
                        mods: Modifiers::NONE,
                    }));
                }
            }
        }
    }

    fn abort_fingers_for_pen(&mut self, out: &mut Vec<TouchAction>) {
        let needs_cancel = matches!(
            self.finger_mode,
            FingerMode::Drawing { .. } | FingerMode::Panning { .. } | FingerMode::Pinching { .. }
        );
        for finger in self.fingers.drain(..) {
            self.rejected_pointers.insert(finger.pointer_id);
        }
        self.tap_cohort = None;
        self.finger_mode = FingerMode::Idle;
        if needs_cancel {
            out.push(TouchAction::Command(Command::Cancel));
        }
    }

    fn handle_palm(&mut self, sample: TouchSample, out: &mut Vec<TouchAction>) {
        if let Some(cohort) = &mut self.tap_cohort {
            cohort.disqualified = true;
        }
        let was_active = self
            .fingers
            .iter()
            .any(|f| f.pointer_id == sample.pointer_id);
        if was_active {
            self.cancel_finger_pointer(sample.pointer_id, out);
        }
        let phase = if sample.canceled {
            TouchPhase::Cancel
        } else {
            sample.phase
        };
        match phase {
            TouchPhase::Up | TouchPhase::Cancel => {
                self.rejected_pointers.remove(&sample.pointer_id);
            }
            TouchPhase::Down
            | TouchPhase::Move
            | TouchPhase::HoverEnter
            | TouchPhase::HoverMove
            | TouchPhase::HoverExit => {
                self.reject(sample.pointer_id);
            }
        }
    }

    fn is_palm_contact(&self, sample: &TouchSample) -> bool {
        let major_dp = if sample.touch_major.is_finite() {
            sample.touch_major / self.dpi
        } else {
            0.0
        };
        let size = if sample.size.is_finite() {
            sample.size
        } else {
            0.0
        };
        major_dp >= self.config.palm_major_dp || size >= self.config.palm_size_threshold
    }

    fn in_pen_suppression(&self, time_ms: u64) -> bool {
        if self.pen.is_some() || self.hover.is_some() {
            return true;
        }
        self.last_pen_up_ms
            .is_some_and(|up| time_ms.saturating_sub(up) < self.config.palm_grace_ms)
    }

    fn handle_finger(&mut self, sample: TouchSample, pos: Vec2, out: &mut Vec<TouchAction>) {
        let phase = if sample.canceled {
            TouchPhase::Cancel
        } else {
            sample.phase
        };

        if self.rejected_pointers.contains(&sample.pointer_id) {
            if matches!(phase, TouchPhase::Up | TouchPhase::Cancel) {
                self.rejected_pointers.remove(&sample.pointer_id);
                if phase == TouchPhase::Cancel
                    && let Some(cohort) = &mut self.tap_cohort
                {
                    cohort.disqualified = true;
                }
            }
            return;
        }

        match phase {
            TouchPhase::Cancel => {
                self.cancel_finger_pointer(sample.pointer_id, out);
            }
            TouchPhase::Down => {
                if self.in_pen_suppression(sample.time_ms) || self.is_palm_contact(&sample) {
                    self.reject(sample.pointer_id);
                    if let Some(cohort) = &mut self.tap_cohort {
                        cohort.disqualified = true;
                    }
                    return;
                }
                if self.finger_mode == FingerMode::Suppressed {
                    self.reject(sample.pointer_id);
                    return;
                }
                self.on_finger_down(sample.pointer_id, pos, sample.time_ms, out);
            }
            TouchPhase::Move => {
                if self.is_palm_contact(&sample) {
                    self.reject(sample.pointer_id);
                    if let Some(cohort) = &mut self.tap_cohort {
                        cohort.disqualified = true;
                    }
                    if self
                        .fingers
                        .iter()
                        .any(|f| f.pointer_id == sample.pointer_id)
                    {
                        self.cancel_finger_pointer(sample.pointer_id, out);
                    }
                    return;
                }
                self.on_finger_move(sample.pointer_id, pos, out);
            }
            TouchPhase::Up => {
                self.on_finger_up(sample.pointer_id, pos, sample.time_ms, out);
            }
            TouchPhase::HoverEnter | TouchPhase::HoverMove | TouchPhase::HoverExit => {}
        }
    }

    fn cancel_finger_pointer(&mut self, pointer_id: i32, out: &mut Vec<TouchAction>) {
        self.fingers.retain(|f| f.pointer_id != pointer_id);
        if let Some(cohort) = &mut self.tap_cohort {
            cohort.disqualified = true;
        }
        let needs_cancel = matches!(
            self.finger_mode,
            FingerMode::Drawing { .. } | FingerMode::Panning { .. } | FingerMode::Pinching { .. }
        );
        if needs_cancel {
            out.push(TouchAction::Command(Command::Cancel));
        }
        if self.fingers.is_empty() {
            self.finger_mode = FingerMode::Idle;
            self.tap_cohort = None;
        } else {
            self.finger_mode = FingerMode::Suppressed;
        }
    }

    fn on_finger_down(
        &mut self,
        pointer_id: i32,
        pos: Vec2,
        time_ms: u64,
        out: &mut Vec<TouchAction>,
    ) {
        if let Some(existing) = self.fingers.iter_mut().find(|f| f.pointer_id == pointer_id) {
            existing.pos = pos;
            return;
        }
        let prev_mode = self.finger_mode;
        self.fingers.push(ActiveFinger {
            pointer_id,
            start_pos: pos,
            pos,
            max_travel: 0.0,
            down_ms: time_ms,
            menu_spent: !self.rejected_pointers.is_empty(),
        });
        if self.fingers.len() > 1 {
            self.spend_menu_hold();
        }

        match &mut self.tap_cohort {
            Some(cohort) => {
                cohort.max_fingers = cohort.max_fingers.max(self.fingers.len());
            }
            None => {
                self.tap_cohort = Some(TapCohort {
                    start_ms: time_ms,
                    max_fingers: self.fingers.len(),
                    disqualified: false,
                });
            }
        }

        match prev_mode {
            FingerMode::Idle => {
                if self.config.finger_draws && self.fingers.len() == 1 {
                    self.finger_mode = FingerMode::Drawing { pointer_id };
                    out.push(TouchAction::Input(InputEvent::Pressure { pressure: None }));
                    out.push(TouchAction::Input(InputEvent::PointerDown {
                        pos,
                        button: PointerButton::Left,
                        mods: Modifiers::NONE,
                    }));
                } else {
                    self.finger_mode = FingerMode::Pending;
                }
            }
            FingerMode::Drawing { .. } => {
                out.push(TouchAction::Command(Command::Cancel));
                if self
                    .fingers
                    .iter()
                    .any(|f| f.max_travel > self.config.tap_slop_dp)
                    && let Some(cohort) = &mut self.tap_cohort
                {
                    cohort.disqualified = true;
                }
                self.finger_mode = FingerMode::Pending;
            }
            FingerMode::Panning { pointer_id: pan_id } => {
                let pan_pos = self
                    .fingers
                    .iter()
                    .find(|f| f.pointer_id == pan_id)
                    .map_or(pos, |f| f.pos);
                out.push(TouchAction::Input(InputEvent::PointerUp {
                    pos: pan_pos,
                    button: PointerButton::Middle,
                    mods: Modifiers::NONE,
                }));
                if let Some(cohort) = &mut self.tap_cohort {
                    cohort.disqualified = true;
                }
                if self.fingers.len() >= 2 {
                    let mid = (self.fingers[0].pos + self.fingers[1].pos) * 0.5;
                    let span = (self.fingers[0].pos - self.fingers[1].pos).length();
                    out.push(TouchAction::Input(InputEvent::PointerDown {
                        pos: mid,
                        button: PointerButton::Middle,
                        mods: Modifiers::NONE,
                    }));
                    self.finger_mode = FingerMode::Pinching {
                        prev_mid: mid,
                        prev_span: span,
                    };
                } else {
                    self.finger_mode = FingerMode::Pending;
                }
            }
            FingerMode::Pending | FingerMode::Pinching { .. } | FingerMode::Suppressed => {}
        }
    }

    fn on_finger_move(&mut self, pointer_id: i32, pos: Vec2, out: &mut Vec<TouchAction>) {
        let Some(idx) = self.fingers.iter().position(|f| f.pointer_id == pointer_id) else {
            return;
        };
        let finger = &mut self.fingers[idx];
        finger.pos = pos;
        let travel = (pos - finger.start_pos).length();
        if travel.is_finite() {
            finger.max_travel = finger.max_travel.max(travel);
        }
        let max_travel = finger.max_travel;
        let start_pos = finger.start_pos;

        match self.finger_mode {
            FingerMode::Idle | FingerMode::Suppressed => {}
            FingerMode::Drawing {
                pointer_id: active_id,
            }
            | FingerMode::Panning {
                pointer_id: active_id,
            } => {
                if pointer_id == active_id {
                    out.push(TouchAction::Input(InputEvent::PointerMove {
                        pos,
                        mods: Modifiers::NONE,
                    }));
                }
            }
            FingerMode::Pending => {
                self.on_finger_move_pending(pointer_id, pos, start_pos, max_travel, out);
            }
            FingerMode::Pinching { prev_span, .. } => {
                self.on_finger_move_pinching(prev_span, out);
            }
        }
    }

    fn on_finger_move_pending(
        &mut self,
        pointer_id: i32,
        pos: Vec2,
        start_pos: Vec2,
        max_travel: f32,
        out: &mut Vec<TouchAction>,
    ) {
        if self.fingers.len() == 1 {
            if max_travel >= self.config.pan_slop_dp {
                if let Some(cohort) = &mut self.tap_cohort {
                    cohort.disqualified = true;
                }
                self.finger_mode = FingerMode::Panning { pointer_id };
                out.push(TouchAction::Input(InputEvent::PointerDown {
                    pos: start_pos,
                    button: PointerButton::Middle,
                    mods: Modifiers::NONE,
                }));
                out.push(TouchAction::Input(InputEvent::PointerMove {
                    pos,
                    mods: Modifiers::NONE,
                }));
            }
        } else if self.fingers.len() == 2 {
            let f0 = self.fingers[0];
            let f1 = self.fingers[1];
            let base_mid = (f0.start_pos + f1.start_pos) * 0.5;
            let base_span = (f0.start_pos - f1.start_pos).length();
            let cur_mid = (f0.pos + f1.pos) * 0.5;
            let cur_span = (f0.pos - f1.pos).length();
            let moved_past_slop = f0.max_travel > self.config.tap_slop_dp
                || f1.max_travel > self.config.tap_slop_dp
                || (cur_span - base_span).abs() > self.config.tap_slop_dp
                || (cur_mid - base_mid).length() > self.config.tap_slop_dp;
            if moved_past_slop {
                if let Some(cohort) = &mut self.tap_cohort {
                    cohort.disqualified = true;
                }
                out.push(TouchAction::Input(InputEvent::PointerDown {
                    pos: base_mid,
                    button: PointerButton::Middle,
                    mods: Modifiers::NONE,
                }));
                out.push(TouchAction::Input(InputEvent::PointerMove {
                    pos: cur_mid,
                    mods: Modifiers::NONE,
                }));
                if let Some(delta) = self.pinch_scroll_delta(base_span, cur_span) {
                    out.push(TouchAction::Input(InputEvent::Scroll {
                        pos: cur_mid,
                        delta,
                    }));
                }
                self.finger_mode = FingerMode::Pinching {
                    prev_mid: cur_mid,
                    prev_span: cur_span,
                };
            }
        } else if max_travel > self.config.tap_slop_dp
            && let Some(cohort) = &mut self.tap_cohort
        {
            cohort.disqualified = true;
        }
    }

    fn on_finger_move_pinching(&mut self, prev_span: f32, out: &mut Vec<TouchAction>) {
        if self.fingers.len() >= 2 {
            let cur_mid = (self.fingers[0].pos + self.fingers[1].pos) * 0.5;
            let cur_span = (self.fingers[0].pos - self.fingers[1].pos).length();
            out.push(TouchAction::Input(InputEvent::PointerMove {
                pos: cur_mid,
                mods: Modifiers::NONE,
            }));
            if let Some(delta) = self.pinch_scroll_delta(prev_span, cur_span) {
                out.push(TouchAction::Input(InputEvent::Scroll {
                    pos: cur_mid,
                    delta,
                }));
            }
            self.finger_mode = FingerMode::Pinching {
                prev_mid: cur_mid,
                prev_span: cur_span,
            };
        }
    }

    fn on_finger_up(
        &mut self,
        pointer_id: i32,
        pos: Vec2,
        time_ms: u64,
        out: &mut Vec<TouchAction>,
    ) {
        let Some(idx) = self.fingers.iter().position(|f| f.pointer_id == pointer_id) else {
            return;
        };
        let finger = self.fingers.remove(idx);
        let travel = (pos - finger.start_pos).length();
        let max_travel = if travel.is_finite() {
            finger.max_travel.max(travel)
        } else {
            finger.max_travel
        };
        if max_travel > self.config.tap_slop_dp
            && let Some(cohort) = &mut self.tap_cohort
        {
            cohort.disqualified = true;
        }

        match self.finger_mode {
            FingerMode::Idle => {}
            FingerMode::Drawing {
                pointer_id: draw_id,
            } => {
                if pointer_id == draw_id {
                    out.push(TouchAction::Input(InputEvent::PointerUp {
                        pos,
                        button: PointerButton::Left,
                        mods: Modifiers::NONE,
                    }));
                }
                if self.fingers.is_empty() {
                    self.finger_mode = FingerMode::Idle;
                    self.tap_cohort = None;
                } else {
                    self.finger_mode = FingerMode::Suppressed;
                }
            }
            FingerMode::Panning { pointer_id: pan_id } => {
                if pointer_id == pan_id {
                    out.push(TouchAction::Input(InputEvent::PointerUp {
                        pos,
                        button: PointerButton::Middle,
                        mods: Modifiers::NONE,
                    }));
                }
                if self.fingers.is_empty() {
                    self.finger_mode = FingerMode::Idle;
                    self.tap_cohort = None;
                } else {
                    self.finger_mode = FingerMode::Suppressed;
                }
            }
            FingerMode::Pinching { prev_mid, .. } => {
                if self.fingers.len() < 2 {
                    out.push(TouchAction::Input(InputEvent::PointerUp {
                        pos: prev_mid,
                        button: PointerButton::Middle,
                        mods: Modifiers::NONE,
                    }));
                    if self.fingers.is_empty() {
                        self.finger_mode = FingerMode::Idle;
                        self.tap_cohort = None;
                    } else {
                        self.finger_mode = FingerMode::Suppressed;
                    }
                }
            }
            FingerMode::Pending => {
                if self.fingers.is_empty() {
                    if let Some(cohort) = self.tap_cohort.take() {
                        let elapsed = time_ms.saturating_sub(cohort.start_ms);
                        if !cohort.disqualified && elapsed <= self.config.tap_max_ms {
                            match cohort.max_fingers {
                                2 => {
                                    out.push(TouchAction::Command(Command::Undo));
                                    out.push(TouchAction::Notice(GestureNotice::Undo));
                                }
                                3 => {
                                    out.push(TouchAction::Command(Command::Redo));
                                    out.push(TouchAction::Notice(GestureNotice::Redo));
                                }
                                _ => {}
                            }
                        }
                    }
                    self.finger_mode = FingerMode::Idle;
                }
            }
            FingerMode::Suppressed => {
                if self.fingers.is_empty() {
                    self.finger_mode = FingerMode::Idle;
                    self.tap_cohort = None;
                }
            }
        }
    }

    fn pinch_scroll_delta(&self, prev_span: f32, cur_span: f32) -> Option<f32> {
        if !prev_span.is_finite()
            || !cur_span.is_finite()
            || prev_span < self.config.pinch_min_span_dp
            || cur_span < self.config.pinch_min_span_dp
        {
            return None;
        }
        let ratio = cur_span / prev_span;
        if !ratio.is_finite() || ratio <= 0.0 {
            return None;
        }
        let delta = ratio.ln() / ZOOM_STEP.ln();
        (delta.is_finite() && delta.abs() > 1e-6).then_some(delta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::camera::{ZOOM_MAX, ZOOM_MIN, ZOOM_STEP};
    use crate::core::command::{Command, Tool};
    use crate::core::editor::{ActiveGesture, Editor};
    use crate::core::geom::{Vec2, approx_eq};
    use crate::core::input::{InputEvent, Modifiers, PointerButton};
    use draw_sys::android::input::{ToolType, TouchPhase, TouchSample};

    const EPS: f32 = 1e-3;

    fn touch_sample(
        id: i32,
        tool: ToolType,
        phase: TouchPhase,
        x: f32,
        y: f32,
        time_ms: u64,
    ) -> TouchSample {
        TouchSample {
            pointer_id: id,
            tool,
            phase,
            x,
            y,
            pressure: if matches!(tool, ToolType::Stylus | ToolType::Eraser) {
                0.5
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

    fn apply_actions(editor: &mut Editor, actions: &[TouchAction]) {
        for action in actions {
            match action {
                TouchAction::Input(ev) => {
                    editor.handle(ev.clone());
                }
                TouchAction::Command(cmd) => {
                    editor.apply(*cmd);
                }
                TouchAction::Notice(_)
                | TouchAction::ShapeRecognizedFeedback { .. }
                | TouchAction::OpenCanvasMenu { .. } => {}
            }
        }
    }

    #[test]
    fn touch_stylus_draws_with_left_button_and_pressure() {
        // Arrange
        let mut router = TouchRouter::new(TouchConfig::default());
        router.set_dpi(2.0);
        let mut out = Vec::new();
        let mut down = touch_sample(1, ToolType::Stylus, TouchPhase::Down, 200.0, 100.0, 10);
        down.pressure = 0.4;
        let mut mv = touch_sample(1, ToolType::Stylus, TouchPhase::Move, 260.0, 140.0, 26);
        mv.pressure = 0.75;
        let mut up = touch_sample(1, ToolType::Stylus, TouchPhase::Up, 260.0, 140.0, 42);
        up.pressure = 0.0;

        // Act
        router.handle_sample(down, Tool::Pen, &mut out);
        router.handle_sample(mv, Tool::Pen, &mut out);
        router.handle_sample(up, Tool::Pen, &mut out);

        // Assert
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::Pressure { pressure: Some(p) }) if approx_eq(*p, 0.4, EPS)
        )));
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerDown {
                pos,
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            }) if pos.approx_eq(Vec2::new(100.0, 50.0), EPS)
        )));
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::Pressure { pressure: Some(p) }) if approx_eq(*p, 0.75, EPS)
        )));
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerMove {
                pos,
                mods: Modifiers::NONE,
            }) if pos.approx_eq(Vec2::new(130.0, 70.0), EPS)
        )));
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerUp {
                pos,
                button: PointerButton::Left,
                mods: Modifiers::NONE,
            }) if pos.approx_eq(Vec2::new(130.0, 70.0), EPS)
        )));
    }

    #[test]
    fn touch_finger_pans_by_default_without_drawing() {
        // Arrange
        let mut router = TouchRouter::default();
        assert!(!router.finger_draws());
        let mut tap_out = Vec::new();
        let mut pan_out = Vec::new();

        // Act: stationary 1-finger tap leaves no stray marks
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 0),
            Tool::Pen,
            &mut tap_out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Up, 101.0, 100.0, 40),
            Tool::Pen,
            &mut tap_out,
        );

        // Act: 1-finger drag beyond slop pans via Middle button
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 100),
            Tool::Pen,
            &mut pan_out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Move, 130.0, 120.0, 120),
            Tool::Pen,
            &mut pan_out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Up, 130.0, 120.0, 140),
            Tool::Pen,
            &mut pan_out,
        );

        // Assert
        assert!(
            tap_out.is_empty(),
            "stationary finger tap emitted {tap_out:?}"
        );
        assert!(
            !pan_out.iter().any(|a| matches!(
                a,
                TouchAction::Input(InputEvent::PointerDown {
                    button: PointerButton::Left,
                    ..
                })
            )),
            "finger must not draw by default: {pan_out:?}"
        );
        assert!(pan_out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerDown {
                button: PointerButton::Middle,
                ..
            })
        )));
        assert!(pan_out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerUp {
                button: PointerButton::Middle,
                ..
            })
        )));
    }

    #[test]
    fn touch_finger_draws_toggle_routes_single_finger_to_active_tool() {
        // Arrange
        let mut router = TouchRouter::default();
        router.set_finger_draws(true);
        let mut out = Vec::new();

        // Act
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Down, 50.0, 60.0, 0),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Move, 90.0, 80.0, 16),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Up, 90.0, 80.0, 32),
            Tool::Pen,
            &mut out,
        );

        // Assert
        assert!(router.finger_draws());
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerDown {
                pos,
                button: PointerButton::Left,
                ..
            }) if pos.approx_eq(Vec2::new(50.0, 60.0), EPS)
        )));
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerUp {
                pos,
                button: PointerButton::Left,
                ..
            }) if pos.approx_eq(Vec2::new(90.0, 80.0), EPS)
        )));
        assert!(
            !out.iter().any(|a| matches!(
                a,
                TouchAction::Input(InputEvent::Pressure { pressure: Some(_) })
            )),
            "finger draws should not emit stylus pressure"
        );
    }

    #[test]
    fn touch_finger_draws_still_allows_two_finger_pinch_by_cancelling_dot() {
        // Arrange
        let mut router = TouchRouter::default();
        router.set_finger_draws(true);
        let mut editor = Editor::new();
        let mut out = Vec::new();

        // Act: finger 0 lands (starts embryonic dot), finger 1 lands and pinches
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 0),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Down, 200.0, 100.0, 20),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Move, 60.0, 100.0, 40),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Move, 240.0, 100.0, 40),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Up, 60.0, 100.0, 60),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Up, 240.0, 100.0, 60),
            Tool::Pen,
            &mut out,
        );
        apply_actions(&mut editor, &out);

        // Assert
        assert!(out.contains(&TouchAction::Command(Command::Cancel)));
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::Scroll { delta, .. }) if *delta > 0.0
        )));
        assert!(
            editor.document().is_empty(),
            "embryonic finger dot must be cancelled before pinch"
        );
        assert!(editor.camera().zoom() > 1.0);
    }

    #[test]
    fn touch_stylus_barrel_button_and_eraser_end_erase_and_restore_tool() {
        // Arrange
        let mut router = TouchRouter::default();
        let mut editor = Editor::new();
        editor.apply(Command::SetTool(Tool::Rect));
        let mut out = Vec::new();

        // Act 1: stylus barrel button down/move/up
        let mut barrel_down = touch_sample(1, ToolType::Stylus, TouchPhase::Down, 100.0, 100.0, 10);
        barrel_down.stylus_primary = true;
        let mut barrel_move = touch_sample(1, ToolType::Stylus, TouchPhase::Move, 140.0, 100.0, 20);
        barrel_move.stylus_primary = true;
        let mut barrel_up = touch_sample(1, ToolType::Stylus, TouchPhase::Up, 140.0, 100.0, 30);
        barrel_up.stylus_primary = true;

        router.handle_sample(barrel_down, editor.tool(), &mut out);
        router.handle_sample(barrel_move, editor.tool(), &mut out);
        router.handle_sample(barrel_up, editor.tool(), &mut out);
        apply_actions(&mut editor, &out);

        // Assert 1
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerDown {
                button: PointerButton::Right,
                ..
            })
        )));
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerUp {
                button: PointerButton::Right,
                ..
            })
        )));
        assert_eq!(editor.tool(), Tool::Rect);

        // Act 2: flipped eraser end
        out.clear();
        router.handle_sample(
            touch_sample(2, ToolType::Eraser, TouchPhase::Down, 100.0, 100.0, 50),
            editor.tool(),
            &mut out,
        );
        router.handle_sample(
            touch_sample(2, ToolType::Eraser, TouchPhase::Move, 120.0, 100.0, 60),
            editor.tool(),
            &mut out,
        );
        router.handle_sample(
            touch_sample(2, ToolType::Eraser, TouchPhase::Up, 120.0, 100.0, 70),
            editor.tool(),
            &mut out,
        );
        apply_actions(&mut editor, &out);

        // Assert 2
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerDown {
                button: PointerButton::Right,
                ..
            })
        )));
        assert_eq!(editor.tool(), Tool::Rect);
    }

    #[test]
    fn touch_stylus_barrel_button_pressed_mid_stroke_takes_over_as_eraser() {
        // Arrange
        let mut router = TouchRouter::default();
        let mut editor = Editor::new();
        let mut out = Vec::new();

        // Act: start normal stylus stroke, then press barrel button mid-stroke
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Down, 100.0, 100.0, 10),
            editor.tool(),
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Move, 120.0, 100.0, 20),
            editor.tool(),
            &mut out,
        );
        let mut takeover = touch_sample(1, ToolType::Stylus, TouchPhase::Move, 130.0, 100.0, 30);
        takeover.stylus_primary = true;
        router.handle_sample(takeover, editor.tool(), &mut out);
        apply_actions(&mut editor, &out);
        let mid_gesture = editor.active_gesture();

        out.clear();
        let mut lift = touch_sample(1, ToolType::Stylus, TouchPhase::Up, 140.0, 100.0, 40);
        lift.stylus_primary = true;
        router.handle_sample(lift, editor.tool(), &mut out);
        apply_actions(&mut editor, &out);

        // Assert
        assert_eq!(mid_gesture, Some(ActiveGesture::Tool(Tool::Eraser)));
        assert_eq!(editor.active_gesture(), None);
        assert_eq!(editor.tool(), Tool::Pen);
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerUp {
                button: PointerButton::Right,
                ..
            })
        )));
    }

    #[test]
    fn touch_palm_rejected_while_pen_hovering_down_and_during_grace_window() {
        // Arrange
        let mut router = TouchRouter::default();
        let mut out = Vec::new();

        // Act 1: finger while stylus hovers -> rejected
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::HoverMove, 50.0, 50.0, 10),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Down, 200.0, 200.0, 20),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Move, 260.0, 200.0, 30),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Up, 260.0, 200.0, 40),
            Tool::Pen,
            &mut out,
        );
        assert!(
            out.is_empty(),
            "finger during hover must be rejected: {out:?}"
        );

        // Act 2: stylus down, finger rejected while down
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Down, 50.0, 50.0, 50),
            Tool::Pen,
            &mut out,
        );
        out.clear();
        router.handle_sample(
            touch_sample(2, ToolType::Finger, TouchPhase::Down, 210.0, 210.0, 60),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(2, ToolType::Finger, TouchPhase::Move, 270.0, 210.0, 70),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(2, ToolType::Finger, TouchPhase::Up, 270.0, 210.0, 80),
            Tool::Pen,
            &mut out,
        );
        assert!(out.is_empty(), "finger while stylus down must be rejected");

        // Act 3: stylus lifts at t=100; finger within 350 ms grace window is rejected
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Up, 50.0, 50.0, 100),
            Tool::Pen,
            &mut out,
        );
        out.clear();
        router.handle_sample(
            touch_sample(3, ToolType::Finger, TouchPhase::Down, 200.0, 200.0, 300),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(3, ToolType::Finger, TouchPhase::Move, 260.0, 200.0, 320),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(3, ToolType::Finger, TouchPhase::Up, 260.0, 200.0, 340),
            Tool::Pen,
            &mut out,
        );
        assert!(
            out.is_empty(),
            "finger during grace window must be rejected"
        );

        // Act 4: after grace window (t=500 >= 450), finger pan works again
        router.handle_sample(
            touch_sample(4, ToolType::Finger, TouchPhase::Down, 200.0, 200.0, 500),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(4, ToolType::Finger, TouchPhase::Move, 260.0, 200.0, 520),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(4, ToolType::Finger, TouchPhase::Up, 260.0, 200.0, 540),
            Tool::Pen,
            &mut out,
        );

        // Assert
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerDown {
                button: PointerButton::Middle,
                ..
            })
        )));
    }

    #[test]
    fn touch_palm_rejected_by_tool_type_and_contact_size_thresholds() {
        // Arrange
        let mut router = TouchRouter::default();
        let mut out = Vec::new();

        // Act 1: ToolType::Palm
        router.handle_sample(
            touch_sample(10, ToolType::Palm, TouchPhase::Down, 100.0, 100.0, 0),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(10, ToolType::Palm, TouchPhase::Move, 160.0, 100.0, 16),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(10, ToolType::Palm, TouchPhase::Up, 160.0, 100.0, 32),
            Tool::Pen,
            &mut out,
        );

        // Act 2: large touch_major (>= 28 dp) stays suppressed even if move shrinks
        let mut big_major = touch_sample(11, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 100);
        big_major.touch_major = 30.0;
        router.handle_sample(big_major, Tool::Pen, &mut out);
        router.handle_sample(
            touch_sample(11, ToolType::Finger, TouchPhase::Move, 180.0, 100.0, 116),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(11, ToolType::Finger, TouchPhase::Up, 180.0, 100.0, 132),
            Tool::Pen,
            &mut out,
        );

        // Act 3: large normalized size (>= 0.45) stays suppressed until lift
        let mut big_size = touch_sample(12, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 200);
        big_size.size = 0.5;
        router.handle_sample(big_size, Tool::Pen, &mut out);
        router.handle_sample(
            touch_sample(12, ToolType::Finger, TouchPhase::Move, 180.0, 100.0, 216),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(12, ToolType::Finger, TouchPhase::Up, 180.0, 100.0, 232),
            Tool::Pen,
            &mut out,
        );

        // Assert
        assert!(
            out.is_empty(),
            "palm contacts must emit no actions: {out:?}"
        );
    }

    #[test]
    fn touch_action_cancel_and_flag_canceled_abort_finger_gesture_without_stray_marks() {
        // Arrange
        let mut router = TouchRouter::default();
        router.set_finger_draws(true);
        let mut editor = Editor::new();
        let mut out = Vec::new();

        // Act: start drawing with finger, then OS cancels it (palm rejected late)
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 0),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Move, 150.0, 100.0, 20),
            Tool::Pen,
            &mut out,
        );
        let mut cancel = touch_sample(0, ToolType::Finger, TouchPhase::Cancel, 150.0, 100.0, 30);
        cancel.canceled = true;
        router.handle_sample(cancel, Tool::Pen, &mut out);
        apply_actions(&mut editor, &out);

        // Assert
        assert!(out.contains(&TouchAction::Command(Command::Cancel)));
        assert!(!out.contains(&TouchAction::Command(Command::Undo)));
        assert!(
            editor.document().is_empty(),
            "cancelled finger stroke must leave no stray marks"
        );
        assert_eq!(editor.active_gesture(), None);
    }

    #[test]
    fn touch_pen_landing_cancels_inflight_finger_pan_cleanly() {
        // Arrange
        let mut router = TouchRouter::default();
        let mut out = Vec::new();

        // Act: start 1-finger pan, then stylus lands mid-pan
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 0),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Move, 150.0, 100.0, 20),
            Tool::Pen,
            &mut out,
        );
        out.clear();
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Down, 200.0, 200.0, 30),
            Tool::Pen,
            &mut out,
        );
        // Finger moves/lifts while stylus is down: ignored
        let after_pen = out.len();
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Move, 180.0, 100.0, 40),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Up, 180.0, 100.0, 50),
            Tool::Pen,
            &mut out,
        );

        // Assert
        let cancel_idx = out
            .iter()
            .position(|a| *a == TouchAction::Command(Command::Cancel));
        let pen_down_idx = out.iter().position(|a| {
            matches!(
                a,
                TouchAction::Input(InputEvent::PointerDown {
                    button: PointerButton::Left,
                    ..
                })
            )
        });
        assert!(
            matches!((cancel_idx, pen_down_idx), (Some(c), Some(p)) if c < p),
            "expected Cancel before stylus PointerDown: {out:?}"
        );
        assert_eq!(
            out.len(),
            after_pen,
            "trailing finger events after pen takeover must be ignored"
        );
    }

    #[test]
    fn touch_hover_move_and_exit_update_and_clear_hover_cursor() {
        // Arrange
        let mut router = TouchRouter::default();
        router.set_dpi(2.0);
        let mut out = Vec::new();
        assert_eq!(router.hover_cursor(), None);

        // Act 1: hover enter
        let mut enter = touch_sample(
            1,
            ToolType::Stylus,
            TouchPhase::HoverEnter,
            200.0,
            100.0,
            10,
        );
        enter.tilt = 0.3;
        enter.orientation = 0.5;
        router.handle_sample(enter, Tool::Pen, &mut out);
        let entered = router.hover_cursor();

        // Act 2: hover move with barrel button held
        let mut hover_move =
            touch_sample(1, ToolType::Stylus, TouchPhase::HoverMove, 240.0, 160.0, 20);
        hover_move.stylus_primary = true;
        hover_move.tilt = 0.4;
        hover_move.orientation = -0.2;
        router.handle_sample(hover_move, Tool::Pen, &mut out);
        let moved = router.hover_cursor();

        // Act 3: hover exit
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::HoverExit, 240.0, 160.0, 30),
            Tool::Pen,
            &mut out,
        );

        // Assert
        let Some(entered) = entered else {
            panic!("expected hover cursor after HoverEnter");
        };
        assert!(entered.pos.approx_eq(Vec2::new(100.0, 50.0), EPS));
        assert!(!entered.eraser);
        assert!(approx_eq(entered.tilt, 0.3, EPS));
        assert!(approx_eq(entered.orientation, 0.5, EPS));

        let Some(moved) = moved else {
            panic!("expected hover cursor after HoverMove");
        };
        assert!(moved.pos.approx_eq(Vec2::new(120.0, 80.0), EPS));
        assert!(moved.eraser);
        assert!(approx_eq(moved.tilt, 0.4, EPS));
        assert!(approx_eq(moved.orientation, -0.2, EPS));

        assert_eq!(router.hover_cursor(), None);
        assert_eq!(out, Vec::new());
    }

    #[test]
    fn touch_two_finger_pinch_zooms_around_midpoint_and_pans() {
        // Arrange
        let mut router = TouchRouter::default();
        let mut out = Vec::new();
        let expected_delta = 2.0_f32.ln() / ZOOM_STEP.ln();

        // Act: 2 fingers at (100,200) and (200,200) -> mid (150,200), span 100
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 200.0, 0),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Down, 200.0, 200.0, 5),
            Tool::Pen,
            &mut out,
        );
        // Move to (80,220) and (280,220) -> mid (180,220), span 200 (2x zoom, +30,+20 pan)
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Move, 80.0, 220.0, 25),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Move, 280.0, 220.0, 25),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Up, 80.0, 220.0, 45),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Up, 280.0, 220.0, 50),
            Tool::Pen,
            &mut out,
        );

        // Assert
        let total_scroll: f32 = out
            .iter()
            .filter_map(|a| match a {
                TouchAction::Input(InputEvent::Scroll { delta, .. }) => Some(*delta),
                _ => None,
            })
            .sum();
        assert!(
            approx_eq(total_scroll, expected_delta, 1e-2),
            "expected cumulative zoom delta {expected_delta}, got {total_scroll} in {out:?}"
        );
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerDown {
                button: PointerButton::Middle,
                ..
            })
        )));
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerUp {
                button: PointerButton::Middle,
                ..
            })
        )));
        assert!(!out.contains(&TouchAction::Command(Command::Undo)));
    }

    #[test]
    fn touch_two_finger_pinch_clamps_to_editor_zoom_bounds_and_ignores_tiny_span() {
        // Arrange
        let mut router = TouchRouter::default();
        let mut editor = Editor::new();
        let mut out = Vec::new();

        // Act 1: degenerate span (< 8 dp) produces no zoom spikes
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 0),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Down, 103.0, 100.0, 5),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Move, 105.0, 100.0, 20),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Up, 100.0, 100.0, 30),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Up, 105.0, 100.0, 35),
            Tool::Pen,
            &mut out,
        );
        assert!(
            !out.iter()
                .any(|a| matches!(a, TouchAction::Input(InputEvent::Scroll { .. }))),
            "tiny span must not emit Scroll: {out:?}"
        );

        // Act 2: extreme zoom in and out through Editor stays within [ZOOM_MIN, ZOOM_MAX]
        for step in 0..10 {
            out.clear();
            let t = 100 + step * 100;
            router.handle_sample(
                touch_sample(0, ToolType::Finger, TouchPhase::Down, 200.0, 200.0, t),
                Tool::Pen,
                &mut out,
            );
            router.handle_sample(
                touch_sample(1, ToolType::Finger, TouchPhase::Down, 220.0, 200.0, t + 5),
                Tool::Pen,
                &mut out,
            );
            router.handle_sample(
                touch_sample(1, ToolType::Finger, TouchPhase::Move, 1200.0, 200.0, t + 20),
                Tool::Pen,
                &mut out,
            );
            router.handle_sample(
                touch_sample(0, ToolType::Finger, TouchPhase::Up, 200.0, 200.0, t + 30),
                Tool::Pen,
                &mut out,
            );
            router.handle_sample(
                touch_sample(1, ToolType::Finger, TouchPhase::Up, 1200.0, 200.0, t + 35),
                Tool::Pen,
                &mut out,
            );
            apply_actions(&mut editor, &out);
        }
        let max_zoom = editor.camera().zoom();

        for step in 0..15 {
            out.clear();
            let t = 2000 + step * 100;
            router.handle_sample(
                touch_sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 200.0, t),
                Tool::Pen,
                &mut out,
            );
            router.handle_sample(
                touch_sample(1, ToolType::Finger, TouchPhase::Down, 1100.0, 200.0, t + 5),
                Tool::Pen,
                &mut out,
            );
            router.handle_sample(
                touch_sample(1, ToolType::Finger, TouchPhase::Move, 120.0, 200.0, t + 20),
                Tool::Pen,
                &mut out,
            );
            router.handle_sample(
                touch_sample(0, ToolType::Finger, TouchPhase::Up, 100.0, 200.0, t + 30),
                Tool::Pen,
                &mut out,
            );
            router.handle_sample(
                touch_sample(1, ToolType::Finger, TouchPhase::Up, 120.0, 200.0, t + 35),
                Tool::Pen,
                &mut out,
            );
            apply_actions(&mut editor, &out);
        }
        let min_zoom = editor.camera().zoom();

        // Assert
        assert!(approx_eq(max_zoom, ZOOM_MAX, EPS), "max_zoom={max_zoom}");
        assert!(approx_eq(min_zoom, ZOOM_MIN, EPS), "min_zoom={min_zoom}");
    }

    #[test]
    fn touch_two_finger_quick_tap_emits_undo() {
        // Arrange
        let mut router = TouchRouter::default();
        let mut out = Vec::new();

        // Act
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 0),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Down, 180.0, 100.0, 20),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Up, 103.0, 102.0, 90),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Up, 182.0, 101.0, 110),
            Tool::Pen,
            &mut out,
        );

        // Assert
        assert_eq!(
            out,
            vec![
                TouchAction::Command(Command::Undo),
                TouchAction::Notice(GestureNotice::Undo),
            ]
        );
    }

    #[test]
    fn touch_three_finger_quick_tap_emits_redo() {
        // Arrange
        let mut router = TouchRouter::default();
        let mut out = Vec::new();

        // Act
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 0),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Down, 160.0, 100.0, 15),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(2, ToolType::Finger, TouchPhase::Down, 220.0, 100.0, 30),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Up, 102.0, 101.0, 100),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Up, 161.0, 102.0, 115),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(2, ToolType::Finger, TouchPhase::Up, 222.0, 100.0, 130),
            Tool::Pen,
            &mut out,
        );

        // Assert
        assert_eq!(
            out,
            vec![
                TouchAction::Command(Command::Redo),
                TouchAction::Notice(GestureNotice::Redo),
            ]
        );
    }

    #[test]
    fn touch_multi_finger_tap_disqualified_by_drag_duration_or_palm_cancel() {
        // Arrange
        let mut router = TouchRouter::default();
        let mut out = Vec::new();

        // Act 1: drag beyond tap slop
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 0),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Down, 180.0, 100.0, 10),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Move, 130.0, 100.0, 40),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Up, 130.0, 100.0, 80),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Up, 180.0, 100.0, 90),
            Tool::Pen,
            &mut out,
        );
        assert!(!out.contains(&TouchAction::Command(Command::Undo)));

        // Act 2: duration > 250 ms
        out.clear();
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 1000),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Down, 180.0, 100.0, 1010),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Up, 100.0, 100.0, 1300),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Up, 180.0, 100.0, 1310),
            Tool::Pen,
            &mut out,
        );
        assert!(out.is_empty(), "slow 2-finger tap must not undo: {out:?}");

        // Act 3: cancelled finger
        out.clear();
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 2000),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Down, 180.0, 100.0, 2010),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Finger, TouchPhase::Cancel, 180.0, 100.0, 2050),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(0, ToolType::Finger, TouchPhase::Up, 100.0, 100.0, 2070),
            Tool::Pen,
            &mut out,
        );

        // Assert
        assert!(!out.contains(&TouchAction::Command(Command::Undo)));
    }

    #[test]
    fn touch_hold_at_end_triggers_recognize_shape_and_pulse_when_recognized() {
        // Arrange
        let mut router = TouchRouter::default();
        let mut out = Vec::new();
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Down, 100.0, 100.0, 0),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Move, 200.0, 100.0, 40),
            Tool::Pen,
            &mut out,
        );
        out.clear();

        // Act
        assert_eq!(router.pending_hold_deadline_ms(), Some(390));
        let early = router.tick_hold(389, || true, &mut out);
        let fired = router.tick_hold(390, || true, &mut out);
        let after_snap = out.len();
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Move, 201.0, 100.0, 410),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Up, 201.0, 100.0, 430),
            Tool::Pen,
            &mut out,
        );

        // Assert
        assert!(!early);
        assert!(fired);
        assert_eq!(
            out[..after_snap],
            [
                TouchAction::Input(InputEvent::PointerUp {
                    pos: Vec2::new(200.0, 100.0),
                    button: PointerButton::Left,
                    mods: Modifiers::NONE,
                }),
                TouchAction::Command(Command::RecognizeShape),
                TouchAction::ShapeRecognizedFeedback {
                    pos: Vec2::new(200.0, 100.0),
                },
            ]
        );
        assert_eq!(
            out.len(),
            after_snap,
            "trailing move/up after hold-snap must be absorbed cleanly"
        );
    }

    #[test]
    fn touch_hold_at_end_does_not_fire_on_quick_lift_short_tap_or_movement() {
        // Arrange
        let mut router = TouchRouter::default();
        let mut out = Vec::new();

        // Case 1: quick lift before 350 ms
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Down, 100.0, 100.0, 0),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Move, 200.0, 100.0, 30),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Up, 200.0, 100.0, 100),
            Tool::Pen,
            &mut out,
        );
        out.clear();
        assert_eq!(router.pending_hold_deadline_ms(), None);
        assert!(!router.tick_hold(500, || true, &mut out));

        // Case 2: short tap (< 12 dp travel)
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Down, 100.0, 100.0, 1000),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Move, 104.0, 100.0, 1020),
            Tool::Pen,
            &mut out,
        );
        out.clear();
        assert_eq!(router.pending_hold_deadline_ms(), None);
        assert!(!router.tick_hold(1500, || true, &mut out));
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Up, 104.0, 100.0, 1520),
            Tool::Pen,
            &mut out,
        );

        // Case 3: movement resets dwell timer
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Down, 100.0, 100.0, 2000),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Move, 150.0, 100.0, 2020),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Move, 180.0, 100.0, 2300),
            Tool::Pen,
            &mut out,
        );
        out.clear();
        assert_eq!(router.pending_hold_deadline_ms(), Some(2650));
        assert!(!router.tick_hold(2400, || true, &mut out));
        assert_eq!(out, Vec::new());
    }

    #[test]
    fn touch_hold_at_end_does_not_cut_unrecognized_handwriting() {
        // Arrange
        let mut router = TouchRouter::default();
        let mut out = Vec::new();
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Down, 100.0, 100.0, 0),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Move, 200.0, 100.0, 50),
            Tool::Pen,
            &mut out,
        );
        out.clear();

        // Act: dwell expires, but shape recognizer reports None (handwriting)
        let fired = router.tick_hold(400, || false, &mut out);
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Move, 250.0, 120.0, 450),
            Tool::Pen,
            &mut out,
        );
        router.handle_sample(
            touch_sample(1, ToolType::Stylus, TouchPhase::Up, 250.0, 120.0, 500),
            Tool::Pen,
            &mut out,
        );

        // Assert
        assert!(!fired);
        assert!(
            !out.contains(&TouchAction::Command(Command::RecognizeShape)),
            "unrecognized handwriting must not invoke RecognizeShape"
        );
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerMove { pos, .. })
                if pos.approx_eq(Vec2::new(250.0, 120.0), EPS)
        )));
        assert!(out.iter().any(|a| matches!(
            a,
            TouchAction::Input(InputEvent::PointerUp {
                pos,
                button: PointerButton::Left,
                ..
            }) if pos.approx_eq(Vec2::new(250.0, 120.0), EPS)
        )));
    }

    /// A router fed by [`Holder::send`], for the hold of one finger (T263).
    struct Holder {
        router: TouchRouter,
        out: Vec<TouchAction>,
    }

    impl Holder {
        fn new(finger_draws: bool) -> Self {
            let mut router = TouchRouter::default();
            router.set_finger_draws(finger_draws);
            Self {
                router,
                out: Vec::new(),
            }
        }

        fn sample(&mut self, sample: TouchSample) {
            self.router.handle_sample(sample, Tool::Pen, &mut self.out);
        }

        fn send(&mut self, id: i32, tool: ToolType, phase: TouchPhase, x: f32, time_ms: u64) {
            self.sample(touch_sample(id, tool, phase, x, 100.0, time_ms));
        }

        fn finger(&mut self, id: i32, phase: TouchPhase, x: f32, time_ms: u64) {
            self.send(id, ToolType::Finger, phase, x, time_ms);
        }

        /// Ticks at `now_ms`: whether the menu opened, and the points the
        /// shell was asked about.
        fn tick(&mut self, now_ms: u64, can_open: bool) -> (bool, Vec<Vec2>) {
            let mut asked = Vec::new();
            let opened = self.router.tick_menu_hold(
                now_ms,
                |pos| {
                    asked.push(pos);
                    can_open
                },
                &mut self.out,
            );
            (opened, asked)
        }

        /// Checks that no wait is armed and that a late tick does nothing.
        fn assert_never(&mut self, case: &str) {
            let before = self.out.clone();
            assert_eq!(self.router.menu_hold_deadline_ms(), None, "{case}");
            assert_eq!(self.tick(60_000, true), (false, Vec::new()), "{case}");
            assert_eq!(self.out, before, "{case}");
        }
    }

    #[test]
    fn hold_opens_the_canvas_menu() {
        // Arrange: 2 px per logical pixel; a drift of 3 dp stays in the slop
        let mut hold = Holder::new(false);
        hold.router.set_dpi(2.0);
        assert_eq!(hold.router.config().menu_hold_ms, DEFAULT_MENU_HOLD_MS);
        assert_eq!(hold.router.menu_hold_deadline_ms(), None);

        // Act
        hold.finger(0, TouchPhase::Down, 200.0, 1000);
        let armed = hold.router.menu_hold_deadline_ms();
        hold.finger(0, TouchPhase::Move, 206.0, 1200);
        let after_drift = hold.router.menu_hold_deadline_ms();
        let early = hold.tick(1499, true);
        let nothing_yet = hold.out.is_empty();
        let due = hold.tick(1500, true);

        // Assert
        let at = Vec2::new(103.0, 50.0);
        assert_eq!(armed, Some(1500));
        assert_eq!(after_drift, Some(1500));
        assert_eq!(early, (false, Vec::new()));
        assert!(nothing_yet);
        assert_eq!(due, (true, vec![at]));
        assert_eq!(hold.out, vec![TouchAction::OpenCanvasMenu { pos: at }]);
        hold.assert_never("once per touch");
    }

    #[test]
    fn hold_of_a_moving_finger_pans() {
        // Arrange
        let mut hold = Holder::new(false);

        // Act: past the pan slop, then back to the start
        hold.finger(0, TouchPhase::Down, 100.0, 0);
        hold.finger(0, TouchPhase::Move, 106.0, 100);
        hold.assert_never("panning");
        hold.finger(0, TouchPhase::Move, 100.0, 200);
        hold.assert_never("back at the start");
        hold.finger(0, TouchPhase::Up, 100.0, 900);

        // Assert
        let middle = |action: &TouchAction| {
            matches!(
                action,
                TouchAction::Input(
                    InputEvent::PointerDown {
                        button: PointerButton::Middle,
                        ..
                    } | InputEvent::PointerUp {
                        button: PointerButton::Middle,
                        ..
                    }
                )
            )
        };
        assert_eq!(hold.out.iter().filter(|a| middle(a)).count(), 2);
    }

    #[test]
    fn hold_of_a_drawing_finger_cancels_its_dot() {
        // Arrange
        let mut hold = Holder::new(true);
        let mut editor = Editor::new();
        editor.apply(Command::SetTool(Tool::Pen));

        // Act: a drift of 10 dp is still a hold
        hold.finger(0, TouchPhase::Down, 100.0, 0);
        hold.finger(0, TouchPhase::Move, 110.0, 200);
        let (opened, _) = hold.tick(500, true);
        hold.finger(0, TouchPhase::Up, 110.0, 700);
        apply_actions(&mut editor, &hold.out);

        // Assert
        assert!(opened);
        assert!(
            hold.out.ends_with(&[
                TouchAction::Command(Command::Cancel),
                TouchAction::OpenCanvasMenu {
                    pos: Vec2::new(110.0, 100.0)
                },
            ]),
            "{:?}",
            hold.out
        );
        assert!(editor.document().is_empty());
        assert!(!editor.can_undo());

        // Past the tap slop it is a drawing, also after coming back
        let mut drawing = Holder::new(true);
        drawing.finger(0, TouchPhase::Down, 100.0, 0);
        drawing.finger(0, TouchPhase::Move, 114.0, 100);
        drawing.assert_never("drawing");
        drawing.finger(0, TouchPhase::Move, 100.0, 200);
        drawing.assert_never("back at the start");
    }

    #[test]
    fn hold_with_a_second_finger_never_opens() {
        for finger_draws in [false, true] {
            for (lifted, left) in [(0, 1), (1, 0)] {
                // Arrange
                let mut hold = Holder::new(finger_draws);
                let case = format!("draws {finger_draws}, lifted {lifted}");

                // Act and assert: with both fingers, then with the one left
                hold.finger(0, TouchPhase::Down, 100.0, 0);
                hold.finger(1, TouchPhase::Down, 200.0, 300);
                hold.assert_never(&case);
                hold.finger(lifted, TouchPhase::Up, 100.0, 400);
                hold.assert_never(&case);
                hold.finger(left, TouchPhase::Up, 200.0, 1500);

                // The next touch can open it again
                hold.finger(0, TouchPhase::Down, 100.0, 3000);
                assert_eq!(
                    hold.router.menu_hold_deadline_ms(),
                    Some(3500),
                    "{case}, next touch"
                );
            }
        }
    }

    #[test]
    fn hold_refused_by_the_shell_leaves_the_finger_alone() {
        for (finger_draws, button) in [(false, PointerButton::Middle), (true, PointerButton::Left)]
        {
            // Arrange
            let mut hold = Holder::new(finger_draws);
            hold.finger(0, TouchPhase::Down, 100.0, 0);
            let before = hold.out.clone();

            // Act
            let refused = hold.tick(500, false);

            // Assert: asked once, nothing cancelled, and the finger goes on
            assert_eq!(refused, (false, vec![Vec2::new(100.0, 100.0)]));
            assert_eq!(hold.out, before);
            hold.assert_never("asked once");
            hold.finger(0, TouchPhase::Move, 160.0, 700);
            hold.finger(0, TouchPhase::Up, 160.0, 800);
            assert!(
                hold.out.iter().any(|a| matches!(
                    a,
                    TouchAction::Input(InputEvent::PointerUp { button: up, .. }) if *up == button
                )),
                "{:?}",
                hold.out
            );
            assert!(!hold.out.contains(&TouchAction::Command(Command::Cancel)));
        }
    }

    #[test]
    fn lifting_after_the_menu_does_nothing() {
        for finger_draws in [false, true] {
            // Arrange
            let mut hold = Holder::new(finger_draws);
            hold.finger(0, TouchPhase::Down, 100.0, 0);
            assert!(hold.tick(500, true).0);
            hold.out.clear();

            // Act
            hold.finger(0, TouchPhase::Move, 180.0, 600);
            hold.finger(0, TouchPhase::Up, 180.0, 650);

            // Assert
            assert!(hold.out.is_empty(), "{:?}", hold.out);
            hold.finger(0, TouchPhase::Down, 100.0, 2000);
            assert_eq!(hold.router.menu_hold_deadline_ms(), Some(2500));
            hold.finger(0, TouchPhase::Move, 180.0, 2100);
            assert!(
                hold.out
                    .iter()
                    .any(|a| matches!(a, TouchAction::Input(InputEvent::PointerDown { .. }))),
                "the next touch works: {:?}",
                hold.out
            );
        }
    }

    #[test]
    fn palm_never_opens_the_menu() {
        for finger_draws in [false, true] {
            // A contact the system calls a palm
            let mut hold = Holder::new(finger_draws);
            hold.send(0, ToolType::Palm, TouchPhase::Down, 100.0, 0);
            hold.assert_never("palm");

            // A finger as large as a palm from the start
            let wide = |phase, time_ms| TouchSample {
                touch_major: 40.0,
                ..touch_sample(0, ToolType::Finger, phase, 100.0, 100.0, time_ms)
            };
            let heavy = |phase, time_ms| TouchSample {
                size: 0.6,
                ..touch_sample(0, ToolType::Finger, phase, 100.0, 100.0, time_ms)
            };
            for large in [wide(TouchPhase::Down, 0), heavy(TouchPhase::Down, 0)] {
                let mut hold = Holder::new(finger_draws);
                hold.sample(large);
                hold.assert_never("large at the start");
            }

            // A finger that grows, also when it is small again
            for large in [wide(TouchPhase::Move, 200), heavy(TouchPhase::Move, 200)] {
                let mut hold = Holder::new(finger_draws);
                hold.finger(0, TouchPhase::Down, 100.0, 0);
                hold.sample(large);
                hold.assert_never("large later");
                hold.finger(0, TouchPhase::Move, 100.0, 300);
                hold.assert_never("small again");
            }
        }
    }

    #[test]
    fn pen_near_never_opens_the_menu() {
        let pen = ToolType::Stylus;
        for finger_draws in [false, true] {
            // The pen itself
            let mut hold = Holder::new(finger_draws);
            hold.send(9, pen, TouchPhase::Down, 300.0, 0);
            hold.assert_never("the pen");

            // A finger that lands while the pen draws, or just after it
            hold.finger(0, TouchPhase::Down, 100.0, 50);
            hold.assert_never("the pen draws");
            hold.send(9, pen, TouchPhase::Up, 300.0, 100);
            hold.finger(0, TouchPhase::Up, 100.0, 120);
            hold.finger(0, TouchPhase::Down, 100.0, 449);
            hold.assert_never("inside the grace time");
            hold.finger(0, TouchPhase::Up, 100.0, 449);
            hold.finger(0, TouchPhase::Down, 100.0, 450);
            assert_eq!(hold.router.menu_hold_deadline_ms(), Some(950));

            // A finger that lands while the pen hovers
            let mut hold = Holder::new(finger_draws);
            hold.send(9, pen, TouchPhase::HoverEnter, 300.0, 0);
            hold.finger(0, TouchPhase::Down, 100.0, 10);
            hold.assert_never("the pen hovers");
            hold.send(9, pen, TouchPhase::HoverExit, 300.0, 20);
            hold.assert_never("the pen hovered");

            // The pen comes near during the wait, and leaves again
            for (enter, leave) in [
                (TouchPhase::HoverEnter, TouchPhase::HoverExit),
                (TouchPhase::HoverMove, TouchPhase::HoverExit),
                (TouchPhase::Down, TouchPhase::Up),
            ] {
                let mut hold = Holder::new(finger_draws);
                hold.finger(0, TouchPhase::Down, 100.0, 0);
                assert_eq!(hold.router.menu_hold_deadline_ms(), Some(500));
                hold.send(9, pen, enter, 300.0, 100);
                hold.assert_never("the pen came");
                hold.send(9, pen, leave, 300.0, 200);
                hold.assert_never("the pen left");
            }
        }
    }

    #[test]
    fn finger_beside_a_palm_never_opens_the_menu() {
        let palm = |phase, time_ms| touch_sample(7, ToolType::Palm, phase, 400.0, 300.0, time_ms);
        let large = |phase, time_ms| TouchSample {
            touch_major: 40.0,
            ..touch_sample(7, ToolType::Finger, phase, 400.0, 300.0, time_ms)
        };
        for finger_draws in [false, true] {
            for (down, up) in [
                (palm(TouchPhase::Down, 50), palm(TouchPhase::Up, 200)),
                (large(TouchPhase::Down, 50), large(TouchPhase::Up, 200)),
            ] {
                // The hand first, then the finger
                let mut hold = Holder::new(finger_draws);
                hold.sample(down);
                hold.finger(0, TouchPhase::Down, 100.0, 100);
                hold.assert_never("the hand rests");
                hold.sample(up);
                hold.assert_never("the hand lifted first");

                // The finger first, then the hand
                let mut hold = Holder::new(finger_draws);
                hold.finger(0, TouchPhase::Down, 100.0, 0);
                hold.sample(down);
                hold.assert_never("the hand landed");
                hold.sample(up);
                hold.assert_never("the hand landed and lifted");
            }
        }
    }
}
