//! Where draw keeps its state and its files, answered once per OS
//! (ADR-T187-5). No other source reads `HOME` or `XDG_STATE_HOME`.
//!
//! | Folder | Linux | Windows |
//! |--------|-------|---------|
//! | [`state_dir`]: autosave, snapshots, diagnostics, crash log | `$XDG_STATE_HOME/draw`, else `$HOME/.local/state/draw` | `%LOCALAPPDATA%\draw` |
//! | [`files_dir`]: saves, PNG and SVG exports | `<XDG_DOCUMENTS_DIR>/draw`, else `$HOME/Documents/draw` (ADR-T205-1) | `Documents\draw` |

#[cfg(target_os = "linux")]
use std::ffi::OsStr;
use std::path::PathBuf;
#[cfg(target_os = "android")]
use std::sync::OnceLock;

use draw_sys::android::storage::AndroidPaths;

/// Why [`files_dir`] has no answer, for the save's log line.
#[cfg(target_os = "linux")]
pub const NO_FILES_DIR: &str = "HOME is not set";

/// Why [`files_dir`] has no answer, for the save's log line.
#[cfg(not(target_os = "linux"))]
pub const NO_FILES_DIR: &str = "the Documents folder is not known";

/// The folders of draw on Android (ADR-T240-1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidDirs {
    /// What [`files_dir`] answers.
    pub files: PathBuf,
    /// What [`state_dir`] answers.
    pub state: PathBuf,
}

/// The folders for the activity's `paths`. Nothing is created.
#[must_use]
pub fn android_dirs(paths: &AndroidPaths) -> AndroidDirs {
    AndroidDirs {
        files: paths.documents_dir(),
        state: paths.autosave_dir(),
    }
}

/// The folders of this run, set once by `run_android`.
#[cfg(target_os = "android")]
static ANDROID_DIRS: OnceLock<AndroidDirs> = OnceLock::new();

/// Sets what [`files_dir`] and [`state_dir`] answer on Android. The first
/// call wins; call it before anything asks.
#[cfg(target_os = "android")]
pub fn set_android_dirs(dirs: AndroidDirs) {
    // A second call finds the folders already set.
    let _ = ANDROID_DIRS.set(dirs);
}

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
    #[cfg(target_os = "android")]
    {
        ANDROID_DIRS.get().map(|dirs| dirs.state.clone())
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "android")))]
    {
        None
    }
}

/// The home directory: `HOME` when set and not empty. `None` elsewhere,
/// and off Linux (ADR-T206-1).
#[must_use]
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map(PathBuf::from)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// The directory of new saves and of PNG and SVG exports, created when
/// missing. `None` when the system gives no place.
#[must_use]
pub fn files_dir() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let home = std::env::var_os("HOME");
        let user_dirs = linux_user_dirs_file(
            std::env::var_os("XDG_CONFIG_HOME").as_deref(),
            home.as_deref(),
        )
        .and_then(|file| std::fs::read_to_string(file).ok());
        let dir = linux_files_dir(home.as_deref(), user_dirs.as_deref())?;
        // A failure shows later as the write's own I/O error (ADR-T205-1).
        let _ = std::fs::create_dir_all(&dir);
        Some(dir)
    }
    #[cfg(windows)]
    {
        let dir = draw_sys::win32::folders::documents()?.join("draw");
        std::fs::create_dir_all(&dir).ok()?;
        Some(dir)
    }
    #[cfg(target_os = "android")]
    {
        let dir = ANDROID_DIRS.get()?.files.clone();
        // As on Linux, a failure shows later as the write's own error.
        let _ = std::fs::create_dir_all(&dir);
        Some(dir)
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "android")))]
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

/// The Linux files directory (ADR-T205-1): `<documents>/draw`, where
/// `<documents>` is the documents folder `user_dirs` (the text of
/// `user-dirs.dirs`) names, else `home/Documents`. `None` without a home.
/// Nothing is created.
#[cfg(target_os = "linux")]
#[must_use]
pub fn linux_files_dir(home: Option<&OsStr>, user_dirs: Option<&str>) -> Option<PathBuf> {
    let home = std::path::Path::new(home.filter(|home| !home.is_empty())?);
    let documents = user_dirs
        .and_then(|text| user_dirs_documents(text, home))
        .unwrap_or_else(|| home.join("Documents"));
    Some(documents.join("draw"))
}

/// Where `user-dirs.dirs` is: in `xdg_config_home` when that is an absolute
/// path, else in `home/.config`; `None` without an absolute home either.
#[cfg(target_os = "linux")]
#[must_use]
pub fn linux_user_dirs_file(
    xdg_config_home: Option<&OsStr>,
    home: Option<&OsStr>,
) -> Option<PathBuf> {
    fn absolute(dir: Option<&OsStr>) -> Option<&std::path::Path> {
        dir.map(std::path::Path::new)
            .filter(|dir| dir.is_absolute())
    }
    absolute(xdg_config_home)
        .map(std::path::Path::to_path_buf)
        .or_else(|| absolute(home).map(|home| home.join(".config")))
        .map(|config| config.join("user-dirs.dirs"))
}

/// The documents folder that `text`, a `user-dirs.dirs` file, names in its
/// last `XDG_DOCUMENTS_DIR="…"` line: `"$HOME/<rel>"` joined to `home`, or
/// an absolute path. `None` when there is none, or it is relative, empty or
/// `$HOME` itself (xdg-user-dirs' way of disabling a folder).
#[cfg(target_os = "linux")]
#[must_use]
pub fn user_dirs_documents(text: &str, home: &std::path::Path) -> Option<PathBuf> {
    let value = text
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            (key.trim() == "XDG_DOCUMENTS_DIR").then_some(value.trim())
        })
        .next_back()?;
    let value = value.strip_prefix('"')?.strip_suffix('"')?;
    let dir = match value.strip_prefix("$HOME") {
        Some(rest) => {
            let rest = rest.strip_prefix('/')?.trim_start_matches('/');
            if rest.is_empty() {
                return None;
            }
            home.join(rest)
        }
        None => PathBuf::from(value),
    };
    dir.is_absolute().then_some(dir).filter(|dir| dir != home)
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

    /// A `user-dirs.dirs` as xdg-user-dirs writes it, localized.
    #[cfg(target_os = "linux")]
    const USER_DIRS: &str = "# written by xdg-user-dirs-update\n\
        XDG_DESKTOP_DIR=\"$HOME/Desktop\"\n\
        XDG_DOCUMENTS_DIR=\"$HOME/Documentos\"\n";

    #[test]
    #[cfg(target_os = "linux")]
    fn user_dirs_documents_parses_the_key() {
        // Arrange
        let home = Path::new("/home/u");

        // Act, Assert: `$HOME/…` is joined to the home.
        assert_eq!(
            user_dirs_documents(USER_DIRS, home),
            Some(PathBuf::from("/home/u/Documentos"))
        );
        // Absolute values, surrounding blanks and other keys around it.
        assert_eq!(
            user_dirs_documents(
                "XDG_MUSIC_DIR=\"$HOME/M\"\n  XDG_DOCUMENTS_DIR = \"/data/docs\"  \n",
                home
            ),
            Some(PathBuf::from("/data/docs"))
        );
        // The last line wins, as in a shell.
        assert_eq!(
            user_dirs_documents("XDG_DOCUMENTS_DIR=\"/a\"\nXDG_DOCUMENTS_DIR=\"/b\"\n", home),
            Some(PathBuf::from("/b"))
        );
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn user_dirs_documents_ignores_unusable_values() {
        // Arrange
        let home = Path::new("/home/u");
        let texts = [
            "",
            "# XDG_DOCUMENTS_DIR=\"/commented\"\n",
            "XDG_DOCUMENTS_DIR=\"$HOME\"\n",
            "XDG_DOCUMENTS_DIR=\"$HOME/\"\n",
            "XDG_DOCUMENTS_DIR=\"relative/docs\"\n",
            "XDG_DOCUMENTS_DIR=\"\"\n",
            "XDG_DOCUMENTS_DIR=\"/unterminated\n",
            "XDG_DOCUMENTS_DIRX=\"/other\"\n",
            "XDG_DESKTOP_DIR=\"/desk\"\n",
        ];

        // Act, Assert
        for text in texts {
            assert_eq!(user_dirs_documents(text, home), None, "{text:?}");
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn linux_files_dir_is_documents_draw() {
        // Arrange
        let home = Some(OsStr::new("/home/u"));

        // Act, Assert
        assert_eq!(
            linux_files_dir(home, Some(USER_DIRS)),
            Some(PathBuf::from("/home/u/Documentos/draw"))
        );
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn linux_files_dir_falls_back_to_home_documents() {
        // Arrange
        let home = Some(OsStr::new("/home/u"));
        let fallback = Some(PathBuf::from("/home/u/Documents/draw"));

        // Act, Assert: no file, or no usable key.
        assert_eq!(linux_files_dir(home, None), fallback);
        assert_eq!(
            linux_files_dir(home, Some("XDG_DOCUMENTS_DIR=\"$HOME\"\n")),
            fallback
        );
        // No home: nowhere, even with an absolute documents folder.
        for no_home in [None, Some(OsStr::new(""))] {
            assert_eq!(linux_files_dir(no_home, Some(USER_DIRS)), None);
            assert_eq!(
                linux_files_dir(no_home, Some("XDG_DOCUMENTS_DIR=\"/docs\"\n")),
                None
            );
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn linux_user_dirs_file_follows_xdg_config_home_then_home() {
        // Arrange
        let home = Some(OsStr::new("/home/u"));

        // Act, Assert
        assert_eq!(
            linux_user_dirs_file(Some(OsStr::new("/cfg")), home),
            Some(PathBuf::from("/cfg/user-dirs.dirs"))
        );
        for xdg in [None, Some(OsStr::new("")), Some(OsStr::new("rel"))] {
            assert_eq!(
                linux_user_dirs_file(xdg, home),
                Some(PathBuf::from("/home/u/.config/user-dirs.dirs")),
                "{xdg:?}"
            );
        }
        assert_eq!(linux_user_dirs_file(None, None), None);
    }

    #[cfg(target_os = "linux")]
    proptest::proptest! {
        #[test]
        fn user_dirs_documents_fuzz(text in "(XDG_DOCUMENTS_DIR|\\$HOME|[ =\"/#a-z\n])*") {
            // Never panics; any answer is absolute and not the home itself.
            let home = Path::new("/home/u");
            if let Some(dir) = user_dirs_documents(&text, home) {
                proptest::prop_assert!(dir.is_absolute(), "{dir:?}");
                proptest::prop_assert_ne!(dir.as_path(), home);
            }
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn files_dir_is_created_when_missing() {
        // Arrange: files_dir reads the real environment; only check that
        // its answer exists as a directory once asked for.

        // Act
        let dir = files_dir();

        // Assert
        if let Some(dir) = dir {
            assert!(dir.ends_with("draw"), "{dir:?}");
            assert!(dir.is_dir(), "{dir:?}");
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn home_dir_is_home_when_set_and_not_empty() {
        // Arrange
        let home = std::env::var_os("HOME").filter(|home| !home.is_empty());

        // Act, Assert
        assert_eq!(home_dir(), home.map(PathBuf::from));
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
        let user_dirs = linux_user_dirs_file(
            std::env::var_os("XDG_CONFIG_HOME").as_deref(),
            home.as_deref(),
        )
        .and_then(|file| std::fs::read_to_string(file).ok());
        assert_eq!(
            files_dir(),
            linux_files_dir(home.as_deref(), user_dirs.as_deref())
        );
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

    #[test]
    fn android_dirs_come_from_the_activity_paths() {
        // Arrange
        let external = Path::new("/storage/emulated/0/Android/data/app/files");
        let internal = Path::new("/data/user/0/app/files");
        let roots = [
            (Some(external), Some(internal), external),
            (None, Some(internal), internal),
        ];

        for (ext, int, root) in roots {
            let paths = draw_sys::android::storage::AndroidPaths::from_activity_dirs(ext, int)
                .unwrap_or_else(|err| panic!("{err}"));

            // Act
            let dirs = android_dirs(&paths);

            // Assert
            assert_eq!(dirs.files, root.join("documents"));
            assert_eq!(dirs.state, root.join("autosave"));
        }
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
