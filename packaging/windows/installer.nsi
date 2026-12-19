; Zrzur (native) for Windows: a one-click, per-user installer.
;
; Proposal 0036, stage A item 1: no wizard pages, no admin, as Discord. One
; small borderless window in the app's colours (logo, a line in the system's
; language, a thin progress bar; rounded on Windows 11), the app is installed
; to %LOCALAPPDATA%\Programs\Zrzur with Start menu and desktop entries, an
; entry under Settings > Apps, the zrzur:// link scheme, and Zrzur opens by
; itself. (Maher, 2026-12-16: the old NSIS page with its title bar, header
; and greyed buttons looked like a wizard from another age.)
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

; (release 27, B1) the 26.5 desktop app (Tauri, cc.zrzur.ZrzurDesktop) that
; this app replaces: its NSIS uninstall key (tauri-bundler: Uninstall\<product
; name>), its exe, its "open at login" value (tauri-plugin-autostart: the
; product name under Run) and Task Manager's switch for it
!define TAURI_UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Zrzur"
!define TAURI_EXE "zrzur-desktop.exe"
!define TAURI_RUNVALUE "Zrzur"
!define STARTUPAPPROVED "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
!define UNINSTROOT "Software\Microsoft\Windows\CurrentVersion\Uninstall"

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

; numeric X.X.X.X for Windows; a pre-release suffix (-beta.1) is dropped here
!ifndef VINUM
  !define VINUM "${VERSION}"
!endif
VIProductVersion "${VINUM}.0"
VIAddVersionKey /LANG=1033 "ProductName" "${NAME}"
VIAddVersionKey /LANG=1033 "FileDescription" "${NAME} Setup"
VIAddVersionKey /LANG=1033 "CompanyName" "Zrzur"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Zrzur contributors, AGPL-3.0-only"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${VERSION}"

; the logo first in the data: the window shows at once (after the 170 MB
; exe, it waited behind a grey "Setup is loading" box)
ReserveFile "zrzur.ico"

!define MUI_ICON "zrzur.ico"
!define MUI_UNICON "zrzur.ico"
!define MUI_INSTFILESPAGE_COLORS "F0F1F8 0D0E16"
!define MUI_INSTFILESPAGE_PROGRESSBAR "smooth"

; one page: the progress, drawn as Zrzur's own small window (SplashShow)
!define MUI_PAGE_CUSTOMFUNCTION_SHOW SplashShow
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

; the line under the logo, in the seven languages
LangString Installing ${LANG_ENGLISH} "Installing Zrzur…"
LangString Installing ${LANG_ARABIC} "جارٍ تثبيت زرزور…"
LangString Installing ${LANG_GERMAN} "Zrzur wird installiert …"
LangString Installing ${LANG_FRENCH} "Installation de Zrzur…"
LangString Installing ${LANG_SPANISH} "Instalando Zrzur…"
LangString Installing ${LANG_RUSSIAN} "Установка Zrzur…"
LangString Installing ${LANG_SIMPCHINESE} "正在安装 Zrzur…"
LangString Starting ${LANG_ENGLISH} "Starting Zrzur…"
LangString Starting ${LANG_ARABIC} "جارٍ تشغيل زرزور…"
LangString Starting ${LANG_GERMAN} "Zrzur wird gestartet …"
LangString Starting ${LANG_FRENCH} "Démarrage de Zrzur…"
LangString Starting ${LANG_SPANISH} "Iniciando Zrzur…"
LangString Starting ${LANG_RUSSIAN} "Запуск Zrzur…"
LangString Starting ${LANG_SIMPCHINESE} "正在启动 Zrzur…"
LangString Brand ${LANG_ENGLISH} "Zrzur"
LangString Brand ${LANG_ARABIC} "زرزور"
LangString Brand ${LANG_GERMAN} "Zrzur"
LangString Brand ${LANG_FRENCH} "Zrzur"
LangString Brand ${LANG_SPANISH} "Zrzur"
LangString Brand ${LANG_RUSSIAN} "Zrzur"
LangString Brand ${LANG_SIMPCHINESE} "Zrzur"

; the app's colours (zrzur-design: bg_app, fg_primary, fg_muted, accent;
; the bar's track is the raised surface). COLORREF for Win32 is 0xBBGGRR.
!define C_BG "0A0B12"
!define C_FG "F0F1F8"
!define C_MUTED "979BB1"
!define REF_ACCENT 0x5F19E0
!define REF_TRACK 0x2A1D1C

; the status line, changed from the section
Var StatusLine
; the window's dots per inch (96 = 100 %)
Var Dpi
; 1 on a first install (a desktop entry is made then, never again: one the
; person deleted stays deleted across updates)
Var Fresh

; (B1) 1 when a 26.5 (Tauri) copy was found and removed; 1 when it opened
; at login (and Task Manager did not turn it off); 1 when it had a desktop
; shortcut
Var Moved
Var TauriAuto
Var HadDesktop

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

; px at 100 % to px at this window's scale
!macro Px OUT VAL
  IntOp ${OUT} ${VAL} * $Dpi
  IntOp ${OUT} ${OUT} / 96
!macroend

!macro HideItem PARENT ID
  GetDlgItem $R0 ${PARENT} ${ID}
  ShowWindow $R0 ${SW_HIDE}
!macroend

; A static text: $R1 x, $R2 y, $R3 w, $R4 h, then its handle in $R5
!macro Label PARENT TEXT SIZE WEIGHT COLOR
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "${TEXT}", i 0x50000001, i $R1, i $R2, i $R3, i $R4, p ${PARENT}, p 0, p 0, p 0) p .R5'
  !insertmacro Px $R6 ${SIZE}
  IntOp $R6 0 - $R6
  System::Call 'gdi32::CreateFontW(i R6, i 0, i 0, i 0, i ${WEIGHT}, i 0, i 0, i 0, i 1, i 0, i 0, i 5, i 0, w "Segoe UI") p .R7'
  SendMessage $R5 ${WM_SETFONT} $R7 1
  SetCtlColors $R5 ${COLOR} transparent
!macroend

; The progress page as Zrzur's own window: 420 x 260, no title bar or
; buttons, the app's background, logo, name, the status line and a thin
; rounded accent bar; centred on the screen
Function SplashShow
  System::Call 'user32::GetDpiForWindow(p $HWNDPARENT) i .s'
  Pop $Dpi
  ${If} $Dpi < 96
    StrCpy $Dpi 96
  ${EndIf}
  !insertmacro Px $0 420
  !insertmacro Px $1 260

  ; the frame: none of the wizard's parts
  !insertmacro HideItem $HWNDPARENT 1
  !insertmacro HideItem $HWNDPARENT 2
  !insertmacro HideItem $HWNDPARENT 3
  !insertmacro HideItem $HWNDPARENT 1028
  !insertmacro HideItem $HWNDPARENT 1256
  !insertmacro HideItem $HWNDPARENT 1035
  !insertmacro HideItem $HWNDPARENT 1034
  !insertmacro HideItem $HWNDPARENT 1036
  !insertmacro HideItem $HWNDPARENT 1037
  !insertmacro HideItem $HWNDPARENT 1038
  !insertmacro HideItem $HWNDPARENT 1039
  !insertmacro HideItem $HWNDPARENT 1045
  ; a popup without caption, border, system menu or sizing
  System::Call 'user32::GetWindowLongW(p $HWNDPARENT, i -16) i .r2'
  IntOp $2 $2 & 0xFF30FFFF
  IntOp $2 $2 & 0xFF7FFFFF
  IntOp $2 $2 | 0x80000000
  System::Call 'user32::SetWindowLongW(p $HWNDPARENT, i -16, i r2)'
  System::Call 'user32::GetSystemMetrics(i 0) i .r3'
  System::Call 'user32::GetSystemMetrics(i 1) i .r4'
  IntOp $3 $3 - $0
  IntOp $3 $3 / 2
  IntOp $4 $4 - $1
  IntOp $4 $4 / 2
  System::Call 'user32::SetWindowPos(p $HWNDPARENT, p 0, i r3, i r4, i r0, i r1, i 0x24)'
  ; Windows 11: rounded corners (DWMWA_WINDOW_CORNER_PREFERENCE = round)
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 33, *i 2, i 4)'
  SetCtlColors $HWNDPARENT "" ${C_BG}

  ; the page fills it
  FindWindow $5 "#32770" "" $HWNDPARENT
  System::Call 'user32::SetWindowPos(p r5, p 0, i 0, i 0, i r0, i r1, i 0x14)'
  SetCtlColors $5 "" ${C_BG}
  !insertmacro HideItem $5 1006
  !insertmacro HideItem $5 1016
  !insertmacro HideItem $5 1027

  ; the logo, 72 px, from the app's own icon (its alpha over the background)
  !insertmacro Px $6 72
  !insertmacro Px $R2 52
  IntOp $R1 $0 - $6
  IntOp $R1 $R1 / 2
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "", i 0x50000A03, i R1, i R2, i r6, i r6, p r5, p 0, p 0, p 0) p .r7'
  System::Call 'user32::LoadImageW(p 0, w "$PLUGINSDIR\zrzur.ico", i 1, i r6, i r6, i 0x10) p .r8'
  SendMessage $7 0x170 $8 0
  SetCtlColors $7 "" ${C_BG}

  ; the name and the status line
  StrCpy $R1 0
  StrCpy $R3 $0
  !insertmacro Px $R2 136
  !insertmacro Px $R4 32
  !insertmacro Label $5 "$(Brand)" 20 700 ${C_FG}
  !insertmacro Px $R2 170
  !insertmacro Px $R4 22
  !insertmacro Label $5 "$(Installing)" 11 400 ${C_MUTED}
  StrCpy $StatusLine $R5

  ; the bar: 200 x 4, rounded, accent on the raised surface, no frame
  GetDlgItem $9 $5 1004
  System::Call 'uxtheme::SetWindowTheme(p r9, w "", w "")'
  System::Call 'user32::GetWindowLongW(p r9, i -16) i .r2'
  IntOp $2 $2 & 0xFF7FFFFF
  System::Call 'user32::SetWindowLongW(p r9, i -16, i r2)'
  ; no sunken edge (WS_EX_CLIENTEDGE, WS_EX_STATICEDGE); the right-to-left
  ; layout stays, so in Arabic it fills from the right
  System::Call 'user32::GetWindowLongW(p r9, i -20) i .r2'
  IntOp $2 $2 & 0xFFFDFDFF
  ${If} $LANGUAGE == ${LANG_ARABIC}
    IntOp $2 $2 | 0x400000
  ${EndIf}
  System::Call 'user32::SetWindowLongW(p r9, i -20, i r2)'
  !insertmacro Px $R3 200
  !insertmacro Px $R4 4
  !insertmacro Px $R2 210
  IntOp $R1 $0 - $R3
  IntOp $R1 $R1 / 2
  System::Call 'user32::SetWindowPos(p r9, p 0, i R1, i R2, i R3, i R4, i 0x24)'
  SendMessage $9 0x409 0 ${REF_ACCENT}
  SendMessage $9 0x2001 0 ${REF_TRACK}
  IntOp $R5 $R3 + 1
  IntOp $R6 $R4 + 1
  System::Call 'gdi32::CreateRoundRectRgn(i 0, i 0, i R5, i R6, i R4, i R4) p .r2'
  System::Call 'user32::SetWindowRgn(p r9, p r2, i 1)'
FunctionEnd

; (release 27, B1) Moving from the 26.5 desktop app (Tauri). Before this
; installer writes its own shortcuts and link scheme: note whether the old
; app opened at login and had a desktop shortcut, then run its own
; uninstaller silently. Its uninstaller keeps the data (no /DELETEAPPDATA):
; the settings file %APPDATA%\Zrzur\zrzur-desktop.json stays for the new
; app to read (apps/desktop/src/platform/moved.rs). It removes the old
; shortcuts (only those pointing at its own exe), its Apps entry, its Run
; value and its zrzur:// key (only while it points at its own exe); this
; installer then writes its own. A per-machine copy (the MSI, or an NSIS
; per-machine install) needs the administrator: Windows asks once, never
; in a silent install; when the person says no, it stays.
Function MoveFromTauri
  StrCpy $Moved 0
  StrCpy $TauriAuto 0
  StrCpy $HadDesktop 0
  ${If} ${FileExists} "$DESKTOP\${NAME}.lnk"
    StrCpy $HadDesktop 1
  ${EndIf}

  ; open at login: the Run value names the old exe, and Task Manager's
  ; StartupApproved entry (when there is one) is not "off" (odd first byte)
  ReadRegStr $R0 HKCU "${RUNKEY}" "${TAURI_RUNVALUE}"
  ${If} $R0 != ""
    ClearErrors
    ${WordFind} "$R0" "${TAURI_EXE}" "E#" $R1
    ${IfNot} ${Errors}
      StrCpy $TauriAuto 1
      System::Alloc 64
      Pop $R2
      System::Call 'advapi32::RegGetValueW(p 0x80000001, w "${STARTUPAPPROVED}", w "${TAURI_RUNVALUE}", i 0x8, p 0, p R2, *i 64) i .R3'
      ${If} $R3 = 0
        System::Call '*$R2(&i1 .R4)'
        IntOp $R4 $R4 & 1
        ${If} $R4 = 1
          StrCpy $TauriAuto 0
        ${EndIf}
      ${EndIf}
      System::Free $R2
    ${EndIf}
  ${EndIf}

  ; per user (the released NSIS installer): its uninstaller in place
  ; (_?=: ExecWait then waits for it), then what it cannot remove itself
  ReadRegStr $R0 HKCU "${TAURI_UNINSTKEY}" "InstallLocation"
  ${WordReplace} "$R0" '"' "" "+" $R0
  ${If} $R0 != ""
  ${AndIf} ${FileExists} "$R0\${TAURI_EXE}"
  ${AndIf} ${FileExists} "$R0\uninstall.exe"
    StrCpy $Moved 1
    ExecWait '"$R0\uninstall.exe" /S _?=$R0' $R1
    Delete "$R0\uninstall.exe"
    RMDir "$R0"
  ${EndIf}

  ; per machine (64-bit registry view: the x64 installers write there)
  SetRegView 64
  ReadRegStr $R0 HKLM "${TAURI_UNINSTKEY}" "InstallLocation"
  ${WordReplace} "$R0" '"' "" "+" $R0
  ${If} $R0 != ""
  ${AndIf} ${FileExists} "$R0\${TAURI_EXE}"
  ${AndIf} ${FileExists} "$R0\uninstall.exe"
    StrCpy $Moved 1
    ${IfNot} ${Silent}
      ExecShellWait "runas" "$R0\uninstall.exe" "/S"
    ${EndIf}
  ${EndIf}
  ; the MSI: an entry named Zrzur by Zrzur, made by Windows Installer,
  ; installed where the old exe is
  StrCpy $R5 0
  ${Do}
    EnumRegKey $R6 HKLM "${UNINSTROOT}" $R5
    ${If} $R6 == ""
      ${ExitDo}
    ${EndIf}
    IntOp $R5 $R5 + 1
    ReadRegStr $R7 HKLM "${UNINSTROOT}\$R6" "DisplayName"
    ${If} $R7 == "${NAME}"
      ReadRegStr $R8 HKLM "${UNINSTROOT}\$R6" "Publisher"
      ReadRegDWORD $R9 HKLM "${UNINSTROOT}\$R6" "WindowsInstaller"
      ReadRegStr $R0 HKLM "${UNINSTROOT}\$R6" "InstallLocation"
      ${If} $R8 == "Zrzur"
      ${AndIf} $R9 = 1
        ${If} $R0 == ""
        ${OrIf} ${FileExists} "$R0\${TAURI_EXE}"
          StrCpy $Moved 1
          ${IfNot} ${Silent}
            ExecShellWait "runas" "$SYSDIR\msiexec.exe" "/x $R6 /qb- /norestart"
          ${EndIf}
          ${ExitDo}
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${Loop}
  SetRegView lastused

  ; the new app shows one note and carries the old settings over
  ${If} $Moved == 1
    CreateDirectory "$APPDATA\Zrzur Native"
    FileOpen $0 "$APPDATA\Zrzur Native\moved-from-tauri" w
    FileWrite $0 "26.5"
    FileClose $0
  ${EndIf}
FunctionEnd

Section "Install"
  SetShellVarContext current
  StrCpy $Fresh 1
  ${If} ${FileExists} "$INSTDIR\zrzur.exe"
    StrCpy $Fresh 0
  ${EndIf}
  !insertmacro StopRunning
  ; (B1) the 26.5 app goes first: its shortcuts and keys are replaced below
  Call MoveFromTauri
  SetOutPath "$INSTDIR"
  SetOverwrite on
  File "/oname=zrzur.exe" "${EXE}"
  File "LICENSE.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; Start menu
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\zrzur.exe" "" "$INSTDIR\zrzur.exe" 0
  !insertmacro SetShortcutAppId "$SMPROGRAMS\${NAME}.lnk"
  ; the desktop, as Discord: on a first install only; when replacing the
  ; 26.5 app, only if it had one (B1)
  ${If} $Moved == 1
    StrCpy $Fresh $HadDesktop
  ${EndIf}
  ${If} $Fresh == 1
    CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\zrzur.exe" "" "$INSTDIR\zrzur.exe" 0
    !insertmacro SetShortcutAppId "$DESKTOP\${NAME}.lnk"
  ${EndIf}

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
  ; (B1) or the 26.5 app opened at login: this one does now
  ${If} $TauriAuto == 1
    StrCpy $0 "1"
  ${EndIf}
  ${If} $0 != ""
    WriteRegStr HKCU "${RUNKEY}" "${APPID}" '"$INSTDIR\zrzur.exe" --autostart'
  ${EndIf}

  ; open Zrzur, as Discord's installer does (not for a silent install,
  ; except the app's own update: /S /relaunch)
  ${IfNot} ${Silent}
    SendMessage $StatusLine ${WM_SETTEXT} 0 "STR:$(Starting)"
    Exec '"$INSTDIR\zrzur.exe"'
    Sleep 700
  ${ElseIf} $Relaunch == 1
    Exec '"$INSTDIR\zrzur.exe" --relaunch'
  ${EndIf}
SectionEnd

; Started by the app's "Restart now" (setup.exe /S /relaunch, see Relaunch
; above): give the app two seconds to end by itself (StopRunning ends it
; otherwise), start it again when done
Function .onInit
  SetShellVarContext current
  InitPluginsDir
  File "/oname=$PLUGINSDIR\zrzur.ico" "zrzur.ico"
  ; a test build in another language (/DFORCE_LANG=1025 is Arabic)
  !ifdef FORCE_LANG
    StrCpy $LANGUAGE ${FORCE_LANG}
  !endif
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
  Delete "$DESKTOP\${NAME}.lnk"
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
