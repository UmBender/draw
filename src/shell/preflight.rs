//! Startup preflight: checks for a display and the window-system
//! libraries before opening the window (T27, ADR-T27-2).
//!
//! `draw-sys` loads its libraries with `dlopen` and fails when one is
//! missing; this check runs first and turns that into one line naming the
//! package to install. The decision ([`check`]) is a pure function over
//! the environment and a library lookup; [`run`] feeds it the real ones.
//! Libraries are found by plain file reads ([`cache_contains_soname`] over
//! `/etc/ld.so.cache`, then the library directories): no `unsafe`, no
//! subprocess.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::{Path, PathBuf};

use crate::shell::backend::Backend;

/// The library list `packaging/runtime-libs`, embedded at build time.
pub const RUNTIME_LIBS: &str = include_str!("../../packaging/runtime-libs");

/// What a library in [`RUNTIME_LIBS`] is to the running app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Loaded by the window backend; the app cannot start without it.
    Required,
    /// One of the OpenGL loaders; at least one of the group is needed.
    Gl,
    /// Loaded by the Wayland backend (the default on Wayland sessions);
    /// a library both backends need also has a `required` or `gl` line.
    Wayland,
    /// Loaded when present, never checked (e.g. `libdecor`).
    Optional,
    /// Named in the binary but not loaded by the chosen backend.
    Unused,
    /// Part of glibc or libgcc, linked rather than loaded.
    Linked,
}

/// One line of [`RUNTIME_LIBS`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeLib {
    /// Soname passed to `dlopen`, e.g. `libX11.so.6`.
    pub soname: String,
    /// What the app needs it for.
    pub role: Role,
    /// Fedora / RHEL package that ships it.
    pub fedora: String,
    /// Debian / Ubuntu package that ships it.
    pub debian: String,
}

/// A line of the library list that does not parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// 1-based line number.
    pub line: usize,
    /// What is wrong with it.
    pub reason: &'static str,
}

/// The parts of the environment the preflight reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Environment {
    /// `DISPLAY`: the X11 (or Xwayland) display.
    pub display: Option<OsString>,
    /// `WAYLAND_DISPLAY`: set in a Wayland session.
    pub wayland_display: Option<OsString>,
    /// `--skip-preflight`.
    pub skip: bool,
}

/// Why the window cannot open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// Neither `DISPLAY` nor `WAYLAND_DISPLAY` is set.
    NoDisplay,
    /// A Wayland session without Xwayland (`DISPLAY` unset).
    NoXWayland,
    /// These libraries are missing (a whole `gl` group, or `required` ones).
    MissingLibs(Vec<RuntimeLib>),
    /// Windows older than 10 1809 (build [`MIN_WINDOWS_BUILD`]).
    WindowsTooOld(WindowsVersion),
    /// Neither a hardware D3D11 device nor WARP could be created; the last
    /// error.
    NoGpuDevice(String),
}

/// The oldest supported Windows 10 build (1809).
pub const MIN_WINDOWS_BUILD: u32 = 17763;

/// The real Windows version (`RtlGetVersion`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowsVersion {
    /// Major version (10 for Windows 10 and 11).
    pub major: u32,
    /// Minor version.
    pub minor: u32,
    /// Build number (17763 is 1809).
    pub build: u32,
}

/// The D3D11 device the Windows preflight picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuChoice {
    /// A hardware adapter.
    Hardware,
    /// The WARP software rasterizer.
    Warp,
}

/// Refuses Windows older than 10 1809.
///
/// # Errors
///
/// [`Problem::WindowsTooOld`] for an older version.
pub fn check_windows_version(version: WindowsVersion) -> Result<(), Problem> {
    if version.major > 10 || (version.major == 10 && version.build >= MIN_WINDOWS_BUILD) {
        Ok(())
    } else {
        Err(Problem::WindowsTooOld(version))
    }
}

/// Picks the D3D11 device: hardware first (unless `force_warp`), then WARP.
///
/// # Errors
///
/// [`Problem::NoGpuDevice`] with the last error when no device works.
pub fn choose_gpu(
    force_warp: bool,
    mut try_device: impl FnMut(GpuChoice) -> Result<(), String>,
) -> Result<GpuChoice, Problem> {
    if !force_warp && try_device(GpuChoice::Hardware).is_ok() {
        return Ok(GpuChoice::Hardware);
    }
    try_device(GpuChoice::Warp)
        .map(|()| GpuChoice::Warp)
        .map_err(Problem::NoGpuDevice)
}

/// Directories searched after `/etc/ld.so.cache` and `LD_LIBRARY_PATH`.
const LIBRARY_DIRS: [&str; 8] = [
    "/usr/lib64",
    "/lib64",
    "/usr/lib/x86_64-linux-gnu",
    "/lib/x86_64-linux-gnu",
    "/usr/lib",
    "/lib",
    "/usr/local/lib64",
    "/usr/local/lib",
];

/// Parses the library list: one `soname role fedora debian` line each,
/// `#` comments and blank lines ignored.
///
/// # Errors
///
/// The first line with the wrong number of fields, an unknown role or a
/// soname that does not look like `lib*.so*`.
pub fn parse_runtime_libs(text: &str) -> Result<Vec<RuntimeLib>, ParseError> {
    let mut libs = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let error = |reason| ParseError {
            line: index + 1,
            reason,
        };
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [soname, role, fedora, debian] = fields[..] else {
            return Err(error("expected `soname role fedora debian`"));
        };
        if !soname.starts_with("lib") || !soname.contains(".so") {
            return Err(error("soname does not look like lib*.so*"));
        }
        let role = match role {
            "required" => Role::Required,
            "gl" => Role::Gl,
            "wayland" => Role::Wayland,
            "optional" => Role::Optional,
            "unused" => Role::Unused,
            "linked" => Role::Linked,
            _ => {
                return Err(error(
                    "role is not required, gl, wayland, optional, unused or linked",
                ));
            }
        };
        libs.push(RuntimeLib {
            soname: soname.to_owned(),
            role,
            fedora: fedora.to_owned(),
            debian: debian.to_owned(),
        });
    }
    Ok(libs)
}

/// Whether an environment variable is set to something.
fn is_set(value: Option<&OsString>) -> bool {
    value.is_some_and(|value| !value.is_empty())
}

/// Decides whether the window can open in `env` with `backend`, given
/// which sonames `found` reports as installed.
///
/// With [`Backend::Wayland`] in a Wayland session the `wayland`
/// libraries are checked first and `DISPLAY` is not needed; when one is
/// missing miniquad falls back to X11, so the window still opens if the
/// X11 check passes (ADR-T46-1). Elsewhere only the X11 check runs.
///
/// # Errors
///
/// The first [`Problem`]: display problems before missing libraries; the
/// missing `wayland` libraries when neither backend can start.
pub fn check(
    env: &Environment,
    backend: Backend,
    libs: &[RuntimeLib],
    found: impl Fn(&str) -> bool,
) -> Result<(), Problem> {
    if env.skip {
        return Ok(());
    }
    if backend == Backend::Wayland && is_set(env.wayland_display.as_ref()) {
        let missing: Vec<RuntimeLib> = libs
            .iter()
            .filter(|lib| lib.role == Role::Wayland && !found(&lib.soname))
            .cloned()
            .collect();
        if missing.is_empty() || check_x11(env, libs, &found).is_ok() {
            return Ok(());
        }
        return Err(Problem::MissingLibs(missing));
    }
    check_x11(env, libs, &found)
}

/// The X11 (or Xwayland) part of [`check`]: a `DISPLAY`, every `required`
/// library and one of the `gl` group.
fn check_x11(
    env: &Environment,
    libs: &[RuntimeLib],
    found: &impl Fn(&str) -> bool,
) -> Result<(), Problem> {
    if !is_set(env.display.as_ref()) {
        return Err(if is_set(env.wayland_display.as_ref()) {
            Problem::NoXWayland
        } else {
            Problem::NoDisplay
        });
    }
    let gl_found = libs
        .iter()
        .any(|lib| lib.role == Role::Gl && found(&lib.soname));
    let missing: Vec<RuntimeLib> = libs
        .iter()
        .filter(|lib| match lib.role {
            Role::Required => !found(&lib.soname),
            Role::Gl => !gl_found,
            Role::Wayland | Role::Optional | Role::Unused | Role::Linked => false,
        })
        .cloned()
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(Problem::MissingLibs(missing))
    }
}

/// Whether the dynamic linker cache bytes name `soname` as a whole entry
/// (preceded by NUL or `/`, followed by NUL).
#[must_use]
pub fn cache_contains_soname(cache: &[u8], soname: &str) -> bool {
    let name = soname.as_bytes();
    if name.is_empty() {
        return false;
    }
    cache.windows(name.len()).enumerate().any(|(at, window)| {
        window == name
            && (at == 0 || matches!(cache[at - 1], 0 | b'/'))
            && cache.get(at + name.len()) == Some(&0)
    })
}

/// Whether `soname` is installed: in the linker cache, in a directory of
/// `LD_LIBRARY_PATH` or in one of [`LIBRARY_DIRS`].
fn library_installed(cache: &[u8], ld_library_path: Option<&OsStr>, soname: &str) -> bool {
    cache_contains_soname(cache, soname)
        || ld_library_path
            .into_iter()
            .flat_map(std::env::split_paths)
            .chain(LIBRARY_DIRS.iter().map(Into::into))
            .any(|dir| dir.is_absolute() && dir.join(soname).exists())
}

/// Runs the preflight against the real environment and file system.
/// Always succeeds off Linux.
///
/// # Errors
///
/// The [`Problem`] found by [`check`].
pub fn run(skip: bool, backend: Backend) -> Result<(), Problem> {
    if !cfg!(target_os = "linux") {
        return Ok(());
    }
    let env = Environment {
        display: std::env::var_os("DISPLAY"),
        wayland_display: std::env::var_os("WAYLAND_DISPLAY"),
        skip,
    };
    // A broken list is caught by the tests; never block startup on it.
    let Ok(libs) = parse_runtime_libs(RUNTIME_LIBS) else {
        return Ok(());
    };
    let cache = std::fs::read("/etc/ld.so.cache").unwrap_or_default();
    let ld_library_path = std::env::var_os("LD_LIBRARY_PATH");
    check(&env, backend, &libs, |soname| {
        library_installed(&cache, ld_library_path.as_deref(), soname)
    })
}

/// Runs the Windows preflight: the version check, then [`choose_gpu`]
/// over real D3D11 devices. `skip` returns the choice from the flag
/// without probing.
///
/// # Errors
///
/// The [`Problem`] found by [`check_windows_version`] or [`choose_gpu`].
#[cfg(windows)]
pub fn run_windows(
    skip: bool,
    gpu: crate::shell::options::GpuMode,
) -> Result<GpuChoice, Problem> {
    use draw_gfx::gpu::d3d11::{D3d11Gpu, D3d11Options};
    use draw_sys::win32::Win32Platform;

    let force_warp = gpu == crate::shell::options::GpuMode::Warp;
    if skip {
        return Ok(if force_warp {
            GpuChoice::Warp
        } else {
            GpuChoice::Hardware
        });
    }
    let (major, minor, build) = Win32Platform::os_version();
    check_windows_version(WindowsVersion {
        major,
        minor,
        build,
    })?;
    choose_gpu(force_warp, |choice| {
        D3d11Gpu::new(D3d11Options {
            warp: choice == GpuChoice::Warp,
            debug: false,
        })
        .map(drop)
        .map_err(|err| err.to_string())
    })
}

/// The file that describes a Flatpak sandbox; it exists only inside one.
pub const FLATPAK_INFO: &str = "/.flatpak-info";

/// The Flatpak's app id, for the fix the warning names.
const FLATPAK_APP_ID: &str = "io.github.UmBender.draw";

/// The `filesystems=` value of the `[Context]` section of a
/// `.flatpak-info` text, trimmed; empty when there is none.
#[must_use]
pub fn flatpak_filesystems(info: &str) -> &str {
    let mut in_context = false;
    for line in info.lines().map(str::trim) {
        if line.starts_with('[') {
            in_context = line == "[Context]";
        } else if in_context
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "filesystems"
        {
            return value.trim();
        }
    }
    ""
}

/// Whether `grants`, a `filesystems=` value, lets the sandbox write `dir`
/// (ADR-T206-1): a writable `host`, `home`, `~/<rel>`, absolute path or
/// `xdg-documents[/<rel>]` (with `documents` the documents folder) that
/// covers it. `!x` removals and other names are not grants.
#[must_use]
pub fn flatpak_grants(grants: &str, home: &Path, documents: &Path, dir: &Path) -> bool {
    grants
        .split(';')
        .map(str::trim)
        .filter(|grant| !grant.is_empty() && !grant.starts_with('!'))
        .filter_map(|grant| {
            let (name, mode) = match grant.rsplit_once(':') {
                Some((name, mode @ ("ro" | "rw" | "create"))) => (name, mode),
                _ => (grant, "rw"),
            };
            (mode != "ro").then_some(name)
        })
        .filter_map(|name| grant_path(name, home, documents))
        .any(|path| dir.starts_with(path))
}

/// The folder a writable grant `name` stands for, if it is one draw knows.
fn grant_path(name: &str, home: &Path, documents: &Path) -> Option<PathBuf> {
    let rest = |prefix: &str| {
        name.strip_prefix(prefix)
            .filter(|rest| rest.is_empty() || rest.starts_with('/'))
            .map(|rest| rest.trim_start_matches('/'))
    };
    match name {
        "host" => Some(PathBuf::from("/")),
        "home" => Some(home.to_path_buf()),
        _ if name.starts_with('/') => Some(PathBuf::from(name)),
        _ => rest("~")
            .map(|rel| home.join(rel))
            .or_else(|| rest("xdg-documents").map(|rel| documents.join(rel))),
    }
}

/// The startup warning for a files folder `dir` the sandbox cannot keep.
#[must_use]
pub fn files_warning(dir: &Path) -> String {
    format!(
        "saves and exports go to {}, which this Flatpak cannot write: they \
         would vanish when draw closes. Fix: flatpak override --user \
         --filesystem=home {FLATPAK_APP_ID}",
        dir.display()
    )
}

/// The warning to give at startup when draw runs in a Flatpak that cannot
/// keep its files; `None` outside a Flatpak, with the grant, or when
/// anything cannot be read. Never stops startup (ADR-T206-1).
#[must_use]
pub fn files_dir_warning() -> Option<String> {
    let info = std::fs::read_to_string(FLATPAK_INFO).ok()?;
    let dir = crate::shell::paths::files_dir()?;
    let home = crate::shell::paths::home_dir()?;
    let documents = dir.parent()?;
    let granted = flatpak_grants(flatpak_filesystems(&info), &home, documents, &dir);
    (!granted).then(|| files_warning(&dir))
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.reason)
    }
}

impl std::error::Error for ParseError {}

impl fmt::Display for Problem {
    /// One line naming what is missing and the packages to install.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hint = "(pass --skip-preflight to start anyway)";
        match self {
            Self::NoDisplay => write!(
                f,
                "no display: DISPLAY and WAYLAND_DISPLAY are unset; \
                 start draw from a graphical session {hint}"
            ),
            Self::NoXWayland => write!(
                f,
                "Wayland session without XWayland (DISPLAY is unset); install \
                 xorg-x11-server-Xwayland (Fedora/RHEL) or xwayland (Debian/Ubuntu) \
                 and enable it {hint}"
            ),
            Self::MissingLibs(libs) => {
                let pick = |role| {
                    libs.iter()
                        .filter(move |lib: &&RuntimeLib| lib.role == role)
                };
                let single = || libs.iter().filter(|lib| lib.role != Role::Gl);
                let mut names: Vec<String> = single().map(|lib| lib.soname.clone()).collect();
                let gl: Vec<&str> = pick(Role::Gl).map(|lib| lib.soname.as_str()).collect();
                if !gl.is_empty() {
                    names.push(gl.join(" or "));
                }
                // One GL loader is enough: suggest the first of the group.
                let wanted: Vec<&RuntimeLib> = single().chain(pick(Role::Gl).take(1)).collect();
                let packages = |of: fn(&RuntimeLib) -> &str| {
                    wanted
                        .iter()
                        .map(|lib| of(lib))
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                write!(
                    f,
                    "missing libraries {}; install `{}` (Fedora/RHEL) or `{}` \
                     (Debian/Ubuntu) {hint}",
                    names.join(", "),
                    packages(|lib| &lib.fedora),
                    packages(|lib| &lib.debian),
                )
            }
            Self::WindowsTooOld(version) => write!(
                f,
                "Windows {}.{}.{} is too old: draw needs Windows 10 1809 \
                 (build {MIN_WINDOWS_BUILD}) or later {hint}",
                version.major, version.minor, version.build
            ),
            Self::NoGpuDevice(error) => write!(
                f,
                "no Direct3D 11 device: neither the graphics card nor WARP \
                 works ({error}) {hint}"
            ),
        }
    }
}

impl std::error::Error for Problem {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::backend::Backend;
    use std::collections::BTreeSet;
    use std::ffi::OsString;

    const LIBS: &str = "\
# soname            role      fedora          debian
libX11.so.6          required  libX11          libx11-6
libXi.so.6           required  libXi           libxi6
libGL.so.1           gl        libglvnd-glx    libgl1
libEGL.so.1          gl        libglvnd-egl    libegl1

libwayland-client.so.0 wayland libwayland-client libwayland-client0
libxkbcommon.so.0    wayland   libxkbcommon    libxkbcommon0
libdecor-0.so.0      optional  libdecor        libdecor-0-0
libfoo.so.1          unused    foo             libfoo1
libc.so.6            linked    glibc           libc6
";

    fn libs() -> Vec<RuntimeLib> {
        parse_runtime_libs(LIBS).unwrap_or_default()
    }

    fn x11() -> Environment {
        Environment {
            display: Some(OsString::from(":0")),
            wayland_display: None,
            skip: false,
        }
    }

    fn all_found(_: &str) -> bool {
        true
    }

    #[test]
    fn parse_runtime_libs_reads_roles_and_packages() {
        // Arrange / Act
        let libs = parse_runtime_libs(LIBS);

        // Assert
        let libs = libs.unwrap_or_default();
        assert_eq!(libs.len(), 9);
        assert_eq!(
            libs[0],
            RuntimeLib {
                soname: "libX11.so.6".to_owned(),
                role: Role::Required,
                fedora: "libX11".to_owned(),
                debian: "libx11-6".to_owned(),
            }
        );
        assert_eq!(libs[2].role, Role::Gl);
        assert_eq!(libs[7].role, Role::Unused);
        assert_eq!(libs[8].role, Role::Linked);
    }

    #[test]
    fn parse_runtime_libs_rejects_bad_lines() {
        // Arrange
        let cases = [
            "libX11.so.6 required libX11",
            "libX11.so.6 sometimes libX11 libx11-6",
            "X11.so.6 required libX11 libx11-6",
            "libX11.so.6 required libX11 libx11-6 extra",
        ];

        for text in cases {
            // Act
            let parsed = parse_runtime_libs(text);

            // Assert
            assert_eq!(parsed.map_err(|err| err.line), Err(1), "{text}");
        }
    }

    #[test]
    fn embedded_runtime_libs_parse() {
        // Arrange / Act
        let libs = parse_runtime_libs(RUNTIME_LIBS);

        // Assert
        let libs = libs.unwrap_or_default();
        for soname in ["libX11.so.6", "libXi.so.6", "libxkbcommon.so.0"] {
            assert!(
                libs.iter()
                    .any(|lib| lib.soname == soname && lib.role == Role::Required),
                "{soname}"
            );
        }
        for soname in ["libGL.so.1", "libEGL.so.1"] {
            assert!(
                libs.iter()
                    .any(|lib| lib.soname == soname && lib.role == Role::Gl),
                "{soname}"
            );
        }
    }

    #[test]
    fn check_no_display_reports_no_display() {
        // Arrange
        let env = Environment {
            display: None,
            wayland_display: Some(OsString::new()),
            skip: false,
        };

        // Act
        let result = check(&env, Backend::X11, &libs(), all_found);

        // Assert
        assert_eq!(result, Err(Problem::NoDisplay));
    }

    #[test]
    fn check_wayland_without_display_reports_xwayland() {
        // Arrange
        let env = Environment {
            display: None,
            wayland_display: Some(OsString::from("wayland-0")),
            skip: false,
        };

        // Act
        let result = check(&env, Backend::X11, &libs(), all_found);

        // Assert
        assert_eq!(result, Err(Problem::NoXWayland));
    }

    #[test]
    fn check_x11_display_with_all_libs_is_ok() {
        // Arrange
        let mut env = x11();
        env.wayland_display = Some(OsString::from("wayland-0"));

        // Act
        let result = check(&env, Backend::X11, &libs(), all_found);

        // Assert
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn check_missing_required_lib_names_its_packages() {
        // Arrange
        let found = |soname: &str| soname != "libXi.so.6";

        // Act
        let result = check(&x11(), Backend::X11, &libs(), found);

        // Assert
        let Err(Problem::MissingLibs(missing)) = result else {
            panic!("expected missing libraries, got {result:?}");
        };
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].soname, "libXi.so.6");
        let message = Problem::MissingLibs(missing).to_string();
        assert!(message.contains("libXi.so.6"), "{message}");
        assert!(message.contains("libXi"), "{message}");
        assert!(message.contains("libxi6"), "{message}");
    }

    #[test]
    fn check_one_gl_lib_is_enough() {
        // Arrange
        let found = |soname: &str| soname != "libGL.so.1";

        // Act
        let result = check(&x11(), Backend::X11, &libs(), found);

        // Assert
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn check_no_gl_lib_names_both() {
        // Arrange
        let found = |soname: &str| !matches!(soname, "libGL.so.1" | "libEGL.so.1");

        // Act
        let result = check(&x11(), Backend::X11, &libs(), found);

        // Assert
        let Err(Problem::MissingLibs(missing)) = result else {
            panic!("expected missing libraries, got {result:?}");
        };
        let names: Vec<&str> = missing.iter().map(|lib| lib.soname.as_str()).collect();
        assert_eq!(names, ["libGL.so.1", "libEGL.so.1"]);
    }

    #[test]
    fn check_unused_libs_are_not_needed() {
        // Arrange
        let found = |soname: &str| !matches!(soname, "libfoo.so.1" | "libc.so.6");

        // Act
        let result = check(&x11(), Backend::X11, &libs(), found);

        // Assert
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn check_skip_flag_skips_everything() {
        // Arrange
        let env = Environment {
            display: None,
            wayland_display: None,
            skip: true,
        };

        // Act
        let result = check(&env, Backend::X11, &libs(), |_| false);

        // Assert
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn cache_contains_soname_matches_whole_names_only() {
        // Arrange
        let cache = b"glibc-ld.so.cache1.1\0libEGL.so.1\0/usr/lib64/libX11.so.6\0libXi.so.6.1\0";

        // Act / Assert
        assert!(cache_contains_soname(cache, "libEGL.so.1"));
        assert!(cache_contains_soname(cache, "libX11.so.6"));
        assert!(!cache_contains_soname(cache, "libGL.so.1"));
        assert!(!cache_contains_soname(cache, "libXi.so.6"));
        assert!(!cache_contains_soname(cache, ""));
    }

    #[test]
    fn problem_message_is_one_line() {
        // Arrange
        let problems = [
            Problem::NoDisplay,
            Problem::NoXWayland,
            Problem::MissingLibs(libs().into_iter().take(4).collect()),
        ];

        for problem in problems {
            // Act
            let message = problem.to_string();

            // Assert
            assert_ne!(message.len(), 0);
            assert!(!message.contains('\n'), "{message}");
        }
    }

    fn wayland() -> Environment {
        Environment {
            display: None,
            wayland_display: Some(OsString::from("wayland-0")),
            skip: false,
        }
    }

    #[test]
    fn parse_runtime_libs_reads_wayland_and_optional_roles() {
        // Arrange / Act
        let libs = libs();

        // Assert
        assert_eq!(libs[4].role, Role::Wayland);
        assert_eq!(libs[5].role, Role::Wayland);
        assert_eq!(libs[6].role, Role::Optional);
    }

    #[test]
    fn check_wayland_backend_without_display_is_ok() {
        // Arrange / Act
        let result = check(&wayland(), Backend::Wayland, &libs(), all_found);

        // Assert
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn check_wayland_backend_ignores_x11_libs() {
        // Arrange
        let found = |soname: &str| {
            !matches!(
                soname,
                "libX11.so.6" | "libXi.so.6" | "libGL.so.1" | "libEGL.so.1"
            )
        };

        // Act
        let result = check(&wayland(), Backend::Wayland, &libs(), found);

        // Assert
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn check_wayland_backend_missing_lib_names_its_packages() {
        // Arrange: no Xwayland to fall back to
        let found = |soname: &str| soname != "libwayland-client.so.0";

        // Act
        let result = check(&wayland(), Backend::Wayland, &libs(), found);

        // Assert
        let Err(Problem::MissingLibs(missing)) = result else {
            panic!("expected missing libraries, got {result:?}");
        };
        let names: Vec<&str> = missing.iter().map(|lib| lib.soname.as_str()).collect();
        assert_eq!(names, ["libwayland-client.so.0"]);
        let message = Problem::MissingLibs(missing).to_string();
        assert!(message.contains("libwayland-client.so.0"), "{message}");
        assert!(message.contains("`libwayland-client`"), "{message}");
        assert!(message.contains("`libwayland-client0`"), "{message}");
    }

    #[test]
    fn check_wayland_backend_without_wayland_libs_falls_back_to_xwayland() {
        // Arrange
        let mut env = wayland();
        env.display = Some(OsString::from(":0"));
        let found = |soname: &str| soname != "libwayland-client.so.0";

        // Act
        let result = check(&env, Backend::Wayland, &libs(), found);

        // Assert: miniquad falls back to X11, which has everything
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn check_wayland_backend_missing_both_names_wayland_libs() {
        // Arrange
        let mut env = wayland();
        env.display = Some(OsString::from(":0"));
        let found = |soname: &str| !matches!(soname, "libwayland-egl.so.1" | "libXi.so.6");
        let libs = parse_runtime_libs(&format!(
            "{LIBS}libwayland-egl.so.1 wayland libwayland-egl libwayland-egl1\n"
        ))
        .unwrap_or_default();

        // Act
        let result = check(&env, Backend::Wayland, &libs, found);

        // Assert: the Wayland libraries are the ones to install
        let Err(Problem::MissingLibs(missing)) = result else {
            panic!("expected missing libraries, got {result:?}");
        };
        let names: Vec<&str> = missing.iter().map(|lib| lib.soname.as_str()).collect();
        assert_eq!(names, ["libwayland-egl.so.1"]);
    }

    #[test]
    fn check_wayland_backend_without_wayland_session_checks_x11() {
        // Arrange
        let found = |soname: &str| soname != "libXi.so.6";

        // Act
        let on_x11 = check(&x11(), Backend::Wayland, &libs(), found);
        let nowhere = check(
            &Environment::default(),
            Backend::Wayland,
            &libs(),
            all_found,
        );

        // Assert
        let Err(Problem::MissingLibs(missing)) = on_x11 else {
            panic!("expected missing libraries, got {on_x11:?}");
        };
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].soname, "libXi.so.6");
        assert_eq!(nowhere, Err(Problem::NoDisplay));
    }

    #[test]
    fn check_x11_backend_ignores_wayland_libs() {
        // Arrange
        let found = |soname: &str| soname != "libwayland-client.so.0";

        // Act
        let result = check(&x11(), Backend::X11, &libs(), found);

        // Assert
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn check_optional_libs_are_not_needed() {
        // Arrange
        let found = |soname: &str| soname != "libdecor-0.so.0";

        // Act
        let on_x11 = check(&x11(), Backend::X11, &libs(), found);
        let on_wayland = check(&wayland(), Backend::Wayland, &libs(), found);

        // Assert
        assert_eq!(on_x11, Ok(()));
        assert_eq!(on_wayland, Ok(()));
    }

    #[test]
    fn embedded_runtime_libs_list_wayland_libs() {
        // Arrange / Act
        let libs = parse_runtime_libs(RUNTIME_LIBS).unwrap_or_default();
        let has = |soname: &str, role: Role| {
            libs.iter()
                .any(|lib| lib.soname == soname && lib.role == role)
        };

        // Assert
        for soname in [
            "libwayland-client.so.0",
            "libwayland-egl.so.1",
            "libxkbcommon.so.0",
            "libEGL.so.1",
        ] {
            assert!(has(soname, Role::Wayland), "{soname}");
        }
        assert!(has("libxkbcommon.so.0", Role::Required));
        assert!(has("libEGL.so.1", Role::Gl));
        assert!(!libs.iter().any(|lib| lib.role == Role::Unused));
    }

    /// Values of the `[name]` TOML table: `key = "a, b"` gives `a`, `b`
    /// for `key`, and a table of `pkg = "*"` lines gives each `pkg`.
    fn toml_names(text: &str, table: &str, key: Option<&str>) -> BTreeSet<String> {
        let header = format!("[{table}]");
        let lines = text
            .lines()
            .skip_while(|line| line.trim() != header)
            .skip(1)
            .take_while(|line| !line.trim_start().starts_with('['))
            .map(str::trim);
        match key {
            Some(key) => lines
                .filter_map(|line| line.strip_prefix(key)?.trim().strip_prefix('='))
                .flat_map(|value| value.trim().trim_matches('"').split(','))
                .map(|name| name.trim().to_owned())
                .filter(|name| !name.is_empty())
                .collect(),
            None => lines
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
                .filter_map(|line| line.split('=').next())
                .map(|name| name.trim().to_owned())
                .collect(),
        }
    }

    #[test]
    fn package_metadata_recommends_wayland_libs() {
        // Arrange
        let cargo = include_str!("../../Cargo.toml");
        let libs = parse_runtime_libs(RUNTIME_LIBS).unwrap_or_default();
        let expected = |pick: fn(&RuntimeLib) -> &str| {
            let depends: BTreeSet<&str> = libs
                .iter()
                .filter(|lib| matches!(lib.role, Role::Required | Role::Gl))
                .map(pick)
                .collect();
            libs.iter()
                .filter(|lib| matches!(lib.role, Role::Wayland | Role::Optional))
                .map(pick)
                .filter(|name| !depends.contains(name))
                .map(str::to_owned)
                .collect::<BTreeSet<String>>()
        };

        // Act
        let deb = toml_names(cargo, "package.metadata.deb", Some("recommends"));
        let rpm = toml_names(cargo, "package.metadata.generate-rpm.recommends", None);

        // Assert
        assert_eq!(deb, expected(|lib| &lib.debian));
        assert_eq!(rpm, expected(|lib| &lib.fedora));
        assert!(deb.contains("libwayland-client0"), "{deb:?}");
        assert!(rpm.contains("libwayland-client"), "{rpm:?}");
    }

    #[test]
    fn flatpak_manifest_allows_wayland_and_x11() {
        // Arrange
        let manifest = include_str!("../../packaging/flatpak/io.github.UmBender.draw.yml");

        // Act
        let args: Vec<&str> = manifest
            .lines()
            .filter_map(|line| line.trim().strip_prefix("- --socket="))
            .collect();

        // Assert
        assert!(args.contains(&"wayland"), "{args:?}");
        assert!(args.contains(&"x11"), "{args:?}");
        assert!(!args.contains(&"fallback-x11"), "{args:?}");
    }

    fn windows(major: u32, minor: u32, build: u32) -> WindowsVersion {
        WindowsVersion {
            major,
            minor,
            build,
        }
    }

    #[test]
    fn windows_preflight_needs_1809() {
        // Arrange
        let old = [
            windows(10, 0, 17134),
            windows(10, 0, 0),
            windows(6, 3, 9600),
        ];

        // Act / Assert
        assert_eq!(MIN_WINDOWS_BUILD, 17763);
        for version in old {
            let problem = check_windows_version(version);
            assert_eq!(problem, Err(Problem::WindowsTooOld(version)));
            let text = problem.err().map(|problem| problem.to_string());
            assert!(text.is_some_and(|text| !text.is_empty()));
        }
    }

    #[test]
    fn windows_preflight_accepts_1809_and_later() {
        // Arrange
        let supported = [
            windows(10, 0, 17763),
            windows(10, 0, 19045),
            windows(10, 0, 22631),
            windows(11, 0, 0),
        ];

        // Act / Assert
        for version in supported {
            assert_eq!(check_windows_version(version), Ok(()), "{version:?}");
        }
    }

    #[test]
    fn windows_preflight_falls_back_to_warp() {
        // Arrange
        let mut tried = Vec::new();

        // Act
        let choice = choose_gpu(false, |gpu| {
            tried.push(gpu);
            match gpu {
                GpuChoice::Hardware => Err("no adapter".to_owned()),
                GpuChoice::Warp => Ok(()),
            }
        });

        // Assert
        assert_eq!(choice, Ok(GpuChoice::Warp));
        assert_eq!(tried, vec![GpuChoice::Hardware, GpuChoice::Warp]);
    }

    #[test]
    fn windows_preflight_prefers_hardware() {
        // Arrange
        let mut tried = Vec::new();

        // Act
        let choice = choose_gpu(false, |gpu| {
            tried.push(gpu);
            Ok(())
        });

        // Assert
        assert_eq!(choice, Ok(GpuChoice::Hardware));
        assert_eq!(tried, vec![GpuChoice::Hardware]);
    }

    #[test]
    fn windows_preflight_forced_warp_skips_hardware() {
        // Arrange
        let mut tried = Vec::new();

        // Act
        let choice = choose_gpu(true, |gpu| {
            tried.push(gpu);
            Ok(())
        });

        // Assert
        assert_eq!(choice, Ok(GpuChoice::Warp));
        assert_eq!(tried, vec![GpuChoice::Warp]);
    }

    #[test]
    fn windows_preflight_fails_when_no_device_works() {
        // Arrange / Act
        let choice = choose_gpu(false, |gpu| Err(format!("{gpu:?} failed")));
        let forced = choose_gpu(true, |_| Err("warp failed".to_owned()));

        // Assert: the last error is kept, with a readable message.
        assert_eq!(choice, Err(Problem::NoGpuDevice("Warp failed".to_owned())));
        assert_eq!(forced, Err(Problem::NoGpuDevice("warp failed".to_owned())));
        let text = choice.err().map(|problem| problem.to_string());
        assert!(text.is_some_and(|text| text.contains("Warp failed")));
    }

    const FLATPAK_INFO_TEXT: &str = "[Application]\nname=io.github.UmBender.draw\n\n\
        [Context]\nshared=ipc;\nsockets=wayland;x11;\nfilesystems=home;\n\n\
        [Environment]\nfilesystems=/not/this;\n";

    #[test]
    fn flatpak_filesystems_reads_the_context_key() {
        // Act, Assert
        assert_eq!(flatpak_filesystems(FLATPAK_INFO_TEXT), "home;");
        assert_eq!(
            flatpak_filesystems("[Context]\nsockets=x11;\n[Instance]\n"),
            ""
        );
        assert_eq!(flatpak_filesystems(""), "");
        assert_eq!(
            flatpak_filesystems("[Context]\n  filesystems = xdg-documents ; \n"),
            "xdg-documents ;"
        );
    }

    #[test]
    fn flatpak_grants_cover_the_files_folder() {
        // Arrange
        let home = Path::new("/home/u");
        let documents = Path::new("/home/u/Documentos");
        let dir = Path::new("/home/u/Documentos/draw");

        // Act, Assert
        for grants in [
            "home;",
            "host;",
            "home:rw;",
            "xdg-documents;",
            "xdg-documents/draw:create;",
            "~/Documentos;",
            "~/Documentos/draw;",
            "/home/u;",
            "!home;xdg-documents;",
            "x11;home",
        ] {
            assert!(flatpak_grants(grants, home, documents, dir), "{grants}");
        }
    }

    #[test]
    fn flatpak_grants_ignore_read_only_and_negations() {
        // Arrange
        let home = Path::new("/home/u");
        let documents = Path::new("/home/u/Documentos");
        let dir = Path::new("/home/u/Documentos/draw");

        // Act, Assert
        for grants in [
            "",
            ";;",
            "home:ro;",
            "!home;",
            "xdg-pictures;",
            "xdg-documents/other;",
            "~/Documentos/drawing;",
            "~/other;",
            "/home/u/Doc;",
            "xdg-download;~/Downloads;",
            "host-os;",
        ] {
            assert!(!flatpak_grants(grants, home, documents, dir), "{grants}");
        }
    }

    proptest::proptest! {
        #[test]
        fn flatpak_grants_fuzz(grants in "(home|host|xdg-documents|~|/|!|:ro|:rw|:create|;|[a-z/])*") {
            // Never panics; a grant that covers the folder keeps it covered.
            let home = Path::new("/home/u");
            let documents = Path::new("/home/u/Documents");
            let dir = Path::new("/home/u/Documents/draw");
            let alone = flatpak_grants(&grants, home, documents, dir);
            let with_home = flatpak_grants(&format!("{grants};home"), home, documents, dir);
            proptest::prop_assert!(with_home);
            if alone {
                let more = format!("{grants};xdg-pictures");
                proptest::prop_assert!(flatpak_grants(&more, home, documents, dir));
            }
        }
    }

    #[test]
    fn files_warning_names_the_folder_and_the_fix() {
        // Act
        let line = files_warning(Path::new("/home/u/Documentos/draw"));

        // Assert
        assert!(line.contains("/home/u/Documentos/draw"), "{line}");
        assert!(
            line.contains("flatpak override --user --filesystem=home io.github.UmBender.draw"),
            "{line}"
        );
    }

    #[test]
    fn files_dir_warning_outside_a_flatpak_is_none() {
        // Arrange: the tests never run inside a Flatpak.
        assert!(!Path::new(FLATPAK_INFO).exists());

        // Act, Assert
        assert_eq!(files_dir_warning(), None);
    }

    #[test]
    fn flatpak_manifest_can_write_saves_and_exports_to_home() {
        // Arrange: saves and exports go to `$HOME` (paths::files_dir); without
        // this permission the sandbox's `$HOME` is ephemeral and files vanish.
        let manifest = include_str!("../../packaging/flatpak/io.github.UmBender.draw.yml");

        // Act
        let args: Vec<&str> = manifest
            .lines()
            .filter_map(|line| line.trim().strip_prefix("- --filesystem="))
            .collect();

        // Assert
        assert!(args.contains(&"home"), "{args:?}");
    }
}
