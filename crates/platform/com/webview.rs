//! Load the signed x64 WebView2 bootstrapper only when a hosted window is requested.
//! See EXCEPTIONS.md at the repository root for the WebView2 linking permission.
//! Do not add a startup dependency on WebView2 to the keyboard or any other module.
use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path, ptr::null, sync::OnceLock};
use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

type Start = unsafe extern "system" fn(*const u16, *const u16, *mut c_void, *mut c_void) -> i32;

/// # Safety
/// The caller is an STA with a message pump. `handler` must be a live
/// ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler interface.
pub unsafe fn start(loader: &Path, data: &Path, handler: *mut c_void) -> Result<(), &'static str> {
    static CREATE: OnceLock<Start> = OnceLock::new();
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    if !loader.is_absolute() || !data.is_absolute() {
        return Err("SpaceColor 路径无效。");
    }
    if CREATE.get().is_none() {
        crate::check_file(loader).map_err(|_| "缺少 SpaceColor WebView2 加载器。")?;
        // Keep the loader mapped for the lifetime of its asynchronous callbacks.
        let module = LoadLibraryExW(
            wide(loader).as_ptr(),
            0,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if module == 0 {
            return Err("无法加载 WebView2。");
        }
        let Some(proc) = GetProcAddress(
            module,
            c"CreateCoreWebView2EnvironmentWithOptions".as_ptr().cast(),
        ) else {
            FreeLibrary(module);
            return Err("WebView2 加载器不兼容。");
        };
        if CREATE
            .set(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                Start,
            >(proc))
            .is_err()
        {
            // Another STA already retained the module for the process.
            FreeLibrary(module);
        }
    }
    let create = CREATE.get().ok_or("无法加载 WebView2。")?;
    if create(null(), wide(data).as_ptr(), std::ptr::null_mut(), handler) < 0 {
        return Err("无法启动 SpaceColor，请检查 WebView2 运行时。");
    }
    Ok(())
}
