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

; Clean install: every new install starts from the new app with default settings.
; Removes the old program files, the saved settings (config.json), the WebView data
; (cache / local storage) and the old log. The "WinDock" logon task (Start with
; Windows) is kept: it points at the same exe path and needs admin to recreate.
!macro WINDOCK_WIPE
  DetailPrint "Removing the previous WinDock version and its settings..."
  ReadEnvStr $1 APPDATA
  ReadEnvStr $2 LOCALAPPDATA
  StrCmp $1 "" +2
    RMDir /r "$1\WinDock"
  StrCmp $2 "" +2
    RMDir /r "$2\app.windock.widget"
  Delete "$INSTDIR\windock.exe"
  Delete "$INSTDIR\windock.log"
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro WINDOCK_STOP
  !insertmacro WINDOCK_WIPE
!macroend

; After an install/update, start WinDock again through its elevated logon task
; (if "Start with Windows" is enabled). If the task does not exist this fails
; silently and the normal "Run WinDock" finish-page option applies.
!macro NSIS_HOOK_POSTINSTALL
  ; No desktop shortcut by default: remove the one silent/passive installs create
  ; (and one left by an older version). The finish-page checkbox can still add it.
  Delete "$DESKTOP\${PRODUCTNAME}.lnk"
  nsExec::Exec 'schtasks.exe /Run /TN WinDock'
  Pop $0
!macroend

; Finish page: "Create desktop shortcut" starts unticked.
!macro NSIS_HOOK_PREFINISHPAGE
  !define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro WINDOCK_STOP
  ; Per-user "Start with Windows" entry (the default since v2.0.4).
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "WinDock"
!macroend
