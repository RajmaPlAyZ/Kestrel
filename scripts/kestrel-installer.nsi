Unicode true
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 32

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "WinVer.nsh"
!include "WinMessages.nsh"
!include "x64.nsh"
!include "Sections.nsh"

!define APP_KEY "Software\Kestrel\Installer"
!define ARP_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Kestrel"
!define FOLDER_VERB "Software\Classes\Directory\shell\Kestrel.Open"
!define BACKGROUND_VERB "Software\Classes\Directory\Background\shell\Kestrel.Open"

Name "Kestrel ${VERSION}"
OutFile "${SETUP_EXE}"
InstallDir "$LOCALAPPDATA\Programs\Kestrel"
!define MUI_ICON "${APP_ICON}"
!define MUI_UNICON "${APP_ICON}"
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
!define MUI_WELCOMEPAGE_TITLE "Install Kestrel ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Edit files, preview SVGs and run terminal agents in one native Windows workspace.$\r$\n$\r$\nSetup works offline. You can choose whether to add Kestrel to PATH and File Explorer."
!define MUI_DIRECTORYPAGE_TEXT_TOP "Choose where to install Kestrel. Setup also adds Kestrel to the Start menu and Windows Installed apps."
!define MUI_FINISHPAGE_TITLE "Kestrel is ready"
!define MUI_FINISHPAGE_RUN "$INSTDIR\kestrel.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Kestrel"

!define MUI_PAGE_CUSTOMFUNCTION_SHOW ShowUpdateWelcome
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipUpdateOptions
!insertmacro MUI_PAGE_DIRECTORY
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipUpdateOptions
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var SetupMutex
Var Updating

!macro UpdateUserPath mode
    System::Call 'kernel32::SetEnvironmentVariableW(w "KESTREL_PATH_MODE", w "${mode}")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "KESTREL_PATH_DIRECTORY", w "$INSTDIR")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "KESTREL_PATH_SCRIPT", w "$INSTDIR\kestrel-path.ps1")'
    nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "try { & ([scriptblock]::Create([IO.File]::ReadAllText($$env:KESTREL_PATH_SCRIPT))); exit 0 } catch { Write-Error $$_; exit 1 }"'
    Pop $0
    System::Call 'kernel32::SetEnvironmentVariableW(w "KESTREL_PATH_MODE", p 0)'
    System::Call 'kernel32::SetEnvironmentVariableW(w "KESTREL_PATH_DIRECTORY", p 0)'
    System::Call 'kernel32::SetEnvironmentVariableW(w "KESTREL_PATH_SCRIPT", p 0)'
    ${If} $0 == 0
        SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=2000
    ${Else}
        DetailPrint "Windows user PATH could not be updated."
        MessageBox MB_OK|MB_ICONEXCLAMATION "Setup could not update your Windows user PATH. Check setup details for the Windows error." /SD IDOK
    ${EndIf}
!macroend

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
    Call DetectInstallation
FunctionEnd

Function DetectInstallation
    StrCpy $Updating 0
    ReadRegStr $0 HKCU "${APP_KEY}" "InstallDir"
    Call CheckInstallDirectory
    ${If} $Updating == 0
        ReadRegStr $0 HKCU "${ARP_KEY}" "InstallLocation"
        Call CheckInstallDirectory
    ${EndIf}
FunctionEnd

Function CheckInstallDirectory
    ${If} $0 != ""
        ${If} ${FileExists} "$0\kestrel.exe"
        ${OrIf} ${FileExists} "$0\kestrel-native.exe"
            StrCpy $INSTDIR "$0"
            StrCpy $Updating 1
        ${EndIf}
    ${EndIf}
FunctionEnd

Function ShowUpdateWelcome
    ${If} $Updating == 1
        SendMessage $mui.WelcomePage.Title ${WM_SETTEXT} 0 "STR:Update Kestrel ${VERSION}"
        SendMessage $mui.WelcomePage.Text ${WM_SETTEXT} 0 "STR:Kestrel is installed in the folder below.$\r$\n$INSTDIR$\r$\n$\r$\nClose Kestrel, then select Update. Setup replaces the application in this folder and keeps your settings and integrations."
        GetDlgItem $0 $HWNDPARENT 1
        SendMessage $0 ${WM_SETTEXT} 0 "STR:&Update"
    ${EndIf}
FunctionEnd

Function SkipUpdateOptions
    ${If} $Updating == 1
        Abort
    ${EndIf}
FunctionEnd

Section "Kestrel" Core
    SectionIn RO
    SetOutPath "$INSTDIR"
    ClearErrors
    File /oname=kestrel.new "${APP_EXE}"
    IfErrors install_failed
    System::Call 'kernel32::MoveFileExW(w "$INSTDIR\kestrel.new", w "$INSTDIR\kestrel.exe", i 9)i.r0'
    StrCmp $0 0 install_failed
    File /oname=THIRD-PARTY-LICENSE.txt "${LICENSE_FILE}"
    File /oname=kestrel-path.ps1 "${PATH_SCRIPT}"
    ClearErrors
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    IfErrors install_failed
    CreateShortcut "$SMPROGRAMS\Kestrel.lnk" "$INSTDIR\kestrel.exe" "" "$INSTDIR\kestrel.exe" 0
    Delete "$INSTDIR\kestrel-native.exe"
    WriteRegStr HKCU "${APP_KEY}" "InstallDir" "$INSTDIR"
    WriteRegStr HKCU "${ARP_KEY}" "DisplayName" "Kestrel"
    WriteRegStr HKCU "${ARP_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${ARP_KEY}" "DisplayIcon" "$INSTDIR\kestrel.exe,0"
    WriteRegStr HKCU "${ARP_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${ARP_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${ARP_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${ARP_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${ARP_KEY}" "NoRepair" 1
    Goto installed
install_failed:
    Delete "$INSTDIR\kestrel.new"
    MessageBox MB_OK|MB_ICONSTOP "Setup could not update the installation. Close Kestrel and run Setup again." /SD IDOK
    SetErrorLevel 1
    Abort
installed:
SectionEnd

Section "Add Kestrel to PATH (current user)" PathOption
    ${If} $Updating == 1
        Return
    ${EndIf}
    WriteRegDWORD HKCU "${APP_KEY}" "PathEnabled" 1
    !insertmacro UpdateUserPath Add
SectionEnd

Section "Add Open with Kestrel to Explorer" ExplorerOption
    ${If} $Updating == 1
        Return
    ${EndIf}
    WriteRegDWORD HKCU "${APP_KEY}" "ExplorerEnabled" 1
    WriteRegStr HKCU "${FOLDER_VERB}" "" "Open with Kestrel"
    WriteRegStr HKCU "${FOLDER_VERB}" "Icon" '"$INSTDIR\kestrel.exe",0'
    WriteRegStr HKCU "${FOLDER_VERB}\command" "" '"$INSTDIR\kestrel.exe" "%1\."'
    WriteRegStr HKCU "${BACKGROUND_VERB}" "" "Open with Kestrel"
    WriteRegStr HKCU "${BACKGROUND_VERB}" "Icon" '"$INSTDIR\kestrel.exe",0'
    WriteRegStr HKCU "${BACKGROUND_VERB}\command" "" '"$INSTDIR\kestrel.exe" "%V\."'
SectionEnd

Section "-Apply integration choices"
    ${If} $Updating == 1
        Return
    ${EndIf}
    ${IfNot} ${SectionIsSelected} ${PathOption}
        WriteRegDWORD HKCU "${APP_KEY}" "PathEnabled" 0
        !insertmacro UpdateUserPath Remove
    ${EndIf}
    ${IfNot} ${SectionIsSelected} ${ExplorerOption}
        WriteRegDWORD HKCU "${APP_KEY}" "ExplorerEnabled" 0
        DeleteRegKey HKCU "${FOLDER_VERB}"
        DeleteRegKey HKCU "${BACKGROUND_VERB}"
    ${EndIf}
    System::Call 'shell32::SHChangeNotify(l 0x08000000, i 0, p 0, p 0)'
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
    !insertmacro MUI_DESCRIPTION_TEXT ${Core} "Install the Kestrel editor and embedded Runtime."
    !insertmacro MUI_DESCRIPTION_TEXT ${PathOption} "Run kestrel . from a new terminal window."
    !insertmacro MUI_DESCRIPTION_TEXT ${ExplorerOption} "Open a folder from its context menu or from the background inside it."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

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
    IfFileExists "$INSTDIR\kestrel-native.exe" 0 remove_current
    ClearErrors
    Delete "$INSTDIR\kestrel-native.exe"
    IfErrors uninstall_failed
remove_current:
    IfFileExists "$INSTDIR\kestrel.exe" 0 removed_binaries
    ClearErrors
    Delete "$INSTDIR\kestrel.exe"
    IfErrors uninstall_failed
removed_binaries:
    IfFileExists "$INSTDIR\kestrel-path.ps1" 0 no_path_script
    !insertmacro UpdateUserPath Remove
no_path_script:
    DeleteRegKey HKCU "${FOLDER_VERB}"
    DeleteRegKey HKCU "${BACKGROUND_VERB}"
    System::Call 'shell32::SHChangeNotify(l 0x08000000, i 0, p 0, p 0)'
    Delete "$SMPROGRAMS\Kestrel.lnk"
    Delete "$INSTDIR\THIRD-PARTY-LICENSE.txt"
    Delete "$INSTDIR\kestrel-path.ps1"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "${ARP_KEY}"
    DeleteRegValue HKCU "${APP_KEY}" "InstallDir"
    DeleteRegValue HKCU "${APP_KEY}" "PathEnabled"
    DeleteRegValue HKCU "${APP_KEY}" "ExplorerEnabled"
    DeleteRegKey /ifempty HKCU "${APP_KEY}"
    Goto removed
uninstall_failed:
    MessageBox MB_OK|MB_ICONEXCLAMATION "Close Kestrel before uninstalling it." /SD IDOK
    SetErrorLevel 1
    Abort
removed:
SectionEnd
