Unicode true
!include "MUI2.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"
!define APPKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Vexel"
Name "Vexel"
OutFile "..\dist\Vexel-1.0.0-Setup-x64.exe"
InstallDir "$LOCALAPPDATA\Programs\Vexel"
RequestExecutionLevel user
SetCompressor /SOLID lzma
VIProductVersion "1.0.0.0"
VIAddVersionKey "ProductName" "Vexel"
VIAddVersionKey "FileDescription" "Vexel Setup"
VIAddVersionKey "FileVersion" "1.0.0"
VIAddVersionKey "ProductVersion" "1.0.0"
VIAddVersionKey "LegalCopyright" "Vexel"
!define MUI_ICON "Vexel.ico"
!define MUI_UNICON "Vexel.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Установка Vexel 1.0.0"
!define MUI_WELCOMEPAGE_TEXT "Vexel будет установлен для текущего пользователя.$\r$\n$\r$\nЗакройте открытые окна Vexel. Профиль браузера сохранится. Для работы нужен Microsoft Edge WebView2 Runtime."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\Vexel.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Открыть Vexel"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Russian"
Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Для Vexel требуется Windows x64."
    Abort
  ${EndIf}
FunctionEnd
Section "Vexel"
 SetShellVarContext current
 SetRegView 64
 SetOutPath "$INSTDIR"
 File /r "..\target\package\app\*.*"
 WriteUninstaller "$INSTDIR\Uninstall.exe"
 CreateShortcut "$SMPROGRAMS\Vexel.lnk" "$INSTDIR\Vexel.exe"
 WriteRegStr HKCU "${APPKEY}" "DisplayName" "Vexel"
 WriteRegStr HKCU "${APPKEY}" "DisplayIcon" "$INSTDIR\Vexel.exe"
 WriteRegStr HKCU "${APPKEY}" "DisplayVersion" "1.0.0"
 WriteRegStr HKCU "${APPKEY}" "InstallLocation" "$INSTDIR"
 WriteRegStr HKCU "${APPKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
 WriteRegDWORD HKCU "${APPKEY}" "NoModify" 1
 WriteRegDWORD HKCU "${APPKEY}" "NoRepair" 1
SectionEnd
Section "Uninstall"
 SetShellVarContext current
 SetRegView 64
 Delete "$SMPROGRAMS\Vexel.lnk"
 !include "..\target\package\remove.nsh"
 Delete "$INSTDIR\.vexel-update\apply.exe"
 Delete "$INSTDIR\.vexel-update\update.json"
 Delete "$INSTDIR\.vexel-update\package.zip"
 RMDir "$INSTDIR\.vexel-update"
 Delete "$INSTDIR\Uninstall.exe"
 RMDir "$INSTDIR"
 DeleteRegKey HKCU "${APPKEY}"
SectionEnd
