//! T203: `draw.exe` closes cleanly, flushes the autosave at log-off and
//! writes a minidump on a native fault (ADR-T203-1).
//!
//! The process tests run only on the Windows CI job; each one kills its
//! `draw.exe` and fails after its own time limit instead of hanging the
//! job. The time-limit test of `ci.yml` runs on every OS.

#![allow(clippy::expect_used)]

/// The CI workflow whose `windows` job must have a time limit.
const CI_WORKFLOW: &str = include_str!("../.github/workflows/ci.yml");

/// The lines of the `windows` job of `ci.yml`, up to the next job.
fn windows_job(workflow: &str) -> Vec<&str> {
    workflow
        .lines()
        .skip_while(|line| *line != "  windows:")
        .enumerate()
        .take_while(|(index, line)| {
            *index == 0 || line.is_empty() || line.starts_with("   ") || line.starts_with("  #")
        })
        .map(|(_, line)| line)
        .collect()
}

#[test]
fn windows_job_has_a_time_limit() {
    // Arrange
    let job = windows_job(CI_WORKFLOW);

    // Act
    let job_limits: Vec<&str> = job
        .iter()
        .copied()
        .filter(|line| line.starts_with("    timeout-minutes:"))
        .collect();

    // Assert
    assert!(job.len() > 1, "no windows job in ci.yml");
    assert_eq!(
        job_limits,
        ["    timeout-minutes: 60"],
        "the windows job needs a 60 min limit"
    );
}

#[cfg(windows)]
mod process {
    use draw::shell::app::WM_CLASS;
    use draw_sys::win32::crash::fault_process;
    use draw_sys::win32::folders::local_app_data;
    use draw_sys::win32::{Simulated, process_window, send_simulated};
    use std::fs::File;
    use std::path::PathBuf;
    use std::process::{Child, Command, ExitStatus, Stdio};
    use std::sync::{Mutex, MutexGuard, PoisonError};
    use std::time::{Duration, Instant, SystemTime};

    /// The process tests share `%LOCALAPPDATA%\draw`: one runs at a time.
    static STATE_DIR: Mutex<()> = Mutex::new(());

    /// How long `draw.exe` may take to show its window.
    const WINDOW_LIMIT: Duration = Duration::from_secs(30);

    /// How long `draw.exe` may take to exit once asked.
    const EXIT_LIMIT: Duration = Duration::from_secs(20);

    /// `STATUS_ACCESS_VIOLATION`, the exit code of a faulted process.
    const ACCESS_VIOLATION: u32 = 0xC000_0005;

    /// A running `draw.exe`, killed when dropped so no test leaves one
    /// behind.
    struct Draw {
        child: Child,
        window: usize,
        stderr: PathBuf,
    }

    impl Drop for Draw {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_file(&self.stderr);
        }
    }

    fn lock() -> MutexGuard<'static, ()> {
        STATE_DIR.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn draw_dir() -> PathBuf {
        local_app_data()
            .expect("LOCALAPPDATA is known")
            .join("draw")
    }

    /// Starts `draw.exe --skip-preflight` and waits for its window; kills
    /// it and fails after [`WINDOW_LIMIT`].
    fn start(name: &str) -> Draw {
        let stderr = std::env::temp_dir().join(format!("draw-T203-{name}.stderr"));
        let file = File::create(&stderr).expect("the stderr file is created");
        let child = Command::new(env!("CARGO_BIN_EXE_draw"))
            .arg("--skip-preflight")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(file))
            .spawn()
            .expect("draw.exe starts");
        let mut draw = Draw {
            child,
            window: 0,
            stderr,
        };
        let started = Instant::now();
        while started.elapsed() < WINDOW_LIMIT {
            if let Some(window) = process_window(draw.child.id(), WM_CLASS) {
                draw.window = window;
                return draw;
            }
            if let Ok(Some(status)) = draw.child.try_wait() {
                panic!("draw.exe exited before its window: {status}");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("no draw.exe window after {WINDOW_LIMIT:?}");
    }

    /// Waits for `draw.exe` to exit; the drop kills it if it fails after
    /// [`EXIT_LIMIT`].
    fn wait_exit(draw: &mut Draw) -> ExitStatus {
        let started = Instant::now();
        while started.elapsed() < EXIT_LIMIT {
            if let Some(status) = draw.child.try_wait().expect("draw.exe can be waited on") {
                return status;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("draw.exe still running after {EXIT_LIMIT:?}");
    }

    /// Draws one stroke: button 1 down, a few moves, then up.
    fn draw_stroke(draw: &Draw) {
        let points = [(100, 100), (140, 120), (180, 160), (220, 200)];
        for (x, y) in points {
            let sent = send_simulated(draw.window, Simulated::Pointer { x, y, buttons: 1 });
            assert!(sent, "pointer message refused");
        }
        let (x, y) = points[points.len() - 1];
        assert!(send_simulated(
            draw.window,
            Simulated::Pointer { x, y, buttons: 0 }
        ));
        std::thread::sleep(Duration::from_millis(500));
    }

    /// What Windows logged about faults of `draw.exe` in the last minute:
    /// event 1000 names the faulting module and offset, event 1001 the
    /// `__fastfail` subcode, which tells a Control Flow Guard failure from
    /// an abort (T213). Called only for a failure message.
    fn fault_events() -> String {
        const QUERY: &str = "/q:*[System[(EventID=1000 or EventID=1001) and \
             TimeCreated[timediff(@SystemTime) <= 60000]] and \
             EventData[Data='draw.exe']]";
        // Error reporting may write its event after the process is gone.
        std::thread::sleep(Duration::from_secs(5));
        // By its System32 path: part of Windows, so no CI job installs it.
        let root = std::env::var_os("SystemRoot").unwrap_or_default();
        let wevtutil = PathBuf::from(root).join(r"System32\wevtutil.exe");
        Command::new(wevtutil)
            .args(["qe", "Application", QUERY, "/c:4", "/rd:true", "/f:text"])
            .output()
            .map_or_else(
                |error| format!("not readable ({error})"),
                |output| {
                    let text = String::from_utf8_lossy(&output.stdout);
                    let errors = String::from_utf8_lossy(&output.stderr);
                    format!("{text}{errors}")
                },
            )
    }

    #[test]
    fn draw_exe_opens_and_closes_cleanly() {
        // Arrange
        let _guard = lock();
        let mut draw = start("close");
        draw_stroke(&draw);

        // Act
        assert!(
            send_simulated(draw.window, Simulated::Close),
            "close refused"
        );
        let status = wait_exit(&mut draw);

        // Assert
        assert_eq!(status.code(), Some(0), "draw.exe exited with {status}");
    }

    /// `draw.log`, empty if there is none.
    fn session_log() -> String {
        std::fs::read_to_string(draw_dir().join("draw.log")).unwrap_or_default()
    }

    #[test]
    fn draw_exe_presents_a_frame() {
        // Arrange
        let _guard = lock();
        let before = session_log();
        let mut draw = start("present");

        // Act: the stroke makes more frames after the first one.
        draw_stroke(&draw);
        assert!(
            send_simulated(draw.window, Simulated::Close),
            "close refused"
        );
        let status = wait_exit(&mut draw);

        // Assert: one line, however many frames were presented. A log that
        // was rotated meanwhile does not start with the old text.
        assert_eq!(status.code(), Some(0), "draw.exe exited with {status}");
        let log = session_log();
        let session = log.strip_prefix(before.as_str()).unwrap_or(&log);
        let lines = session
            .lines()
            .filter(|line| line.ends_with("first frame presented"))
            .count();
        assert_eq!(lines, 1, "draw.log of the session: {session}");
    }

    #[test]
    fn end_session_flushes_the_autosave() {
        // Arrange
        let _guard = lock();
        let test_start = SystemTime::now() - Duration::from_secs(2);
        let mut draw = start("end-session");
        draw_stroke(&draw);

        // Act
        assert!(
            send_simulated(draw.window, Simulated::EndSession),
            "end session refused"
        );
        let status = wait_exit(&mut draw);

        // Assert
        assert_eq!(status.code(), Some(0), "draw.exe exited with {status}");
        let autosave = draw_dir().join("autosave.snap");
        let written = std::fs::metadata(&autosave)
            .and_then(|meta| meta.modified())
            .expect("the autosave is written");
        assert!(written >= test_start, "the autosave predates the test");
    }

    #[test]
    fn native_fault_writes_a_minidump() {
        // Arrange
        let _guard = lock();
        let dump = draw_dir().join("crash.dmp");
        let _ = std::fs::remove_file(&dump);
        let mut draw = start("fault");

        // Act
        fault_process(draw.child.id()).expect("the fault is injected");
        let status = wait_exit(&mut draw);

        // Assert
        let stderr = std::fs::read_to_string(&draw.stderr).unwrap_or_default();
        let log = std::fs::read_to_string(draw_dir().join("draw.log")).unwrap_or_default();
        // Where the filter stopped: the line in `crash.log` comes before the
        // dump, and the size tells no dump from an empty or a partial one
        // (T213).
        let crash_log = std::fs::read_to_string(draw_dir().join("crash.log")).unwrap_or_default();
        let dump_size = std::fs::metadata(&dump).map_or_else(
            |error| format!("none ({error})"),
            |meta| format!("{} bytes", meta.len()),
        );
        let code = status
            .code()
            .map(|code| u32::from_ne_bytes(code.to_ne_bytes()));
        assert_eq!(
            code,
            Some(ACCESS_VIOLATION),
            "draw.exe exited with {status}\nstderr: {stderr}\ncrash.log: {crash_log}\n\
             crash.dmp: {dump_size}\ndraw.log: {log}\nevents: {}",
            fault_events()
        );
        assert!(
            stderr.contains("fatal exception: access violation (0xc0000005)"),
            "stderr: {stderr}"
        );
        let bytes = std::fs::read(&dump).expect("the minidump is written");
        assert!(bytes.starts_with(b"MDMP"), "no MDMP signature");
    }
}
