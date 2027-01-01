; نصب‌کننده‌ی FM: فقط برای کاربر فعلی، بدون دسترسی مدیر، و همه‌چیز برگشت‌پذیر
Unicode true
!include "MUI2.nsh"
!ifndef VERSION
  !define VERSION "0.10.0"
!endif
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\FM"

Name "FM"
OutFile "FM-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\FM"
InstallDirRegKey HKCU "Software\FM" "InstallDir"
RequestExecutionLevel user
SetCompressor zlib
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "FM"
VIAddVersionKey "CompanyName" "FM project"
VIAddVersionKey "FileDescription" "FM Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "FM project"

!define MUI_ICON "..\assets\fm.ico"
!define MUI_UNICON "..\assets\fm.ico"
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\FM.exe"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Farsi"

Section "FM" SecMain
  SectionIn RO
  ; نسخه‌ی قبلی بسته شود تا فایلش قابل جایگزینی باشد
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "FM.exe"
  ExecWait '"$PLUGINSDIR\FM.exe" --quit'
  SetOutPath "$INSTDIR"
  File "FM.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\FM.lnk" "$INSTDIR\FM.exe"
  WriteRegStr HKCU "Software\FM" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "DisplayName" "FM"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "Publisher" "FM project"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\FM.exe"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
SectionEnd

Section "Desktop shortcut" SecDesktop
  CreateShortcut "$DESKTOP\FM.lnk" "$INSTDIR\FM.exe"
SectionEnd

Section /o "Open in FM (folder menu)" SecMenu
  ExecWait '"$INSTDIR\FM.exe" --enable menu'
SectionEnd

Section /o "Default file manager" SecDefault
  ExecWait '"$INSTDIR\FM.exe" --enable default'
SectionEnd

Section /o "Dock (starts with Windows)" SecDock
  ExecWait '"$INSTDIR\FM.exe" --enable dock'
SectionEnd

Section /o "Island (starts with Windows)" SecIsland
  ExecWait '"$INSTDIR\FM.exe" --enable island'
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "File manager, downloader and task manager."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "A shortcut on the desktop."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMenu} "Adds Open in FM to the folder right-click menu."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDefault} "Folders open in FM instead of Explorer. Can be turned off in Settings."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDock} "A replacement for the taskbar. Can be turned off in Settings."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecIsland} "Small bar at the top of the screen. Can be turned off in Settings."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  ; اول همه‌ی تغییرات ویندوز برمی‌گردد
  ExecWait '"$INSTDIR\FM.exe" --cleanup'
  Delete "$INSTDIR\FM.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\FM.lnk"
  Delete "$DESKTOP\FM.lnk"
  DeleteRegKey HKCU "${KEY}"
  DeleteRegKey HKCU "Software\FM"
SectionEnd
