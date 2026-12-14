//! Both Flash and its app-server are GUI processes. Without a console to
//! inherit, each console helper (Git, provider CLIs, etc.) gets a new window.
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::core::w;

#[repr(C)]
struct AllocConsoleOptions {
    mode: i32,
    use_show_window: i32,
    show_window: u16,
}

const ALLOC_CONSOLE_MODE_NO_WINDOW: i32 = 2;
type AllocConsoleWithOptions =
    unsafe extern "system" fn(*const AllocConsoleOptions, *mut i32) -> i32;

pub(super) fn prepare() {
    // Resolve at startup so Windows versions before 11 24H2 can still load
    // Flash. The Windows SDK used for the build may also predate this API.
    // SAFETY: kernel32 stays loaded for the process lifetime. The signature
    // and options match ConsoleApi.h, and the result pointer is optional.
    unsafe {
        let module = GetModuleHandleW(w!("kernel32.dll"));
        let Some(address) = GetProcAddress(module, c"AllocConsoleWithOptions".as_ptr().cast())
        else {
            return;
        };
        let allocate: AllocConsoleWithOptions = std::mem::transmute(address);
        let options = AllocConsoleOptions {
            mode: ALLOC_CONSOLE_MODE_NO_WINDOW,
            use_show_window: 0,
            show_window: 0,
        };
        let status = allocate(&options, std::ptr::null_mut());
        if status < 0 {
            eprintln!("Could not allocate a windowless console for Flash helpers: {status:#x}");
        }
    }
}
