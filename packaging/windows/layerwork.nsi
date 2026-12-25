Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "WordFunc.nsh"
!include "payload.nsh"

!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Layerwork"
!define ROOT "$LOCALAPPDATA\Programs\Layerwork"
!define LINK "$SMPROGRAMS\Layerwork.lnk"
!define MUI_ICON "payload\layerwork.ico"
!define MUI_UNICON "payload\layerwork.ico"
Name "Layerwork ${VERSION}"
OutFile "${SETUP}"
InstallDir "${ROOT}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1033 "ProductName" "Layerwork"
VIAddVersionKey /LANG=1033 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "FileDescription" "Layerwork Setup"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}.0"
VIAddVersionKey /LANG=1033 "CompanyName" "Layerwork contributors"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Layerwork contributors"

!define MUI_WELCOMEPAGE_TEXT "Setup installs Layerwork for your Windows account. Close any open Layerwork windows before continuing.$\r$\n$\r$\nYour projects and filament library stay where they are. Install Git for Windows before creating projects."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TEXT "You can now open Layerwork from the Start menu."
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

!macro Stop message
    MessageBox MB_OK|MB_ICONSTOP "${message}" /SD IDOK
    SetErrorLevel 1
    Abort
!macroend

; A replaced directory must never redirect cleanup into external files.
!macro PlainFolder folder
    StrCpy $8 "${folder}"
    System::Call 'kernel32::GetFileAttributesW(w r8)i.r9'
    ${If} $9 != -1
        IntOp $9 $9 & 0x400
        ${If} $9 != 0
            !insertmacro Stop "The Layerwork program directory contains a link. Check the installation before continuing."
        ${EndIf}
    ${EndIf}
!macroend

Function .onInit
    SetShellVarContext current
    SetRegView 64
    ${IfNot} ${RunningX64}
        !insertmacro Stop "Layerwork requires 64-bit Windows."
    ${EndIf}
    ; Only the per-user application directory belongs to this installer.
    StrCpy $INSTDIR "${ROOT}"
    !insertmacro CheckFolders
FunctionEnd

Function un.onInit
    SetShellVarContext current
    SetRegView 64
    ReadRegStr $0 HKCU "${KEY}" "InstallLocation"
    ${If} $0 != "${ROOT}"
    ${OrIf} $INSTDIR != "${ROOT}"
        !insertmacro Stop "Run the registered Layerwork uninstaller for this account."
    ${EndIf}
    !insertmacro CheckFolders
FunctionEnd

Section "Layerwork"
    ReadRegStr $0 HKCU "${KEY}" "InstallLocation"
    ${If} $0 != ""
        ${If} $0 != "$INSTDIR"
            Goto occupied
        ${EndIf}
        ReadRegStr $1 HKCU "${KEY}" "DisplayVersion"
        ${VersionCompare} "$1" "${VERSION}" $2
        ${If} $2 == 1
            !insertmacro Stop "A newer Layerwork version is already installed."
        ${EndIf}
        ; The previous release knows exactly which helpers and DLLs it owns.
        ; _?= prevents an asynchronous uninstaller copy during an upgrade.
        ClearErrors
        ExecWait '"$INSTDIR\Uninstall.exe" /S _?=$INSTDIR' $1
        ${If} ${Errors}
        ${OrIf} $1 != 0
            !insertmacro Stop "Close Layerwork and retry the upgrade."
        ${EndIf}
        Delete "$INSTDIR\Uninstall.exe"
    ${EndIf}

    IfFileExists "$INSTDIR\Uninstall.exe" occupied 0
    IfFileExists "${LINK}" occupied 0
    !insertmacro RequireFree
    ClearErrors
    !insertmacro InstallFiles
    SetOutPath "$INSTDIR"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortCut "${LINK}" "$INSTDIR\layerwork.exe" "" "$INSTDIR\layerwork.ico"
    WriteRegStr HKCU "${KEY}" "DisplayName" "Layerwork"
    WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${KEY}" "Publisher" "Layerwork contributors"
    WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\layerwork.ico"
    WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${KEY}" "EstimatedSize" ${INSTALLED_KIB}
    WriteRegDWORD HKCU "${KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
    ${If} ${Errors}
        !insertmacro Stop "Layerwork could not finish installing. Check available space and account permissions."
    ${EndIf}
    SetErrorLevel 0
    Goto done
occupied:
    !insertmacro Stop "A file in the Layerwork install location or Start menu is already in use. Setup will leave it untouched."
done:
SectionEnd

Section "Uninstall"
    ; Explicit files, then empty directories only. Leave all other files,
    ; projects, settings, credentials, and library records in place.
    !insertmacro RemoveFiles
    Delete "${LINK}"
    DeleteRegKey HKCU "${KEY}"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    SetErrorLevel 0
    Goto done
locked:
    !insertmacro Stop "Close Layerwork before uninstalling or upgrading."
done:
SectionEnd
