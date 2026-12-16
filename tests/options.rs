//! The command line as `Options` (T154, ADR-T154-1): every flag, its value
//! check and the refusals.

use std::ffi::OsString;
use std::path::PathBuf;

use draw::shell::autosave::{Launch, Which};
use draw::shell::backend::Backend;
use draw::shell::diag::Level;
use draw::shell::options::{GpuMode, Options, Parsed, TabletMode, needs_console, parse};

fn args(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

fn run(list: &[&str]) -> Options {
    match parse(args(list)) {
        Parsed::Run(options) => options,
        other @ (Parsed::Help | Parsed::Version | Parsed::Refused(_)) => {
            panic!("{list:?} gave {other:?}")
        }
    }
}

fn refused(list: &[&str]) -> String {
    match parse(args(list)) {
        Parsed::Refused(message) => message,
        other @ (Parsed::Run(_) | Parsed::Help | Parsed::Version) => {
            panic!("{list:?} gave {other:?}")
        }
    }
}

#[test]
fn defaults_without_arguments() {
    // Arrange, Act
    let options = run(&[]);

    // Assert
    assert_eq!(options, Options::default());
    assert_eq!(options.log, Level::Info);
    assert_eq!(options.msaa_samples, 4);
    assert!(!options.frame_times);
    assert_eq!(options.backend, None);
    assert!(!options.skip_preflight);
    assert_eq!(options.tablet, TabletMode::Auto);
    assert_eq!(options.snapshot, None);
    assert_eq!(options.launch, Launch::Normal);
    assert_eq!(options.from_md, None);
    assert_eq!(options.file, None);
}

#[test]
fn log_takes_every_level() {
    for (text, level) in [
        ("off", Level::Off),
        ("error", Level::Error),
        ("warn", Level::Warn),
        ("info", Level::Info),
        ("debug", Level::Debug),
        ("TRACE", Level::Trace),
    ] {
        assert_eq!(run(&["--log", text]).log, level, "{text}");
    }
}

#[test]
fn log_refuses_an_unknown_level() {
    let message = refused(&["--log", "loud"]);

    assert!(message.contains("--log"), "{message}");
    assert!(message.contains("loud"), "{message}");
}

#[test]
fn msaa_takes_off_and_the_counts() {
    for (text, samples) in [("off", 1), ("1", 1), ("2", 2), ("4", 4), ("8", 8)] {
        assert_eq!(run(&["--msaa", text]).msaa_samples, samples, "{text}");
    }
}

#[test]
fn msaa_refuses_other_counts() {
    for text in ["3", "16", "-1", "x", ""] {
        let message = refused(&["--msaa", text]);
        assert!(message.contains("--msaa"), "{text}: {message}");
    }
}

#[test]
fn backend_takes_x11_and_wayland() {
    assert_eq!(run(&["--backend", "x11"]).backend, Some(Backend::X11));
    assert_eq!(
        run(&["--backend", "Wayland"]).backend,
        Some(Backend::Wayland)
    );
}

#[test]
fn backend_refuses_an_unknown_name() {
    let message = refused(&["--backend", "mir"]);

    assert!(message.contains("--backend"), "{message}");
    assert!(message.contains("mir"), "{message}");
}

#[test]
fn from_md_takes_input_and_optional_output() {
    let a = run(&["--from-md", "notes.md"]);
    let b = run(&["--from-md=notes.md", "out.draw"]);

    assert_eq!(a.from_md, Some(PathBuf::from("notes.md")));
    assert_eq!(a.file, None);
    assert_eq!(b.from_md, Some(PathBuf::from("notes.md")));
    assert_eq!(b.file, Some(PathBuf::from("out.draw")));
}

#[test]
fn platform_flag_is_refused_after_cutover() {
    let message = refused(&["--platform", "native"]);

    assert!(message.contains("--platform"), "{message}");
}

#[test]
fn tablet_takes_auto_on_off() {
    assert_eq!(run(&["--tablet", "auto"]).tablet, TabletMode::Auto);
    assert_eq!(run(&["--tablet", "on"]).tablet, TabletMode::On);
    assert_eq!(run(&["--tablet", "OFF"]).tablet, TabletMode::Off);
}

#[test]
fn tablet_refuses_an_unknown_mode() {
    let message = refused(&["--tablet", "maybe"]);

    assert!(message.contains("--tablet"), "{message}");
}

#[test]
fn frame_times_and_skip_preflight_take_no_value() {
    // Act
    let options = run(&["--frame-times", "--skip-preflight", "a.draw"]);

    // Assert: the word after them is the file, not a value
    assert!(options.frame_times);
    assert!(options.skip_preflight);
    assert_eq!(options.file, Some(PathBuf::from("a.draw")));
}

#[test]
fn a_flag_without_its_value_is_refused() {
    for flag in ["--log", "--msaa", "--backend", "--tablet", "--snapshot"] {
        let message = refused(&[flag]);
        assert!(message.contains(flag), "{message}");
        assert!(message.contains("value"), "{message}");
    }
}

#[test]
fn value_with_equals_sign_is_accepted() {
    // Act
    let options = run(&["--log=debug", "--msaa=2", "--backend=x11", "--tablet=on"]);

    // Assert
    assert_eq!(options.log, Level::Debug);
    assert_eq!(options.msaa_samples, 2);
    assert_eq!(options.backend, Some(Backend::X11));
    assert_eq!(options.tablet, TabletMode::On);
}

#[test]
fn flags_in_any_order_and_with_a_file_and_recover() {
    // Act
    let first = run(&["a.draw", "--log", "warn", "--recover", "prev"]);
    let second = run(&["--recover", "prev", "--log", "warn", "a.draw"]);

    // Assert
    assert_eq!(first.log, Level::Warn);
    assert_eq!(first.launch, Launch::Recover(Which::Previous));
    assert_eq!(first.file, Some(PathBuf::from("a.draw")));
    assert_eq!(first, second);
    assert_eq!(
        run(&["--recover"]).launch,
        Launch::Recover(Which::Latest),
        "a bare --recover"
    );
}

#[test]
fn hidden_flags_take_paths() {
    // Act
    let options = run(&[
        "--snapshot",
        "s.snap",
        "--e2e-dump",
        "d",
        "--e2e-idle=i",
        "--e2e-clipboard",
        "c",
    ]);

    // Assert
    assert_eq!(options.snapshot, Some(PathBuf::from("s.snap")));
    assert_eq!(options.e2e.dump, Some(PathBuf::from("d")));
    assert_eq!(options.e2e.idle, Some(PathBuf::from("i")));
    assert_eq!(options.e2e.clipboard, Some(PathBuf::from("c")));
}

#[test]
fn unknown_flag_is_refused() {
    for flag in ["--other", "--experimental", "-x", "--DRAW_LOG"] {
        let message = refused(&["a.draw", flag]);
        assert!(message.contains(flag), "{message}");
    }
}

#[test]
fn report_flag_takes_one_or_two_files() {
    // Act
    let one = run(&["--report", "a.txt"]);
    let two = run(&["--report", "a.txt", "b.txt"]);
    let equals = run(&["--report=a.txt"]);

    // Assert
    assert_eq!(one.report, Some((PathBuf::from("a.txt"), None)));
    assert_eq!(
        two.report,
        Some((PathBuf::from("a.txt"), Some(PathBuf::from("b.txt"))))
    );
    assert_eq!(equals.report, one.report);
    assert_eq!(run(&[]).report, None);
}

#[test]
fn report_flag_refuses_no_file() {
    assert!(refused(&["--report"]).contains("--report"));
    assert!(refused(&["--report", "--log", "info"]).contains("--report"));
}

#[test]
fn report_flag_refuses_three_files() {
    assert!(refused(&["--report", "a", "b", "c"]).contains("--report"));
}

#[test]
fn console_attach_only_for_cli_modes() {
    // Arrange
    let cli = [
        &["--help"][..],
        &["--version"][..],
        &["--from-md", "in.md"][..],
        &["--report", "a.txt"][..],
        &["--trace-export", "dump", "out.json"][..],
    ];

    // Act / Assert
    for list in cli {
        assert!(needs_console(&parse(args(list))), "{list:?}");
    }
}

#[test]
fn console_attach_for_refused_arguments() {
    // Arrange
    let parsed = parse(args(&["--no-such-flag"]));

    // Act / Assert
    assert!(matches!(parsed, Parsed::Refused(_)));
    assert!(needs_console(&parsed));
}

#[test]
fn console_not_attached_for_the_window() {
    // Arrange
    let window = [
        &[][..],
        &["notes.draw"][..],
        &["--log", "debug", "--frame-times"][..],
        &["--gpu", "warp"][..],
    ];

    // Act / Assert
    for list in window {
        assert!(!needs_console(&parse(args(list))), "{list:?}");
    }
}

#[test]
fn gpu_defaults_to_auto() {
    assert_eq!(run(&[]).gpu, GpuMode::Auto);
    assert_eq!(GpuMode::default(), GpuMode::Auto);
}

#[test]
fn gpu_flag_takes_warp_in_any_case() {
    assert_eq!(run(&["--gpu", "warp"]).gpu, GpuMode::Warp);
    assert_eq!(run(&["--gpu", "WARP"]).gpu, GpuMode::Warp);
    assert_eq!(run(&["--gpu=Warp"]).gpu, GpuMode::Warp);
    assert_eq!(run(&["--gpu", "auto"]).gpu, GpuMode::Auto);
    assert_eq!(run(&["--gpu", "AUTO"]).gpu, GpuMode::Auto);
}

#[test]
fn gpu_flag_refuses_unknown_values() {
    assert!(refused(&["--gpu", "vulkan"]).contains("--gpu"));
    assert!(refused(&["--gpu", ""]).contains("--gpu"));
    assert!(refused(&["--gpu"]).contains("--gpu"));
}

#[test]
fn trace_export_flag_takes_dump_and_output() {
    // Act
    let two = run(&["--trace-export", "d.log", "o.json"]);
    let equals = run(&["--trace-export=d.log", "o.json"]);

    // Assert
    assert_eq!(
        two.trace_export,
        Some((PathBuf::from("d.log"), PathBuf::from("o.json")))
    );
    assert_eq!(equals.trace_export, two.trace_export);
    assert_eq!(run(&[]).trace_export, None);
}

#[test]
fn trace_export_flag_refuses_missing_or_extra_files() {
    assert!(refused(&["--trace-export"]).contains("--trace-export"));
    assert!(refused(&["--trace-export", "d.log"]).contains("--trace-export"));
    assert!(refused(&["--trace-export", "a", "b", "c"]).contains("--trace-export"));
    assert!(refused(&["--trace-export", "--log", "info"]).contains("--trace-export"));
}

#[test]
fn help_and_version_win() {
    assert!(matches!(parse(args(&["--help"])), Parsed::Help));
    assert!(matches!(parse(args(&["--version"])), Parsed::Version));
    assert!(matches!(
        parse(args(&["--log", "loud", "--help"])),
        Parsed::Help
    ));
    assert!(matches!(
        parse(args(&["--msaa", "3", "--version"])),
        Parsed::Version
    ));
}

#[test]
fn detach_defaults_to_off() {
    // Arrange, Act
    let options = run(&[]);

    // Assert
    assert!(!options.detach);
    assert!(!Options::default().detach);
}

#[test]
fn detach_flag_sets_option() {
    // Arrange, Act
    let options = run(&["--detach", "a.draw"]);

    // Assert
    assert!(options.detach);
    assert_eq!(options.file, Some(PathBuf::from("a.draw")));
}

#[test]
fn short_detach_flag_sets_option() {
    // Arrange, Act
    let options = run(&["-d", "a.draw"]);
    let after = run(&["a.draw", "-d"]);

    // Assert
    assert!(options.detach);
    assert_eq!(options.file, Some(PathBuf::from("a.draw")));
    assert!(after.detach);
    assert_eq!(after.file, Some(PathBuf::from("a.draw")));
}

#[test]
fn short_detach_flag_refuses_value() {
    // Arrange, Act
    let inline = refused(&["-d=yes"]);
    let other = refused(&["-x"]);
    let grouped = refused(&["-dx"]);

    // Assert
    assert!(inline.contains("-d"), "{inline}");
    assert!(other.contains("-x"), "{other}");
    assert!(grouped.contains("-dx"), "{grouped}");
}

#[test]
fn without_detach_removes_the_short_flag() {
    // Arrange
    let input = args(&["-d", "--log", "debug", "a.draw", "--detach", "-d"]);

    // Act
    let output = draw::shell::options::without_detach(input);

    // Assert
    assert_eq!(output, args(&["--log", "debug", "a.draw"]));
}

#[test]
fn detach_flag_refuses_value() {
    // Arrange, Act
    let message = refused(&["--detach=yes"]);

    // Assert
    assert!(message.contains("--detach"), "{message}");
    assert!(message.contains("takes no value"), "{message}");
}

#[test]
fn without_detach_removes_only_the_flag() {
    // Arrange
    let input = args(&["--log", "debug", "--detach", "a.draw", "--detach"]);

    // Act
    let output = draw::shell::options::without_detach(input);

    // Assert
    assert_eq!(output, args(&["--log", "debug", "a.draw"]));
}

#[cfg(unix)]
#[test]
fn detach_command_runs_setsid_fork_on_unix() {
    // Arrange
    let exe = std::path::Path::new("/opt/draw/draw");
    let rest = args(&["--log", "debug", "a.draw"]);

    // Act
    let command = draw::shell::options::detach_command(exe, &rest);

    // Assert
    assert_eq!(command.get_program(), "setsid");
    let got: Vec<OsString> = command.get_args().map(OsString::from).collect();
    assert_eq!(
        got,
        args(&["--fork", "/opt/draw/draw", "--log", "debug", "a.draw"])
    );
}

#[cfg(windows)]
#[test]
fn detach_command_runs_the_exe_directly_on_windows() {
    // Arrange
    let exe = std::path::Path::new("C:\\draw\\draw.exe");
    let rest = args(&["a.draw"]);

    // Act
    let command = draw::shell::options::detach_command(exe, &rest);

    // Assert
    assert_eq!(command.get_program(), exe.as_os_str());
    let got: Vec<OsString> = command.get_args().map(OsString::from).collect();
    assert_eq!(got, rest);
}

#[test]
fn detach_with_help_or_version_still_wins() {
    // Arrange, Act, Assert
    assert_eq!(parse(args(&["--detach", "--help"])), Parsed::Help);
    assert_eq!(parse(args(&["--version", "--detach"])), Parsed::Version);
}

#[test]
fn detach_with_unknown_flag_is_refused() {
    // Arrange, Act
    let message = refused(&["--detach", "--nope"]);

    // Assert
    assert!(message.contains("--nope"), "{message}");
}

#[test]
fn detach_with_cli_modes_parses_normally() {
    // Arrange, Act
    let md = run(&["--detach", "--from-md", "in.md", "out.draw"]);
    let report = run(&["--detach", "--report", "a.json"]);
    let trace = run(&["--detach", "--trace-export", "d.json", "o.json"]);

    // Assert
    assert!(md.detach && md.from_md.is_some());
    assert!(report.detach && report.report.is_some());
    assert!(trace.detach && trace.trace_export.is_some());
}
