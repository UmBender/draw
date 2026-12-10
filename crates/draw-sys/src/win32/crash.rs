//! Native faults on Windows: an unhandled-exception filter that writes a
//! diagnostics line and a minidump (ADR-T203-1).

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A fresh path in the temporary directory for one test's dump.
    fn temp_dump(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("draw-T203-{}-{name}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn write_minidump_writes_an_mdmp_file() {
        // Arrange
        let path = temp_dump("unit.dmp");

        // Act
        write_minidump(&path).expect("the minidump is written");

        // Assert
        let bytes = std::fs::read(&path).expect("the minidump is readable");
        assert!(bytes.starts_with(b"MDMP"), "no MDMP signature");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn dbghelp_loads_from_system32() {
        // Arrange
        let path = temp_dump("system32.dmp");
        write_minidump(&path).expect("the minidump is written");
        let root = std::env::var_os("SystemRoot").expect("SystemRoot is set");
        let system32 = PathBuf::from(root).join("System32");

        // Act
        let dll = dbghelp_path().expect("dbghelp.dll is loaded");

        // Assert
        let folder = dll.parent().expect("dbghelp.dll has a folder");
        assert!(
            folder.to_string_lossy().eq_ignore_ascii_case(&system32.to_string_lossy()),
            "dbghelp.dll loaded from {}",
            dll.display()
        );
        assert!(
            dll.file_name()
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("dbghelp.dll"))
        );
        let _ = std::fs::remove_file(&path);
    }
}
