//! "Start with Windows": a Scheduled Task that runs WinDock at logon with
//! highest privileges, so enabling/disabling NICs needs no UAC prompt.

use super::{elevate, run_hidden};

const TASK: &str = "WinDock";

pub fn is_enabled() -> bool {
    run_hidden("schtasks.exe", &["/Query", "/TN", TASK])
}

pub fn set(enable: bool) -> Result<(), String> {
    if !enable {
        return elevate::run("schtasks.exe", &format!("/Delete /TN {TASK} /F"));
    }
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
    result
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
