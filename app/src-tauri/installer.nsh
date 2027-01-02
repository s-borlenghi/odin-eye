; Additions to the installer for Windows that Tauri makes.

; An older version is there already: one question, and then it is updated in its own folder. Without
; this, the installer asks whether to uninstall first, and opens the uninstaller.
; /UPDATE and /P are words of Tauri's installer: keep what is there, and only show the progress.
; /R opens the app at the end. The names of Tauri, such as VERSION, do not exist yet at this place,
; so the version comes from the installer itself.
!define MUI_CUSTOMFUNCTION_GUIINIT OfferUpdate
Function OfferUpdate
  Push $0
  Push $1
  Push $2
  Push $3
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/P" $1
  ${If} ${Errors}
    ReadRegStr $1 SHCTX "Software\Microsoft\Windows\CurrentVersion\Uninstall\$(^Name)" "DisplayVersion"
    ${If} $1 != ""
      ; 1: this one is newer
      ${GetFileVersion} "$EXEPATH" $3
      StrCpy $3 $3 -2 ; 3.1.0.0 is written 3.1.0
      ${VersionCompare} "$3" "$1" $2
      ${If} $2 = 1
      ${AndIf} ${Cmd} `MessageBox MB_YESNO|MB_ICONQUESTION "$(^Name) $1 is installed on this computer.$\n$\nUpdate it to version $3? Your names, comments and settings stay. If the app is open, it is closed.$\n$\nChoose No to install in another way." IDYES`
        Exec '"$EXEPATH" /P /UPDATE /R'
        Quit
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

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
