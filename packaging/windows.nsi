; Makes Tide-Setup.exe. Run by packaging/build.sh, which passes VERSION, FROM (the files) and OUT.
; It installs for one person, without asking for an administrator. "Tide-Setup.exe /S" installs without a window.
Unicode true
SetCompressor /SOLID lzma
!include MUI2.nsh
!ifndef NAME
  !define NAME "Tide"
!endif
!define GONE "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"

Name "${NAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${GONE}" "InstallLocation"
RequestExecutionLevel user
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "${NAME} Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT License"

!define MUI_ICON "..\tide.ico"
!define MUI_UNICON "..\tide.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\Tide.exe"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section
  SetOutPath "$INSTDIR"
  ; Windows lets a running program be renamed but not replaced.
  Delete "$INSTDIR\Tide.old.exe"
  Rename "$INSTDIR\Tide.exe" "$INSTDIR\Tide.old.exe"
  ClearErrors
  File "${FROM}\Tide.exe"
  File "${FROM}\WebView2Loader.dll"
  File "${FROM}\LICENSE"
  File "..\tide.ico"
  SetOutPath "$INSTDIR\licenses"
  File "${FROM}\licenses\*.*"
  SetOutPath "$INSTDIR"
  Delete "$INSTDIR\Tide.old.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  ; A shortcut that is there already may open a folder someone chose.
  IfFileExists "$SMPROGRAMS\${NAME}.lnk" +2
    CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\Tide.exe" "" "$INSTDIR\tide.ico"
  WriteRegStr HKCU "${GONE}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${GONE}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${GONE}" "Publisher" "bwmannering"
  WriteRegStr HKCU "${GONE}" "DisplayIcon" "$INSTDIR\tide.ico"
  WriteRegStr HKCU "${GONE}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${GONE}" "URLInfoAbout" "https://github.com/bwmannering/tide"
  WriteRegStr HKCU "${GONE}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${GONE}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${GONE}" "NoModify" 1
  WriteRegDWORD HKCU "${GONE}" "NoRepair" 1
  SectionGetSize 0 $0
  WriteRegDWORD HKCU "${GONE}" "EstimatedSize" $0
SectionEnd

!macro FORGET KIND
  DeleteRegValue HKCU "Software\Classes\.${KIND}\OpenWithProgids" "TideNotes.Note"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.${KIND}\shell\TideNotes"
!macroend

; Takes away the program only. Notes are in a folder of their own, which this never touches.
Section "Uninstall"
  Delete "$INSTDIR\Tide.exe"
  IfFileExists "$INSTDIR\Tide.exe" 0 +4
    MessageBox MB_OK|MB_ICONINFORMATION "Please close Tide first, then uninstall it again." /SD IDOK
    SetErrorLevel 1
    Abort
  ; "Open in Tide", if it was this copy that was switched on.
  ReadRegStr $0 HKCU "Software\Classes\TideNotes.Note\shell\open\command" ""
  StrLen $1 '"$INSTDIR\Tide.exe"'
  StrCpy $0 $0 $1
  StrCmp $0 '"$INSTDIR\Tide.exe"' 0 kept
    DeleteRegKey HKCU "Software\Classes\TideNotes.Note"
    DeleteRegKey HKCU "Software\TideNotes"
    DeleteRegValue HKCU "Software\RegisteredApplications" "TideNotes"
    !insertmacro FORGET "md"
    !insertmacro FORGET "markdown"
    !insertmacro FORGET "txt"
  kept:
  Delete "$INSTDIR\Tide.old.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\tide.ico"
  RMDir /r "$INSTDIR\licenses"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  DeleteRegKey HKCU "${GONE}"
SectionEnd
