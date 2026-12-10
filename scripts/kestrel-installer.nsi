Unicode true
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 32

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "WinVer.nsh"
!include "x64.nsh"

!define APP_KEY "Software\Kestrel\Installer"
!define ARP_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Kestrel"

Name "Kestrel ${VERSION}"
OutFile "${SETUP_EXE}"
InstallDir "$LOCALAPPDATA\Programs\Kestrel"
InstallDirRegKey HKCU "${APP_KEY}" "InstallDir"
Icon "${APP_ICON}"
UninstallIcon "${APP_ICON}"
BrandingText "Kestrel | Windows x64"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1033 "FileDescription" "Kestrel Setup"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "ProductName" "Kestrel"
VIAddVersionKey /LANG=1033 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "See the included license notices."

!define MUI_ABORTWARNING
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "${HEADER_BITMAP}"
!define MUI_HEADERIMAGE_UNBITMAP "${HEADER_BITMAP}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${WELCOME_BITMAP}"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${WELCOME_BITMAP}"
!define MUI_WELCOMEPAGE_TITLE "Install Kestrel"
!define MUI_WELCOMEPAGE_TEXT "Set up the native Windows workbench with the code editor and embedded Herdr runtime.$\r$\n$\r$\nSetup runs offline."
!define MUI_DIRECTORYPAGE_TEXT_TOP "Choose where to install Kestrel. Setup also adds Kestrel to the Start menu and Windows Installed apps."
!define MUI_FINISHPAGE_TITLE "Kestrel is ready"
!define MUI_FINISHPAGE_RUN "$INSTDIR\kestrel-native.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Kestrel"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var SetupMutex

Function .onInit
    SetShellVarContext current
    SetRegView 64
    ${IfNot} ${RunningX64}
        MessageBox MB_OK|MB_ICONSTOP "This installer requires 64-bit Windows." /SD IDOK
        SetErrorLevel 1
        Quit
    ${EndIf}
    ${IfNot} ${AtLeastWin10}
        MessageBox MB_OK|MB_ICONSTOP "Kestrel requires Windows 10 version 1809 or later." /SD IDOK
        SetErrorLevel 1
        Quit
    ${EndIf}
    ReadRegStr $0 HKLM "SOFTWARE\Microsoft\Windows NT\CurrentVersion" "CurrentBuildNumber"
    ${If} $0 < 17763
        MessageBox MB_OK|MB_ICONSTOP "Update Windows to version 1809 or later to use Kestrel terminals." /SD IDOK
        SetErrorLevel 1
        Quit
    ${EndIf}
    System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\KestrelSetup") p.s ?e'
    Pop $0
    Pop $SetupMutex
    ${If} $0 == 183
        MessageBox MB_OK|MB_ICONEXCLAMATION "Kestrel Setup is already running." /SD IDOK
        SetErrorLevel 1
        Quit
    ${EndIf}
FunctionEnd

Section "Kestrel"
    SetOutPath "$INSTDIR"
    ClearErrors
    File /oname=kestrel-native.new "${APP_EXE}"
    IfErrors install_failed
    System::Call 'kernel32::MoveFileExW(w "$INSTDIR\kestrel-native.new", w "$INSTDIR\kestrel-native.exe", i 9)i.r0'
    StrCmp $0 0 install_failed
    File /oname=THIRD-PARTY-LICENSE.txt "${LICENSE_FILE}"
    ClearErrors
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    IfErrors install_failed
    CreateShortcut "$SMPROGRAMS\Kestrel.lnk" "$INSTDIR\kestrel-native.exe" "" "$INSTDIR\kestrel-native.exe" 0
    WriteRegStr HKCU "${APP_KEY}" "InstallDir" "$INSTDIR"
    WriteRegStr HKCU "${ARP_KEY}" "DisplayName" "Kestrel"
    WriteRegStr HKCU "${ARP_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${ARP_KEY}" "DisplayIcon" "$INSTDIR\kestrel-native.exe,0"
    WriteRegStr HKCU "${ARP_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${ARP_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${ARP_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${ARP_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${ARP_KEY}" "NoRepair" 1
    Goto installed
install_failed:
    Delete "$INSTDIR\kestrel-native.new"
    MessageBox MB_OK|MB_ICONSTOP "Setup could not update the installation. Close Kestrel and run Setup again." /SD IDOK
    SetErrorLevel 1
    Abort
installed:
SectionEnd

Function un.onInit
    SetShellVarContext current
    SetRegView 64
    System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\KestrelSetup") p.s ?e'
    Pop $0
    Pop $SetupMutex
    ${If} $0 == 183
        MessageBox MB_OK|MB_ICONEXCLAMATION "Close the other Kestrel Setup window first." /SD IDOK
        SetErrorLevel 1
        Quit
    ${EndIf}
FunctionEnd

Section "Uninstall"
    IfFileExists "$INSTDIR\kestrel-native.exe" 0 removed_app
    ClearErrors
    Delete "$INSTDIR\kestrel-native.exe"
    IfErrors uninstall_failed
removed_app:
    Delete "$SMPROGRAMS\Kestrel.lnk"
    Delete "$INSTDIR\THIRD-PARTY-LICENSE.txt"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "${ARP_KEY}"
    DeleteRegKey HKCU "${APP_KEY}"
    Goto removed
uninstall_failed:
    MessageBox MB_OK|MB_ICONEXCLAMATION "Close Kestrel before uninstalling it." /SD IDOK
    SetErrorLevel 1
    Abort
removed:
SectionEnd
