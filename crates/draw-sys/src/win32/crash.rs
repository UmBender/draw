//! Native faults on Windows: an unhandled-exception filter that writes a
//! diagnostics line and a minidump (ADR-T203-1).

use std::path::{Path, PathBuf};

use super::platform::Win32Error;

/// What the filter saw of one native fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaultInfo {
    /// The exception code (`0xC0000005` for an access violation).
    pub code: u32,
    /// The address of the faulting instruction.
    pub address: usize,
}

/// Installs the unhandled-exception filter: on a native fault it calls
/// `on_fault` (the diagnostics line), then writes a minidump to
/// `dump_path`. `false` when it was already installed.
pub fn install_filter(dump_path: PathBuf, on_fault: fn(&FaultInfo)) -> bool {
    let _ = (dump_path, on_fault);
    todo!("T203 behaviour: SetUnhandledExceptionFilter")
}

/// Writes a minidump (`MiniDumpNormal`) of the current process to `path`,
/// with `dbghelp.dll` loaded from System32 only.
///
/// # Errors
///
/// When `dbghelp.dll` cannot be loaded, the file cannot be created or
/// `MiniDumpWriteDump` fails.
pub fn write_minidump(path: &Path) -> Result<(), Win32Error> {
    let _ = path;
    todo!("T203 behaviour: MiniDumpWriteDump")
}

/// Where the loaded `dbghelp.dll` lives; `None` before it was loaded.
#[must_use]
pub fn dbghelp_path() -> Option<PathBuf> {
    todo!("T203 behaviour: GetModuleFileNameW of dbghelp.dll")
}

/// Makes process `pid` fault with an access violation (a test aid: a
/// remote thread that starts at address 0).
///
/// # Errors
///
/// When the process cannot be opened or the thread cannot be created.
pub fn fault_process(pid: u32) -> Result<(), Win32Error> {
    let _ = pid;
    todo!("T203 behaviour: CreateRemoteThread at address 0")
}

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
