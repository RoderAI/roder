//! Resolve the current user's Store installation without relying on the PATH
//! inherited from a terminal or on the package's versioned directory name.
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
    Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily},
};
use windows_sys::core::w;

pub(super) fn desktop_program() -> Option<PathBuf> {
    let family = w!("OpenAI.Codex_2p2nqsd0c76g0");
    let (mut count, mut chars) = (0, 0);
    // SAFETY: first query sizes, then supply buffers of exactly those sizes.
    // The returned names point into storage, which stays live through lookup.
    unsafe {
        if GetPackagesByPackageFamily(family, &mut count, null_mut(), &mut chars, null_mut())
            != ERROR_INSUFFICIENT_BUFFER
        {
            return None;
        }
        let mut names = vec![null_mut(); count as usize];
        let mut storage = vec![0; chars as usize];
        if GetPackagesByPackageFamily(
            family,
            &mut count,
            names.as_mut_ptr(),
            &mut chars,
            storage.as_mut_ptr(),
        ) != ERROR_SUCCESS
        {
            return None;
        }
        for name in names.into_iter().take(count as usize) {
            let mut len = 0;
            if GetPackagePathByFullName(name, &mut len, null_mut()) != ERROR_INSUFFICIENT_BUFFER {
                continue;
            }
            let mut path = vec![0; len as usize];
            if GetPackagePathByFullName(name, &mut len, path.as_mut_ptr()) == ERROR_SUCCESS {
                let root = OsString::from_wide(&path[..len as usize - 1]);
                let exe = PathBuf::from(root).join("app/resources/codex.exe");
                if exe.is_file() {
                    return Some(exe);
                }
            }
        }
    }
    None
}
