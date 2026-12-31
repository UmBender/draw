//! Binary entry point: starts the crash hook, the diagnostics log and the
//! signal handlers, checks the system, then opens the window and hands
//! control to the shell. A quit signal closes the window in order and
//! then ends the process by that signal (ADR-T48-1).

#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(any(target_os = "linux", windows))]
use std::future::Future;
#[cfg(any(target_os = "linux", windows))]
use std::task::{Context, Poll, Waker};

#[cfg(any(target_os = "linux", windows))]
use draw::shell::app;
#[cfg(any(target_os = "linux", windows))]
use draw::shell::backend::Backend;
#[cfg(any(target_os = "linux", windows))]
use draw::shell::diag::{self, Level};
#[cfg(target_os = "linux")]
use draw::shell::gpu_native::{ClosingWayland, ClosingX11, WaylandGpu, X11Gpu};
use draw::shell::options::{self, Parsed};
#[cfg(any(target_os = "linux", windows))]
use draw::shell::{backend, tablet};
#[cfg(windows)]
use draw_gfx::gpu::d3d11::{D3d11Gpu, D3d11Options};
#[cfg(target_os = "linux")]
use draw_sys::signal;
#[cfg(target_os = "linux")]
use draw_sys::wayland::WaylandPlatform;
#[cfg(windows)]
use draw_sys::win32::Win32Platform;
#[cfg(target_os = "linux")]
use draw_sys::x11::{GlBackend, X11Platform};

/// The size of the window: pixels on X11, logical pixels on Wayland when
/// the compositor lets the window choose (T185).
#[cfg(target_os = "linux")]
const NATIVE_SIZE: (u32, u32) = (1280, 800);

/// Runs `future` to its end on this thread. The native platform's futures
/// are ready at once, so polling in a loop is enough.
#[cfg(any(target_os = "linux", windows))]
fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
        std::thread::yield_now();
    }
}

/// The text of `--version`.
fn version_text() -> String {
    format!("draw {}", env!("CARGO_PKG_VERSION"))
}

/// The text of `--help`.
fn help_text() -> String {
    format!(
        "{}\n\n\
Usage: draw [FILE.draw | IMAGE.png | FILE.pdf] [OPTIONS]\n\
       draw --from-md FILE.md [OUT.draw]\n\
       draw --report REPORT.txt [OTHER.txt]\n\
       draw --trace-export DUMP.log OUT.json\n\
       draw --help | --version\n\n\
Options:\n  \
  --background <file>  Load a PNG image as the locked page background\n  \
  --session <id>    Start or go on with a study session; needs --session-document\n  \
  --session-document <file>  Where the session writes its drawing\n  \
  --question <ref>  Turn to the page of this question; needs --session-picture\n  \
  --session-picture <file>   Where the session writes the PNG of that page\n  \
  --from-md <file>  Convert a Markdown file to .draw and exit\n  \
  --recover [prev]  Open the last autosave (or the one before it)\n  \
  --report <a> [b]  Print a diagnostics report, or compare two, and exit\n  \
  --trace-export <d> <o>  Write a dump as a Perfetto trace (Chrome JSON), and exit\n  \
  -d, --detach      Start the window in the background and return to the shell (Linux, Windows)\n  \
  --help            Show this help\n  \
  --version         Show the version\n\n\
Debugging (for troubleshooting only):\n  \
  --log <level>        Log level: off, error, warn, info (default), debug, trace\n  \
  --frame-times        Log how long each re-render takes\n  \
  --skip-preflight     Skip the check for a display and libraries\n  \
  --backend <name>     Window backend on Linux: wayland or x11\n  \
  --renderer <name>    Document drawing: layers (default) or retained (experimental)\n  \
  --msaa <n>           Anti-aliasing samples: off, 2, 4 (default), 8\n  \
  --tablet <mode>      Pen mode: auto (default), on, off",
        version_text()
    )
}

fn main() {
    #[cfg(windows)]
    if !Win32Platform::restrict_dll_search() {
        eprintln!("draw: SetDefaultDllDirectories failed; DLLs load from the default path");
    }
    let parsed = options::parse(std::env::args_os().skip(1));
    #[cfg(windows)]
    if options::needs_console(&parsed) {
        // No parent console (started from Explorer): nothing to print to.
        let _ = Win32Platform::attach_parent_console();
    }
    let options = match parsed {
        Parsed::Run(options) => options,
        Parsed::Help => {
            println!("{}", help_text());
            return;
        }
        Parsed::Version => {
            println!("{}", version_text());
            return;
        }
        Parsed::Refused(problem) => {
            eprintln!("draw: {problem}\nTry `draw --help`.");
            std::process::exit(2);
        }
    };
    if let Some((first, second)) = options.report.as_ref() {
        match draw::shell::diag::report::show(first, second.as_deref()) {
            Ok(text) => print!("{text}"),
            Err(problem) => {
                eprintln!("draw: {problem}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some((dump, output)) = options.trace_export.as_ref() {
        match draw::shell::diag::trace::run(dump, output) {
            Ok(text) => print!("{text}"),
            Err(problem) => {
                eprintln!("draw: {problem}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(input) = options.from_md.as_deref() {
        if let Err(problem) = convert_markdown(input, options.file.as_deref()) {
            eprintln!("draw: {problem}");
            std::process::exit(1);
        }
        return;
    }
    if options.detach {
        // The detached copy has no terminal: tell the problem here.
        if let Some(path) = options.file.as_deref() {
            let checked = if draw::shell::file::is_png_path(path) {
                draw::shell::file::open_background(path).map(|_| ())
            } else {
                draw::shell::file::check(path)
            };
            if let Err(problem) = checked {
                eprintln!("draw: {problem}");
                std::process::exit(1);
            }
        }
        if let Some(Err(problem)) = options.pdf.as_deref().map(draw::shell::file::check_pdf) {
            eprintln!("draw: {problem}");
            std::process::exit(1);
        }
        if let Some(Err(problem)) = options
            .background
            .as_deref()
            .map(draw::shell::file::open_background)
        {
            eprintln!("draw: {problem}");
            std::process::exit(1);
        }
        match options::detach(std::env::args_os().skip(1)) {
            Ok(()) => std::process::exit(0),
            Err(problem) => {
                eprintln!("draw: cannot detach: {problem}");
                std::process::exit(1);
            }
        }
    }
    start(options);
}

/// Opens the window and runs the app until it closes (ADR-T48-1).
#[cfg(target_os = "linux")]
fn start(options: options::Options) {
    let backend = backend::choose(
        options.backend,
        std::env::var_os(backend::WAYLAND_DISPLAY_ENV).as_deref(),
    );
    let tablet = tablet::detect(options.tablet);
    draw::shell::crash::install_hook();
    diag::init(options.log, backend, tablet.pen);
    if !signal::install_fatal(app::on_fatal_signal) {
        diag::log(Level::Warn, "signal: fatal-signal handler not installed");
    }
    if let Err(problem) = draw::shell::preflight::run(options.skip_preflight, backend) {
        eprintln!("draw: {problem}");
        diag::log(Level::Error, &format!("preflight: {problem}"));
        diag::finish("preflight failed");
        std::process::exit(1);
    }
    // A Flatpak that cannot keep the files says so; startup goes on.
    if let Some(warning) = draw::shell::preflight::files_dir_warning() {
        eprintln!("draw: {warning}");
        diag::log(Level::Warn, &warning);
    }
    if !signal::install_quit() {
        diag::log(Level::Warn, "signal: SIGINT/SIGTERM handler not installed");
    }
    match backend {
        // The own Wayland backend and the OpenGL ES Gpu (T171, ADR-T171-1).
        Backend::Wayland => run_wayland(options, backend, tablet),
        // The own X11 backend and the OpenGL ES Gpu (T178, ADR-T178-1).
        Backend::X11 => run_x11(options, backend, tablet),
        // `backend::choose` never picks it on Linux; X11 is the safe window.
        Backend::Windows => run_x11(options, Backend::X11, tablet),
    }
    finish(signal::received());
}

/// The Win32 window and the Direct3D 11 Gpu (T192).
#[cfg(windows)]
fn start(options: options::Options) {
    let backend = Backend::Windows;
    let tablet = tablet::detect(options.tablet);
    draw::shell::crash::install_hook();
    diag::init(options.log, backend, tablet.pen);
    if let Some(warning) = backend::ignored_on_windows(options.backend) {
        eprintln!("draw: {warning}");
        diag::log(Level::Warn, &warning);
    }
    let choice = match draw::shell::preflight::run_windows(options.skip_preflight, options.gpu) {
        Ok(choice) => choice,
        Err(problem) => {
            eprintln!("draw: {problem}");
            diag::log(Level::Error, &format!("preflight: {problem}"));
            diag::finish("preflight failed");
            std::process::exit(1);
        }
    };
    let platform = match Win32Platform::open("draw", app::WM_CLASS) {
        Ok(platform) => platform,
        Err(problem) => {
            eprintln!("draw: Win32 window: {problem}");
            diag::log(Level::Error, &format!("win32: {problem}"));
            diag::finish("win32 window failed");
            std::process::exit(1);
        }
    };
    let gpu_options = D3d11Options {
        warp: choice == draw::shell::preflight::GpuChoice::Warp,
        debug: false,
    };
    let gpu = match D3d11Gpu::for_window(platform.handle(), platform.client_size(), gpu_options) {
        Ok(gpu) => gpu,
        Err(problem) => {
            eprintln!("draw: Direct3D 11: {problem}");
            diag::log(Level::Error, &format!("d3d11: {problem}"));
            diag::finish("d3d11 failed");
            std::process::exit(1);
        }
    };
    block_on(app::run(platform, gpu, options, Backend::Windows, tablet));
    diag::finish("window closed");
}

/// No window backend on other systems: says so and fails (ADR-T187-6).
#[cfg(not(any(target_os = "linux", windows)))]
fn start(_options: options::Options) {
    eprintln!(
        "draw: the Windows window is not ready yet; \
         --help, --version, --from-md, --report and --trace-export work"
    );
    std::process::exit(1);
}

/// Converts a Markdown file at `input` into a `.draw` file at `output`
/// (defaulting to `input` with a `.draw` extension).
fn convert_markdown(
    input: &std::path::Path,
    output: Option<&std::path::Path>,
) -> Result<(), String> {
    let source =
        std::fs::read_to_string(input).map_err(|err| format!("{}: {err}", input.display()))?;
    let target = output.map_or_else(
        || input.with_extension("draw"),
        std::path::Path::to_path_buf,
    );
    let doc = draw::core::markdown::markdown_to_doc(&source);
    std::fs::write(&target, doc.to_text()).map_err(|err| format!("{}: {err}", target.display()))?;
    println!("{}", target.display());
    Ok(())
}

/// Runs the app over the own X11 backend and the OpenGL ES Gpu
/// (T178, ADR-T178-1).
#[cfg(target_os = "linux")]
fn run_x11(options: options::Options, backend: Backend, tablet: tablet::Choice) {
    let opened = X11Platform::open(
        None,
        "draw",
        app::WM_CLASS,
        NATIVE_SIZE.0,
        NATIVE_SIZE.1,
        GlBackend::Glx,
    );
    let platform = match opened {
        Ok(platform) => platform,
        Err(problem) => {
            eprintln!("draw: X11 window: {problem}");
            diag::log(Level::Error, &format!("x11: {problem}"));
            diag::finish("x11 window failed");
            std::process::exit(1);
        }
    };
    let gpu = match X11Gpu::new(platform.share_gl()) {
        Ok(gpu) => gpu,
        Err(problem) => {
            eprintln!("draw: OpenGL: {problem}");
            diag::log(Level::Error, &format!("gl: {problem}"));
            diag::finish("gl failed");
            std::process::exit(1);
        }
    };
    let platform = ClosingX11::new(platform, finish_native);
    block_on(app::run(platform, gpu, options, backend, tablet));
}

/// Runs the app over the own Wayland backend and the OpenGL ES Gpu
/// (T171, ADR-T171-1).
#[cfg(target_os = "linux")]
fn run_wayland(options: options::Options, backend: Backend, tablet: tablet::Choice) {
    // `--renderer retained` already anti-aliases every world shape via
    // feathered edges (`FEATHERED_FRAGMENT_SOURCE`), so window MSAA is
    // redundant and multiplies zoomed-in fill-rate cost.
    let window_samples = if options.renderer == options::Renderer::Retained {
        0
    } else {
        options.msaa_samples
    };
    let opened =
        WaylandPlatform::connect_with(None, "draw", app::WM_CLASS, window_samples, NATIVE_SIZE);
    let platform = match opened {
        Ok(platform) => platform,
        Err(problem) => {
            eprintln!("draw: Wayland window: {problem}");
            diag::log(Level::Error, &format!("wayland: {problem}"));
            diag::finish("wayland window failed");
            std::process::exit(1);
        }
    };
    let gpu = match WaylandGpu::new(platform.share_gl()) {
        Ok(gpu) => gpu,
        Err(problem) => {
            eprintln!("draw: OpenGL: {problem}");
            diag::log(Level::Error, &format!("gl: {problem}"));
            diag::finish("gl failed");
            std::process::exit(1);
        }
    };
    let platform = ClosingWayland::new(platform, finish_native);
    block_on(app::run(platform, gpu, options, backend, tablet));
}

/// Logs the end of the session and ends the process by `received`'s signal.
#[cfg(target_os = "linux")]
fn finish(received: Option<signal::QuitSignal>) {
    if let Some(quit) = received {
        diag::log(Level::Info, &app::signal_line(quit));
    }
    diag::finish(app::exit_reason(received));
    if let Some(quit) = received {
        signal::reraise(quit);
    }
}

/// The end of a native run: the window closed, or the quit signal
/// `number` came. The frame loop never returns, so this ends the process.
#[cfg(target_os = "linux")]
fn finish_native(number: Option<i32>) {
    finish(number.and_then(signal::QuitSignal::from_number));
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The prefix of the variables draw once read, split so the source guard
    /// `tests/no_draw_env.rs` does not match it.
    const OLD_PREFIX: &str = concat!("DRAW", "_");

    /// AC-1 of T167: `main` picks the interpreters with a `match` and runs
    /// the generic `app::run`.
    #[test]
    fn main_runs_generic_run_through_a_match() {
        let source = include_str!("main.rs");
        let production = source.split("#[cfg(test)]").next().unwrap_or(source);

        for needed in [
            "match backend",
            "app::run(",
            "X11Platform::open(",
            "X11Gpu::new(",
            "ClosingX11::new(",
            "WaylandPlatform::connect_with(",
            "WaylandGpu::new(",
            "ClosingWayland::new(",
        ] {
            assert!(production.contains(needed), "{needed} missing");
        }
        for removed in ["run_on", "MqPlatform", "MqGpu", "macroquad", "miniquad"] {
            assert!(!production.contains(removed), "{removed} is still used");
        }
    }

    /// T185 AC-4: the Wayland window asks for the size of the X11 window,
    /// tall enough for the whole toolbar.
    #[test]
    fn main_opens_wayland_at_the_native_size() {
        let source = include_str!("main.rs");
        let production = source.split("#[cfg(test)]").next().unwrap_or(source);
        let Some((_, body)) = production.split_once("fn run_wayland(") else {
            panic!("run_wayland missing");
        };
        let body = body.split("\nfn ").next().unwrap_or(body);

        assert!(body.contains("NATIVE_SIZE"), "{body}");
        assert!(!body.contains("WaylandPlatform::connect("), "{body}");
    }

    #[test]
    fn help_lists_the_flags() {
        let text = help_text();

        assert!(text.contains("Debugging"), "{text}");
        for flag in [
            "--log",
            "--frame-times",
            "--skip-preflight",
            "--backend",
            "--msaa",
            "--tablet",
            "--recover",
            "-d, --detach",
        ] {
            assert!(text.contains(flag), "{flag} missing: {text}");
        }
        assert!(!text.contains("--platform"), "{text}");
        assert!(!text.contains(OLD_PREFIX), "{text}");
        assert!(!text.contains("X11 only"), "{text}");
    }

    /// T232 AC-7.
    #[test]
    fn help_lists_the_session_flags() {
        let text = help_text();

        for flag in [
            "--session <",
            "--session-document <",
            "--question <",
            "--session-picture <",
        ] {
            assert!(text.contains(flag), "{flag} missing: {text}");
        }
    }

    #[test]
    fn help_hides_the_test_flags() {
        let text = help_text();

        for hidden in [
            "--snapshot",
            "--e2e-dump",
            "--e2e-idle",
            "--e2e-clipboard",
            "--e2e-frame",
        ] {
            assert!(!text.contains(hidden), "{hidden} shown: {text}");
        }
    }

    /// T192 AC-1: on Windows `main` runs `app::run` over the Win32 platform
    /// and the D3D11 GPU, without `dyn`; AC-2/AC-4: no console window, the
    /// DLL search is restricted first.
    #[test]
    fn main_runs_the_windows_arm() {
        let source = include_str!("main.rs");
        let production = source.split("#[cfg(test)]").next().unwrap_or(source);
        let Some((_, after)) = production.split_once("#[cfg(windows)]\nfn start(") else {
            panic!("the cfg(windows) start is missing");
        };
        let body = after.split("\n}\n").next().unwrap_or(after);

        for needed in ["Win32Platform", "D3d11Gpu", "Backend::Windows", "app::run("] {
            assert!(body.contains(needed), "{needed} missing: {body}");
        }
        assert!(!body.contains("dyn "), "{body}");
        assert!(
            production.contains("#![cfg_attr(windows, windows_subsystem = \"windows\")]"),
            "the console is not hidden"
        );
        for needed in [
            "restrict_dll_search()",
            "attach_parent_console()",
            "needs_console(",
        ] {
            assert!(production.contains(needed), "{needed} missing");
        }
    }

    #[test]
    fn help_does_not_list_the_gpu_flag() {
        let text = help_text();

        assert!(!text.contains("--gpu"), "{text}");
        assert!(!text.contains("warp"), "{text}");
    }

    #[test]
    fn version_prints_package_version() {
        assert!(version_text().contains(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn site_names_no_draw_variable() {
        let config = include_str!("../site/src/configuration.md");
        for line in config.lines() {
            assert!(
                !line.contains(OLD_PREFIX),
                "an old variable name is left in the site config: {line}"
            );
        }
        assert!(config.contains("\n### Debugging\n"));
    }
}
