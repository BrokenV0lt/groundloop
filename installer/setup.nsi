; Build with: makensis -DVERSION=3.1.0 setup.nsi, after putting Groundloop.exe and Plugins beside this file.
!ifndef VERSION
  !error "Pass -DVERSION=X.Y.Z"
!endif
Unicode true
SetCompressor /SOLID lzma
SetCompressorDictSize 64
!include MUI2.nsh
!include WinVer.nsh
!include x64.nsh
!include FileFunc.nsh
Name "Groundloop"
OutFile "Groundloop-Setup-${VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\Groundloop"
InstallDirRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Groundloop" "InstallLocation"
RequestExecutionLevel user
VIProductVersion ${VERSION}.0
VIAddVersionKey "ProductName" "Groundloop"
VIAddVersionKey "FileDescription" "Groundloop Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "BrokenV0lt"
VIAddVersionKey "LegalCopyright" "MIT License, BrokenV0lt"
!define MUI_ICON "..\assets\app.ico"
!define MUI_UNICON "..\assets\app.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\Groundloop.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Groundloop"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!define UK "Software\Microsoft\Windows\CurrentVersion\Uninstall\Groundloop"
Var Updating
Function .onInit
  ; /UPDATE comes from the app itself: keep the shortcuts as they are and open the app afterwards.
  StrCpy $Updating 0
  ${GetParameters} $R1
  ClearErrors
  ${GetOptions} $R1 "/UPDATE" $R2
  ${IfNot} ${Errors}
    StrCpy $Updating 1
  ${EndIf}
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Groundloop needs 64-bit Windows."
    Abort
  ${EndIf}
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_ICONSTOP "Groundloop needs Windows 10 or newer."
    Abort
  ${EndIf}
FunctionEnd
Section
  ; Groundloop used to be called Voltage Studio. Remove that version first; songs and settings stay.
  IfFileExists "$LOCALAPPDATA\Programs\Voltage Studio\Uninstall.exe" 0 noold
    againold:
    ExecWait '"$LOCALAPPDATA\Programs\Voltage Studio\Uninstall.exe" /S _?=$LOCALAPPDATA\Programs\Voltage Studio'
    IfFileExists "$LOCALAPPDATA\Programs\Voltage Studio\Voltage Studio.exe" 0 goneold
      MessageBox MB_RETRYCANCEL "Close Voltage Studio, then press Retry." /SD IDCANCEL IDRETRY againold
      Abort
    goneold:
    Delete "$LOCALAPPDATA\Programs\Voltage Studio\Uninstall.exe"
    RMDir "$LOCALAPPDATA\Programs\Voltage Studio"
  noold:
  SetOutPath "$INSTDIR"
  ; During an update the app is still closing, so wait up to 20 seconds for it.
  StrCpy $R0 0
  retry:
  ClearErrors
  File "Groundloop.exe"
  IfErrors 0 ok
    ${If} $Updating == 1
    ${AndIf} $R0 < 40
      IntOp $R0 $R0 + 1
      Sleep 500
      Goto retry
    ${EndIf}
    MessageBox MB_RETRYCANCEL "Close Groundloop, then press Retry." /SD IDCANCEL IDRETRY retry
    ${If} $Updating == 1
      Exec '"$INSTDIR\Groundloop.exe"'
    ${EndIf}
    Abort
  ok:
  File "README.txt"
  File "Licenses.txt"
  RMDir /r "$INSTDIR\Plugins"
  File /r "Plugins"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  ${If} $Updating == 0
  CreateShortcut "$SMPROGRAMS\Groundloop.lnk" "$INSTDIR\Groundloop.exe"
  CreateShortcut "$DESKTOP\Groundloop.lnk" "$INSTDIR\Groundloop.exe"
  ${EndIf}
  WriteRegStr HKCU "Software\Classes\.volt" "" "Groundloop.Project"
  WriteRegStr HKCU "Software\Classes\Groundloop.Project" "" "Groundloop project"
  WriteRegStr HKCU "Software\Classes\Groundloop.Project\DefaultIcon" "" "$INSTDIR\Groundloop.exe,0"
  WriteRegStr HKCU "Software\Classes\Groundloop.Project\shell\open\command" "" '"$INSTDIR\Groundloop.exe" "%1"'
  WriteRegStr HKCU "${UK}" "DisplayName" "Groundloop"
  WriteRegStr HKCU "${UK}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UK}" "DisplayIcon" "$INSTDIR\Groundloop.exe"
  WriteRegStr HKCU "${UK}" "Publisher" "BrokenV0lt"
  WriteRegStr HKCU "${UK}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UK}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UK}" "URLInfoAbout" "https://brokenv0lt.github.io/groundloop/"
  WriteRegDWORD HKCU "${UK}" "NoModify" 1
  WriteRegDWORD HKCU "${UK}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UK}" "EstimatedSize" $0
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  ${If} $Updating == 1
    Exec '"$INSTDIR\Groundloop.exe"'
  ${EndIf}
SectionEnd
Section Uninstall
  Delete "$INSTDIR\Groundloop.exe"
  Delete "$INSTDIR\README.txt"
  Delete "$INSTDIR\Licenses.txt"
  RMDir /r "$INSTDIR\Plugins"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Groundloop.lnk"
  Delete "$DESKTOP\Groundloop.lnk"
  DeleteRegKey HKCU "Software\Classes\Groundloop.Project"
  DeleteRegKey HKCU "Software\Classes\.volt"
  DeleteRegKey HKCU "${UK}"
SectionEnd
