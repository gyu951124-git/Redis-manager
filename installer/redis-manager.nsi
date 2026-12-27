Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
SetCompressorDictSize 32

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "WinVer.nsh"
!include "x64.nsh"

!ifndef APP_VERSION
  !error "APP_VERSION is required."
!endif
!ifndef APP_EXE
  !error "APP_EXE is required."
!endif
!ifndef APP_ICON
  !error "APP_ICON is required."
!endif
!ifndef OUTPUT_PATH
  !error "OUTPUT_PATH is required."
!endif

!define APP_NAME "Redis Manager"
!define APP_KEY "Software\RedisManager"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\RedisManager"

Name "${APP_NAME}"
Caption "${APP_NAME} 설치"
OutFile "${OUTPUT_PATH}"
InstallDir "$LOCALAPPDATA\Programs\Redis Manager"
InstallDirRegKey HKCU "${APP_KEY}" "InstallDir"
BrandingText "${APP_NAME}"
ShowInstDetails show
ShowUninstDetails show
VIProductVersion "${APP_VERSION}.0"
VIAddVersionKey /LANG=1042 "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=1042 "FileDescription" "${APP_NAME} 설치 프로그램"
VIAddVersionKey /LANG=1042 "FileVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=1042 "ProductVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=1042 "LegalCopyright" "Redis Manager contributors"

!define MUI_ICON "${APP_ICON}"
!define MUI_UNICON "${APP_ICON}"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Redis Manager 설치"
!define MUI_WELCOMEPAGE_TEXT "Redis Manager를 설치합니다.$\r$\n$\r$\n설치 후 시작 메뉴 또는 바탕 화면에서 앱을 실행할 수 있습니다."
!define MUI_FINISHPAGE_TITLE "설치가 완료되었습니다"
!define MUI_FINISHPAGE_RUN "$INSTDIR\redis-manager.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Redis Manager 실행"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "Korean"

Function .onInit
  SetShellVarContext current
  SetRegView 64
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "64비트 Windows가 필요합니다."
    Abort
  ${EndIf}
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "Windows 10 이상이 필요합니다."
    Abort
  ${EndIf}
  FindWindow $0 "" "Redis Manager"
  ${If} $0 != 0
    MessageBox MB_OK|MB_ICONEXCLAMATION "Redis Manager를 종료한 뒤 설치 프로그램을 다시 실행해주세요."
    Abort
  ${EndIf}
FunctionEnd

Section "Redis Manager (필수)" SecApp
  SectionIn RO
  SetShellVarContext current
  SetRegView 64
  SetOutPath "$INSTDIR"
  File /oname=redis-manager.exe "${APP_EXE}"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\Redis Manager"
  CreateShortcut "$SMPROGRAMS\Redis Manager\Redis Manager.lnk" "$INSTDIR\redis-manager.exe" "" "$INSTDIR\redis-manager.exe" 0
  CreateShortcut "$SMPROGRAMS\Redis Manager\Redis Manager 제거.lnk" "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "${APP_KEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\redis-manager.exe,0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0
SectionEnd

Section "바탕 화면 바로 가기" SecDesktop
  SetShellVarContext current
  CreateShortcut "$DESKTOP\Redis Manager.lnk" "$INSTDIR\redis-manager.exe" "" "$INSTDIR\redis-manager.exe" 0
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecApp} "앱과 시작 메뉴 바로 가기를 설치합니다."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "바탕 화면에서 바로 실행할 수 있는 아이콘을 만듭니다."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function un.onInit
  SetShellVarContext current
  SetRegView 64
  FindWindow $0 "" "Redis Manager"
  ${If} $0 != 0
    MessageBox MB_OK|MB_ICONEXCLAMATION "Redis Manager를 종료한 뒤 제거 프로그램을 다시 실행해주세요."
    Abort
  ${EndIf}
FunctionEnd

Section "Uninstall"
  SetShellVarContext current
  SetRegView 64
  Delete "$INSTDIR\redis-manager.exe"
  Delete "$INSTDIR\uninstall.exe"
  Delete "$SMPROGRAMS\Redis Manager\Redis Manager.lnk"
  Delete "$SMPROGRAMS\Redis Manager\Redis Manager 제거.lnk"
  RMDir "$SMPROGRAMS\Redis Manager"
  Delete "$DESKTOP\Redis Manager.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "${APP_KEY}"
  RMDir "$INSTDIR"
SectionEnd
