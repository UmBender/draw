//! Native faults on Windows: an unhandled-exception filter that writes a
//! diagnostics line and a minidump (ADR-T203-1).

#![allow(unsafe_code)]

use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt as _;
use std::os::windows::io::AsRawHandle as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows::core::{PCSTR, s, w};

use super::platform::{RawProc, Win32Error, system_proc};

/// `EXCEPTION_RECORD` (the fields the filter reads come first).
#[repr(C)]
struct ExceptionRecord {
    code: u32,
    flags: u32,
    record: *mut ExceptionRecord,
    address: *mut c_void,
}

/// `EXCEPTION_POINTERS`.
#[repr(C)]
struct ExceptionPointers {
    record: *const ExceptionRecord,
    context: *const c_void,
}

/// `MINIDUMP_EXCEPTION_INFORMATION` (`dbghelp.h` packs it to 4 bytes).
#[repr(C, packed(4))]
struct DumpException {
    thread_id: u32,
    pointers: *const ExceptionPointers,
    client_pointers: i32,
}

// TEST: native_fault_writes_a_minidump
/// `LPTOP_LEVEL_EXCEPTION_FILTER`.
type Filter = unsafe extern "system" fn(*const ExceptionPointers) -> i32;

// TEST: write_minidump_writes_an_mdmp_file
/// `MiniDumpWriteDump`.
type MiniDumpWriteDump = unsafe extern "system" fn(
    *mut c_void,
    u32,
    *mut c_void,
    u32,
    *const DumpException,
    *const c_void,
    *const c_void,
) -> i32;

/// `EXCEPTION_EXECUTE_HANDLER`: the process ends with the exception code,
/// without the Windows Error Reporting dialog.
const EXECUTE_HANDLER: i32 = 1;

/// `MiniDumpNormal` (ADR-T203-1).
const MINIDUMP_NORMAL: u32 = 0;

/// What the filter calls before it writes the dump.
type OnFault = fn(&FaultInfo);

/// Where the filter writes the dump, and what it calls first.
static FILTER: OnceLock<(PathBuf, OnFault)> = OnceLock::new();

/// The `dbghelp.dll` loaded from System32, as its module handle.
static DBGHELP: OnceLock<Option<usize>> = OnceLock::new();

/// The address of `name` in kernel32.
fn kernel32(name: PCSTR) -> Result<RawProc, Win32Error> {
    system_proc(w!("kernel32.dll"), name)
        .ok_or_else(|| Win32Error::new("GetProcAddress", &std::io::Error::last_os_error()))
}

/// The System32 folder (`GetSystemDirectoryW`).
fn system32() -> Option<PathBuf> {
    // TEST: dbghelp_loads_from_system32
    type GetSystemDirectoryW = unsafe extern "system" fn(*mut u16, u32) -> u32;
    let proc = kernel32(s!("GetSystemDirectoryW")).ok()?;
    // SAFETY: `GetSystemDirectoryW` has this signature; the pointer comes
    // from kernel32.
    let get = unsafe { std::mem::transmute::<RawProc, GetSystemDirectoryW>(proc) };
    let mut buffer = [0u16; 520];
    // TEST: dbghelp_loads_from_system32
    // SAFETY: `buffer` is live and writable for its whole length.
    let length = unsafe { get(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    let name = buffer.get(..length).filter(|name| !name.is_empty())?;
    Some(PathBuf::from(OsString::from_wide(name)))
}

/// Loads `dbghelp.dll` by its full System32 path, once.
fn dbghelp() -> Option<usize> {
    *DBGHELP.get_or_init(|| {
        // TEST: dbghelp_loads_from_system32
        type LoadLibraryW = unsafe extern "system" fn(*const u16) -> *mut c_void;
        let proc = kernel32(s!("LoadLibraryW")).ok()?;
        // SAFETY: `LoadLibraryW` has this signature; the pointer comes from
        // kernel32.
        let load = unsafe { std::mem::transmute::<RawProc, LoadLibraryW>(proc) };
        let path = system32()?.join("dbghelp.dll");
        let wide: Vec<u16> = path.as_os_str().encode_wide_nul();
        // TEST: dbghelp_loads_from_system32
        // SAFETY: `wide` is a NUL-terminated wide string that outlives the
        // call; the module is never freed.
        let module = unsafe { load(wide.as_ptr()) };
        (!module.is_null()).then_some(module as usize)
    })
}

/// `encode_wide` with a closing NUL.
trait EncodeWideNul {
    fn encode_wide_nul(&self) -> Vec<u16>;
}

impl EncodeWideNul for std::ffi::OsStr {
    fn encode_wide_nul(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt as _;
        self.encode_wide().chain([0]).collect()
    }
}

/// A breadcrumb on stderr (best effort), so a failure inside the dump can
/// be told from one before it.
fn note(text: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr().lock(), "{text}");
}

/// Writes the minidump of the current process, with `exception` when a
/// fault is being handled.
fn write_dump(path: &Path, exception: Option<&DumpException>) -> Result<(), Win32Error> {
    // TEST: write_minidump_writes_an_mdmp_file
    type GetProcAddress = unsafe extern "system" fn(*mut c_void, *const u8) -> Option<RawProc>;
    type CurrentId = unsafe extern "system" fn() -> u32;
    let module = dbghelp().ok_or_else(|| {
        Win32Error::new("LoadLibraryW(dbghelp)", &std::io::Error::last_os_error())
    })?;
    // `GetCurrentProcess` already has the `RawProc` signature (`fn() -> isize`).
    let current = kernel32(s!("GetCurrentProcess"))?;
    // TEST: write_minidump_writes_an_mdmp_file
    // SAFETY: each pointer comes from kernel32 and has the signature named.
    let (get_proc, current_id) = unsafe {
        (
            std::mem::transmute::<RawProc, GetProcAddress>(kernel32(s!("GetProcAddress"))?),
            std::mem::transmute::<RawProc, CurrentId>(kernel32(s!("GetCurrentProcessId"))?),
        )
    };
    note("write_dump: kernel32 functions found");
    // Diagnosis only (T213): the same lookup by the imported function, which
    // Control Flow Guard does not check, then by the pointer, which it does.
    // TEST: native_fault_writes_a_minidump
    // SAFETY: `module` is the loaded dbghelp; the name is a static C string.
    let imported = unsafe {
        windows::Win32::System::LibraryLoader::GetProcAddress(
            windows::Win32::Foundation::HMODULE(module as *mut c_void),
            s!("MiniDumpWriteDump"),
        )
    };
    note(if imported.is_some() {
        "write_dump: the imported GetProcAddress found MiniDumpWriteDump"
    } else {
        "write_dump: the imported GetProcAddress found nothing"
    });
    // TEST: write_minidump_writes_an_mdmp_file
    // SAFETY: `module` is the loaded dbghelp; the name is a static C string.
    let proc = unsafe { get_proc(module as *mut c_void, s!("MiniDumpWriteDump").0) }
        .ok_or_else(|| Win32Error::new("MiniDumpWriteDump", &"not exported"))?;
    note("write_dump: the GetProcAddress pointer returned");
    // SAFETY: `MiniDumpWriteDump` has this signature (dbghelp.h).
    let dump = unsafe { std::mem::transmute::<RawProc, MiniDumpWriteDump>(proc) };
    let file =
        std::fs::File::create(path).map_err(|error| Win32Error::new("CreateFile", &error))?;
    // TEST: write_minidump_writes_an_mdmp_file
    // SAFETY: the pseudo handle, the id and the open file are valid for the
    // call; `exception` is null or points at live pointers.
    let written = unsafe {
        dump(
            current() as *mut c_void,
            current_id(),
            file.as_raw_handle(),
            MINIDUMP_NORMAL,
            exception.map_or(std::ptr::null(), std::ptr::from_ref),
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if written == 0 {
        return Err(Win32Error::new(
            "MiniDumpWriteDump",
            &std::io::Error::last_os_error(),
        ));
    }
    Ok(())
}

/// The unhandled-exception filter: the diagnostics line, then the dump,
/// then the end of the process with the exception code.
// TEST: native_fault_writes_a_minidump
unsafe extern "system" fn filter(pointers: *const ExceptionPointers) -> i32 {
    type CurrentThreadId = unsafe extern "system" fn() -> u32;
    let Some((path, on_fault)) = FILTER.get() else {
        return 0;
    };
    // TEST: native_fault_writes_a_minidump
    // SAFETY: Windows passes live exception pointers to the filter.
    let record = unsafe { pointers.as_ref() }.and_then(|p| unsafe { p.record.as_ref() });
    let info = FaultInfo {
        code: record.map_or(0, |r| r.code),
        address: record.map_or(0, |r| r.address as usize),
    };
    on_fault(&info);
    // TEST: native_fault_writes_a_minidump
    let thread_id = kernel32(s!("GetCurrentThreadId")).map_or(0, |proc| {
        // SAFETY: `GetCurrentThreadId` has this signature.
        let id = unsafe { std::mem::transmute::<RawProc, CurrentThreadId>(proc) };
        // SAFETY: plain call.
        unsafe { id() }
    });
    let exception = DumpException {
        thread_id,
        pointers,
        client_pointers: 0,
    };
    note("fault filter: writing the minidump");
    match write_dump(path, Some(&exception)) {
        Ok(()) => note("fault filter: minidump written"),
        Err(error) => note(&format!("fault filter: minidump failed: {error:?}")),
    }
    EXECUTE_HANDLER
}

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
pub fn install_filter(dump_path: PathBuf, on_fault: OnFault) -> bool {
    // TEST: native_fault_writes_a_minidump
    type SetUnhandledExceptionFilter = unsafe extern "system" fn(Option<Filter>) -> Option<Filter>;
    if FILTER.set((dump_path, on_fault)).is_err() {
        return false;
    }
    // Loaded now: the filter should not load a library after a fault.
    let _ = dbghelp();
    let Ok(proc) = kernel32(s!("SetUnhandledExceptionFilter")) else {
        return false;
    };
    // TEST: native_fault_writes_a_minidump
    // SAFETY: `SetUnhandledExceptionFilter` has this signature.
    let set = unsafe { std::mem::transmute::<RawProc, SetUnhandledExceptionFilter>(proc) };
    // TEST: native_fault_writes_a_minidump
    // SAFETY: `filter` lives for the whole process.
    let _ = unsafe { set(Some(filter)) };
    true
}

/// Writes a minidump (`MiniDumpNormal`) of the current process to `path`,
/// with `dbghelp.dll` loaded from System32 only.
///
/// # Errors
///
/// When `dbghelp.dll` cannot be loaded, the file cannot be created or
/// `MiniDumpWriteDump` fails.
pub fn write_minidump(path: &Path) -> Result<(), Win32Error> {
    write_dump(path, None)
}

/// Where the loaded `dbghelp.dll` lives; `None` before it was loaded.
#[must_use]
pub fn dbghelp_path() -> Option<PathBuf> {
    // TEST: dbghelp_loads_from_system32
    type GetModuleFileNameW = unsafe extern "system" fn(*mut c_void, *mut u16, u32) -> u32;
    let module = (*DBGHELP.get()?)?;
    let proc = kernel32(s!("GetModuleFileNameW")).ok()?;
    // SAFETY: `GetModuleFileNameW` has this signature.
    let get = unsafe { std::mem::transmute::<RawProc, GetModuleFileNameW>(proc) };
    let mut buffer = [0u16; 1024];
    // TEST: dbghelp_loads_from_system32
    // SAFETY: `module` is loaded and never freed; `buffer` is writable.
    let length = unsafe {
        get(
            module as *mut c_void,
            buffer.as_mut_ptr(),
            buffer.len() as u32,
        )
    } as usize;
    let name = buffer.get(..length).filter(|name| !name.is_empty())?;
    Some(PathBuf::from(OsString::from_wide(name)))
}

/// Makes process `pid` fault with an access violation (a test aid: a
/// remote thread that starts at address 0).
///
/// # Errors
///
/// When the process cannot be opened or the thread cannot be created.
pub fn fault_process(pid: u32) -> Result<(), Win32Error> {
    /// `PROCESS_CREATE_THREAD | PROCESS_QUERY_INFORMATION |
    /// PROCESS_VM_OPERATION | PROCESS_VM_WRITE | PROCESS_VM_READ`.
    const ACCESS: u32 = 0x0002 | 0x0400 | 0x0008 | 0x0020 | 0x0010;
    // TEST: native_fault_writes_a_minidump
    type OpenProcess = unsafe extern "system" fn(u32, i32, u32) -> *mut c_void;
    type CreateRemoteThread = unsafe extern "system" fn(
        *mut c_void,
        *const c_void,
        usize,
        usize,
        *const c_void,
        u32,
        *mut u32,
    ) -> *mut c_void;
    // TEST: native_fault_writes_a_minidump
    type CloseHandle = unsafe extern "system" fn(*mut c_void) -> i32;
    let last = || std::io::Error::last_os_error();
    // TEST: native_fault_writes_a_minidump
    // SAFETY: each pointer comes from kernel32 and has the signature named.
    let (open, create, close, fault_entry) = unsafe {
        (
            std::mem::transmute::<RawProc, OpenProcess>(kernel32(s!("OpenProcess"))?),
            std::mem::transmute::<RawProc, CreateRemoteThread>(kernel32(s!("CreateRemoteThread"))?),
            std::mem::transmute::<RawProc, CloseHandle>(kernel32(s!("CloseHandle"))?),
            // `EnterCriticalSection` is a valid CFG target in kernel32 that
            // dereferences its single pointer argument; passing NULL causes
            // `STATUS_ACCESS_VIOLATION` even when the target binary has CFG.
            kernel32(s!("EnterCriticalSection"))? as usize,
        )
    };
    // TEST: native_fault_writes_a_minidump
    // SAFETY: plain call with constant flags.
    let process = unsafe { open(ACCESS, 0, pid) };
    if process.is_null() {
        return Err(Win32Error::new("OpenProcess", &last()));
    }
    // TEST: native_fault_writes_a_minidump
    // SAFETY: `process` is open with PROCESS_CREATE_THREAD; the thread runs
    // `EnterCriticalSection(NULL)` and faults with an access violation inside
    // `pid`.
    let thread = unsafe {
        create(
            process,
            std::ptr::null(),
            0,
            fault_entry,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
        )
    };
    let error = last();
    // TEST: native_fault_writes_a_minidump
    // SAFETY: both handles are open (or null, which only fails).
    unsafe {
        if !thread.is_null() {
            close(thread);
        }
        close(process);
    }
    if thread.is_null() {
        return Err(Win32Error::new("CreateRemoteThread", &error));
    }
    Ok(())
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
            folder
                .to_string_lossy()
                .eq_ignore_ascii_case(&system32.to_string_lossy()),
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
