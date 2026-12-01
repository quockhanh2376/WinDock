pub mod autostart;
pub mod desktop;
mod elevate;
mod info;
mod tray_promote;

pub use elevate::is_elevated;
pub use info::Collector;
pub use tray_promote::promote_tray_icon;

use std::os::windows::process::CommandExt;
use std::process::Command;

use base64::Engine;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;

pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Returns false if another WinDock is already running in this session.
pub fn single_instance() -> bool {
    let name = wide("Local\\WinDock.SingleInstance");
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        // The handle is intentionally leaked: it must live as long as the process.
        !h.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// True when the Windows taskbar uses the light theme (so the tray needs a dark icon).
pub fn taskbar_light() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let val = wide("SystemUsesLightTheme");
    let mut data = 0u32;
    let mut len = 4u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            val.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut data as *mut u32 as *mut _,
            &mut len,
        )
    };
    rc == 0 && data == 1
}

/// Opens the classic "Network Connections" control panel (ncpa.cpl).
pub fn open_network_connections() {
    let _ = Command::new("control.exe").arg("ncpa.cpl").spawn();
}

/// Enable or disable a network adapter by its name (needs Administrator).
/// Runs directly when WinDock is elevated, otherwise asks for UAC.
pub fn set_adapter(name: &str, enable: bool) -> Result<(), String> {
    let verb = if enable { "Enable" } else { "Disable" };
    let script = format!(
        "$ErrorActionPreference='Stop'; Get-NetAdapter -Name '{}' | {}-NetAdapter -Confirm:$false",
        name.replace('\'', "''"),
        verb
    );
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
    elevate::run(
        "powershell.exe",
        &format!("-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -EncodedCommand {encoded}"),
    )
}

/// Run a hidden helper command without elevation and report success.
pub(crate) fn run_hidden(exe: &str, args: &[&str]) -> bool {
    Command::new(exe)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}
