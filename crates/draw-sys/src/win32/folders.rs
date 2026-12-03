//! Known Folders (`SHGetKnownFolderPath`) behind safe functions, so the
//! root crate, which forbids `unsafe`, can ask Windows where the user's
//! folders are (ADR-T187-5).

#![allow(unsafe_code)]

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt as _;
use std::path::PathBuf;

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Documents, FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows::core::GUID;

/// The user's local application data folder (`%LOCALAPPDATA%`), or `None`
/// when Windows does not give it.
#[must_use]
pub fn local_app_data() -> Option<PathBuf> {
    known_folder(&FOLDERID_LocalAppData)
}

/// The user's Documents folder, or `None` when Windows does not give it.
#[must_use]
pub fn documents() -> Option<PathBuf> {
    known_folder(&FOLDERID_Documents)
}

/// The path of the known folder `id`, copied out of the string Windows
/// allocates; `None` on any failure.
fn known_folder(id: &GUID) -> Option<PathBuf> {
    // TEST: known_folders_are_absolute_directories
    // SAFETY: `id` points to a GUID that lives through the call, the flags
    // are the defaults and no token means the calling user. On success the
    // result is a NUL-terminated string allocated with `CoTaskMemAlloc`
    // that this function owns.
    let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok()?;
    if path.is_null() {
        return None;
    }
    // TEST: known_folders_are_absolute_directories
    // SAFETY: `path` is the non-null, NUL-terminated string just returned;
    // the slice is copied before the string is freed below.
    let wide = unsafe { path.as_wide() }.to_vec();
    // TEST: known_folders_are_absolute_directories
    // SAFETY: `path` came from `CoTaskMemAlloc` in the call above, is freed
    // once here and never used again.
    unsafe { CoTaskMemFree(Some(path.as_ptr().cast_const().cast())) };
    Some(PathBuf::from(OsString::from_wide(&wide)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_folders_are_absolute_directories() {
        // Arrange, Act
        let folders = [
            ("LocalAppData", local_app_data()),
            ("Documents", documents()),
        ];

        // Assert
        for (name, folder) in folders {
            let Some(folder) = folder else {
                panic!("{name}: no known folder");
            };
            assert!(folder.is_absolute(), "{name}: {}", folder.display());
            assert!(folder.is_dir(), "{name}: {}", folder.display());
        }
    }
}
