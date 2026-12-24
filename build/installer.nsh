; Extra choices in the MMGrab installer. electron-builder picks this file up by its name.

!ifndef BUILD_UNINSTALLER
  Var wantDesktop
  Var wantStartMenu
  Var desktopBox
  Var startMenuBox

  ; Always install for the current user, so no admin password is needed.
  !macro customInstallMode
    StrCpy $isForceCurrentInstall "1"
  !macroend

  !macro customInit
    StrCpy $wantDesktop ${BST_CHECKED}
    StrCpy $wantStartMenu ${BST_CHECKED}
    ; When installing over an older copy, start from what the user has now.
    ReadRegStr $0 HKCU "${INSTALL_REGISTRY_KEY}" InstallLocation
    ${if} $0 != ""
      ${ifNot} ${FileExists} "$DESKTOP\${SHORTCUT_NAME}.lnk"
        StrCpy $wantDesktop ${BST_UNCHECKED}
      ${endIf}
      ${ifNot} ${FileExists} "$SMPROGRAMS\${SHORTCUT_NAME}.lnk"
        StrCpy $wantStartMenu ${BST_UNCHECKED}
      ${endIf}
    ${endIf}
  !macroend

  !macro customPageAfterChangeDir
    Page custom choicesShow choicesLeave

    Function choicesShow
      !insertmacro MUI_HEADER_TEXT "Shortcuts" "Choose where to add ${PRODUCT_NAME}."
      nsDialogs::Create 1018
      Pop $0
      ${NSD_CreateCheckbox} 0 0 100% 14u "Add a desktop shortcut"
      Pop $desktopBox
      ${NSD_SetState} $desktopBox $wantDesktop
      ${NSD_CreateCheckbox} 0 20u 100% 14u "Add to the Start menu"
      Pop $startMenuBox
      ${NSD_SetState} $startMenuBox $wantStartMenu
      nsDialogs::Show
    FunctionEnd

    Function choicesLeave
      ${NSD_GetState} $desktopBox $wantDesktop
      ${NSD_GetState} $startMenuBox $wantStartMenu
    FunctionEnd
  !macroend

  !macro applyShortcut WANTED LINK
    ${if} ${WANTED} == ${BST_CHECKED}
      ${ifNot} ${FileExists} "${LINK}"
        CreateShortCut "${LINK}" "$appExe" "" "$appExe" 0 "" "" "${APP_DESCRIPTION}"
        ClearErrors
        WinShell::SetLnkAUMI "${LINK}" "${APP_ID}"
      ${endIf}
    ${else}
      WinShell::UninstShortcut "${LINK}"
      Delete "${LINK}"
    ${endIf}
  !macroend

  !macro customInstall
    !insertmacro applyShortcut $wantDesktop "$newDesktopLink"
    !insertmacro applyShortcut $wantStartMenu "$newStartMenuLink"
    ; The "Run MMGrab" box on the last page must work without the Start menu shortcut.
    StrCpy $launchLink "$appExe"
    ; Version 0.1.1 could open MMGrab with Windows. That option is gone, so undo it.
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCT_NAME}"
  !macroend
!endif
