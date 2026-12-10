; Installs the tzip command next to the app and registers it on the user PATH (see archive-shell/src/cli_path).
; The CLI must be built before `tauri build`: cargo build --release -p archive-cli
!define TZIP_CLI_SRC "${TAURIDIR}\..\..\target\release\tzip.exe"
!if /FileExists "${TZIP_CLI_SRC}"
!else
  !error "tzip.exe not found at ${TZIP_CLI_SRC}; run: cargo build --release -p archive-cli"
!endif

!macro NSIS_HOOK_POSTINSTALL
  SetOutPath "$INSTDIR"
  File "${TZIP_CLI_SRC}"
  ExecWait '"$INSTDIR\tzip-desktop.exe" --cli-register'
!macroend

; Removes the right-click menu entries and the PATH entry when TZip is uninstalled (not when it is only being updated).
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ${If} ${FileExists} "$INSTDIR\tzip-desktop.exe"
      ExecWait '"$INSTDIR\tzip-desktop.exe" --shell-uninstall'
    ${EndIf}
    Delete "$INSTDIR\tzip.exe"
  ${EndIf}
!macroend
