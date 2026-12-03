Unicode True

!include "LogicLib.nsh"
!include "x64.nsh"

!define PRODUCT "B for Item Search (Terminal)"
!define EXE "b-for-item-search-tui.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\BForItemSearchTui"

Name "${PRODUCT}"
OutFile "${OUTPUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\B for Item Search Terminal"
RequestExecutionLevel user
SetCompressor /SOLID lzma

Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "This installer requires 64-bit Windows."
    Abort
  ${EndIf}
  SetRegView 64
  ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  ${If} $0 != ""
    StrCpy $INSTDIR $0
  ${EndIf}
FunctionEnd

Section "Terminal app"
  SetOutPath "$INSTDIR"
  ClearErrors
  File /oname=${EXE} "${INPUT_FILE}"
  IfErrors install_failed
  WriteUninstaller "$INSTDIR\Uninstall-TUI.exe"
  IfErrors install_failed

  CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '$\"$INSTDIR\Uninstall-TUI.exe$\"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  Goto install_done

  install_failed:
    MessageBox MB_ICONSTOP "Close B for Brahmin Item Search Terminal and check that the install folder is writable."
    Abort
  install_done:
SectionEnd

Section "Uninstall"
  SetRegView 64
  ClearErrors
  Delete "$INSTDIR\${EXE}"
  IfErrors uninstall_failed
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  Delete "$INSTDIR\Uninstall-TUI.exe"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  RMDir "$INSTDIR"
  Goto uninstall_done

  uninstall_failed:
    MessageBox MB_ICONSTOP "Close B for Brahmin Item Search Terminal before uninstalling."
    Abort
  uninstall_done:
SectionEnd
