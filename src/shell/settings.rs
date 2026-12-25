//! The settings of the tablet interface: the panel that changes them and the
//! file that keeps them (T260, ADR-T260-1).

use std::path::{Path, PathBuf};

use draw_core::machine::Effect;
use draw_gfx::gpu::Gpu;
use draw_sys::android::lifecycle::SafeInsets;

use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::InputEvent;
use crate::core::smoothing::SmoothingLevel;
use crate::shell::app::TabletShell;
use crate::shell::render_ctx::RenderCtx;
use crate::shell::tablet_ui::{DockEdge, Handedness};

/// The name of the file in the state folder.
pub const FILE_NAME: &str = "settings";

/// The values the panel shows and the file keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Settings {
    /// Whether one finger draws instead of moving the page.
    pub finger_draws: bool,
    /// The edge the dock sits on.
    pub dock_edge: DockEdge,
    /// The writing hand.
    pub handedness: Handedness,
    /// The anti-tremor level of the editor.
    pub smoothing: SmoothingLevel,
    /// Whether the dots of the canvas are on.
    pub dots: bool,
}

impl Settings {
    /// The present values of `editor` and `shell`.
    #[must_use]
    pub fn of(editor: &Editor, shell: &TabletShell) -> Self {
        todo!()
    }

    /// Gives the values to `editor` and `shell`. The editor changes through
    /// `CycleSmoothing` and `ToggleGridSnap`, only where they differ.
    pub fn apply(self, editor: &mut Editor, shell: &mut TabletShell) {
        todo!()
    }

    /// These settings after `choice`.
    #[must_use]
    pub fn with(self, choice: SettingChoice) -> Self {
        todo!()
    }

    /// The text of the file.
    #[must_use]
    pub fn to_text(self) -> String {
        todo!()
    }

    /// The settings of a file. `None` when `text` is damaged.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        todo!()
    }
}

/// One choice of the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingChoice {
    /// What a finger does: `true` draws.
    Finger(bool),
    /// The edge of the dock.
    Dock(DockEdge),
    /// The writing hand.
    Hand(Handedness),
    /// The anti-tremor level.
    Smoothing(SmoothingLevel),
    /// The dots of the canvas, flipped.
    Dots,
}

impl SettingChoice {
    /// The text on the control.
    #[must_use]
    pub const fn label(self) -> &'static str {
        todo!()
    }

    /// Whether the control shows as chosen with `settings`.
    #[must_use]
    pub fn is_chosen(self, settings: Settings) -> bool {
        todo!()
    }
}

/// Where the parts of the panel are, in dp.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsLayout {
    /// The panel.
    pub frame: Aabb,
    /// The title, in a tall window.
    pub title: Option<Aabb>,
    /// The four group labels.
    pub groups: Vec<(&'static str, Aabb)>,
    /// The twelve choices, in the order of the panel.
    pub choices: Vec<(SettingChoice, Aabb)>,
    /// The hint, in a tall window.
    pub hint: Option<Aabb>,
    /// The *Done* button.
    pub done: Aabb,
}

/// The panel centred in the safe area of `viewport`.
#[must_use]
pub fn layout(viewport: Vec2, insets: SafeInsets) -> SettingsLayout {
    todo!()
}

/// Commits an open text, closes the popover and opens the panel.
pub fn open(editor: &mut Editor, shell: &mut TabletShell, effects: &mut Vec<Effect>) -> bool {
    todo!()
}

/// Gives `event` to the open panel. Returns whether the view needs a redraw.
pub fn handle(editor: &mut Editor, shell: &mut TabletShell, event: &InputEvent) -> bool {
    todo!()
}

/// Draws the panel.
pub fn draw<G: Gpu>(ctx: &mut RenderCtx<G>, layout: &SettingsLayout, settings: Settings) {
    todo!()
}

/// The file and the values last kept.
#[derive(Debug)]
pub struct SettingsFile {
    path: Option<PathBuf>,
    kept: Settings,
}

impl SettingsFile {
    /// Reads the file of `state_dir`; the defaults without a readable one.
    #[must_use]
    pub fn load(state_dir: Option<&Path>) -> Self {
        todo!()
    }

    /// The values last kept.
    #[must_use]
    pub const fn settings(&self) -> Settings {
        self.kept
    }

    /// Keeps and writes `settings` if they differ. Returns whether a file was
    /// written; a failure is logged once.
    pub fn keep(&mut self, settings: Settings) -> bool {
        todo!()
    }
}

/// Loads the file and applies it. `None` without the tablet interface.
pub fn start(
    tablet_ui: bool,
    state_dir: Option<&Path>,
    editor: &mut Editor,
    shell: &mut TabletShell,
) -> Option<SettingsFile> {
    todo!()
}

/// Keeps the present values, once per loop turn. Nothing while the dock grip
/// is dragged.
pub fn turn(file: &mut Option<SettingsFile>, editor: &Editor, shell: &TabletShell) -> bool {
    todo!()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::{fs, io};

    use draw_sys::android::lifecycle::SafeInsets;
    use proptest::prelude::*;

    use super::{
        FILE_NAME, SettingChoice, Settings, SettingsFile, SettingsLayout, handle, layout, open,
        start, turn,
    };
    use crate::core::command::Command;
    use crate::core::editor::Editor;
    use crate::core::geom::{Aabb, Vec2};
    use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
    use crate::core::smoothing::SmoothingLevel;
    use crate::shell::app::TabletShell;
    use crate::shell::tablet_ui::{DockEdge, Handedness, safe_rect};

    const VIEW: Vec2 = Vec2::new(1280.0, 800.0);
    const NONE: Modifiers = Modifiers::NONE;

    const EDGES: [DockEdge; 3] = [DockEdge::Top, DockEdge::Left, DockEdge::Right];
    const HANDS: [Handedness; 2] = [Handedness::RightHanded, Handedness::LeftHanded];
    const LEVELS: [SmoothingLevel; 4] = [
        SmoothingLevel::Off,
        SmoothingLevel::Low,
        SmoothingLevel::Medium,
        SmoothingLevel::High,
    ];

    /// The choices with their labels, in the order of the panel.
    const CHOICES: [(SettingChoice, &str); 12] = [
        (SettingChoice::Finger(false), "Moves the page"),
        (SettingChoice::Finger(true), "Draws"),
        (SettingChoice::Dock(DockEdge::Top), "Top"),
        (SettingChoice::Dock(DockEdge::Left), "Left"),
        (SettingChoice::Dock(DockEdge::Right), "Right"),
        (SettingChoice::Hand(Handedness::RightHanded), "Right"),
        (SettingChoice::Hand(Handedness::LeftHanded), "Left"),
        (SettingChoice::Smoothing(SmoothingLevel::Off), "Off"),
        (SettingChoice::Smoothing(SmoothingLevel::Low), "Low"),
        (SettingChoice::Smoothing(SmoothingLevel::Medium), "Medium"),
        (SettingChoice::Smoothing(SmoothingLevel::High), "High"),
        (SettingChoice::Dots, "Dots on the canvas"),
    ];

    /// The choices of each labelled group, as ranges of [`CHOICES`].
    const GROUPS: [(&str, std::ops::Range<usize>); 4] = [
        ("A finger on the canvas", 0..2),
        ("Dock position", 2..5),
        ("Writing hand", 5..7),
        ("Anti-tremor", 7..11),
    ];

    const DEFAULT_TEXT: &str = "finger move\ndock top\nhand right\nsmoothing low\ndots off\n";

    /// Five values that are all different from the defaults.
    const OTHER: Settings = Settings {
        finger_draws: true,
        dock_edge: DockEdge::Left,
        handedness: Handedness::LeftHanded,
        smoothing: SmoothingLevel::High,
        dots: true,
    };
    const OTHER_TEXT: &str = "finger draw\ndock left\nhand left\nsmoothing high\ndots on\n";

    fn every_combination() -> Vec<Settings> {
        let mut all = Vec::new();
        for finger_draws in [false, true] {
            for dock_edge in EDGES {
                for handedness in HANDS {
                    for smoothing in LEVELS {
                        for dots in [false, true] {
                            all.push(Settings {
                                finger_draws,
                                dock_edge,
                                handedness,
                                smoothing,
                                dots,
                            });
                        }
                    }
                }
            }
        }
        assert_eq!(all.len(), 96);
        all
    }

    /// A folder of one test, which is not there yet; removed at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(test: &str) -> Self {
            let name = format!("draw-settings-{}-{test}", std::process::id());
            let root = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&root);
            let _ = fs::remove_file(&root);
            Self(root)
        }

        /// The folder with a settings file in it.
        fn with_file(test: &str, bytes: &[u8]) -> io::Result<Self> {
            let folder = Self::new(test);
            fs::create_dir_all(&folder.0)?;
            fs::write(folder.file(), bytes)?;
            Ok(folder)
        }

        fn dir(&self) -> Option<&Path> {
            Some(&self.0)
        }

        fn file(&self) -> PathBuf {
            self.0.join(FILE_NAME)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
            let _ = fs::remove_file(&self.0);
        }
    }

    fn rig() -> (Editor, TabletShell) {
        let mut editor = Editor::new();
        editor.handle(InputEvent::Resize { size: VIEW });
        (editor, TabletShell::new(true))
    }

    /// The panel open over an empty canvas.
    fn open_rig() -> (Editor, TabletShell, SettingsLayout) {
        let (mut editor, mut shell) = rig();
        assert!(!shell.settings_open);
        let _ = open(&mut editor, &mut shell, &mut Vec::new());
        assert!(shell.settings_open);
        let panel = layout(VIEW, shell.insets);
        (editor, shell, panel)
    }

    fn press(pos: Vec2, button: PointerButton) -> InputEvent {
        InputEvent::PointerDown {
            pos,
            button,
            mods: NONE,
        }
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

    /// Whether 8 dp or more are between the two, on one of the axes.
    fn apart(a: Aabb, b: Aabb) -> bool {
        let gap = 7.9;
        a.max.x + gap <= b.min.x
            || b.max.x + gap <= a.min.x
            || a.max.y + gap <= b.min.y
            || b.max.y + gap <= a.min.y
    }

    // ---- AC-1 panel ----------------------------------------------------------

    #[test]
    fn panel_shows_every_setting() {
        // Assert: the choices, their labels and their order, tall and short.
        for viewport in [VIEW, Vec2::new(640.0, 400.0)] {
            let panel = layout(viewport, SafeInsets::default());
            let listed: Vec<_> = panel
                .choices
                .iter()
                .map(|&(choice, _)| (choice, choice.label()))
                .collect();
            assert_eq!(listed, CHOICES);

            // Assert: each label is over the choices of its group.
            let labels: Vec<_> = panel.groups.iter().map(|group| group.0).collect();
            assert_eq!(labels, GROUPS.map(|(label, _)| label));
            for (&(label, rect), (_, range)) in panel.groups.iter().zip(GROUPS) {
                let choices = &panel.choices[range];
                assert!(near(rect.min.x, choices[0].1.min.x), "{label}");
                for (choice, target) in choices {
                    assert!(near(rect.max.y, target.min.y), "{label} {choice:?}");
                    assert!(near(target.width(), choices[0].1.width()), "{choice:?}");
                }
            }
        }

        // Assert: one choice of each group is chosen; the switch shows dots.
        for settings in every_combination() {
            for (label, range) in GROUPS {
                let chosen = CHOICES[range]
                    .iter()
                    .filter(|(choice, _)| choice.is_chosen(settings))
                    .count();
                assert_eq!(chosen, 1, "{label} {settings:?}");
            }
            assert_eq!(SettingChoice::Dots.is_chosen(settings), settings.dots);
            for choice in [
                SettingChoice::Finger(settings.finger_draws),
                SettingChoice::Dock(settings.dock_edge),
                SettingChoice::Hand(settings.handedness),
                SettingChoice::Smoothing(settings.smoothing),
            ] {
                assert!(choice.is_chosen(settings), "{choice:?} {settings:?}");
            }
        }

        // Act, Assert: a value changed outside the panel shows in it.
        let (mut editor, mut shell, _) = open_rig();
        assert_eq!(Settings::of(&editor, &shell), Settings::default());
        editor.apply(Command::CycleSmoothing);
        editor.apply(Command::ToggleGridSnap);
        shell.ui.dock_edge = DockEdge::Right;
        let now = Settings::of(&editor, &shell);
        for choice in [
            SettingChoice::Smoothing(SmoothingLevel::Medium),
            SettingChoice::Dots,
            SettingChoice::Dock(DockEdge::Right),
        ] {
            assert!(choice.is_chosen(now), "{choice:?}");
        }
    }

    #[test]
    fn panel_fits_every_window() {
        let bars = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 12.0,
            right: 20.0,
        };
        for (width, height, tall) in [
            (1280.0, 800.0, true),
            (800.0, 1280.0, true),
            (540.0, 900.0, true),
            (640.0, 400.0, false),
        ] {
            for insets in [SafeInsets::default(), bars] {
                // Act
                let viewport = Vec2::new(width, height);
                let safe = safe_rect(viewport, insets);
                let panel = layout(viewport, insets);

                // Assert: the frame, centred in the safe area.
                let frame = panel.frame;
                assert!(inside(safe, frame), "{viewport:?} {frame:?}");
                assert!(near(frame.width(), (safe.width() - 16.0).min(620.0)));
                assert!(near(frame.height(), if tall { 520.0 } else { 240.0 }));
                assert!(near(frame.center().x, safe.center().x));
                assert!(near(frame.center().y, safe.center().y));

                // Assert: a low window has no title and no hint.
                assert_eq!(panel.title.is_some(), tall);
                assert_eq!(panel.hint.is_some(), tall);

                // Assert: the targets.
                let mut targets: Vec<Aabb> = panel.choices.iter().map(|c| c.1).collect();
                targets.push(panel.done);
                for (index, &target) in targets.iter().enumerate() {
                    assert!(inside(frame, target), "{viewport:?} {target:?}");
                    assert!(target.width() >= 47.9 && target.height() >= 47.9);
                    for &other in &targets[index + 1..] {
                        assert!(apart(target, other), "{target:?} {other:?}");
                    }
                }
                assert!(near(panel.done.width(), 96.0) && near(panel.done.height(), 48.0));
                assert!(near(panel.done.max.x, frame.max.x - 16.0));
                assert!(near(panel.done.max.y, frame.max.y - 16.0));

                // Assert: no text is over a target or outside the frame.
                let texts = panel.groups.iter().map(|group| group.1);
                for text in texts.chain(panel.title).chain(panel.hint) {
                    assert!(inside(frame, text), "{text:?}");
                    for target in &targets {
                        let free = text.max.y <= target.min.y + 0.1
                            || target.max.y <= text.min.y + 0.1
                            || text.max.x <= target.min.x + 0.1
                            || target.max.x <= text.min.x + 0.1;
                        assert!(free, "{text:?} {target:?}");
                    }
                }
            }
        }

        // Assert: 536 is the lowest safe area with the tall panel.
        let none = SafeInsets::default();
        assert!(layout(Vec2::new(900.0, 536.0), none).title.is_some());
        assert!(layout(Vec2::new(900.0, 535.0), none).title.is_none());
    }

    #[test]
    fn tap_applies_the_choice_at_once() {
        for from in [Settings::default(), OTHER] {
            for (index, (choice, _)) in CHOICES.into_iter().enumerate() {
                // Arrange
                let (mut editor, mut shell, panel) = open_rig();
                from.apply(&mut editor, &mut shell);
                assert_eq!(Settings::of(&editor, &shell), from);
                let drawing = editor.file().to_text();

                // Act
                let spot = panel.choices[index].1.center();
                let redraw = handle(&mut editor, &mut shell, &press(spot, PointerButton::Left));

                // Assert
                let now = Settings::of(&editor, &shell);
                assert_eq!(now, from.with(choice), "{choice:?}");
                if choice == SettingChoice::Dots {
                    assert_eq!(now.dots, !from.dots);
                } else {
                    assert!(choice.is_chosen(now), "{choice:?}");
                }
                assert!(redraw || now == from, "{choice:?}");
                assert!(shell.settings_open, "{choice:?}");
                assert_eq!(editor.file().to_text(), drawing);
            }
        }
    }

    #[test]
    fn done_outside_and_keys_close_the_panel() {
        let key = |key| InputEvent::KeyDown { key, mods: NONE };
        let (_, _, panel) = open_rig();
        let outside = panel.frame.min - Vec2::new(20.0, 20.0);

        // Act, Assert: what closes it.
        for event in [
            press(panel.done.center(), PointerButton::Left),
            press(outside, PointerButton::Left),
            key(Key::Escape),
            key(Key::Enter),
        ] {
            let (mut editor, mut shell, _) = open_rig();
            assert!(handle(&mut editor, &mut shell, &event), "{event:?}");
            assert!(!shell.settings_open, "{event:?}");
            assert_eq!(Settings::of(&editor, &shell), Settings::default());
            assert_eq!(editor.document().len(), 0);
        }

        // Act, Assert: what does nothing.
        let (first, second) = (panel.choices[0].1, panel.choices[1].1);
        let between = Vec2::new(f32::midpoint(first.max.x, second.min.x), first.center().y);
        let (mut editor, mut shell, _) = open_rig();
        for event in [
            press(between, PointerButton::Left),
            press(panel.frame.min + Vec2::new(4.0, 4.0), PointerButton::Left),
            press(outside, PointerButton::Right),
            press(second.center(), PointerButton::Right),
            InputEvent::PointerMove {
                pos: second.center(),
                mods: NONE,
            },
            InputEvent::PointerUp {
                pos: outside,
                button: PointerButton::Left,
                mods: NONE,
            },
            key(Key::Backspace),
            InputEvent::Char {
                ch: 'r',
                mods: NONE,
            },
        ] {
            let tool = editor.tool();
            assert!(!handle(&mut editor, &mut shell, &event), "{event:?}");
            assert!(shell.settings_open, "{event:?}");
            assert_eq!(Settings::of(&editor, &shell), Settings::default());
            assert_eq!(editor.tool(), tool, "{event:?}");
        }
    }

    // ---- AC-2 kept -----------------------------------------------------------

    #[test]
    fn settings_round_trip() -> io::Result<()> {
        let folder = Folder::new("round-trip");
        let mut file = SettingsFile::load(folder.dir());
        for settings in every_combination() {
            // Act, Assert: through text.
            assert_eq!(Settings::parse(&settings.to_text()), Some(settings));

            // Act, Assert: through the file, written only when it differs.
            let differs = settings != file.settings();
            assert_eq!(file.keep(settings), differs, "{settings:?}");
            assert_eq!(file.settings(), settings);
            assert_eq!(SettingsFile::load(folder.dir()).settings(), settings);
            assert!(!file.keep(settings), "{settings:?}");

            // Act, Assert: through the editor and the shell.
            let (mut editor, mut shell) = rig();
            settings.apply(&mut editor, &mut shell);
            assert_eq!(Settings::of(&editor, &shell), settings);
        }
        assert!(fs::read_to_string(folder.file())?.ends_with("dots on\n"));
        Ok(())
    }

    #[test]
    fn file_text_is_pinned() {
        assert_eq!(FILE_NAME, "settings");
        for (settings, text) in [(Settings::default(), DEFAULT_TEXT), (OTHER, OTHER_TEXT)] {
            assert_eq!(settings.to_text(), text);
            assert_eq!(Settings::parse(text), Some(settings));
        }
        for (choice, line) in [
            (SettingChoice::Dock(DockEdge::Right), "dock right"),
            (
                SettingChoice::Smoothing(SmoothingLevel::Off),
                "smoothing off",
            ),
            (
                SettingChoice::Smoothing(SmoothingLevel::Medium),
                "smoothing medium",
            ),
        ] {
            let text = Settings::default().with(choice).to_text();
            assert!(text.lines().any(|found| found == line), "{text}");
        }
    }

    #[test]
    fn missing_file_or_folder_gives_the_defaults() -> io::Result<()> {
        // Act: no folder.
        let folder = Folder::new("missing");
        let (mut editor, mut shell) = rig();
        let mut file = start(true, folder.dir(), &mut editor, &mut shell);

        // Assert: loading creates nothing, and neither does a turn.
        assert!(file.is_some());
        assert_eq!(Settings::of(&editor, &shell), Settings::default());
        assert!(!turn(&mut file, &editor, &shell));
        assert!(!folder.0.exists());

        // Act, Assert: the first change creates both.
        shell.finger_draws = true;
        assert!(turn(&mut file, &editor, &shell));
        let mut names = Vec::new();
        for entry in fs::read_dir(&folder.0)? {
            names.push(entry?.file_name());
        }
        assert_eq!(names, [FILE_NAME]);

        // Act, Assert: a folder without the file.
        fs::remove_file(folder.file())?;
        let file = SettingsFile::load(folder.dir());
        assert_eq!(file.settings(), Settings::default());
        assert!(!folder.file().exists());
        Ok(())
    }

    #[test]
    fn changes_made_elsewhere_are_saved() {
        let folder = Folder::new("elsewhere");
        let (mut editor, mut shell) = rig();
        let mut file = start(true, folder.dir(), &mut editor, &mut shell);
        let saved = || SettingsFile::load(folder.dir()).settings();
        let mut expected = Settings::default();

        // Act, Assert: smoothing, dots and the dock, one after the other.
        editor.apply(Command::CycleSmoothing);
        expected.smoothing = SmoothingLevel::Medium;
        assert!(turn(&mut file, &editor, &shell));
        assert_eq!(saved(), expected);

        editor.apply(Command::ToggleGridSnap);
        expected.dots = true;
        assert!(turn(&mut file, &editor, &shell));
        assert_eq!(saved(), expected);

        shell.ui.dock_edge = DockEdge::Right;
        expected.dock_edge = DockEdge::Right;
        assert!(turn(&mut file, &editor, &shell));
        assert_eq!(saved(), expected);

        // Assert: a turn without a change writes nothing.
        assert!(!turn(&mut file, &editor, &shell));
    }

    #[test]
    fn dragging_the_grip_saves_only_at_the_end() {
        // Arrange
        let folder = Folder::new("grip");
        let (mut editor, mut shell) = rig();
        let mut file = start(true, folder.dir(), &mut editor, &mut shell);

        // Act, Assert: the dock follows the finger.
        shell.ui.dragging_grip = true;
        for edge in [DockEdge::Left, DockEdge::Right] {
            shell.ui.dock_edge = edge;
            assert!(!turn(&mut file, &editor, &shell));
            assert!(!folder.file().exists());
        }

        // Act, Assert: the finger lifts.
        shell.ui.dragging_grip = false;
        assert!(turn(&mut file, &editor, &shell));
        let saved = SettingsFile::load(folder.dir()).settings();
        assert_eq!(saved.dock_edge, DockEdge::Right);
    }

    #[test]
    fn start_applies_the_file_over_a_restored_editor() -> io::Result<()> {
        // Arrange: a snapshot brought medium smoothing and dots.
        let text = "finger draw\ndock right\nhand left\nsmoothing off\ndots off\n";
        let folder = Folder::with_file("restored", text.as_bytes())?;
        let (mut editor, mut shell) = rig();
        editor.apply(Command::CycleSmoothing);
        editor.apply(Command::ToggleGridSnap);

        // Act
        let mut file = start(true, folder.dir(), &mut editor, &mut shell);

        // Assert
        let expected = Settings {
            finger_draws: true,
            dock_edge: DockEdge::Right,
            handedness: Handedness::LeftHanded,
            smoothing: SmoothingLevel::Off,
            dots: false,
        };
        assert_eq!(Settings::of(&editor, &shell), expected);
        assert_eq!(file.as_ref().map(SettingsFile::settings), Some(expected));
        assert!(!shell.settings_open);
        assert!(!turn(&mut file, &editor, &shell));
        Ok(())
    }

    #[test]
    fn opening_another_drawing_keeps_the_settings() -> io::Result<()> {
        // Arrange
        let folder = Folder::with_file("another", OTHER_TEXT.as_bytes())?;
        let (mut editor, mut shell) = rig();
        let mut file = start(true, folder.dir(), &mut editor, &mut shell);
        let (other, _) = rig();
        assert_ne!(other.smoothing(), OTHER.smoothing);
        assert_ne!(other.helpers().grid_snap, OTHER.dots);

        // Act
        editor.apply_file(other.file());

        // Assert
        assert_eq!(Settings::of(&editor, &shell), OTHER);
        assert!(!turn(&mut file, &editor, &shell));
        assert_eq!(fs::read_to_string(folder.file())?, OTHER_TEXT);
        Ok(())
    }

    #[test]
    fn desktop_interface_never_touches_the_file() -> io::Result<()> {
        // Arrange
        let folder = Folder::with_file("desktop", OTHER_TEXT.as_bytes())?;
        let (mut editor, _) = rig();
        let mut shell = TabletShell::new(false);

        // Act
        let mut file = start(false, folder.dir(), &mut editor, &mut shell);

        // Assert
        assert!(file.is_none());
        assert_eq!(Settings::of(&editor, &shell), Settings::default());
        editor.apply(Command::CycleSmoothing);
        assert!(!turn(&mut file, &editor, &shell));
        assert_eq!(fs::read_to_string(folder.file())?, OTHER_TEXT);
        Ok(())
    }

    #[test]
    fn failed_write_keeps_the_values_in_memory() -> io::Result<()> {
        // Act, Assert: no state folder.
        let mut file = SettingsFile::load(None);
        assert_eq!(file.settings(), Settings::default());
        assert!(!file.keep(OTHER));
        assert_eq!(file.settings(), OTHER);

        // Act, Assert: a file where the folder should be.
        let folder = Folder::new("blocked");
        fs::write(&folder.0, "not a folder")?;
        let mut file = SettingsFile::load(folder.dir());
        assert_eq!(file.settings(), Settings::default());
        assert!(!file.keep(OTHER));
        assert_eq!(file.settings(), OTHER);
        assert_eq!(fs::read_to_string(&folder.0)?, "not a folder");

        // Act, Assert: the same value is not tried again, the next one is.
        fs::remove_file(&folder.0)?;
        assert!(!file.keep(OTHER));
        assert!(!folder.0.exists());
        let next = OTHER.with(SettingChoice::Dots);
        assert!(file.keep(next));
        assert_eq!(SettingsFile::load(folder.dir()).settings(), next);
        Ok(())
    }

    // ---- AC-3 damaged file ---------------------------------------------------

    #[test]
    fn damaged_file_gives_the_defaults() -> io::Result<()> {
        let damage: [&[u8]; 4] = [
            b"smoothing strong\n",
            b"dots true\n",
            b"hand\n",
            b"x \xff\xfe\n",
        ];
        for bad in damage {
            // Arrange: two good lines, then the damage.
            let mut bytes = b"finger draw\ndock left\n".to_vec();
            bytes.extend_from_slice(bad);
            let folder = Folder::with_file("damaged", &bytes)?;
            let (mut editor, mut shell) = rig();

            // Act
            let mut file = start(true, folder.dir(), &mut editor, &mut shell);

            // Assert: the defaults, and the file stays as it is.
            assert_eq!(Settings::of(&editor, &shell), Settings::default());
            assert!(!turn(&mut file, &editor, &shell));
            assert_eq!(fs::read(folder.file())?, bytes);

            // Act, Assert: a change replaces it.
            shell.ui.handedness = Handedness::LeftHanded;
            assert!(turn(&mut file, &editor, &shell));
            let text = DEFAULT_TEXT.replace("hand right", "hand left");
            assert_eq!(fs::read_to_string(folder.file())?, text);
        }
        Ok(())
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let dock_left = Settings::default().with(SettingChoice::Dock(DockEdge::Left));
        for (text, expected) in [
            // An unknown key, whatever its value.
            ("future 3 of 4\ndock left\nDock right\n", dock_left),
            // Blank lines, and lines of another system.
            ("\n\r\ndock left\r\n\n", dock_left),
            // More than one space, and no end of the last line.
            ("dock   left  ", dock_left),
            // A repeated key: the last one wins.
            ("dock right\ndock top\ndock left\n", dock_left),
            // Every key is missing.
            ("", Settings::default()),
        ] {
            assert_eq!(Settings::parse(text), Some(expected), "{text:?}");
        }
        assert_eq!(dock_left.to_text(), DEFAULT_TEXT.replace("top", "left"));
    }

    proptest! {
        #[test]
        fn any_text_parses_without_panic(
            text in prop_oneof![
                any::<String>(),
                "((finger|dock|hand|smoothing|dots|x) ?(move|left|high|on|z)?\r?\n?){0,8}",
            ],
        ) {
            if let Some(settings) = Settings::parse(&text) {
                prop_assert_eq!(Settings::parse(&settings.to_text()), Some(settings));
            }
        }
    }
}
