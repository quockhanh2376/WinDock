//! "Start with Windows". Two ways, only one active at a time:
//! * the "WinDock" Scheduled Task: runs WinDock at logon with highest privileges, so
//!   enabling/disabling NICs needs no UAC prompt (creating it needs admin once);
//! * the per-user Run key (HKCU\...\Run "WinDock"): needs no admin, so it is the
//!   default turned on at the first run after install. WinDock then starts normally
//!   (not elevated) and asks UAC only when a NIC is switched.

use super::{elevate, run_hidden, wide};
use windows_sys::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};

const TASK: &str = "WinDock";
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_NAME: &str = "WinDock";

pub fn task_exists() -> bool {
    run_hidden("schtasks.exe", &["/Query", "/TN", TASK])
}

fn run_key_exists() -> bool {
    let (k, v) = (wide(RUN_KEY), wide(RUN_NAME));
    let mut len = 0u32;
    let rc = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut len)
    };
    rc == 0
}

fn set_run_key() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let data = wide(&format!("\"{}\"", exe.display()));
    let (k, v) = (wide(RUN_KEY), wide(RUN_NAME));
    let rc = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), REG_SZ, data.as_ptr() as *const _, (data.len() * 2) as u32)
    };
    if rc == 0 { Ok(()) } else { Err(format!("Run key: error {rc}")) }
}

fn remove_run_key() {
    let (k, v) = (wide(RUN_KEY), wide(RUN_NAME));
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr()) };
}

pub fn is_enabled() -> bool {
    run_key_exists() || task_exists()
}

/// First run after install: start with Windows by default (no admin needed).
pub fn enable_default() -> Result<(), String> {
    if is_enabled() { Ok(()) } else { set_run_key() }
}

/// At startup: if the admin task exists the Run key would start a second, non-elevated
/// copy first, so keep only the task.
pub fn tidy() {
    if run_key_exists() && task_exists() {
        remove_run_key();
    }
}

/// Tray toggle. Enabling tries the admin task (one UAC prompt); if that is refused it
/// falls back to the Run key so WinDock still starts with Windows.
pub fn set(enable: bool) -> Result<(), String> {
    if !enable {
        remove_run_key();
        return if task_exists() { elevate::run("schtasks.exe", &format!("/Delete /TN {TASK} /F")) } else { Ok(()) };
    }
    match create_task() {
        Ok(()) => {
            remove_run_key();
            Ok(())
        }
        Err(e) => set_run_key().map_err(|e2| format!("{e}; {e2}")),
    }
}

fn create_task() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let user = format!(
        "{}\\{}",
        std::env::var("USERDOMAIN").unwrap_or_default(),
        std::env::var("USERNAME").unwrap_or_default()
    );
    let xml = task_xml(&exe.to_string_lossy(), &user);
    let path = std::env::temp_dir().join("windock-task.xml");
    // Task Scheduler expects UTF-16 LE with BOM for this declaration.
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(xml.encode_utf16().flat_map(|c| c.to_le_bytes()));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let result = elevate::run(
        "schtasks.exe",
        &format!("/Create /TN {TASK} /XML \"{}\" /F", path.display()),
    );
    let _ = std::fs::remove_file(&path);
    result?;
    if task_exists() { Ok(()) } else { Err("Scheduled Task was not created".into()) }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn task_xml(exe: &str, user: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>WinDock desktop info widget</Description></RegistrationInfo>
  <Triggers>
    <LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId><Delay>PT5S</Delay></LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec><Command>{exe}</Command></Exec>
  </Actions>
</Task>
"#,
        user = esc(user),
        exe = esc(exe)
    )
}
