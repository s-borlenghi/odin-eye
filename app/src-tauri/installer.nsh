; Additions to the installer for Windows that Tauri makes.

; Versions up to 0.2 went to AppData\Local\Odin Eye, where programs do not belong. The notes of the
; user are there now. This removes the old program; its uninstaller keeps notes and settings.
!macro NSIS_HOOK_PREINSTALL
  Push $0
  Push $1
  SetShellVarContext current
  StrCpy $0 "$LOCALAPPDATA\${PRODUCTNAME}"
  StrCpy $1 "$LOCALAPPDATA\Programs\${PRODUCTNAME}"
  ${If} ${FileExists} "$0\uninstall.exe"
    ; With _? it runs from its own folder, so that waiting for it works. It cannot delete itself then.
    ExecWait '"$0\uninstall.exe" /S _?=$0'
    Delete "$0\uninstall.exe"
    RMDir "$0"
    DeleteRegKey HKCU "${MANUPRODUCTKEY}"
  ${EndIf}
  ; The installer suggests the folder of the last time.
  ${If} $INSTDIR == $0
    StrCpy $INSTDIR $1
  ${EndIf}
  ${If} $MultiUser.InstallMode == "AllUsers"
    SetShellVarContext all
  ${EndIf}
  Pop $1
  Pop $0
  SetOutPath $INSTDIR
!macroend

; The user can choose to delete the notes and settings too.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    RmDir /r "$LOCALAPPDATA\${PRODUCTNAME}"
  ${EndIf}
!macroend
