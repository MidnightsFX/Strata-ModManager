; strata-cli is installed beside strata.exe. These put that folder on the user's PATH and take it off
; again; strata-cli edits the PATH itself (src-tauri/cli/src/winpath.rs). The broadcast tells
; Explorer, so terminals started from it afterwards see the change.

!macro NSIS_HOOK_POSTINSTALL
  Push $0
  nsExec::Exec '"$INSTDIR\strata-cli.exe" --add-to-path'
  Pop $0
  SendMessage 0xFFFF 0x1A 0 "STR:Environment" /TIMEOUT=5000
  Pop $0
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Push $0
  nsExec::Exec '"$INSTDIR\strata-cli.exe" --remove-from-path'
  Pop $0
  SendMessage 0xFFFF 0x1A 0 "STR:Environment" /TIMEOUT=5000
  Pop $0
!macroend
