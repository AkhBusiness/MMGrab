; Extra choices in the MMGrab installer. electron-builder picks this file up by its name.

!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"

!ifndef BUILD_UNINSTALLER
  Var wantDesktop
  Var wantStartup
  Var desktopBox
  Var startupBox

  ; Always install for the current user, so no admin password is needed.
  !macro customInstallMode
    StrCpy $isForceCurrentInstall "1"
  !macroend

  !macro customInit
    StrCpy $wantDesktop ${BST_CHECKED}
    StrCpy $wantStartup ${BST_UNCHECKED}
    ; When installing over an older copy, start from what the user has now.
    ReadRegStr $0 HKCU "${INSTALL_REGISTRY_KEY}" InstallLocation
    ${if} $0 != ""
    ${andIfNot} ${FileExists} "$DESKTOP\${SHORTCUT_NAME}.lnk"
      StrCpy $wantDesktop ${BST_UNCHECKED}
    ${endIf}
    ReadRegStr $0 HKCU "${RUN_KEY}" "${PRODUCT_NAME}"
    ${if} $0 != ""
      StrCpy $wantStartup ${BST_CHECKED}
    ${endIf}
  !macroend

  !macro customPageAfterChangeDir
    Page custom choicesShow choicesLeave

    Function choicesShow
      !insertmacro MUI_HEADER_TEXT "Shortcuts and startup" "Choose how you want to open ${PRODUCT_NAME}."
      nsDialogs::Create 1018
      Pop $0
      ${NSD_CreateCheckbox} 0 0 100% 14u "Add a desktop shortcut"
      Pop $desktopBox
      ${NSD_SetState} $desktopBox $wantDesktop
      ${NSD_CreateCheckbox} 0 20u 100% 14u "Open ${PRODUCT_NAME} when Windows starts"
      Pop $startupBox
      ${NSD_SetState} $startupBox $wantStartup
      nsDialogs::Show
    FunctionEnd

    Function choicesLeave
      ${NSD_GetState} $desktopBox $wantDesktop
      ${NSD_GetState} $startupBox $wantStartup
    FunctionEnd
  !macroend

  !macro customInstall
    ${if} $wantDesktop == ${BST_CHECKED}
      ${ifNot} ${FileExists} "$newDesktopLink"
        CreateShortCut "$newDesktopLink" "$appExe" "" "$appExe" 0 "" "" "${APP_DESCRIPTION}"
        ClearErrors
        WinShell::SetLnkAUMI "$newDesktopLink" "${APP_ID}"
      ${endIf}
    ${else}
      WinShell::UninstShortcut "$newDesktopLink"
      Delete "$newDesktopLink"
    ${endIf}
    ${if} $wantStartup == ${BST_CHECKED}
      WriteRegStr HKCU "${RUN_KEY}" "${PRODUCT_NAME}" '"$appExe"'
    ${else}
      DeleteRegValue HKCU "${RUN_KEY}" "${PRODUCT_NAME}"
    ${endIf}
  !macroend
!endif

!macro customUnInstall
  ${ifNot} ${isUpdated}
    DeleteRegValue HKCU "${RUN_KEY}" "${PRODUCT_NAME}"
  ${endIf}
!macroend
