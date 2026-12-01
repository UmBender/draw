//! Where draw keeps its state and its files, answered once per OS
//! (ADR-T187-5). No other source reads `HOME` or `XDG_STATE_HOME`.
//!
//! | Folder | Linux | Windows |
//! |--------|-------|---------|
//! | [`state_dir`]: autosave, snapshots, diagnostics, crash log | `$XDG_STATE_HOME/draw`, else `$HOME/.local/state/draw` | `%LOCALAPPDATA%\draw` |
//! | [`files_dir`]: saves, PNG and SVG exports | `$HOME` | `Documents\draw` |

#[cfg(target_os = "linux")]
use std::ffi::OsStr;
use std::path::PathBuf;

/// Why [`files_dir`] has no answer, for the save's log line.
#[cfg(target_os = "linux")]
pub const NO_FILES_DIR: &str = "HOME is not set";

/// Why [`files_dir`] has no answer, for the save's log line.
#[cfg(not(target_os = "linux"))]
pub const NO_FILES_DIR: &str = "the Documents folder is not known";

/// draw's state directory: the autosave, the snapshots, the diagnostics
/// log and dumps, and the crash log. `None` when the system gives no
/// place. Nothing is created.
#[must_use]
pub fn state_dir() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        linux_state_dir(
            std::env::var_os("XDG_STATE_HOME").as_deref(),
            std::env::var_os("HOME").as_deref(),
        )
    }
    #[cfg(windows)]
    {
        draw_sys::win32::folders::local_app_data().map(|dir| dir.join("draw"))
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

/// The directory of new saves and of PNG and SVG exports. On Windows it
/// is created when missing. `None` when the system gives no place.
#[must_use]
pub fn files_dir() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        linux_files_dir(std::env::var_os("HOME").as_deref())
    }
    #[cfg(windows)]
    {
        let dir = draw_sys::win32::folders::documents()?.join("draw");
        std::fs::create_dir_all(&dir).ok()?;
        Some(dir)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

/// The Linux state directory (ADR-T47-1): `xdg_state_home/draw` when that
/// is an absolute path, else `home/.local/state/draw`; `None` without an
/// absolute home either.
#[cfg(target_os = "linux")]
#[must_use]
pub fn linux_state_dir(xdg_state_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    fn absolute(dir: Option<&OsStr>) -> Option<&std::path::Path> {
        dir.map(std::path::Path::new)
            .filter(|dir| dir.is_absolute())
    }
    absolute(xdg_state_home)
        .map(std::path::Path::to_path_buf)
        .or_else(|| absolute(home).map(|home| home.join(".local/state")))
        .map(|state| state.join("draw"))
}

/// The Linux files directory: `home` when it is set and not empty.
#[cfg(target_os = "linux")]
#[must_use]
pub fn linux_files_dir(home: Option<&OsStr>) -> Option<PathBuf> {
    home.filter(|home| !home.is_empty()).map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "linux")]
    use std::ffi::OsStr;
    use std::path::Path;

    #[test]
    #[cfg(target_os = "linux")]
    fn linux_state_dir_follows_xdg_state_home_then_home() {
        // Arrange
        let home = Some(OsStr::new("/home/u"));
        let fallback = Some(PathBuf::from("/home/u/.local/state/draw"));

        // Act, Assert: an absolute XDG_STATE_HOME wins.
        assert_eq!(
            linux_state_dir(Some(OsStr::new("/state")), home),
            Some(PathBuf::from("/state/draw"))
        );
        // Unset, empty or relative: the home's `.local/state`.
        for xdg in [None, Some(OsStr::new("")), Some(OsStr::new("rel"))] {
            assert_eq!(linux_state_dir(xdg, home), fallback, "{xdg:?}");
        }
        // No absolute home either: nowhere.
        assert_eq!(linux_state_dir(None, None), None);
        assert_eq!(linux_state_dir(None, Some(OsStr::new(""))), None);
        assert_eq!(
            linux_state_dir(Some(OsStr::new("rel")), Some(OsStr::new("rel"))),
            None
        );
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn linux_files_dir_is_home() {
        // Arrange, Act, Assert
        assert_eq!(
            linux_files_dir(Some(OsStr::new("/home/me"))),
            Some(PathBuf::from("/home/me"))
        );
        assert_eq!(
            linux_files_dir(Some(OsStr::new("rel"))),
            Some(PathBuf::from("rel"))
        );
        assert_eq!(linux_files_dir(Some(OsStr::new(""))), None);
        assert_eq!(linux_files_dir(None), None);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn linux_dirs_read_the_environment() {
        // Arrange
        let xdg = std::env::var_os("XDG_STATE_HOME");
        let home = std::env::var_os("HOME");

        // Act, Assert
        assert_eq!(
            state_dir(),
            linux_state_dir(xdg.as_deref(), home.as_deref())
        );
        assert_eq!(files_dir(), linux_files_dir(home.as_deref()));
    }

    #[test]
    #[cfg(windows)]
    fn windows_dirs_come_from_known_folders() {
        // Arrange
        let Some(local) = draw_sys::win32::folders::local_app_data() else {
            panic!("no LocalAppData known folder");
        };
        let Some(documents) = draw_sys::win32::folders::documents() else {
            panic!("no Documents known folder");
        };

        // Act
        let state = state_dir();
        let files = files_dir();

        // Assert
        assert_eq!(state, Some(local.join("draw")));
        assert_eq!(files, Some(documents.join("draw")));
        assert!(documents.join("draw").is_dir());
    }

    /// The source files of the workspace, `src/` and `crates/*/src/`.
    fn sources(root: &Path) -> Vec<PathBuf> {
        let mut dirs = vec![root.join("src")];
        if let Ok(crates) = std::fs::read_dir(root.join("crates")) {
            dirs.extend(crates.filter_map(Result::ok).map(|e| e.path().join("src")));
        }
        let mut files = Vec::new();
        while let Some(dir) = dirs.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for path in entries.filter_map(Result::ok).map(|e| e.path()) {
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    files.push(path);
                }
            }
        }
        files
    }

    #[test]
    fn home_and_xdg_are_read_only_in_paths() {
        // Arrange
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let this = root.join("src").join("shell").join("paths.rs");
        let names = [
            concat!("\"", "HOME", "\""),
            concat!("\"", "XDG_STATE_HOME", "\""),
        ];

        // Act
        let mut readers = Vec::new();
        let files = sources(root);
        for file in files.iter().filter(|file| **file != this) {
            let text = std::fs::read_to_string(file).unwrap_or_default();
            for (number, line) in text.lines().enumerate() {
                if names.iter().any(|name| line.contains(name)) {
                    readers.push(format!(
                        "{}:{}: {}",
                        file.display(),
                        number + 1,
                        line.trim()
                    ));
                }
            }
        }

        // Assert
        assert!(files.len() > 50, "{} files", files.len());
        assert!(
            readers.is_empty(),
            "only shell::paths reads HOME and XDG_STATE_HOME (ADR-T187-5):\n{}",
            readers.join("\n")
        );
    }
}
