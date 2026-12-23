//! App-side iPhone/iPad host bridge.
//!
//! Rune's upstream iOS shell does not expose the in-app browser, Quick Look previews, responder
//! paste, or security-scoped folder bookmarks. The small Swift host in `ios/App/HostController.swift`
//! implements them and exports the `@_cdecl("grim_…")` functions called here.

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;

unsafe extern "C" {
    fn grim_open_in_app(url_utf8: *const c_char) -> bool;
    fn grim_dismiss_in_app_browser();
    fn grim_preview_file(path_utf8: *const c_char) -> bool;
    fn grim_request_paste_action() -> bool;
    fn grim_security_scoped_bookmark(path_utf8: *const c_char, out_len: *mut usize) -> *mut u8;
    fn grim_resolve_security_scoped_bookmark(
        data: *const u8,
        len: usize,
        out_refreshed: *mut *mut u8,
        out_refreshed_len: *mut usize,
    ) -> *mut c_char;
    fn grim_stop_security_scoped_access(path_utf8: *const c_char);
    fn grim_free(ptr: *mut c_void);
}

fn c_path(path: &Path) -> Option<CString> {
    CString::new(path.to_string_lossy().as_bytes()).ok()
}

/// Present `url` in an in-app `SFSafariViewController` on the main thread.
pub fn open_in_app(url: &str) -> Result<(), String> {
    let c = CString::new(url).map_err(|_| "invalid URL".to_string())?;
    // SAFETY: `c` is a valid NUL-terminated UTF-8 string for the duration of the call.
    if unsafe { grim_open_in_app(c.as_ptr()) } {
        Ok(())
    } else {
        Err("couldn't open the sign-in sheet".to_string())
    }
}

/// Dismiss the in-app browser, if one is presented.
pub fn dismiss_in_app_browser() {
    // SAFETY: the Swift helper only touches UIKit on the main thread.
    unsafe { grim_dismiss_in_app_browser() }
}

/// Preview a local file in Quick Look.
pub fn preview_file(path: &Path) -> Result<(), String> {
    let c = c_path(path).ok_or_else(|| "invalid path".to_string())?;
    // SAFETY: `c` is a valid NUL-terminated UTF-8 string for the duration of the call.
    if unsafe { grim_preview_file(c.as_ptr()) } {
        Ok(())
    } else {
        Err(format!("no preview for {}", path.display()))
    }
}

/// Ask UIKit's responder chain to perform `paste:`, so the system authenticates the clipboard read.
/// Returns whether the action was delivered.
pub fn request_paste_action() -> bool {
    // SAFETY: the Swift helper only touches UIKit on the main thread.
    unsafe { grim_request_paste_action() }
}

/// Make a security-scoped bookmark for a folder picked from Files, if possible.
pub fn security_scoped_bookmark(path: &Path) -> Option<Vec<u8>> {
    let c = c_path(path)?;
    let mut len = 0usize;
    // SAFETY: `c` is a valid NUL-terminated UTF-8 string; the result is a malloc'd buffer of `len`
    // bytes that we copy and free.
    let ptr = unsafe { grim_security_scoped_bookmark(c.as_ptr(), &mut len) };
    if ptr.is_null() {
        return None;
    }
    // SAFETY: the Swift helper returns `len` initialized bytes at `ptr`.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
    // SAFETY: `ptr` came from malloc via the Swift helper.
    unsafe { grim_free(ptr.cast()) };
    Some(bytes)
}

/// Resolve a security-scoped folder bookmark, starting access for the run. Returns the resolved
/// path and, when the bookmark was stale, its refreshed bytes.
pub fn resolve_security_scoped_bookmark(data: &[u8]) -> Result<(String, Option<Vec<u8>>), String> {
    let mut refreshed_ptr: *mut u8 = std::ptr::null_mut();
    let mut refreshed_len = 0usize;
    // SAFETY: `data` is a valid byte slice; the result path is a malloc'd C string and any refreshed
    // bookmark is a malloc'd buffer of `refreshed_len` bytes.
    let ptr = unsafe {
        grim_resolve_security_scoped_bookmark(
            data.as_ptr(),
            data.len(),
            &mut refreshed_ptr,
            &mut refreshed_len,
        )
    };
    if ptr.is_null() {
        return Err("couldn't resolve the folder bookmark".to_string());
    }
    // SAFETY: `ptr` is a valid NUL-terminated UTF-8 string from the Swift helper.
    let path = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
    // SAFETY: `ptr` came from malloc via the Swift helper.
    unsafe { grim_free(ptr.cast()) };
    let refreshed = if refreshed_ptr.is_null() || refreshed_len == 0 {
        None
    } else {
        // SAFETY: the Swift helper returns `refreshed_len` initialized bytes at `refreshed_ptr`.
        let bytes = unsafe { std::slice::from_raw_parts(refreshed_ptr, refreshed_len) }.to_vec();
        // SAFETY: `refreshed_ptr` came from malloc via the Swift helper.
        unsafe { grim_free(refreshed_ptr.cast()) };
        Some(bytes)
    };
    Ok((path, refreshed))
}

/// Stop any security-scoped access this run started for `path`.
pub fn stop_security_scoped_access(path: &Path) {
    let Some(c) = c_path(path) else { return };
    // SAFETY: `c` is a valid NUL-terminated UTF-8 string for the duration of the call.
    unsafe { grim_stop_security_scoped_access(c.as_ptr()) }
}
