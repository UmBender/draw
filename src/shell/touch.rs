//! Pure touch and pen input arbitration, palm rejection, pinch-zoom/pan,
//! multi-finger tap, and hold-at-end shape recognition (T230, ADR-T230-1).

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
                TouchAction::Notice(_) | TouchAction::ShapeRecognizedFeedback { .. } => {}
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
        assert!(tap_out.is_empty(), "stationary finger tap emitted {tap_out:?}");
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
        let mut barrel_down =
            touch_sample(1, ToolType::Stylus, TouchPhase::Down, 100.0, 100.0, 10);
        barrel_down.stylus_primary = true;
        let mut barrel_move =
            touch_sample(1, ToolType::Stylus, TouchPhase::Move, 140.0, 100.0, 20);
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
        assert!(out.is_empty(), "finger during hover must be rejected: {out:?}");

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
        assert!(out.is_empty(), "finger during grace window must be rejected");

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
        let mut big_major =
            touch_sample(11, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 100);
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
        let mut big_size =
            touch_sample(12, ToolType::Finger, TouchPhase::Down, 100.0, 100.0, 200);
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
        assert!(out.is_empty(), "palm contacts must emit no actions: {out:?}");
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
        let mut enter =
            touch_sample(1, ToolType::Stylus, TouchPhase::HoverEnter, 200.0, 100.0, 10);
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
        assert!(out.is_empty());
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
        assert!(out.is_empty());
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
}
