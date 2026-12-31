; Makes Tide-Setup.exe. Run by packaging/build.sh, which passes VERSION, FROM (the files) and OUT.
; It installs for one person, without asking for an administrator. "Tide-Setup.exe /S" installs without a window.
Unicode true
SetCompressor /SOLID lzma
!include MUI2.nsh
!include LogicLib.nsh
!ifndef NAME
  !define NAME "Tide"
!endif
!define GONE "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"

Name "${NAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${GONE}" "InstallLocation"
RequestExecutionLevel user
; A file that cannot be written stops the setup, also without a window, instead of being left out.
AllowSkipFiles off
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

; Windows lets the files of a running program be renamed but not replaced. A renamed one can be in use itself, so each gets a number.
!macro ASIDE FILE
  StrCpy $1 0
  ${Do}
    IntOp $1 $1 + 1
    Delete "$INSTDIR\${FILE}.old$1"
  ${LoopWhile} ${FileExists} "$INSTDIR\${FILE}.old$1"
  Rename "$INSTDIR\${FILE}" "$INSTDIR\${FILE}.old$1"
!macroend

Section
  SetOutPath "$INSTDIR"
  !insertmacro ASIDE "Tide.exe"
  !insertmacro ASIDE "WebView2Loader.dll"
  ClearErrors
  File "${FROM}\Tide.exe"
  File "${FROM}\WebView2Loader.dll"
  File "${FROM}\LICENSE"
  File "..\tide.ico"
  SetOutPath "$INSTDIR\licenses"
  File "${FROM}\licenses\*.*"
  SetOutPath "$INSTDIR"
  ; Those still in use stay until next time.
  Delete "$INSTDIR\Tide.exe.old*"
  Delete "$INSTDIR\WebView2Loader.dll.old*"
  Delete "$INSTDIR\Tide.old*.exe"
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
  ; Windows looks again at the icons it had in mind.
  System::Call "shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)"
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
  Delete "$INSTDIR\Tide.exe.old*"
  Delete "$INSTDIR\Tide.old*.exe"
  Delete "$INSTDIR\WebView2Loader.dll.old*"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\tide.ico"
  RMDir /r "$INSTDIR\licenses"
  RMDir /r "$INSTDIR\icons"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  DeleteRegKey HKCU "${GONE}"
SectionEnd
