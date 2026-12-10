; Removes the right-click menu entries when TZip is uninstalled (not when it is only being updated).
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ${If} ${FileExists} "$INSTDIR\tzip-desktop.exe"
      ExecWait '"$INSTDIR\tzip-desktop.exe" --shell-uninstall'
    ${EndIf}
  ${EndIf}
!macroend