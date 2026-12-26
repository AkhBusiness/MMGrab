!include "${TAURIDIR}\..\common\installer\shortcuts.nsh"

; Where versions up to 0.1.3 (made with Electron) wrote down their folder.
!define OLD_KEY "Software\fdfb3b66-1d25-516f-8c5e-9158da5394f6"

!macro NSIS_HOOK_PREINSTALL
  StrCpy $R7 0
  ReadRegStr $R8 HKCU "${OLD_KEY}" "InstallLocation"
  ${If} $R8 != ""
  ${AndIf} ${FileExists} "$R8\Uninstall ${PRODUCTNAME}.exe"
    StrCpy $R7 1
  ${EndIf}
  !insertmacro PMM_REMEMBER_SHORTCUTS $R7

  ; Replace the old version, so there are never two. Settings are kept.
  ${If} $R7 = 1
    DetailPrint "Removing the previous version..."
    SetOutPath $TEMP
    ExecWait '"$R8\Uninstall ${PRODUCTNAME}.exe" /S /currentuser _?=$R8'
    Delete "$R8\Uninstall ${PRODUCTNAME}.exe"
    RMDir "$R8"
    ; Version 0.1.1 could open MMGrab with Windows.
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
    SetOutPath $INSTDIR
  ${EndIf}
!macroend

; Windows shows an app's notifications under this name and picture. Without it they would need the
; Start menu shortcut, which is a choice.
!define NOTIFY_KEY "Software\Classes\AppUserModelId\${BUNDLEID}"

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "${NOTIFY_KEY}" "DisplayName" "${PRODUCTNAME}"
  WriteRegStr HKCU "${NOTIFY_KEY}" "IconUri" "$INSTDIR\icon.png"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegKey HKCU "${NOTIFY_KEY}"
!macroend

!macro NSIS_HOOK_PREFINISHPAGE
  !insertmacro PMM_SHORTCUTS_PAGE
!macroend
