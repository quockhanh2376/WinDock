//! Windows 11 hides new tray icons in the "^" overflow. Each icon has a key under
//! HKCU\Control Panel\NotifyIconSettings\<id> (ExecutablePath, IsPromoted) that
//! Explorer creates when the icon first appears and watches for changes; setting
//! IsPromoted = 1 shows the icon on the taskbar, just like the user flipping it on in
//! Settings > Personalization > Taskbar > Other system tray icons.

use super::wide;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    REG_DWORD, RRF_RT_REG_SZ,
};

const ROOT: &str = "Control Panel\\NotifyIconSettings";

fn sub_keys() -> Vec<String> {
    let mut out = Vec::new();
    let root = wide(ROOT);
    let mut h: HKEY = std::ptr::null_mut();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, root.as_ptr(), 0, KEY_READ, &mut h) } != 0 {
        return out;
    }
    let mut i = 0;
    loop {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let rc = unsafe {
            RegEnumKeyExW(
                h,
                i,
                buf.as_mut_ptr(),
                &mut len,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if rc != 0 {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
        i += 1;
    }
    unsafe { RegCloseKey(h) };
    out
}

fn exe_path_of(key: &str) -> Option<String> {
    let sub = wide(&format!("{ROOT}\\{key}"));
    let val = wide("ExecutablePath");
    let mut buf = [0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            val.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut _,
            &mut len,
        )
    };
    if rc != 0 {
        return None;
    }
    let n = (len as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..n]))
}

/// Set IsPromoted = 1 on this exe's tray-icon entry. Returns false while Explorer has
/// not created the entry yet.
pub fn promote_tray_icon() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let exe = exe.display().to_string().to_lowercase();
    let mut done = false;
    for key in sub_keys() {
        if exe_path_of(&key).map(|p| p.to_lowercase()) != Some(exe.clone()) {
            continue;
        }
        let sub = wide(&format!("{ROOT}\\{key}"));
        let val = wide("IsPromoted");
        let one = 1u32;
        let rc = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, sub.as_ptr(), val.as_ptr(), REG_DWORD, &one as *const u32 as *const _, 4)
        };
        done |= rc == 0;
    }
    done
}
