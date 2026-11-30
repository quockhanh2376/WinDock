use std::os::windows::process::CommandExt;
use std::process::Command;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE};
use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject, INFINITE,
};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

use super::{wide, CREATE_NO_WINDOW};

pub fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elev = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elev as *mut TOKEN_ELEVATION as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        CloseHandle(token);
        ok != 0 && elev.TokenIsElevated != 0
    }
}

/// Run `exe args` with Administrator rights and wait for it.
/// If WinDock is already elevated it runs hidden directly; otherwise Windows shows UAC.
pub fn run(exe: &str, args: &str) -> Result<(), String> {
    if is_elevated() {
        let out = Command::new(exe)
            .raw_arg(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            return Ok(());
        }
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { format!("exit code {:?}", out.status.code()) } else { err });
    }

    let verb = wide("runas");
    let file = wide(exe);
    let params = wide(args);
    unsafe {
        let mut sei: SHELLEXECUTEINFOW = std::mem::zeroed();
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = SEE_MASK_NOCLOSEPROCESS;
        sei.lpVerb = verb.as_ptr();
        sei.lpFile = file.as_ptr();
        sei.lpParameters = params.as_ptr();
        sei.lpDirectory = null();
        sei.nShow = SW_HIDE;
        if ShellExecuteExW(&mut sei) == 0 {
            let code = GetLastError();
            return Err(if code == 1223 { "UAC cancelled".into() } else { format!("ShellExecuteEx error {code}") });
        }
        if sei.hProcess.is_null() {
            return Ok(());
        }
        WaitForSingleObject(sei.hProcess, INFINITE);
        let mut exit = 0u32;
        GetExitCodeProcess(sei.hProcess, &mut exit);
        CloseHandle(sei.hProcess);
        if exit == 0 {
            Ok(())
        } else {
            Err(format!("exit code {exit}"))
        }
    }
}
