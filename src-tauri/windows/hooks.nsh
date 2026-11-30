; WinDock installer hooks (Tauri 2 NSIS).
; WinDock normally runs elevated from the "WinDock" Scheduled Task, so a plain
; per-user installer cannot kill it. Ending the task works without elevation.

!macro WINDOCK_STOP
  DetailPrint "Closing running WinDock..."
  nsExec::Exec 'schtasks.exe /End /TN WinDock'
  Pop $0
  nsExec::Exec 'taskkill.exe /F /IM windock.exe'
  Pop $0
  Sleep 1500
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro WINDOCK_STOP
!macroend

; After an install/update, start WinDock again through its elevated logon task
; (if "Start with Windows" is enabled). If the task does not exist this fails
; silently and the normal "Run WinDock" finish-page option applies.
!macro NSIS_HOOK_POSTINSTALL
  nsExec::Exec 'schtasks.exe /Run /TN WinDock'
  Pop $0
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro WINDOCK_STOP
!macroend
