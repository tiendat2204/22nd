//! Windows DLL search hardening (T5 review I1). portable-pty loads `conpty.dll` by bare name,
//! and the default search order would also look in the current directory and every `PATH`
//! entry, so a planted `conpty.dll` there could run inside the app. After
//! [`restrict_dll_search`], DLLs loaded by bare name come only from the app's own directory and
//! System32 (plus directories added with `AddDllDirectory`, which the app never calls).

use windows_sys::Win32::System::LibraryLoader::{
    SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
};

/// `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS)` for the whole process. Call
/// once at startup, before the first terminal opens.
pub fn restrict_dll_search() -> std::io::Result<()> {
    // SAFETY: plain Win32 call with a documented flag; it reads no memory of ours.
    let ok = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The flag is accepted (it is on every supported Windows), and calling again is harmless.
    /// System DLLs still load by bare name afterwards.
    #[test]
    fn dll_search_is_restricted_and_system_dlls_still_load() {
        use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
        restrict_dll_search().unwrap();
        restrict_dll_search().unwrap();
        let name: Vec<u16> = "version.dll\0".encode_utf16().collect();
        // SAFETY: NUL-terminated UTF-16 name. The module stays loaded for the test process.
        let h = unsafe { LoadLibraryW(name.as_ptr()) };
        assert!(!h.is_null(), "System32 DLLs must still resolve");
    }
}
