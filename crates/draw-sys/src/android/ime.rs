//! Pure soft-keyboard (IME) state and decoding for Android (ADR-T236-1).

use crate::android::keymap::{AKEY_EVENT_ACTION_DOWN, AKEYCODE_DEL, decode_key_event};
use crate::platform::{RawEvent, RawKey, RawMods};

/// Most characters one [`ImeEvent::Delete`] removes, before and after the
/// caret together.
pub const MAX_IME_DELETE: u32 = 256;

/// `JNIEnv` slot of `ExceptionClear`.
pub const JNI_EXCEPTION_CLEAR: usize = 17;
/// `JNIEnv` slot of `DeleteLocalRef`.
pub const JNI_DELETE_LOCAL_REF: usize = 23;
/// `JNIEnv` slot of `GetObjectClass`.
pub const JNI_GET_OBJECT_CLASS: usize = 31;
/// `JNIEnv` slot of `GetMethodID`.
pub const JNI_GET_METHOD_ID: usize = 33;
/// `JNIEnv` slot of `CallObjectMethodA`.
pub const JNI_CALL_OBJECT_METHOD_A: usize = 36;
/// `JNIEnv` slot of `CallVoidMethodA`.
pub const JNI_CALL_VOID_METHOD_A: usize = 63;
/// `JNIEnv` slot of `NewString`.
pub const JNI_NEW_STRING: usize = 163;
/// `JNIEnv` slot of `GetStringLength`.
pub const JNI_GET_STRING_LENGTH: usize = 164;
/// `JNIEnv` slot of `RegisterNatives`.
pub const JNI_REGISTER_NATIVES: usize = 215;
/// `JNIEnv` slot of `GetStringRegion`.
pub const JNI_GET_STRING_REGION: usize = 220;
/// `JNIEnv` slot of `ExceptionCheck`.
pub const JNI_EXCEPTION_CHECK: usize = 228;
/// `JavaVM` slot of `AttachCurrentThread`.
pub const JNI_VM_ATTACH_CURRENT_THREAD: usize = 4;
/// `JavaVM` slot of `DetachCurrentThread`.
pub const JNI_VM_DETACH_CURRENT_THREAD: usize = 5;

/// One callback of the soft keyboard, as `DrawActivity` forwards it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImeEvent {
    /// Final text, which replaces the current composition.
    Commit(String),
    /// Text still being composed, which replaces the previous composition.
    Compose(String),
    /// The current composition stays as it is and becomes final.
    FinishComposing,
    /// Deletes characters around the caret.
    Delete {
        /// Characters to delete before the caret.
        before: u32,
        /// Characters to delete after the caret.
        after: u32,
    },
    /// A key event the keyboard sent instead of text.
    Key {
        /// `AKEY_EVENT_ACTION_*`.
        action: i32,
        /// `AKEYCODE_*`.
        keycode: i32,
        /// `AMETA_*` flags.
        meta_state: i32,
    },
    /// The height the keyboard covers changed.
    Inset {
        /// Covered height at the bottom of the window, in physical pixels.
        bottom_px: i32,
    },
    /// A hardware keyboard was attached or detached.
    HardwareKeyboard {
        /// Whether one is attached and not hidden.
        attached: bool,
    },
}

/// What the app knows about the soft keyboard: whether it asked for it, the
/// text being composed and the height it covers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImeState {
    /// Whether the app wants the keyboard open.
    visible: bool,
    /// The composition already typed into the editor.
    composing: String,
    /// Last reported keyboard height in physical pixels.
    inset_px: i32,
    /// Whether the next text or deletion replaces selected text (T282).
    selecting: bool,
    /// Whether a hardware keyboard is attached.
    hardware_keyboard: bool,
}

impl ImeState {
    /// Records whether the app wants the keyboard, and forgets the
    /// composition on a change. Returns whether it changed.
    pub fn set_visible(&mut self, visible: bool) -> bool {
        let changed = self.visible != visible;
        if changed {
            self.visible = visible;
            self.composing.clear();
        }
        changed
    }

    /// Whether the app wants the keyboard open.
    #[must_use]
    pub fn visible(&self) -> bool {
        self.visible
    }

    /// Whether a hardware keyboard is attached, false until the first
    /// [`ImeEvent::HardwareKeyboard`].
    #[must_use]
    pub fn hardware_keyboard(&self) -> bool {
        self.hardware_keyboard
    }

    /// Forgets the composition, so the next event starts a new one.
    pub fn restart(&mut self) {
        self.composing.clear();
    }

    /// Records whether text is selected. When a selection appears the
    /// composition is forgotten, because the next text replaces the selection
    /// and not the composition. Until that text comes, a deletion of any
    /// length is one Backspace.
    pub fn set_selecting(&mut self, selecting: bool) {
        if selecting && !self.selecting {
            self.composing.clear();
        }
        self.selecting = selecting;
    }

    /// Decodes one keyboard event into the [`RawEvent`]s that reproduce it.
    /// Only [`ImeEvent::Inset`] and [`ImeEvent::HardwareKeyboard`] have an
    /// effect while the keyboard is hidden.
    pub fn apply(&mut self, event: ImeEvent, out: &mut Vec<RawEvent>) {
        if let ImeEvent::Inset { bottom_px } = event {
            self.inset_px = bottom_px.max(0);
            return;
        }
        if let ImeEvent::HardwareKeyboard { attached } = event {
            self.hardware_keyboard = attached;
            return;
        }
        if !self.visible {
            return;
        }
        let emitted = out.len();
        self.decode(event, out);
        if out.len() > emitted {
            // It replaced the selection.
            self.selecting = false;
        }
    }

    /// The part of [`ImeState::apply`] for a visible keyboard.
    fn decode(&mut self, event: ImeEvent, out: &mut Vec<RawEvent>) {
        match event {
            ImeEvent::Commit(text) => {
                self.compose(&text, out);
                self.composing.clear();
            }
            ImeEvent::Compose(text) => self.compose(&text, out),
            ImeEvent::FinishComposing => self.composing.clear(),
            ImeEvent::Delete { before, after } if self.selecting => {
                if before > 0 || after > 0 {
                    push_stroke(RawKey::Backspace, out);
                }
            }
            ImeEvent::Delete { before, after } => {
                let before = before.min(MAX_IME_DELETE);
                let after = after.min(MAX_IME_DELETE - before);
                for _ in 0..before {
                    push_stroke(RawKey::Backspace, out);
                    self.composing.pop();
                }
                for _ in 0..after {
                    push_stroke(RawKey::Delete, out);
                }
            }
            ImeEvent::Key {
                action,
                keycode,
                meta_state,
            } => {
                if action == AKEY_EVENT_ACTION_DOWN {
                    if keycode == AKEYCODE_DEL {
                        self.composing.pop();
                    } else {
                        self.composing.clear();
                    }
                }
                decode_key_event(action, keycode, meta_state, 0, out);
            }
            ImeEvent::Inset { .. } | ImeEvent::HardwareKeyboard { .. } => {}
        }
    }

    /// Replaces the composition with `text`: Backspaces for the tail that
    /// changed, then the new characters.
    fn compose(&mut self, text: &str, out: &mut Vec<RawEvent>) {
        let text: String = text
            .chars()
            .filter(|ch| matches!(ch, '\n' | '\t') || !ch.is_control())
            .collect();
        let shared = self
            .composing
            .chars()
            .zip(text.chars())
            .take_while(|(old, new)| old == new)
            .count();
        for _ in self.composing.chars().skip(shared) {
            push_stroke(RawKey::Backspace, out);
        }
        for ch in text.chars().skip(shared) {
            match ch {
                '\n' => push_stroke(RawKey::Enter, out),
                '\t' => push_stroke(RawKey::Tab, out),
                _ => out.push(RawEvent::Char {
                    ch,
                    mods: RawMods::default(),
                    repeat: false,
                }),
            }
        }
        self.composing = text;
    }

    /// Keyboard height in logical dp; zero for an unusable `dpi_scale`.
    #[must_use]
    pub fn inset_bottom_dp(&self, dpi_scale: f32) -> f32 {
        if !dpi_scale.is_finite() || dpi_scale <= 0.0 {
            return 0.0;
        }
        #[allow(clippy::cast_precision_loss)] // Screen heights are far below 2^24.
        let px = self.inset_px as f32;
        let dp = px / dpi_scale;
        if dp.is_finite() { dp } else { 0.0 }
    }
}

/// Emits the press and the release of `key` without modifiers.
fn push_stroke(key: RawKey, out: &mut Vec<RawEvent>) {
    out.extend([true, false].map(|down| RawEvent::Key {
        key,
        mods: RawMods::default(),
        down,
        repeat: false,
    }));
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::android::keymap::{AKEYCODE_DEL, AKEYCODE_ENTER, AMETA_SHIFT_ON};
    use crate::platform::{RawEvent, RawKey, RawMods};

    /// `AKEY_EVENT_ACTION_DOWN`.
    const ACTION_DOWN: i32 = 0;

    fn shown() -> ImeState {
        let mut state = ImeState::default();
        assert!(state.set_visible(true));
        state
    }

    fn feed(state: &mut ImeState, event: ImeEvent) -> Vec<RawEvent> {
        let mut out = Vec::new();
        state.apply(event, &mut out);
        out
    }

    fn ch(ch: char) -> RawEvent {
        RawEvent::Char {
            ch,
            mods: RawMods::default(),
            repeat: false,
        }
    }

    /// The press and the release every IME key is made of.
    fn stroke(key: RawKey) -> [RawEvent; 2] {
        [true, false].map(|down| RawEvent::Key {
            key,
            mods: RawMods::default(),
            down,
            repeat: false,
        })
    }

    fn presses(events: &[RawEvent], wanted: RawKey) -> usize {
        events
            .iter()
            .filter(|e| matches!(e, RawEvent::Key { key, down: true, .. } if *key == wanted))
            .count()
    }

    /// Replays `events` on `text` with the caret at its end, as the editor does.
    fn replay(text: &mut String, events: &[RawEvent]) {
        for event in events {
            if let RawEvent::Char { ch, .. } = event {
                text.push(*ch);
            } else if let RawEvent::Key {
                key: RawKey::Backspace,
                down: true,
                ..
            } = event
            {
                assert!(text.pop().is_some(), "Backspace on an empty text");
            }
        }
    }

    fn packaging(relative: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packaging/android/app/src/main")
            .join(relative)
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path)
            .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()))
    }

    #[test]
    fn ime_commit_portuguese_accents_emits_chars_without_keys() {
        // Arrange
        let mut state = shown();

        // Act
        let events = feed(&mut state, ImeEvent::Commit("ação é".to_owned()));

        // Assert
        let expected: Vec<RawEvent> = "ação é".chars().map(ch).collect();
        assert_eq!(events, expected);
    }

    #[test]
    fn ime_commit_newline_and_tab_emit_enter_and_tab_keys() {
        // Arrange
        let mut state = shown();

        // Act
        let events = feed(&mut state, ImeEvent::Commit("a\n\tb".to_owned()));

        // Assert
        let mut expected = vec![ch('a')];
        expected.extend(stroke(RawKey::Enter));
        expected.extend(stroke(RawKey::Tab));
        expected.push(ch('b'));
        assert_eq!(events, expected);
    }

    #[test]
    fn ime_commit_control_chars_are_dropped() {
        // Arrange
        let mut state = shown();

        // Act
        let committed = feed(
            &mut state,
            ImeEvent::Commit("a\u{0}\u{7}\r\u{1b}\u{7f}\u{85}b".to_owned()),
        );
        let composed = feed(&mut state, ImeEvent::Compose("x\u{7}y".to_owned()));
        let cleared = feed(&mut state, ImeEvent::Compose(String::new()));

        // Assert: a dropped character is not deleted later either.
        assert_eq!(committed, [ch('a'), ch('b')]);
        assert_eq!(composed, [ch('x'), ch('y')]);
        assert_eq!(presses(&cleared, RawKey::Backspace), 2);
    }

    #[test]
    fn ime_compose_replaces_only_the_changed_tail() {
        // Arrange
        let mut state = shown();
        assert_eq!(
            feed(&mut state, ImeEvent::Compose("caf".to_owned())),
            [ch('c'), ch('a'), ch('f')]
        );

        // Act
        let grown = feed(&mut state, ImeEvent::Compose("cafe".to_owned()));
        let accented = feed(&mut state, ImeEvent::Compose("café".to_owned()));
        let same = feed(&mut state, ImeEvent::Compose("café".to_owned()));

        // Assert
        assert_eq!(grown, [ch('e')]);
        let mut expected = stroke(RawKey::Backspace).to_vec();
        expected.push(ch('é'));
        assert_eq!(accented, expected);
        assert_eq!(same, []);
    }

    #[test]
    fn ime_commit_after_compose_does_not_duplicate_text() {
        // Arrange
        let mut state = shown();
        let _ = feed(&mut state, ImeEvent::Compose("não".to_owned()));

        // Act
        let commit = feed(&mut state, ImeEvent::Commit("não ".to_owned()));
        let next = feed(&mut state, ImeEvent::Commit("não".to_owned()));
        let _ = feed(&mut state, ImeEvent::Compose("oi".to_owned()));
        let finish = feed(&mut state, ImeEvent::FinishComposing);
        let after_finish = feed(&mut state, ImeEvent::Compose("oi".to_owned()));

        // Assert: each commit or finish ends the composition.
        assert_eq!(commit, [ch(' ')]);
        assert_eq!(next, [ch('n'), ch('ã'), ch('o')]);
        assert_eq!(finish, []);
        assert_eq!(after_finish, [ch('o'), ch('i')]);
    }

    #[test]
    fn ime_restart_forgets_the_composition() {
        // Arrange
        let mut restarted = shown();
        let _ = feed(&mut restarted, ImeEvent::Compose("ab".to_owned()));
        let mut reopened = restarted.clone();

        // Act
        restarted.restart();
        assert!(reopened.set_visible(false));
        assert!(reopened.set_visible(true));

        // Assert
        for state in [&mut restarted, &mut reopened] {
            assert!(state.visible());
            assert_eq!(
                feed(state, ImeEvent::Commit("abc".to_owned())),
                [ch('a'), ch('b'), ch('c')]
            );
        }
    }

    #[test]
    fn ime_delete_emits_backspaces_then_deletes_and_is_capped() {
        // Arrange
        let mut state = shown();
        let cap = usize::try_from(MAX_IME_DELETE).unwrap_or(0);

        // Act
        let small = feed(
            &mut state,
            ImeEvent::Delete {
                before: 2,
                after: 1,
            },
        );
        let before = feed(
            &mut state,
            ImeEvent::Delete {
                before: u32::MAX,
                after: 0,
            },
        );
        let after = feed(
            &mut state,
            ImeEvent::Delete {
                before: 0,
                after: u32::MAX,
            },
        );
        let both = feed(
            &mut state,
            ImeEvent::Delete {
                before: u32::MAX,
                after: u32::MAX,
            },
        );

        // Assert
        let mut expected = stroke(RawKey::Backspace).to_vec();
        expected.extend(stroke(RawKey::Backspace));
        expected.extend(stroke(RawKey::Delete));
        assert_eq!(small, expected);
        assert_eq!(cap, 256);
        assert_eq!(presses(&before, RawKey::Backspace), cap);
        assert_eq!(presses(&after, RawKey::Delete), cap);
        assert!(presses(&both, RawKey::Backspace) + presses(&both, RawKey::Delete) <= cap);
    }

    /// T282 AC-3.
    #[test]
    fn ime_selecting_forgets_the_composition() {
        // Arrange
        let mut state = shown();
        let _ = feed(&mut state, ImeEvent::Compose("ab".to_owned()));

        // Nothing is selected, frame after frame: the composition goes on.
        state.set_selecting(false);
        assert_eq!(
            feed(&mut state, ImeEvent::Compose("abc".to_owned())),
            [ch('c')]
        );

        // Act: the whole word replaces the selection.
        state.set_selecting(true);
        state.set_selecting(true);

        // Assert
        assert_eq!(
            feed(&mut state, ImeEvent::Commit("abcd".to_owned())),
            [ch('a'), ch('b'), ch('c'), ch('d')]
        );
    }

    /// T282 AC-3.
    #[test]
    fn ime_delete_with_a_selection_is_one_backspace() {
        for (before, after) in [(1, 0), (3, 0), (0, 2), (2, 2), (u32::MAX, u32::MAX)] {
            let mut state = shown();
            state.set_selecting(true);

            let out = feed(&mut state, ImeEvent::Delete { before, after });

            assert_eq!(out, stroke(RawKey::Backspace), "{before}, {after}");
        }
    }

    /// T282 AC-3.
    #[test]
    fn ime_selecting_ends_with_the_first_text() {
        let delete_two = || ImeEvent::Delete {
            before: 2,
            after: 0,
        };

        // Several events may come before the next frame.
        for first in [
            ImeEvent::Compose("a".to_owned()),
            ImeEvent::Commit("a".to_owned()),
            delete_two(),
        ] {
            let mut state = shown();
            state.set_selecting(true);
            assert_ne!(feed(&mut state, first), []);
            let out = feed(&mut state, delete_two());
            assert_eq!(presses(&out, RawKey::Backspace), 2);
        }

        // The composition that replaced the selection goes on.
        let mut state = shown();
        state.set_selecting(true);
        assert_eq!(
            feed(&mut state, ImeEvent::Compose("h".to_owned())),
            [ch('h')]
        );
        assert_eq!(
            feed(&mut state, ImeEvent::Compose("he".to_owned())),
            [ch('e')]
        );

        // Events that emit nothing leave the selection as it is.
        let mut state = shown();
        state.set_selecting(true);
        for nothing in [
            ImeEvent::Compose(String::new()),
            ImeEvent::Commit(String::new()),
            ImeEvent::Delete {
                before: 0,
                after: 0,
            },
        ] {
            assert_eq!(feed(&mut state, nothing), []);
        }
        assert_eq!(feed(&mut state, delete_two()), stroke(RawKey::Backspace));
    }

    #[test]
    fn ime_events_while_hidden_are_ignored() {
        // Arrange
        let mut state = ImeState::default();
        assert!(!state.visible());
        assert!(!state.set_visible(false));
        let key = |keycode| ImeEvent::Key {
            action: ACTION_DOWN,
            keycode,
            meta_state: AMETA_SHIFT_ON,
        };

        // Act / Assert: nothing is typed or deleted.
        for event in [
            ImeEvent::Commit("a".to_owned()),
            ImeEvent::Compose("b".to_owned()),
            ImeEvent::FinishComposing,
            ImeEvent::Delete {
                before: 1,
                after: 1,
            },
            key(AKEYCODE_DEL),
        ] {
            assert_eq!(feed(&mut state, event), []);
        }

        // The height still arrives: the keyboard closes after it is hidden.
        assert_eq!(feed(&mut state, ImeEvent::Inset { bottom_px: 90 }), []);
        assert!((state.inset_bottom_dp(1.0) - 90.0).abs() < 1e-4);

        // Shown, the same key goes through the key decoder.
        assert!(state.set_visible(true));
        assert!(!state.set_visible(true));
        let events = feed(&mut state, key(AKEYCODE_ENTER));
        assert_eq!(
            events.first(),
            Some(&RawEvent::Key {
                key: RawKey::Enter,
                mods: RawMods {
                    shift: true,
                    ..RawMods::default()
                },
                down: true,
                repeat: false,
            })
        );
    }

    /// T265 AC-2.
    #[test]
    fn hardware_keyboard_is_known_while_the_soft_one_is_hidden() {
        // Arrange
        let mut state = ImeState::default();
        assert!(!state.hardware_keyboard());

        // Act, Assert: hidden, then shown.
        for visible in [false, true] {
            state.set_visible(visible);
            for attached in [true, true, false] {
                let events = feed(&mut state, ImeEvent::HardwareKeyboard { attached });
                assert_eq!(events, []);
                assert_eq!(state.hardware_keyboard(), attached);
            }
        }

        // It does not end a composition: only the new letter is typed.
        let _ = feed(&mut state, ImeEvent::Compose("a".to_owned()));
        let _ = feed(&mut state, ImeEvent::HardwareKeyboard { attached: true });
        let events = feed(&mut state, ImeEvent::Compose("ab".to_owned()));
        assert_eq!(events, [ch('b')]);
    }

    #[test]
    fn ime_inset_converts_px_to_dp_and_sanitizes() {
        // Arrange
        let mut state = shown();
        assert!(state.inset_bottom_dp(1.5).abs() < 1e-4);

        // Act
        let _ = feed(&mut state, ImeEvent::Inset { bottom_px: 450 });

        // Assert
        assert!((state.inset_bottom_dp(1.5) - 300.0).abs() < 1e-4);
        for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            let dp = state.inset_bottom_dp(scale);
            assert!(dp.is_finite() && dp >= 0.0, "scale {scale} gave {dp}");
        }
        let _ = feed(&mut state, ImeEvent::Inset { bottom_px: -20 });
        assert!(state.inset_bottom_dp(1.5).abs() < 1e-4);
    }

    /// Property over generated sequences (this crate has no proptest): any
    /// compositions followed by a commit leave exactly the committed text.
    #[test]
    fn ime_compose_sequence_equals_final_commit() {
        // Arrange: a small alphabet makes shared prefixes common.
        const ALPHABET: [char; 6] = ['a', 'b', 'ã', 'é', '\\', '😀'];
        let mut seed: u32 = 0x2360_0236;
        let mut next = |bound: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) % bound
        };
        let mut word = || -> String {
            let len = next(6);
            (0..len)
                .filter_map(|_| ALPHABET.get(next(6) as usize))
                .collect()
        };

        for case in 0..500 {
            let mut state = shown();
            let mut text = "keep".to_owned();

            // Act
            for _ in 0..case % 7 {
                let step = word();
                let events = feed(&mut state, ImeEvent::Compose(step.clone()));
                replay(&mut text, &events);
                assert_eq!(text, format!("keep{step}"));
            }
            let last = word();
            let events = feed(&mut state, ImeEvent::Commit(last.clone()));
            replay(&mut text, &events);

            // Assert
            assert_eq!(text, format!("keep{last}"), "case {case}");
        }
    }

    #[test]
    fn jni_slots_match_the_jni_specification() {
        // Assert: indexes of the JNI specification's function tables.
        assert_eq!(JNI_EXCEPTION_CLEAR, 17);
        assert_eq!(JNI_DELETE_LOCAL_REF, 23);
        assert_eq!(JNI_GET_OBJECT_CLASS, 31);
        assert_eq!(JNI_GET_METHOD_ID, 33);
        assert_eq!(JNI_CALL_OBJECT_METHOD_A, 36);
        assert_eq!(JNI_CALL_VOID_METHOD_A, 63);
        assert_eq!(JNI_NEW_STRING, 163);
        assert_eq!(JNI_GET_STRING_LENGTH, 164);
        assert_eq!(JNI_REGISTER_NATIVES, 215);
        assert_eq!(JNI_GET_STRING_REGION, 220);
        assert_eq!(JNI_EXCEPTION_CHECK, 228);
        assert_eq!(JNI_VM_ATTACH_CURRENT_THREAD, 4);
        assert_eq!(JNI_VM_DETACH_CURRENT_THREAD, 5);
    }

    #[test]
    fn android_manifest_launches_draw_activity() {
        // Act
        let manifest = read(&packaging("AndroidManifest.xml"));

        // Assert
        assert!(
            manifest.contains("android:name=\".DrawActivity\"")
                || manifest.contains("android:name=\"io.github.umbender.draw.DrawActivity\"")
        );
        assert!(!manifest.contains("android:name=\"android.app.NativeActivity\""));
        assert!(!manifest.contains("android:hasCode=\"false\""));
        assert!(manifest.contains("android:name=\"android.app.lib_name\""));
    }

    #[test]
    fn draw_activity_uses_only_stock_sdk_and_declares_natives() {
        // Act
        let java = read(&packaging("java/io/github/umbender/draw/DrawActivity.java"));

        // Assert
        for import in java
            .lines()
            .filter_map(|l| l.trim().strip_prefix("import "))
        {
            let import = import.trim_start_matches("static ");
            assert!(
                import.starts_with("android.") || import.starts_with("java."),
                "not a stock SDK import: {import}"
            );
        }
        for required in [
            "package io.github.umbender.draw;",
            "extends NativeActivity",
            "BaseInputConnection",
            "InputMethodManager",
            "native void nativeImeCommit(String ",
            "native void nativeImeCompose(String ",
            "native void nativeImeFinishComposing()",
            "native void nativeImeDelete(int ",
            "native void nativeImeKey(int ",
            "native void nativeImeInset(int ",
            "void setImeVisible(boolean ",
            "void restartIme()",
            "TYPE_TEXT_FLAG_NO_SUGGESTIONS",
            "IME_FLAG_NO_EXTRACT_UI",
        ] {
            assert!(java.contains(required), "DrawActivity misses `{required}`");
        }
    }
}
