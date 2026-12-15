; Zrzur (native) for Windows: a one-click, per-user installer.
;
; Proposal 0036, stage A item 1: no wizard pages, no admin. A small window
; shows the progress in the system's language, the app is installed to
; %LOCALAPPDATA%\Programs\Zrzur with a Start menu entry, an entry under
; Settings > Apps, the zrzur:// link scheme, and Zrzur opens by itself.
;
; Build: packaging/build-windows.ps1 (passes VERSION, EXE, OUTFILE).
; Silent: setup.exe /S (installs, does not start the app).
; Saved as UTF-8 with a byte order mark (NSIS reads it as Unicode only then).

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!ifndef EXE
  !error "pass /DEXE=<path to zrzur.exe>"
!endif
!ifndef OUTFILE
  !define OUTFILE "Zrzur-${VERSION}-setup.exe"
!endif

!define NAME "Zrzur"
; the app's AppUserModelID (apps/desktop/src/platform/identity.rs)
!define APPID "cc.zrzur.ZrzurNative"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPID}"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define SCHEME "zrzur"

!include MUI2.nsh
!include LogicLib.nsh
!include x64.nsh
!include FileFunc.nsh
!include WordFunc.nsh
!include Win\COM.nsh
!include Win\Propkey.nsh

Name "${NAME}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Zrzur"
BrandingText "${NAME} ${VERSION}"
ShowInstDetails nevershow
ShowUninstDetails nevershow
AutoCloseWindow true

VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1033 "ProductName" "${NAME}"
VIAddVersionKey /LANG=1033 "FileDescription" "${NAME} Setup"
VIAddVersionKey /LANG=1033 "CompanyName" "Zrzur"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Zrzur contributors, AGPL-3.0-only"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${VERSION}"

!define MUI_ICON "zrzur.ico"
!define MUI_UNICON "zrzur.ico"
!define MUI_INSTFILESPAGE_COLORS "F0F1F8 0D0E16"
!define MUI_INSTFILESPAGE_PROGRESSBAR "smooth"

; one page: the progress (its title and text come translated with NSIS)
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_INSTFILES

; the seven languages; the system's language is chosen without asking
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Arabic"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "SimpChinese"

; 1 when started by the app's "Restart now" (apps/desktop/src/platform/update.rs
; runs setup.exe /S /relaunch, no shell in between)
Var Relaunch

; Ends a running Zrzur from this folder only (never another copy elsewhere)
!macro StopRunning
  ; the 64-bit PowerShell: a 32-bit one cannot read a 64-bit process's path
  ; the path inside a single-quoted PowerShell string: a ' in it (a
  ; profile folder like O'Brien) is doubled, or the command breaks
  ${WordReplace} "$INSTDIR\zrzur.exe" "'" "''" "+" $R9
  ${DisableX64FSRedirection}
  nsExec::Exec `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "Get-Process zrzur -ErrorAction SilentlyContinue | Where-Object { $$_.Path -eq '$R9' } | Stop-Process -Force"`
  Pop $0
  ${EnableX64FSRedirection}
  Sleep 500
!macroend

; Gives a shortcut the app's AppUserModelID, so the taskbar groups the
; window with it and notifications use its name and icon
!macro SetShortcutAppId LNK
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      ${IPersistFile::Load} $1 '("${LNK}",2)'
      ${IUnknown::QueryInterface} $0 '("${IID_IPropertyStore}",.r2)'
      ${If} $2 P<> 0
        System::Call 'shlwapi::SHStrDupW(w "${APPID}", *p .r4)'
        System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID})p.r5'
        ; PROPVARIANT on x86: vt, 6 reserved bytes, the string pointer
        System::Call '*(&i2 ${VT_LPWSTR}, &i6, p r4, &i4)p.r6'
        ${IPropertyStore::SetValue} $2 '(r5,r6)'
        ${IPropertyStore::Commit} $2 ""
        ${IUnknown::Release} $2 ""
        System::Free $5
        System::Free $6
        System::Call 'ole32::CoTaskMemFree(p r4)'
        ${IPersistFile::Save} $1 '("${LNK}",1)'
      ${EndIf}
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
!macroend

Section "Install"
  SetShellVarContext current
  !insertmacro StopRunning
  SetOutPath "$INSTDIR"
  SetOverwrite on
  File "/oname=zrzur.exe" "${EXE}"
  File "LICENSE.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; Start menu
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\zrzur.exe" "" "$INSTDIR\zrzur.exe" 0
  !insertmacro SetShortcutAppId "$SMPROGRAMS\${NAME}.lnk"

  ; Settings > Apps
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\zrzur.exe,0"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "Zrzur"
  WriteRegStr HKCU "${UNINSTKEY}" "URLInfoAbout" "https://zrzur.com"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" "$0"

  ; zrzur:// links (invites from the website)
  WriteRegStr HKCU "Software\Classes\${SCHEME}" "" "URL:${NAME}"
  WriteRegStr HKCU "Software\Classes\${SCHEME}" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\${SCHEME}\DefaultIcon" "" "$INSTDIR\zrzur.exe,0"
  ; --url: the app reads only the one argument after it as the link, never
  ; options (a link with a quote in it cannot add --api)
  WriteRegStr HKCU "Software\Classes\${SCHEME}\shell\open\command" "" '"$INSTDIR\zrzur.exe" --url "%1"'

  ; an existing "open when the computer starts" follows the new exe
  ReadRegStr $0 HKCU "${RUNKEY}" "${APPID}"
  ${If} $0 != ""
    WriteRegStr HKCU "${RUNKEY}" "${APPID}" '"$INSTDIR\zrzur.exe" --autostart'
  ${EndIf}

  ; open Zrzur, as Discord's installer does (not for a silent install,
  ; except the app's own update: /S /relaunch)
  ${IfNot} ${Silent}
    Exec '"$INSTDIR\zrzur.exe"'
  ${ElseIf} $Relaunch == 1
    Exec '"$INSTDIR\zrzur.exe" --relaunch'
  ${EndIf}
SectionEnd

; Started by the app's "Restart now" (setup.exe /S /relaunch, see Relaunch
; above): give the app two seconds to end by itself (StopRunning ends it
; otherwise), start it again when done
Function .onInit
  SetShellVarContext current
  StrCpy $Relaunch 0
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/relaunch" $1
  ${IfNot} ${Errors}
    StrCpy $Relaunch 1
    Sleep 2000
  ${EndIf}
FunctionEnd

Function un.onInit
  SetShellVarContext current
FunctionEnd

Section "Uninstall"
  !insertmacro StopRunning
  Delete "$INSTDIR\zrzur.exe"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  DeleteRegKey HKCU "${UNINSTKEY}"
  DeleteRegValue HKCU "${RUNKEY}" "${APPID}"
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\${APPID}"
  ; the link scheme only while it still points here (another Zrzur may own it)
  ReadRegStr $0 HKCU "Software\Classes\${SCHEME}\shell\open\command" ""
  ${If} $0 == '"$INSTDIR\zrzur.exe" --url "%1"'
    DeleteRegKey HKCU "Software\Classes\${SCHEME}"
  ${ElseIf} $0 == '"$INSTDIR\zrzur.exe" "%1"'
    DeleteRegKey HKCU "Software\Classes\${SCHEME}"
  ${EndIf}
  ; settings and the signed-in account (%APPDATA%\Zrzur Native, Credential
  ; Manager) stay, as with Discord: a reinstall finds them
SectionEnd
