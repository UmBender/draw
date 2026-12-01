//! Known Folders (`SHGetKnownFolderPath`) behind safe functions, so the
//! root crate, which forbids `unsafe`, can ask Windows where the user's
//! folders are (ADR-T187-5).

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_folders_are_absolute_directories() {
        // Arrange, Act
        let folders = [("LocalAppData", local_app_data()), ("Documents", documents())];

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
