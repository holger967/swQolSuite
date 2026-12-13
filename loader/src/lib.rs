//! EXPERIMENTAL auto-loader for swQolSuite.
//!
//! Stormworks loads `dinput8.dll` by name, so Windows looks in the game folder first.
//! Put this `dinput8.dll` next to `swqols.dll` in the game folder and the mod loads by
//! itself every time the game starts. Delete `dinput8.dll` to go back to normal.
//!
//! - Every DirectInput export is passed on to the real `dinput8.dll` in the system folder,
//!   so input keeps working.
//! - `swqols.dll` is loaded on a separate thread once the game window has been visible
//!   for a few seconds, the same moment the injector would normally be run.
//! - If `swqols.dll` is missing, nothing else happens and the game starts normally.

#![allow(non_snake_case, clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

type BOOL = i32;
type HRESULT = i32;
type HMODULE = *mut c_void;
type HWND = *mut c_void;

const DLL_PROCESS_ATTACH: u32 = 1;
const TRUE: BOOL = 1;
const FALSE: BOOL = 0;
const S_FALSE: HRESULT = 1;
const E_FAIL: HRESULT = 0x8000_4005_u32 as i32;
const MAX_PATH: usize = 260;

/// Give up waiting for the game window after this long.
const WINDOW_TIMEOUT: Duration = Duration::from_secs(300);
/// Extra time after the game window appears, so the main menu can finish starting.
const MENU_DELAY: Duration = Duration::from_secs(5);

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleFileNameW(module: HMODULE, buffer: *mut u16, size: u32) -> u32;
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    fn LoadLibraryW(name: *const u16) -> HMODULE;
    fn GetModuleHandleW(name: *const u16) -> HMODULE;
    fn GetProcAddress(module: HMODULE, name: *const u8) -> *mut c_void;
    fn DisableThreadLibraryCalls(module: HMODULE) -> BOOL;
    fn GetCurrentProcessId() -> u32;
    fn CreateThread(
        attributes: *mut c_void,
        stack_size: usize,
        start: unsafe extern "system" fn(*mut c_void) -> u32,
        parameter: *mut c_void,
        flags: u32,
        thread_id: *mut u32,
    ) -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> BOOL;
}

#[link(name = "user32")]
extern "system" {
    fn EnumWindows(callback: unsafe extern "system" fn(HWND, isize) -> BOOL, param: isize) -> BOOL;
    fn GetWindowThreadProcessId(window: HWND, process_id: *mut u32) -> u32;
    fn IsWindowVisible(window: HWND) -> BOOL;
}

static THIS_MODULE: AtomicUsize = AtomicUsize::new(0);
static REAL_DINPUT8: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

#[no_mangle]
pub extern "system" fn DllMain(module: HMODULE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        THIS_MODULE.store(module as usize, Ordering::Release);
        unsafe {
            DisableThreadLibraryCalls(module);
            // Loading other DLLs from DllMain is unsafe, so do it on a new thread.
            let thread = CreateThread(
                std::ptr::null_mut(),
                0,
                load_mod_thread,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
            );
            if !thread.is_null() {
                CloseHandle(thread);
            }
        }
    }
    TRUE
}

unsafe extern "system" fn load_mod_thread(_: *mut c_void) -> u32 {
    let start = Instant::now();
    while !has_visible_window() {
        if start.elapsed() > WINDOW_TIMEOUT {
            return 1;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    std::thread::sleep(MENU_DELAY);

    // Already injected some other way (for example by swqols-inject.exe): don't load twice.
    let name: Vec<u16> = "swqols.dll\0".encode_utf16().collect();
    if !GetModuleHandleW(name.as_ptr()).is_null() {
        return 0;
    }

    let Some(mut path) = folder_of(THIS_MODULE.load(Ordering::Acquire) as HMODULE) else {
        return 1;
    };
    path.extend("swqols.dll".encode_utf16());
    path.push(0);
    // If swqols.dll is missing this just fails and the game carries on normally.
    if LoadLibraryW(path.as_ptr()).is_null() {
        1
    } else {
        0
    }
}

fn has_visible_window() -> bool {
    unsafe extern "system" fn check_window(window: HWND, found: isize) -> BOOL {
        let mut owner = 0;
        GetWindowThreadProcessId(window, &mut owner);
        if owner == GetCurrentProcessId() && IsWindowVisible(window) != FALSE {
            *(found as *mut bool) = true;
            return FALSE; // stop searching
        }
        TRUE
    }

    let mut found = false;
    unsafe {
        EnumWindows(check_window, std::ptr::addr_of_mut!(found) as isize);
    }
    found
}

/// The folder containing `module`, with a trailing backslash, as UTF-16 without a terminator.
fn folder_of(module: HMODULE) -> Option<Vec<u16>> {
    let mut buffer = vec![0u16; 32 * 1024];
    let length =
        unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if length == 0 || length >= buffer.len() {
        return None;
    }
    let slash = buffer[..length].iter().rposition(|&c| c == u16::from(b'\\'))?;
    buffer.truncate(slash + 1);
    Some(buffer)
}

/// The real `dinput8.dll` from the system folder, loaded on first use.
fn real_dinput8() -> HMODULE {
    let loaded = REAL_DINPUT8.load(Ordering::Acquire);
    if !loaded.is_null() {
        return loaded;
    }
    let mut path = vec![0u16; MAX_PATH];
    let length = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
    if length == 0 || length >= path.len() {
        return std::ptr::null_mut();
    }
    path.truncate(length);
    path.extend("\\dinput8.dll".encode_utf16());
    path.push(0);
    // LoadLibrary is reference counted, so a race here only loads it twice.
    let module = unsafe { LoadLibraryW(path.as_ptr()) };
    REAL_DINPUT8.store(module, Ordering::Release);
    module
}

/// Looks up `name` (null terminated) in the real `dinput8.dll`.
fn real_function(name: &[u8]) -> Option<*mut c_void> {
    let module = real_dinput8();
    if module.is_null() {
        return None;
    }
    let function = unsafe { GetProcAddress(module, name.as_ptr()) };
    (!function.is_null()).then_some(function)
}

// The exports of dinput8.dll, each passed on to the real one.

#[no_mangle]
pub unsafe extern "system" fn DirectInput8Create(
    instance: *mut c_void,
    version: u32,
    riid: *const c_void,
    out: *mut *mut c_void,
    outer: *mut c_void,
) -> HRESULT {
    type F = unsafe extern "system" fn(
        *mut c_void,
        u32,
        *const c_void,
        *mut *mut c_void,
        *mut c_void,
    ) -> HRESULT;
    match real_function(b"DirectInput8Create\0") {
        Some(f) => std::mem::transmute::<*mut c_void, F>(f)(instance, version, riid, out, outer),
        None => E_FAIL,
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllCanUnloadNow() -> HRESULT {
    type F = unsafe extern "system" fn() -> HRESULT;
    match real_function(b"DllCanUnloadNow\0") {
        Some(f) => std::mem::transmute::<*mut c_void, F>(f)(),
        None => S_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    clsid: *const c_void,
    riid: *const c_void,
    out: *mut *mut c_void,
) -> HRESULT {
    type F = unsafe extern "system" fn(*const c_void, *const c_void, *mut *mut c_void) -> HRESULT;
    match real_function(b"DllGetClassObject\0") {
        Some(f) => std::mem::transmute::<*mut c_void, F>(f)(clsid, riid, out),
        None => E_FAIL,
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllRegisterServer() -> HRESULT {
    type F = unsafe extern "system" fn() -> HRESULT;
    match real_function(b"DllRegisterServer\0") {
        Some(f) => std::mem::transmute::<*mut c_void, F>(f)(),
        None => E_FAIL,
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllUnregisterServer() -> HRESULT {
    type F = unsafe extern "system" fn() -> HRESULT;
    match real_function(b"DllUnregisterServer\0") {
        Some(f) => std::mem::transmute::<*mut c_void, F>(f)(),
        None => E_FAIL,
    }
}

#[no_mangle]
pub unsafe extern "system" fn GetdfDIJoystick() -> *const c_void {
    type F = unsafe extern "system" fn() -> *const c_void;
    match real_function(b"GetdfDIJoystick\0") {
        Some(f) => std::mem::transmute::<*mut c_void, F>(f)(),
        None => std::ptr::null(),
    }
}
