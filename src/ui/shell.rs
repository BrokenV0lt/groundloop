//! Small jobs that go through Windows itself: opening links, changing shortcut icons and closing down.
use std::path::Path;

/// Ends the app at once. Some plugins crash while they unload, and by now everything is saved.
pub fn quit() { #[cfg(windows)] unsafe { use windows_sys::Win32::System::Threading::*; TerminateProcess(GetCurrentProcess(), 0); } }
pub fn open(what: impl AsRef<std::ffi::OsStr>) { #[cfg(windows)] let _ = std::process::Command::new("explorer").arg(what).spawn(); #[cfg(not(windows))] let _ = what; }

/// Points every shortcut to this app (desktop, Start menu, taskbar) at a new icon file. Returns how many changed.
#[cfg(not(windows))] pub fn set_shortcut_icons(_: &Path) -> usize { 0 }
#[cfg(windows)] pub fn set_shortcut_icons(ico: &Path) -> usize {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::PathBuf, ptr::null_mut}; use windows_sys::{core::GUID, Win32::{System::Com::*, UI::Shell::*}};
    let Ok(exe) = std::env::current_exe() else { return 0 }; let env = |k: &str| std::env::var_os(k).map(PathBuf::from); let mut dirs = vec![]; if let Some(u) = env("USERPROFILE") { dirs.push(u.join("Desktop")); dirs.push(u.join("OneDrive").join("Desktop")) } if let Some(u) = env("OneDrive") { dirs.push(u.join("Desktop")) } if let Some(a) = env("APPDATA") { dirs.push(a.join("Microsoft/Windows/Start Menu/Programs")); dirs.push(a.join("Microsoft/Internet Explorer/Quick Launch/User Pinned/TaskBar")) } dirs.dedup();
    let w = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>(); const LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046); const ISLW: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046); const IPF: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
    type Q = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32; type R = unsafe extern "system" fn(*mut c_void) -> u32; type GP = unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> i32; type SI = unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32; type LD = unsafe extern "system" fn(*mut c_void, *const u16, u32) -> i32; type SV = unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32;
    let mut n = 0; let mut seen = std::collections::HashSet::new();
    unsafe {
        let ok = CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32) >= 0; let f = |o: *mut c_void, i: usize| -> *const c_void { *(*(o as *const *const *const c_void)).add(i) };
        for d in dirs { let Ok(rd) = std::fs::read_dir(&d) else { continue }; for e in rd.flatten() { let p = e.path(); if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) || !seen.insert(p.clone()) { continue }
            let mut l: *mut c_void = null_mut(); if CoCreateInstance(&LINK, null_mut(), CLSCTX_INPROC_SERVER, &ISLW, &mut l) < 0 { continue } let mut q: *mut c_void = null_mut(); std::mem::transmute::<*const c_void, Q>(f(l, 0))(l, &IPF, &mut q);
            if !q.is_null() { let name = w(&p); if std::mem::transmute::<*const c_void, LD>(f(q, 5))(q, name.as_ptr(), 2) >= 0 { let mut b = [0u16; 1024]; std::mem::transmute::<*const c_void, GP>(f(l, 3))(l, b.as_mut_ptr(), 1024, null_mut(), 0); let t = String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]);
                if t.eq_ignore_ascii_case(&exe.to_string_lossy()) { let i = w(ico); std::mem::transmute::<*const c_void, SI>(f(l, 17))(l, i.as_ptr(), 0); if std::mem::transmute::<*const c_void, SV>(f(q, 6))(q, name.as_ptr(), 1) >= 0 { n += 1; SHChangeNotify(SHCNE_UPDATEITEM as i32, SHCNF_PATHW, name.as_ptr() as *const c_void, std::ptr::null()); } } } std::mem::transmute::<*const c_void, R>(f(q, 2))(q); }
            std::mem::transmute::<*const c_void, R>(f(l, 2))(l); } }
        if n > 0 { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()); } if ok { CoUninitialize() }
    } n
}

/// Sets this window's title bar and taskbar icons. The window library only handles one of the two.
#[cfg(not(windows))] pub fn set_window_icon(_: &crate::icon::Look) {}
#[cfg(windows)] pub fn set_window_icon(k: &crate::icon::Look) {
    use std::sync::atomic::{AtomicIsize, Ordering::Relaxed}; use windows_sys::Win32::{Foundation::*, System::Threading::GetCurrentProcessId, UI::WindowsAndMessaging::*}; static OLD: [AtomicIsize; 2] = [AtomicIsize::new(0), AtomicIsize::new(0)];
    unsafe extern "system" fn find(h: HWND, out: LPARAM) -> i32 { let mut pid = 0; GetWindowThreadProcessId(h, &mut pid); let mut t = [0u16; 16]; let n = GetWindowTextW(h, t.as_mut_ptr(), 16) as usize; if pid == GetCurrentProcessId() && String::from_utf16_lossy(&t[..n]) == "Groundloop" { *(out as *mut HWND) = h; return 0 } 1 }
    unsafe { let mut h: HWND = std::ptr::null_mut(); EnumWindows(Some(find), &mut h as *mut HWND as LPARAM); if h.is_null() { return }
        for (i, (kind, n)) in [(ICON_SMALL, 32), (ICON_BIG, 64)].into_iter().enumerate() { let b = crate::icon::dib(n, &crate::icon::render(n, k)); let ic = CreateIconFromResourceEx(b.as_ptr(), b.len() as u32, 1, 0x0003_0000, n as i32, n as i32, 0); if ic.is_null() { continue } SendMessageW(h, WM_SETICON, kind as usize, ic as isize); let o = OLD[i].swap(ic as isize, Relaxed); if o != 0 { DestroyIcon(o as HICON); } } }
}
